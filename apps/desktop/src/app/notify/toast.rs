//! Windows' notifications: toasts, with the sender's picture, a box to
//! type a reply in and core's buttons, replaced and taken down by the
//! chat's tag. This file says what a toast is and keeps track of the ones
//! up; Windows' side of it is winrt.rs, which tests stand in for.
//!
//! A toast's picture is a file Windows reads for as long as the toast is
//! up (its list too), so [`Keeper`] deletes each with its toast, and all
//! of them when we quit. A leftover from a crash goes at a later start
//! (photo.rs).
//!
//! A press reaches us through the toast's own event and through our COM
//! class (winrt.rs says why both), so each toast is numbered and only its
//! first press counts: a typed reply must never go twice.

use super::own::{Command, Event, Kind, Note, BODY_MAX, TITLE_MAX};
use super::{photo, REPLY};
use guild_core::notify_buttons::{buttons, fit};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

#[cfg(windows)]
mod winrt;

/// The reply box's id: what's typed comes back under it.
const BOX: &str = "reply";
/// Pictures kept at once: Windows' list keeps 20 toasts an app.
const PICTURES: usize = 20;

/// Post through Windows from now on, on a thread of our own: its calls can
/// wait on the notification service.
#[cfg(windows)]
pub(super) fn start(commands: UnboundedSender<Command>, posts: UnboundedReceiver<Command>, events: UnboundedSender<Event>) {
    let presses = Presses::new(events.clone(), commands);
    let worker = std::thread::Builder::new().name("sigcord-notifications".into()).spawn(move || {
        winrt::enter();
        // Held as long as we post: it's how Windows reaches us.
        let _class = winrt::serve(&presses).inspect_err(|e| tracing::warn!("notifications: presses in Windows' list won't reach us: {e}"));
        winrt::introduce();
        photo::sweep_stale();
        Keeper::new(winrt::Toasts::new(presses), photo::dir(), events).run(posts);
    });
    if let Err(e) = worker {
        tracing::warn!("notifications: no worker thread: {e}");
    }
}

/// A toast as Windows takes it.
#[derive(Clone, Debug)]
struct Made {
    /// Windows' tag for it (64 characters at most), from ours.
    key: String,
    #[cfg_attr(not(windows), allow(dead_code))]
    n: u64,
    xml: String,
    /// Into Windows' list, in the last one's place, without popping up.
    #[cfg_attr(not(windows), allow(dead_code))]
    quiet: bool,
}

/// Where toasts go up and come down.
trait Shelf {
    fn show(&mut self, t: &Made) -> Result<(), String>;
    fn remove(&mut self, key: &str);
}

/// One that's up.
struct Up {
    tag: String,
    n: u64,
    photo: Option<PathBuf>,
}

impl Up {
    fn drop_photo(&mut self) {
        if let Some(p) = self.photo.take() {
            let _ = std::fs::remove_file(p);
        }
    }
}

struct Keeper<S> {
    shelf: S,
    /// Where pictures are written; None and they go without.
    dir: Option<PathBuf>,
    events: UnboundedSender<Event>,
    /// Oldest first.
    up: Vec<Up>,
}

