//! Linux's notifications: org.freedesktop.Notifications on the session
//! bus (Desktop Notifications Specification 1.2 and 1.3), which the
//! desktop's own server answers. What each can do differs, so it's asked
//! (GetCapabilities), and a post has only that: buttons where it has
//! them; Reply typed in it where it says "inline-reply" (KDE's), else a
//! button that opens the chat; the body escaped where it reads markup,
//! since other people write it. The picture travels in the message as
//! pixels, so no file is ever written for it.
//!
//! The server gives each notification a number. We keep the number of
//! each tag's, to replace it with a newer one and to close it.

use super::own::{Command, Event, Kind, Note, APP_ID, APP_NAME, BODY_MAX, TITLE_MAX};
use super::{MARK_READ, REPLY};
use guild_core::notify_buttons::{buttons, fit, OPEN};
use std::collections::HashMap;
use std::time::Duration;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use zbus::export::futures_core::Stream;
use zbus::proxy::{OwnerChangedStream, SignalStream};
use zbus::zvariant::Value;
use zbus::{Message, Proxy};

const SERVICE: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";
/// A server that doesn't answer mustn't hold the next one up.
const ANSWER: Duration = Duration::from_secs(10);
/// KDE's Reply typed in the notification: this action, and a signal of
/// its own with the text.
const INLINE_REPLY: &str = "inline-reply";
/// Why one closed (NotificationClosed): its time was up.
const EXPIRED: u32 = 1;
/// Kept of a server's list, the newest: enough for any list someone reads.
const LISTED: usize = 200;

/// What the server can show.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Caps {
    actions: bool,
    body: bool,
    markup: bool,
    inline_reply: bool,
    /// It keeps what isn't seen (else it's gone after a moment).
    persistence: bool,
    /// One that takes another's place pops up again. It mustn't by the
    /// spec ("no flicker or other visual cues"), and KDE's doesn't, but
    /// GNOME's does, and Cinnamon's, made from it (each says it's GNOME's).
    pops_again: bool,
    /// The picture's hint, by its version of the spec.
    image: &'static str,
}

impl Caps {
    fn new(caps: &[String], vendor: &str, spec: &str) -> Caps {
        let has = |c: &str| caps.iter().any(|x| x == c);
        let mut v = spec.split('.').map(|n| n.trim().parse::<u32>().unwrap_or(0));
        let version = (v.next().unwrap_or(0), v.next().unwrap_or(0));
        Caps {
            actions: has("actions"),
            body: has("body"),
            markup: has("body-markup"),
            inline_reply: has("inline-reply"),
            persistence: has("persistence"),
            pops_again: vendor == "GNOME",
            image: match version {
                (1, 0) => "icon_data",
                (1, 1) => "image_data",
                _ => "image-data",
            },
        }
    }
}

/// Notify's arguments after the app's name, the number it replaces and
/// its icon.
#[derive(Debug)]
struct Args {
    summary: String,
    body: String,
    actions: Vec<String>,
    hints: HashMap<&'static str, Value<'static>>,
    expire: i32,
}

fn args(note: &Note, caps: &Caps) -> Args {
    // The title is plain text by the spec, whatever the body is.
    let (mut summary, mut body) = (fit(&note.title, TITLE_MAX), fit(&note.body, BODY_MAX));
    if !caps.body {
        summary = guild_core::tr!("{title}: {body}", in "a notification on a computer that gives it one line", title = summary, body = std::mem::take(&mut body));
    } else if caps.markup {
        body = escape(&body);
    }
    let mut hints: HashMap<&'static str, Value<'static>> = HashMap::from([
        ("desktop-entry", APP_ID.into()),
        // Quiet, as the Mac's are: a call has its own ringing.
        ("suppress-sound", true.into()),
        // Low: into GNOME's list without a banner.
        ("urgency", u8::from(!note.silent).into()),
    ]);
    match note.kind {
        Kind::Chat => drop(hints.insert("category", "im.received".into())),
        Kind::Ring => drop(hints.insert("category", "call.incoming".into())),
        Kind::Plain => {}
    }
    let mut actions = vec![];
    if caps.actions {
        let mut add = |id: &str, label: &str| actions.extend([id.to_string(), label.to_string()]);
        // A click on it; some draw this as a button with its label.
        add("default", OPEN.text());
        for (id, label) in &note.buttons {
            if *id == REPLY && caps.inline_reply {
                let words = buttons();
                add(INLINE_REPLY, label);
                hints.insert("x-kde-reply-placeholder-text", words.reply_placeholder.into());
                hints.insert("x-kde-reply-submit-button-text", words.send.into());
            } else {
                add(id, label);
            }
        }
    }
    if let Some(p) = &note.photo {
        let (w, h) = (p.width() as i32, p.height() as i32);
        hints.insert(caps.image, Value::new((w, h, w * 4, true, 8i32, 4i32, p.as_raw().clone())));
    }
    // The server's own time, then its list. A ring's stays while it rings
    // on a server without one (we close it when the ring ends).
    let expire = if note.kind == Kind::Ring && !caps.persistence { 0 } else { -1 };
    Args { summary, body, actions, hints, expire }
}

