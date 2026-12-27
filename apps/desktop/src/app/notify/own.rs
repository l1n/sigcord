//! Linux's and Windows' system notifications, posted by us rather than
//! GPUI: with Reply, Mark As Read, the sender's picture and taking one
//! back, as the Mac's have (mac.rs). GPUI's have no typed reply and no
//! picture, and on Linux can't be taken back. Linux's are
//! org.freedesktop.Notifications (linux.rs), Windows' toasts (toast.rs).
//!
//! What a notification says, its buttons and what a press does are core's
//! and notify.rs's, the same on every desktop. A [`Center`] takes posts and
//! withdrawals in order; what comes back goes through
//! `notification_response`, as the Mac's do. One the system can't show (no
//! notification service, Wine) shows in our own window instead, as a bare
//! Mac binary's do.

// The tests of all but `start` run on the Mac too.
#![cfg_attr(target_os = "macos", allow(dead_code))]

use super::making::{Making, Ticket};
use super::*;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use tokio::sync::oneshot;

/// Who's notifying: the bundle id, as everywhere (main.rs).
pub(super) const APP_ID: &str = "org.signalguilds.desktop";
pub(super) const APP_NAME: &str = "sigcord";
/// The most of a title and a body we hand over; the Mac cuts them itself.
pub(super) const TITLE_MAX: usize = 120;
pub(super) const BODY_MAX: usize = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// A chat's messages (and a failed reply's).
    Chat,
    /// A call ringing: up until the ring ends, when we take it down.
    Ring,
    /// An event, a summary, the friend map, an update.
    Plain,
}

#[derive(Clone, Debug)]
pub(super) struct Note {
    /// A newer one with the same tag takes its place, and presses carry it.
    pub tag: String,
    pub title: String,
    pub body: String,
    /// Ids and words, in core's order.
    pub buttons: Vec<(&'static str, &'static str)>,
    pub photo: Option<image::RgbaImage>,
    pub kind: Kind,
    /// Less of the one that's up, in its place without popping up; nothing
    /// where none is (`Shown::quiet`).
    pub quiet: bool,
    /// News, without popping up (`Shown::silent`).
    pub silent: bool,
    /// What our own window shows if the system can't; nothing for what it
    /// shows anyway (a ring's card, an update's bar).
    pub toast: Option<Box<Toast>>,
}

#[derive(Debug)]
pub(super) enum Command {
    Show(Box<Note>),
    Dismiss(String),
    /// We're quitting: leave nothing behind that can't work without us.
    Quit(oneshot::Sender<()>),
    /// A toast went by itself (its number): its picture can go (toast.rs).
    #[cfg_attr(not(windows), allow(dead_code))]
    Gone(u64),
}

#[derive(Debug)]
pub(super) enum Event {
    /// A click on the one tagged `tag`, or on its button `action`, with
    /// what was typed. `token`: Linux's, to come forward with (below).
    Pressed { tag: String, action: Option<String>, typed: Option<String>, token: Option<String> },
    /// The system couldn't show it.
    NotShown(Box<Note>),
}

/// The app's way to its notifications. A global, so what posts one (a
/// ring, the friend map, an update) needs nothing but the app.
#[derive(Clone)]
pub(super) struct Center {
    commands: UnboundedSender<Command>,
    making: Making,
}

impl Global for Center {}

impl Center {
    pub fn new(commands: UnboundedSender<Command>) -> Self {
        Center { commands, making: Default::default() }
    }

    pub fn begin(&self, tag: &str, quiet: bool) -> Ticket {
        self.making.begin(tag, quiet)
    }

    /// Post it, unless it was taken back or a newer one began.
    pub fn show(&self, ticket: Ticket, note: Note) {
        self.making.done(ticket, |quiet| {
            let _ = self.commands.send(Command::Show(Box::new(Note { quiet, ..note })));
        });
    }

    pub fn dismiss(&self, tag: &str) {
        self.making.take_back(tag, || {
            let _ = self.commands.send(Command::Dismiss(tag.to_string()));
        });
    }

    /// Done once nothing's left that needs us.
    fn quit(&self) -> oneshot::Receiver<()> {
        let (tx, rx) = oneshot::channel();
        let _ = self.commands.send(Command::Quit(tx));
        rx
    }
}

/// Post through the system from now on, presses going to the app.
#[cfg(not(target_os = "macos"))]
pub(super) fn start(rt: &Rt, window: &Window, cx: &mut Context<GuildApp>) {
    let (commands, posts) = unbounded_channel();
    let (tx, events) = unbounded_channel();
    #[cfg(target_os = "linux")]
    rt.spawn(super::linux::run(None, posts, tx));
    #[cfg(windows)]
    {
        let _ = rt;
        super::toast::start(commands.clone(), posts, tx);
    }
    wire(commands, events, window, cx);
}