impl<S: Shelf> Keeper<S> {
    fn new(shelf: S, dir: Option<PathBuf>, events: UnboundedSender<Event>) -> Self {
        Keeper { shelf, dir, events, up: vec![] }
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    fn run(mut self, mut posts: UnboundedReceiver<Command>) {
        while let Some(c) = posts.blocking_recv() {
            self.on(c);
        }
    }

    fn on(&mut self, c: Command) {
        match c {
            Command::Show(note) => self.show(note),
            Command::Dismiss(tag) => {
                // Also one from before a restart, which only Windows knows.
                self.shelf.remove(&key(&tag));
                self.forget(|u| u.tag == tag);
            }
            Command::Gone(n) => self.forget(|u| u.n == n),
            // The toasts stay, as the Mac's do, and a click starts us; the
            // pictures don't.
            Command::Quit(done) => {
                self.forget(|_| true);
                let _ = done.send(());
            }
        }
    }

    fn show(&mut self, note: Box<Note>) {
        // Less of the one that's up; nothing where none is.
        if note.quiet && !self.up.iter().any(|u| u.tag == note.tag) {
            return;
        }
        let n = number();
        let photo = note.photo.as_ref().zip(self.dir.as_deref()).and_then(|(img, dir)| {
            photo::write_new(dir, &photo::png(img)).inspect_err(|e| tracing::warn!("notification picture: {e}")).ok()
        });
        let made = Made { key: key(&note.tag), n, xml: xml(&note, n, photo.as_deref()), quiet: note.quiet || note.silent };
        let mut up = Up { tag: note.tag.clone(), n, photo };
        match self.shelf.show(&made) {
            Ok(()) => {
                // It took the place of the chat's last.
                self.forget(|u| u.tag == note.tag);
                self.up.push(up);
                while self.up.len() > PICTURES {
                    self.up.remove(0).drop_photo();
                }
            }
            // The one that's up stays, saying a little more than is left.
            Err(e) if note.quiet => {
                tracing::warn!("notification not changed: {e}");
                up.drop_photo();
            }
            Err(e) => {
                tracing::warn!("notification not shown, so it shows in the window: {e}");
                up.drop_photo();
                let _ = self.events.send(Event::NotShown(note));
            }
        }
    }

    fn forget(&mut self, which: impl Fn(&Up) -> bool) {
        self.up.retain_mut(|u| {
            let gone = which(u);
            if gone {
                u.drop_photo();
            }
            !gone
        });
    }
}

/// Presses, from whichever way Windows tells us, on whichever thread.
#[derive(Clone)]
struct Presses {
    events: UnboundedSender<Event>,
    commands: UnboundedSender<Command>,
    /// Toasts already pressed, the last few.
    done: Arc<Mutex<VecDeque<u64>>>,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl Presses {
    fn new(events: UnboundedSender<Event>, commands: UnboundedSender<Command>) -> Self {
        Presses { events, commands, done: Default::default() }
    }

    /// `args` are the toast's or its button's (`press_args`); `typed` the
    /// reply box, which comes with a press anywhere on the toast.
    fn pressed(&self, args: &str, typed: Option<String>) {
        let Some((action, n, tag)) = read_args(args) else {
            tracing::debug!("a toast with none of our arguments was pressed");
            return;
        };
        {
            let mut done = self.done.lock().unwrap_or_else(|e| e.into_inner());
            if done.contains(&n) {
                return;
            }
            done.push_back(n);
            if done.len() > 64 {
                done.pop_front();
            }
        }
        let typed = typed.filter(|_| action.as_deref() == Some(REPLY));
        let _ = self.events.send(Event::Pressed { tag, action, typed, token: None });
        self.gone(n);
    }

    /// A toast is gone for good: pressed, or swept away by the person.
    fn gone(&self, n: u64) {
        let _ = self.commands.send(Command::Gone(n));
    }
}

/// A number no other toast has, one from before a restart included.
fn number() -> u64 {
    static LAST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    use std::sync::atomic::Ordering::Relaxed;
    let now = super::now_ms();
    LAST.try_update(Relaxed, Relaxed, |last| Some(now.max(last + 1))).map_or(now, |last| now.max(last + 1))
}

/// Our tag as Windows' (ours can be longer than its 64): FNV-1a, the same
/// in every run and build, so one from before a restart is replaced too.
fn key(tag: &str) -> String {
    let h = tag.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3));
    format!("{h:016x}")
}

/// What a press hands back: the button's id ("open" for the toast), the
/// toast's number and our tag.
fn press_args(action: &str, n: u64, tag: &str) -> String {
    format!("{action}|{n}|{tag}")
}

fn read_args(args: &str) -> Option<(Option<String>, u64, String)> {
    let mut parts = args.splitn(3, '|');
    let (action, n, tag) = (parts.next()?, parts.next()?.parse().ok()?, parts.next()?);
    Some(((action != "open").then(|| action.to_string()), n, tag.to_string()))
}

/// The toast's XML (Microsoft's "Toast content schema").
fn xml(note: &Note, n: u64, photo: Option<&Path>) -> String {
    let arg = |action: &str| escape(&press_args(action, n, &note.tag));
    let words = buttons();
    // A ring's stays up the longer time (25 s), then in Windows' list
    // until the ring ends and we take it down.
    let long = if note.kind == Kind::Ring { r#" duration="long""# } else { "" };
    let picture = photo.map(|p| format!(r#"<image placement="appLogoOverride" hint-crop="circle" src="{}"/>"#, escape(&file_uri(p)))).unwrap_or_default();
    let mut actions = String::new();
    for (id, label) in &note.buttons {
        let (label, arg) = (escape(label), arg(id));
        if *id == REPLY {
            // The box goes before the buttons, and this one sits beside it.
            actions.insert_str(0, &format!(r#"<input id="{BOX}" type="text" placeHolderContent="{}"/>"#, escape(words.reply_placeholder)));
            actions.push_str(&format!(r#"<action content="{label}" arguments="{arg}" hint-inputId="{BOX}"/>"#));
        } else {
            actions.push_str(&format!(r#"<action content="{label}" arguments="{arg}"/>"#));
        }
    }
    if !actions.is_empty() {
        actions = format!("<actions>{actions}</actions>");
    }
    format!(
        r#"<toast launch="{}"{long}><visual><binding template="ToastGeneric"><text>{}</text><text>{}</text>{picture}</binding></visual>{actions}<audio silent="true"/></toast>"#,
        arg("open"),
        escape(&fit(&note.title, TITLE_MAX)),
        escape(&fit(&note.body, BODY_MAX)),
    )
}

/// Other people write what's in here: text, never markup.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

/// A path as a file: address, as Windows' own `Uri` writes it.
fn file_uri(p: &Path) -> String {
    let mut out = String::from("file:///");
    for b in p.to_string_lossy().replace('\\', "/").trim_start_matches('/').bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' | b':' => out.push(b as char),
            b => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests;