/// Text as body-markup shows it unchanged.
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

/// The button a server's action key stands for; None for the
/// notification itself.
fn action_of(key: &str) -> Option<&'static str> {
    match key {
        MARK_READ => Some(MARK_READ),
        REPLY | INLINE_REPLY => Some(REPLY),
        _ => None,
    }
}

/// The desktop's server, once it has answered.
struct Server {
    proxy: Proxy<'static>,
    signals: SignalStream<'static>,
    owner: OwnerChangedStream<'static>,
    /// None until asked, and again after another takes its place.
    caps: Option<Caps>,
    /// Up now: each tag's number.
    ids: HashMap<String, u32>,
    /// Those that ran their time and that the server keeps in its list:
    /// closed, but still there to take down (KDE's; GNOME's says nothing
    /// until one leaves its list too).
    listed: Vec<(String, u32)>,
    /// What lets our window come forward for the press that follows it
    /// (Wayland), and for which.
    token: Option<(u32, String)>,
}

impl Server {
    /// The bus at `address` (a test's own), else the session's.
    async fn connect(address: Option<&str>) -> zbus::Result<Server> {
        let conn = match address {
            Some(a) => zbus::connection::Builder::address(a)?.build().await?,
            None => zbus::Connection::session().await?,
        };
        let proxy = Proxy::new_owned(conn, SERVICE, PATH, SERVICE).await?;
        // Asked first: it starts the server, where the desktop only does
        // so when it's needed.
        let caps = Self::ask(&proxy).await?;
        let signals = proxy.receive_all_signals().await?;
        let owner = proxy.receive_owner_changed().await?;
        Ok(Server { proxy, signals, owner, caps: Some(caps), ids: HashMap::new(), listed: vec![], token: None })
    }

    async fn ask(proxy: &Proxy<'_>) -> zbus::Result<Caps> {
        let caps: Vec<String> = answer(proxy.call("GetCapabilities", &())).await?;
        let (name, vendor, version, spec): (String, String, String, String) = answer(proxy.call("GetServerInformation", &())).await?;
        let all = Caps::new(&caps, &vendor, &spec);
        tracing::info!("notifications: {name} {version} (spec {spec}): {all:?}");
        Ok(all)
    }

    async fn show(&mut self, note: &Note) -> zbus::Result<()> {
        let caps = match self.caps {
            Some(c) => c,
            None => *self.caps.insert(Self::ask(&self.proxy).await?),
        };
        // What's up says more than is left to say, and stays so where
        // saying less would pop up as if it were new.
        if note.quiet && (caps.pops_again || !self.ids.contains_key(&note.tag)) {
            return Ok(());
        }
        let a = args(note, &caps);
        let replaces = self.ids.get(&note.tag).copied().unwrap_or(0);
        // Not translated: the call's name.
        let id: u32 = answer(self.proxy.call("Notify", &(APP_NAME, replaces, "", a.summary, a.body, a.actions, a.hints, a.expire))).await?;
        self.ids.insert(note.tag.clone(), id);
        Ok(())
    }

    async fn dismiss(&mut self, tag: &str) {
        let listed = self.listed.extract_if(.., |(t, _)| t == tag).map(|(_, id)| id);
        for id in listed.chain(self.ids.remove(tag)).collect::<Vec<_>>() {
            if let Err(e) = answer(self.proxy.call::<_, _, ()>("CloseNotification", &(id,))).await {
                // Gone already: some servers say so as an error.
                tracing::debug!("notification not closed: {e}");
            }
        }
    }