/// Hand `events` to the app, and give it `commands` as its [`Center`].
pub(super) fn wire(commands: UnboundedSender<Command>, mut events: UnboundedReceiver<Event>, window: &Window, cx: &mut Context<GuildApp>) {
    let center = Center::new(commands);
    cx.set_global(center.clone());
    // The app's own, not this view's: on Linux and Windows closing the
    // window quits, and the view has gone by then.
    App::on_app_quit(cx, move |_| {
        let done = center.quit();
        async move {
            let _ = done.await;
        }
    })
    .detach();
    let win = window.window_handle();
    cx.spawn(async move |this, cx| {
        while let Some(e) = events.recv().await {
            let _ = win.update(cx, |_, window, cx| this.update(cx, |a, cx| a.own_event(e, window, cx)));
        }
    })
    .detach();
}

impl GuildApp {
    fn own_event(&mut self, e: Event, window: &mut Window, cx: &mut Context<Self>) {
        match e {
            Event::Pressed { tag, action, typed, token } => {
                if let Some(text) = typed {
                    stash_typed(tag.clone(), text);
                }
                // Under Wayland the window comes forward only with it. For
                // this press alone: Mark As Read leaves it unused.
                #[cfg(target_os = "linux")]
                gpui_linux::set_activation_token(token);
                #[cfg(not(target_os = "linux"))]
                let _ = token;
                self.notification_response(SystemNotificationResponse { tag: tag.into(), action_id: action.map(Into::into) }, window, cx);
                #[cfg(target_os = "linux")]
                gpui_linux::set_activation_token(None);
            }
            Event::NotShown(note) => {
                if let Some(toast) = note.toast {
                    self.push_toast(*toast);
                    cx.notify();
                }
            }
        }
    }

    /// Post a chat's (or an event's, a summary's) through `center`: with
    /// the sender's picture once we have it.
    pub(super) fn post_own(&self, center: Center, toast: Toast, cx: &mut Context<Self>) {
        let chat = toast.group.is_some() && toast.event.is_none();
        let mut note = Note {
            tag: toast.tag.clone(),
            title: toast.title.clone(),
            body: toast.body.clone(),
            buttons: if chat && !toast.plain { notify_buttons::chat(toast.reply) } else { vec![] },
            photo: None,
            kind: if chat { Kind::Chat } else { Kind::Plain },
            quiet: toast.quiet,
            silent: toast.silent,
            toast: Some(Box::new(toast.clone())),
        };
        let ticket = center.begin(&note.tag, note.quiet);
        let Some((aci, name, picture)) = toast.sender.clone().filter(|_| chat) else { return center.show(ticket, note) };
        let (client, svg) = (self.client.clone(), cx.svg_renderer());
        self.rt.spawn(async move {
            note.photo = photo::drawn(client, svg, aci, name, picture, toast.shows_photo()).await;
            center.show(ticket, note);
        });
    }
}

/// Post one that isn't a chat's.
pub(super) fn show(n: SystemNotification, kind: Kind, toast: Option<Toast>, cx: &App) -> Result<(), SystemNotification> {
    let Some(center) = cx.try_global::<Center>() else { return Err(n) };
    let ticket = center.begin(&n.tag, false);
    let toast = toast.map(Box::new);
    center.show(ticket, Note { tag: n.tag.to_string(), title: n.title.to_string(), body: n.body.to_string(), buttons: vec![], photo: None, kind, quiet: false, silent: false, toast });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn note(tag: &str) -> Note {
        Note { tag: tag.into(), title: "t".into(), body: "b".into(), buttons: vec![], photo: None, kind: Kind::Chat, quiet: false, silent: false, toast: None }
    }

    /// The chat was opened while its picture was being fetched: it isn't
    /// posted after it was taken down, to stay up unread.
    #[test]
    fn one_taken_back_while_its_made_is_never_posted() {
        let (tx, mut posts) = unbounded_channel();
        let c = Center::new(tx);
        let ticket = c.begin("g1", false);
        let other = c.begin("g2", false);
        c.dismiss("g1");
        c.show(ticket, note("g1"));
        c.show(other, note("g2"));
        assert!(matches!(posts.try_recv(), Ok(Command::Dismiss(t)) if t == "g1"));
        assert!(matches!(posts.try_recv(), Ok(Command::Show(n)) if n.tag == "g2"));
        assert!(posts.try_recv().is_err());
        // The next one for the chat is posted; of two at once, the newer.
        let (old, new) = (c.begin("g1", false), c.begin("g1", false));
        c.show(new, Note { title: "new".into(), ..note("g1") });
        c.show(old, note("g1"));
        assert!(matches!(posts.try_recv(), Ok(Command::Show(n)) if n.title == "new"));
        assert!(posts.try_recv().is_err());
    }
}