    /// A signal: a press on one of ours, or one gone. Servers may tell
    /// everyone about every app's, so only our own numbers count.
    fn heard(&mut self, m: &Message) -> Option<Event> {
        let header = m.header();
        let body = m.body();
        let tag_of = |id: u32| self.ids.iter().find(|(_, i)| **i == id).map(|(t, _)| t.clone());
        match header.member()?.as_str() {
            "ActivationToken" => {
                self.token = body.deserialize().ok();
                None
            }
            "ActionInvoked" => {
                let (id, key): (u32, String) = body.deserialize().ok()?;
                let tag = tag_of(id)?;
                let token = self.token.take().filter(|(i, _)| *i == id).map(|(_, t)| t);
                Some(Event::Pressed { tag, action: action_of(&key).map(str::to_string), typed: None, token })
            }
            "NotificationReplied" => {
                let (id, text): (u32, String) = body.deserialize().ok()?;
                Some(Event::Pressed { tag: tag_of(id)?, action: Some(REPLY.into()), typed: Some(text), token: None })
            }
            "NotificationClosed" => {
                let (id, why): (u32, u32) = body.deserialize().ok()?;
                self.listed.retain(|(_, i)| *i != id);
                let gone: Vec<_> = self.ids.extract_if(|_, i| *i == id).collect();
                if why == EXPIRED && self.caps.is_some_and(|c| c.persistence) {
                    self.listed.extend(gone);
                    let most = self.listed.len().saturating_sub(LISTED);
                    self.listed.drain(..most);
                }
                None
            }
            _ => None,
        }
    }
}

// Not translated: for the log.
async fn answer<T>(call: impl std::future::Future<Output = zbus::Result<T>>) -> zbus::Result<T> {
    match tokio::time::timeout(ANSWER, call).await {
        Ok(r) => r,
        Err(_) => Err(zbus::Error::Failure("the notification server didn't answer".into())),
    }
}

async fn next<S: Stream + Unpin>(s: &mut S) -> Option<S::Item> {
    std::future::poll_fn(|cx| std::pin::Pin::new(&mut *s).poll_next(cx)).await
}

/// Something from the server's side.
enum Heard {
    Signal(Option<Message>),
    Owner(bool),
}

async fn listen(server: &mut Option<Server>) -> Heard {
    match server {
        Some(s) => tokio::select! {
            m = next(&mut s.signals) => Heard::Signal(m),
            o = next(&mut s.owner) => Heard::Owner(o.is_some()),
        },
        None => std::future::pending().await,
    }
}

/// Post and take down what `commands` say, in order, and tell of presses,
/// until the app lets go of it. Connects on the first post.
pub(super) async fn run(address: Option<String>, mut commands: UnboundedReceiver<Command>, events: UnboundedSender<Event>) {
    let mut server: Option<Server> = None;
    loop {
        tokio::select! {
            // What the server has said comes first: one it closed isn't up any
            // more, for the next post to take its place.
            biased;
            h = listen(&mut server) => match h {
                Heard::Signal(Some(m)) => {
                    if let Some(e) = server.as_mut().and_then(|s| s.heard(&m)) {
                        let _ = events.send(e);
                    }
                }
                // Another server, or none: its numbers mean nothing now.
                Heard::Owner(true) => {
                    if let Some(s) = &mut server {
                        s.caps = None;
                        s.ids.clear();
                        s.listed.clear();
                    }
                }
                // The bus closed.
                Heard::Signal(None) | Heard::Owner(false) => server = None,
            },
            c = commands.recv() => match c {
                None => return,
                // None up to say less in the place of.
                Some(Command::Show(note)) if note.quiet && server.is_none() => {}
                Some(Command::Show(note)) => {
                    if server.is_none() {
                        server = Server::connect(address.as_deref()).await.inspect_err(|e| tracing::warn!("no notification server, so they show in the window: {e}")).ok();
                    }
                    let shown = match &mut server {
                        Some(s) => s.show(&note).await.inspect_err(|e| tracing::warn!("notification not shown: {e}")).is_ok(),
                        None => false,
                    };
                    if !shown {
                        // Ask anew next time: it may have gone, or changed.
                        server = None;
                        let _ = events.send(Event::NotShown(note));
                    }
                }
                Some(Command::Dismiss(tag)) => {
                    if let Some(s) = &mut server {
                        s.dismiss(&tag).await;
                    }
                }
                Some(Command::Quit(done)) => {
                    // Nobody would hear their buttons, and unlike the Mac
                    // nothing starts us for one.
                    if let Some(s) = &mut server {
                        for tag in s.ids.keys().cloned().collect::<Vec<_>>() {
                            s.dismiss(&tag).await;
                        }
                    }
                    let _ = done.send(());
                }
                Some(Command::Gone(_)) => {}
            },
        }
    }
}

#[cfg(test)]
pub(super) mod fake;
#[cfg(test)]
mod tests;
