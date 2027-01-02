//! Notifications. Core picks which new messages deserve one (it applies
//! the mute and level settings and Do Not Disturb, and hides what AutoMod
//! flagged) and folds them as the phone does (guild_core::notify_fold:
//! one per chat, held and counted, bursts as one); here we only show
//! them: as system notifications from an app bundle, else as in-app toasts
//! (macOS refuses notifications to a bare `cargo run` binary). A chat's
//! system notification has Mark As Read, and Reply where we can post,
//! typed in the notification and sent without opening the window, and
//! shows the sender's picture (`photo`). GPUI's own notifications take
//! buttons but no typed reply and no picture, so ours are posted by us: on
//! the Mac (the presage build, the one that's bundled) chats' through
//! `mac`; on Linux and Windows everything through `own` (freedesktop's
//! over D-Bus in `linux`, toasts in `toast`), which also takes one back
//! (GPUI's on Linux can't). Linux and Windows post from a bare binary, so
//! there's no bundle to wait for. What one says, its buttons and what a
//! press does are core's (guild_core::notify_fold, notify_buttons). See
//! docs/design/desktop-platforms.md, Notifications on Linux and Windows.
//! Also a channel's or chat's right-click menu, whose mute and
//! notification rows are core's (notify_menu.rs).

use super::*;
use guild_core::notify_buttons::{self, press, Press};
#[cfg(any(not(target_os = "macos"), feature = "presage", test))]
use guild_core::notify_buttons::{MARK_READ_ID as MARK_READ, REPLY_ID as REPLY};
use guild_core::notify_fold::{self, Shown};
use guild_core::views::{Notification, NotifyLevel, NotifySetting};

mod awake;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(all(target_os = "macos", feature = "presage"))]
mod mac;
#[cfg(any(not(target_os = "macos"), feature = "presage", test))]
mod making;
#[cfg(any(not(target_os = "macos"), test))]
mod own;
#[cfg(test)]
mod own_ui_tests;
mod photo;
#[cfg(test)]
mod reply_ui_tests;
#[cfg(any(windows, test))]
mod toast;

/// The language changed: the system holds the buttons' words for us.
pub fn words_changed() {
    #[cfg(all(target_os = "macos", feature = "presage"))]
    mac::words_changed();
}

/// How long to gather a burst before folding it (core's, as the phone's).
pub(super) const GATHER: Duration = Duration::from_millis(notify_fold::GATHER_MS);
const TOAST_FOR: Duration = Duration::from_secs(6);
/// Toasts' bottom edge, up from the window's: above the composer.
const TOAST_BOTTOM: f32 = 88.;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Toast {
    /// The OS notification's tag: core's (`Shown::tag`, the phone's ids).
    /// A chat's group, `event:{id}`, a failed reply's own, or "summary".
    pub tag: String,
    pub title: String,
    pub body: String,
    /// Where a click goes; none for a summary of several channels.
    pub group: Option<String>,
    pub server: Option<String>,
    pub mention: bool,
    /// From someone whose message request we haven't answered.
    pub request: bool,
    /// A reminder that this event is starting: a click opens the Events list.
    pub event: Option<String>,
    /// We may post in the chat (not a request or announcement-only): Reply.
    pub reply: bool,
    /// The newest message's sender (ACI, name, and for a webhook's or
    /// bridged author's post the picture its host sent), for the picture
    /// on a chat's system notification.
    pub sender: Option<(String, String, Option<guild_core::Attachment>)>,
    /// Less of the one that's up, in its place without alerting
    /// (`Shown::quiet`).
    pub quiet: bool,
    /// News, but no banner for it: into the system's list (`Shown::silent`).
    pub silent: bool,
    /// No buttons: it's about one message of ours, not the chat's messages
    /// (`Shown::message`, or a scheduled one that wasn't sent), or sigcord
    /// is locked (`Shown::locked`).
    pub plain: bool,
}

impl From<Shown> for Toast {
    fn from(s: Shown) -> Self {
        let sender = s.messages.last().map(|m| (m.author.clone(), m.name.clone(), m.webhook_avatar.clone()));
        Toast {
            plain: s.message.is_some() || s.locked || s.tag.starts_with(guild_core::scheduled::TAG),
            tag: s.tag,
            title: s.title,
            body: s.body,
            group: s.group,
            server: s.server,
            mention: s.mention,
            request: s.request,
            event: s.event,
            reply: s.reply,
            sender,
            quiet: s.quiet,
            silent: s.silent,
        }
    }
}

impl Toast {
    /// A stranger's photo waits until their request is accepted, as Signal
    /// blurs it: their initials until then.
    #[cfg_attr(all(target_os = "macos", not(feature = "presage")), allow(dead_code))]
    fn shows_photo(&self) -> bool {
        !self.request
    }
}

/// A chat's buttons (core's), as GPUI takes them.
pub(super) fn actions(toast: &Toast) -> Vec<SystemNotificationAction> {
    if toast.group.is_none() || toast.event.is_some() || toast.plain {
        return vec![];
    }
    notify_buttons::chat(toast.reply).into_iter().map(|(id, label)| SystemNotificationAction { id: id.into(), label: label.into() }).collect()
}

/// Replies typed in notifications, by tag, from the moment `mac`'s
/// delegate (or `own`) sees one until the same response reaches
/// `notification_response` (at once).
static TYPED: std::sync::Mutex<Vec<(String, String, Instant)>> = std::sync::Mutex::new(Vec::new());

#[cfg_attr(all(target_os = "macos", not(feature = "presage")), allow(dead_code))]
pub(super) fn stash_typed(tag: String, text: String) {
    let mut t = TYPED.lock().unwrap_or_else(|e| e.into_inner());
    t.push((tag, text, Instant::now()));
    // Ones never taken (no window to hand them to) mustn't pile up.
    if t.len() > 16 {
        t.remove(0);
    }
}

pub(super) fn take_typed(tag: &str) -> Option<String> {
    let mut t = TYPED.lock().unwrap_or_else(|e| e.into_inner());
    // A leftover is never sent by some later press on the same chat.
    t.retain(|(_, _, at)| at.elapsed() < Duration::from_secs(60));
    let i = t.iter().position(|(g, _, _)| g == tag)?;
    Some(t.remove(i).1)
}

/// Where a reply typed in a notification goes: the client (a fake in
/// tests).
pub(super) trait ReplyTo {
    fn send(&self, group: GroupId, text: String) -> impl std::future::Future<Output = Result<(), guild_core::ClientError>> + Send;
    fn mark_read(&self, group: &GroupId);
}

impl ReplyTo for Client {
    /// Through the outbox, as the composer sends: one that fails stays in
    /// the chat, failed, with Retry (see DESIGN.md, Sending files). This
    /// waits for the end, as there's no row on screen to watch.
    fn send(&self, group: GroupId, text: String) -> impl std::future::Future<Output = Result<(), guild_core::ClientError>> + Send {
        let c = self.clone();
        async move {
            let at = c.start_text(&group, &text, None).await?;
            c.send_outcome(&group, at).await
        }
    }
    fn mark_read(&self, group: &GroupId) {
        Client::mark_read(self, group)
    }
}

/// A reply typed in a chat's notification: send it there, then mark the
/// chat read, as the phones do. If it doesn't go, the notification that
/// says why: beside the chat's, and a click opens the chat.
pub(super) async fn send_reply(c: &impl ReplyTo, group: &str, text: &str) -> Option<Toast> {
    let g = match group_id(group) {
        Ok(g) => g,
        Err(e) => return Some(reply_failed(group, moderation::error_text(&e))),
    };
    match c.send(g, text.to_string()).await {
        Ok(()) => {
            c.mark_read(&g);
            None
        }
        Err(e) => Some(reply_failed(group, moderation::error_text(&e))),
    }
}

/// The notification for a reply that didn't go: core's
/// (`notify_fold::reply_failed`, the phone's id), under a tag of its own,
/// so the chat's next message doesn't replace it (it took the chat's tag).
/// Mark as Read, but no Reply (try again in the app, where it waits with
/// Retry unless it was refused outright).
fn reply_failed(group: &str, why: String) -> Toast {
    Toast::from(notify_fold::reply_failed(group, None, why))
}

/// Where we post ourselves (own.rs, on Linux and Windows), start to; on the
/// Mac, read what's typed in a notification (after GPUI's delegate is in
/// place: app.rs calls this right after asking GPUI for responses).
pub(super) fn start(rt: &Rt, window: &Window, cx: &mut Context<GuildApp>) {
    #[cfg(all(target_os = "macos", feature = "presage"))]
    if !mac::install() {
        tracing::info!("typed replies in notifications are off: GPUI's notification delegate isn't in place");
    }
    #[cfg(not(target_os = "macos"))]
    own::start(rt, window, cx);
    #[cfg(target_os = "macos")]
    let _ = (rt, window, cx);
}

/// Post one that isn't a chat's: a ring's (`ring`), the friend map's, an
/// update's. `toast` is what our window shows instead if this system can't.
pub(super) fn show_system(n: SystemNotification, ring: bool, toast: Option<Toast>, cx: &mut App) {
    #[cfg(any(not(target_os = "macos"), test))]
    let n = match own::show(n, if ring { own::Kind::Ring } else { own::Kind::Plain }, toast, cx) {
        Ok(()) => return,
        Err(n) => n,
    };
    #[cfg(all(target_os = "macos", not(test)))]
    let _ = (ring, toast);
    cx.show_system_notification(n);
}

/// An update is ready; a click brings the app forward, to its bar.
#[cfg_attr(feature = "app-store", allow(dead_code))]
pub fn show_update(title: String, body: String, cx: &mut App) {
    show_system(SystemNotification { tag: "sigcord-update".into(), title: title.into(), body: body.into(), actions: vec![] }, false, None, cx);
}

/// Take one down, wherever it was posted.
pub(super) fn dismiss_system(tag: &str, cx: &App) {
    #[cfg(any(not(target_os = "macos"), test))]
    if let Some(c) = cx.try_global::<own::Center>() {
        return c.dismiss(tag);
    }
    cx.dismiss_system_notification(tag).detach();
}

/// Take a chat's down: its own, a failed reply's, or a summary of many
/// (core's tags). One the system still has from before a restart goes too,
/// but on Linux, where nothing says which was whose.
pub(super) fn dismiss_chat(tag: &str, cx: &App) {
    #[cfg(all(target_os = "macos", feature = "presage"))]
    if mac::ready() && notify_fold::tag_chat(tag).is_some() {
        return mac::dismiss(tag);
    }
    dismiss_system(tag, cx);
}

pub(super) fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

pub(super) fn muted_now(s: &NotifySetting) -> bool {
    s.muted_until.map(|t| t > now_ms()).unwrap_or(false)
}

/// System notifications work from an app bundle, and aren't wanted while
/// the screenshot driver runs.
static NO_SYSTEM: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn disable_system_notifications() {
    NO_SYSTEM.store(true, std::sync::atomic::Ordering::Relaxed);
}

impl GuildApp {
    /// Whether to post to the OS (from an app bundle) or show toasts.
    pub(super) fn system_notifications(cx: &App) -> bool {
        !NO_SYSTEM.load(std::sync::atomic::Ordering::Relaxed) && std::env::var_os("GUILDS_NO_SYSTEM_NOTIFY").is_none() && cx.app_path().is_ok()
    }

    /// A gathered batch of core's notifications (empty: a chat's held ones
    /// may be due), folded by core: what's read comes down, the rest is
    /// shown.
    pub(super) fn on_notifications(&mut self, batch: Vec<Notification>, cx: &mut Context<Self>) {
        let open = self.chat_before_us().cloned();
        self.notify_fold.lock(crate::app_lock::look(cx));
        let folded = notify_fold::fold(&mut self.notify_fold, batch, open.as_deref(), now_ms());
        if let Some(at) = folded.wake_at {
            let wait = Duration::from_millis(at.saturating_sub(now_ms()));
            let awake = awake::Awake::new();
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                // One being gathered folds what's held too, in a moment: a
                // read may be among it.
                let _ = this.update(cx, |app, cx| if !app.notes_gathering { app.on_notifications(vec![], cx) });
                drop(awake);
            })
            .detach();
        }
        for tag in &folded.gone {
            self.toasts.retain(|(t, _)| t.tag != *tag);
            if self.system_notify {
                dismiss_chat(tag, cx);
            }
        }
        for toast in folded.shown.into_iter().map(Toast::from) {
            if self.system_notify {
                self.post_system(toast, cx);
            } else {
                self.push_toast(toast);
            }
        }
        cx.notify();
    }

    /// Show one in our own window, the newest three.
    pub(super) fn push_toast(&mut self, toast: Toast) {
        // Our window has no list for one to go into without popping up.
        if toast.quiet || toast.silent {
            // Says less, for as long as it had left; nothing if it's gone.
            if let Some((up, _)) = self.toasts.iter_mut().find(|(t, _)| t.tag == toast.tag) {
                up.body = toast.body;
            }
            return;
        }
        self.toasts.push((toast, Instant::now()));
        if self.toasts.len() > 3 {
            let extra = self.toasts.len() - 3;
            self.toasts.drain(..extra);
        }
    }

    /// Post to the OS: through `own` on Linux and Windows, a chat's through
    /// `mac` where that's in place (typed Reply, the sender's picture),
    /// anything else through GPUI.
    fn post_system(&self, toast: Toast, cx: &mut Context<Self>) {
        #[cfg(any(not(target_os = "macos"), test))]
        if let Some(center) = cx.try_global::<own::Center>().cloned() {
            return self.post_own(center, toast, cx);
        }
        let tag = toast.tag.clone();
        #[cfg(all(target_os = "macos", feature = "presage"))]
        if toast.group.is_some() && toast.event.is_none() && mac::ready() {
            let with_photo = toast.shows_photo();
            let ticket = mac::begin(&tag, toast.quiet);
            let note = mac::Note { tag, title: toast.title, body: toast.body, buttons: !toast.plain, reply: toast.reply, photo: None, quiet: toast.quiet, silent: toast.silent };
            let (client, svg) = (self.client.clone(), cx.svg_renderer());
            self.rt.spawn(async move {
                let photo = match toast.sender {
                    Some((aci, name, picture)) => photo::for_sender(client, svg, aci, name, picture, with_photo).await,
                    None => None,
                };
                mac::show(ticket, mac::Note { photo, ..note });
            });
            return;
        }
        // GPUI's always alert: the one that's up stays as it is, but not to
        // tell what's locked.
        if toast.quiet || toast.silent {
            if crate::app_lock::locked() {
                dismiss_system(&tag, cx);
            }
            return;
        }
        cx.show_system_notification(SystemNotification { tag: tag.into(), title: toast.title.clone().into(), body: toast.body.clone().into(), actions: actions(&toast) });
    }

    /// Send a reply typed in a chat's notification; if it doesn't go, a
    /// notification says why.
    fn reply_from_notification(&mut self, group: String, text: String, cx: &mut Context<Self>) {
        let client = self.client.clone();
        let g = group.clone();
        let h = self.rt.spawn(async move { send_reply(&client, &g, &text).await });
        cx.spawn(async move |this, cx| {
            let failed = h.await.unwrap_or_else(|e| {
                tracing::error!("a reply from a notification broke off: {e}");
                Some(reply_failed(&group, guild_core::client_error::BROKE_OFF.text().into()))
            });
            let _ = this.update(cx, |app, cx| match failed {
                // Read now, as on the phones: the notification can go.
                None => {
                    dismiss_chat(&group, cx);
                    cx.notify();
                }
                Some(toast) => app.post_system(toast, cx),
            });
        })
        .detach();
    }

    /// As a reply typed in `group`'s notification that didn't go.
    #[cfg(test)]
    pub(super) fn debug_post_reply_failed(&self, group: &str, cx: &mut Context<Self>) {
        self.post_system(reply_failed(group, "no".into()), cx);
    }

    /// A system notification or one of its buttons was clicked.
    pub(super) fn notification_response(&mut self, resp: SystemNotificationResponse, window: &mut Window, cx: &mut Context<Self>) {
        if crate::app_lock::look(cx) {
            return self.pressed_locked(resp, window, cx);
        }
        let typed = take_typed(&resp.tag);
        match press(&resp.tag, resp.action_id.as_deref(), typed) {
            Press::Send { group, text } => self.reply_from_notification(group, text, cx),
            Press::MarkRead(group) => {
                if let Ok(g) = group_id(&group) {
                    self.client.mark_read(&g);
                }
                dismiss_chat(&group, cx);
                // A failed reply's, pressed: it goes too.
                if *resp.tag != *group {
                    dismiss_chat(&resp.tag, cx);
                }
                cx.notify();
            }
            Press::Reply(group) => {
                cx.activate(true);
                window.activate_window();
                self.arrive(&group, window, cx);
                self.composer.update(cx, |s, cx| s.focus(window, cx));
            }
            Press::Open(tag) => {
                cx.activate(true);
                // On Linux and Windows that does nothing: the window comes
                // forward itself. On a Mac this brings it out of the Dock.
                window.activate_window();
                self.arrive(&tag, window, cx);
            }
        }
    }

    /// The open chat is on screen: its notification, the system's or our
    /// window's, goes at once, as the phone's does (notify.dart, _seen).
    /// Read any other way, or elsewhere, it goes when core says so
    /// (`on_notifications`).
    pub(super) fn notification_seen(&mut self, cx: &mut Context<Self>) {
        // Not where that waits for the newest message: core's word then.
        let Some(g) = self.chat_before_us().filter(|_| !self.client.read_at_newest()).cloned() else { return };
        self.toasts.retain(|(t, _)| *t.tag != *g);
        if self.system_notify {
            dismiss_chat(&g, cx);
        }
    }

    /// A system notification was clicked: its tag is core's (a chat's, a
    /// failed reply's, an event's), or a ring's key (ring_note.rs: the
    /// call's chat).
    pub(super) fn open_notified(&mut self, tag: &str, cx: &mut Context<Self>) {
        if tag == "summary" {
            return;
        }
        if let Some(chat) = self.ring_note_chat(tag) {
            return self.open_notified(&chat, cx);
        }
        if let Some(event) = tag.strip_prefix("event:") {
            // The server whose events have it.
            let server = self.servers.iter().map(|s| s.id.clone()).find(|sid| self.client.events(sid).iter().any(|e| e.id == event));
            let Some(server) = server else { return };
            if server != self.selected_server {
                self.select_server(server, cx);
            }
            self.events_pending = true;
            cx.notify();
            return;
        }
        let Some(chat) = notify_fold::tag_chat(tag) else { return };
        let Ok(g) = group_id(chat) else { return };
        let server = self.client.server_of_group(&g);
        // Left or deleted since: we stay where we are.
        let tree = self.client.channels(server.as_ref().map_or(HOME, |s| s.as_str()));
        if !tree.categories.iter().flat_map(|c| &c.channels).any(|c| c.group == chat) {
            return self.notify_error(guild_core::engine::arrive::GONE.text(), cx);
        }
        // Open already: it may have a new line to go to.
        if self.selected_group.as_deref() == Some(chat) {
            self.leave_map(cx);
            return self.back_in_sight(true, cx);
        }
        self.navigate(server.map(|s| s.0), chat.to_string(), cx);
    }

    pub(super) fn expire_toasts(&mut self, cx: &mut Context<Self>) {
        let before = self.toasts.len();
        self.toasts.retain(|(_, at)| at.elapsed() < TOAST_FOR);
        if self.toasts.len() != before {
            cx.notify();
        }
    }

    pub(super) fn render_toasts(&mut self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.toasts.is_empty() {
            return None;
        }
        // Above the composer, and Jump to Present while it shows, never
        // over its words: core's rule, the phone's notices' too.
        let bottom = guild_core::present::notice_bottom(TOAST_BOTTOM, self.composer_top(window), self.present_bar_top(window));
        let mut col = div().absolute().debug_selector(|| "toasts".into()).bottom(px(bottom)).right(px(16.)).w(px(340.)).flex().flex_col().gap_2();
        for (i, (toast, _)) in self.toasts.clone().into_iter().enumerate() {
            let (group, server, event) = (toast.group.clone(), toast.server.clone(), toast.event.is_some());
            let tag = toast.tag.clone();
            col = col.child(
                div()
                    .id(("toast", i))
                    .occlude()
                    .relative()
                    .pl_4()
                    .pr_3()
                    .py_2p5()
                    .rounded(px(8.))
                    .bg(t::menu())
                    .border_1()
                    .border_color(t::border())
                    .shadow_lg()
                    .overflow_hidden()
                    .flex()
                    .gap_3()
                    .cursor_pointer()
                    .hover(|s| s.bg(t::sidebar()))
                    // A border, which follows the round corners: a bar stuck out of them.
                    .child(div().absolute().top_0().bottom_0().left_0().right_0().rounded(px(7.)).border_l_4().border_color(if toast.mention { rich::mention_bar() } else { t::accent() }))
                    .child(div().pt_0p5().child(tw::icon(if toast.event.is_some() { "calendar" } else if toast.mention { "at-sign" } else if toast.request { "user-plus" } else { "message-square" }, px(18.)).text_color(t::muted())))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .child(div().font_weight(FontWeight::BOLD).text_color(t::text_strong()).child(tw::line(&toast.title, px(16.))))
                            .child(div().text_sm().text_color(t::text()).line_clamp(2).text_ellipsis().child(SharedString::from(toast.body.clone()))),
                    )
                    .child(
                        div()
                            .id(("toast-x", i))
                            .flex_none()
                            .cursor_pointer()
                            .child(tw::icon("x", px(14.)).text_color(t::faint()))
                            .says(guild_core::tr!("Dismiss", in "a button: takes a notice away"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                if i < this.toasts.len() {
                                    this.toasts.remove(i);
                                }
                                cx.notify();
                            })),
                    )
                    .says(guild_core::spoken::line([toast.title.clone(), toast.body.clone()]))
                    .on_click(cx.listener(move |this, _, w, cx| {
                        if i < this.toasts.len() {
                            this.toasts.remove(i);
                        }
                        if event {
                            if let Some(s) = server.clone().filter(|s| *s != this.selected_server) {
                                this.select_server(s, cx);
                            }
                            this.open_events(w, cx);
                        } else if let Some(g) = group.clone() {
                            // One about a message of ours leads to it.
                            this.arrive(if notify_fold::tag_message(&tag).is_some() { &tag } else { &g }, w, cx);
                        }
                        cx.notify();
                    })),
            );
        }
        Some(col.into_any_element())
    }

    // ------------------------------------------------------------ settings

    pub(super) fn mute(&mut self, target: &str, dur: Option<Option<u64>>, cx: &mut Context<Self>) {
        let mut s = self.client.notify_setting(target);
        s.muted_until = match dur {
            None => None,
            Some(None) => Some(u64::MAX),
            Some(Some(ms)) => Some(now_ms() + ms),
        };
        self.client.set_notify(target, s);
        self.chan_menu = None;
        self.cat_menu = None;
        self.server_menu = false;
        self.server_menu_page = None;
        self.rail_menu = None;
        cx.notify();
    }

    pub(super) fn set_level(&mut self, target: &str, level: NotifyLevel, cx: &mut Context<Self>) {
        let mut s = self.client.notify_setting(target);
        s.level = level;
        self.client.set_notify(target, s);
        self.chan_menu = None;
        self.cat_menu = None;
        self.server_menu = false;
        self.server_menu_page = None;
        self.rail_menu = None;
        cx.notify();
    }

    /// Right-click on a channel or chat.
    pub(super) fn render_chan_menu(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.chan_menu.clone()?;
        // Core's mute and notification rows (notify_menu.rs); a row's page
        // takes the menu's place.
        let place = self.chat_place(&menu.group, &menu.kind);
        if let Some(page) = menu.page {
            let items = self.notify_page("chan-menu", &menu.group, &place, page, |this| {
                if let Some(m) = this.chan_menu.as_mut() {
                    m.page = None;
                }
            }, cx);
            let panel = div()
                .id("chan-menu")
                .occlude()
                .w(px(232.))
                .p_1p5()
                .rounded(px(6.))
                .bg(t::menu())
                .border_1()
                .border_color(t::border())
                .shadow_lg()
                .flex()
                .flex_col()
                .gap_0p5()
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .closes(cx.listener(|this, _, _, cx| {
                    this.chan_menu = None;
                    cx.notify();
                }))
                .children(items);
            return Some(deferred(anchored().position(menu.at).snap_to_window_with_margin(px(8.)).child(narrow::within(panel, px(self.window_height())))).with_priority(2).into_any_element());
        }
        let items = self.notify_rows("chan-menu", &menu.group, &place, |this, page| {
            if let Some(m) = this.chan_menu.as_mut() {
                m.page = Some(page);
            }
        }, cx);
        // Flags on the chat, from core, say what else its menu has: Mark
        // As Read only with something to read (as the phone's menu).
        let ch = self.tree.categories.iter().flat_map(|c| &c.channels).find(|c| c.group == menu.group).cloned();
        let can_read = ch.as_ref().is_some_and(|c| c.can_mark_read);
        // Or Mark Unread, where there's nothing to read (mark_unread.rs).
        let mark_unread = ch.as_ref().is_some_and(|c| c.can_mark_unread).then(|| self.chat_mark_unread_row(menu.group.clone(), cx));
        let dm_items = ch.map(|ch| self.dm_menu_items(&ch, &menu.name, cx)).unwrap_or_default();
        let spam_items = self.spam_menu_items(&menu.group, menu.report_spam, cx);
        let group_items = self.plain_group_menu_items(&menu.group, cx);
        // Edit, Permissions and Delete, for who manages channels (chan_manage.rs).
        let manage_items = self.chan_manage_items(&menu, cx);
        // Developer Mode's ids, for any kind of channel or chat (copy_ids.rs).
        let copy_ids = self.copy_rows("chan-menu-copy", &guild_core::engine::copy_ids::CopyTarget::Channel { group: menu.group.clone() }, cx);
        let style = group_id(&menu.group).ok().map(|g| self.chat_style_row("chan-menu-style", guild_core::chat_style::Place::Chat(g), cx));
        let g = menu.group.clone();
        let panel = div()
            .id("chan-menu")
            .occlude()
            .w(px(232.))
            .p_1p5()
            .rounded(px(6.))
            .bg(t::menu())
            .border_1()
            .border_color(t::border())
            .shadow_lg()
            .flex()
            .flex_col()
            .gap_0p5()
            .text_sm()
            .font_weight(FontWeight::MEDIUM)
            .closes(cx.listener(|this, _, _, cx| {
                this.chan_menu = None;
                cx.notify();
            }))
            .child(div().px_2().pt_1().pb_1().text_xs().text_color(t::faint()).child(tw::line(&menu.name, px(14.))))
            .when(can_read, |d| {
                d.child(
                    div()
                        .id("chan-menu-read")
                        .h(px(32.))
                        .px_2()
                        .flex()
                        .items_center()
                        .rounded(px(4.))
                        .text_color(t::text())
                        .cursor_pointer()
                        .hover(|s| s.bg(t::accent()).text_color(t::on_accent()))
                        .child(guild_core::app_words::MARK_READ.text())
                        .says(guild_core::app_words::MARK_READ.text())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Ok(gid) = group_id(&g) {
                                this.client.mark_read(&gid);
                            }
                            this.chan_menu = None;
                            cx.notify();
                        })),
                )
                .child(div().h(px(1.)).mx_1().my_0p5().bg(t::hover_strong()))
            })
            .when_some(mark_unread, |d, row| d.child(row).child(div().h(px(1.)).mx_1().my_0p5().bg(t::hover_strong())))
            .children(items)
            .children(dm_items)
            .children(group_items)
            .children(spam_items)
            .children(style)
            .children(manage_items)
            .children(copy_ids);
        Some(deferred(anchored().position(menu.at).snap_to_window_with_margin(px(8.)).child(narrow::within(panel, px(self.window_height())))).with_priority(2).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // gpui's glob exports its own `test`; we want Rust's.
    use core::prelude::v1::test;

    fn note(group: &str, title: &str, author: &str, body: &str, mention: bool) -> Notification {
        Notification {
            group: group.into(),
            server: None,
            title: title.into(),
            author: "a".into(),
            author_name: author.into(),
            body: body.into(),
            sent_at: 1,
            mention,
            request: false,
            event: None,
            direct: false,
            can_send: true,
            ..Default::default()
        }
    }

    /// What a batch shows, folded by core (its own tests cover folding:
    /// guild_core::notify_fold, and its vectors).
    fn coalesce(batch: Vec<Notification>) -> Vec<Toast> {
        notify_fold::fold(&mut Default::default(), batch, None, now_ms()).shown.into_iter().map(Toast::from).collect()
    }

    /// The tag posted is core's, for a chat, an event and a summary.
    #[test]
    fn system_tags_are_cores() {
        let event = |id: &str| Notification { server: Some("s1".into()), title: "Movie night".into(), event: Some(id.into()), ..Default::default() };
        let mut batch = vec![event("e1"), event("e2"), note("g1", "#general", "Ada", "hi", false)];
        batch.extend((0..6).map(|i| note(&format!("g{i}"), &format!("#c{i}"), "Ada", "x", false)));
        let shown = notify_fold::fold(&mut Default::default(), batch, None, now_ms()).shown;
        assert!(shown.iter().any(|s| s.tag == "summary"), "{shown:?}");
        let tags: Vec<String> = shown.iter().map(|s| s.tag.clone()).collect();
        assert!(tags.contains(&"event:e1".to_string()) && tags.contains(&"event:e2".to_string()), "{tags:?}");
        for s in shown {
            let tag = s.tag.clone();
            assert_eq!(Toast::from(s).tag, tag);
        }
    }

    #[test]
    fn a_folded_chat_is_one_toast() {
        let t = coalesce(vec![note("g1", "#general", "Ada", "one", false), Notification { sent_at: 2, ..note("g1", "#general", "Grace", "two", true) }]);
        assert_eq!(t, vec![Toast { tag: "g1".into(), title: "#general".into(), body: "Grace: two (+1 more)".into(), group: Some("g1".into()), server: None, mention: true, request: false, event: None, reply: true, sender: Some(("a".into(), "Grace".into(), None)), quiet: false, silent: false, plain: false }]);
        let batch: Vec<_> = (0..6).map(|i| note(&format!("g{i}"), &format!("#c{i}"), "Ada", "x", false)).collect();
        let t = coalesce(batch);
        assert_eq!((t.len(), t[0].title.as_str(), t[0].group.as_deref()), (1, "6 new messages", None));
    }

    /// A bridged Discord author's post: their name, and the picture their
    /// host sent, for the notification's photo.
    #[test]
    fn a_webhook_post_carries_its_picture() {
        let mut n = note("g1", "#general", "Dee", "hello from Discord", false);
        let pic = guild_core::Attachment { id: "pic".into(), content_type: "image/png".into(), ..Default::default() };
        (n.webhook, n.webhook_avatar) = (Some("Dee".into()), Some(pic.clone()));
        let t = coalesce(vec![n]);
        assert_eq!(t[0].body, "Dee: hello from Discord");
        assert_eq!(t[0].sender, Some(("a".into(), "Dee".into(), Some(pic))));
    }

    #[test]
    fn requests_say_so() {
        let mut n = note("g9", "Sam", "Sam", "hello?", false);
        (n.request, n.direct) = (true, true);
        let t = coalesce(vec![n]);
        assert_eq!(t[0].title, "Message request · Sam");
        assert_eq!(t[0].body, "hello?");
        assert!(t[0].request);
        assert!(!t[0].reply, "a request is answered in the app");
    }

    #[test]
    fn chats_get_mark_read_and_reply_where_we_can_post() {
        let ids = |t: &Toast| actions(t).into_iter().map(|a| (a.id.to_string(), a.label.to_string())).collect::<Vec<_>>();
        let t = coalesce(vec![note("g1", "#general", "Ada", "hi", false)]);
        assert_eq!(ids(&t[0]), [("read".to_string(), "Mark As Read".to_string()), ("reply".to_string(), "Reply".to_string())]);

        let mut announcements = note("g2", "#news", "Ada", "news", false);
        announcements.can_send = false;
        let t = coalesce(vec![announcements]);
        assert_eq!(ids(&t[0]), [("read".to_string(), "Mark As Read".to_string())], "we can't post there");

        // A summary of several chats, and an event reminder: no buttons.
        let batch: Vec<_> = (0..6).map(|i| note(&format!("g{i}"), "#c", "Ada", "x", false)).collect();
        let t = coalesce(batch);
        assert!(actions(&t[0]).is_empty());
        let mut ev = note("g3", "Movie night", "", "Starting now", false);
        ev.event = Some("e1".into());
        ev.server = Some("s1".into());
        let t = coalesce(vec![ev]);
        assert!(actions(&t[0]).is_empty());
    }

    #[test]
    fn typed_text_waits_for_its_own_notification() {
        stash_typed("t-g1".into(), "first".into());
        stash_typed("t-g2".into(), "second".into());
        assert_eq!(take_typed("t-g2").as_deref(), Some("second"));
        assert_eq!(take_typed("t-g2"), None, "taken once");
        assert_eq!(take_typed("t-g1").as_deref(), Some("first"));
        // Never taken: the oldest go.
        for i in 0..20 {
            stash_typed(format!("t-many-{i}"), "x".into());
        }
        assert_eq!(take_typed("t-many-0"), None);
        assert!(take_typed("t-many-19").is_some());
    }

    /// Records what a typed reply did, and fails like core when told to.
    #[derive(Default)]
    struct FakeClient {
        sent: std::sync::Mutex<Vec<(GroupId, String)>>,
        read: std::sync::Mutex<Vec<GroupId>>,
        fail: Option<guild_core::ClientError>,
    }

    impl ReplyTo for FakeClient {
        fn send(&self, group: GroupId, text: String) -> impl std::future::Future<Output = Result<(), guild_core::ClientError>> + Send {
            self.sent.lock().unwrap().push((group, text));
            let res = match &self.fail {
                Some(guild_core::ClientError::Slowmode { wait }) => Err(guild_core::ClientError::Slowmode { wait: *wait }),
                Some(_) => Err(guild_core::ClientError::NoSend),
                None => Ok(()),
            };
            async move { res }
        }
        fn mark_read(&self, group: &GroupId) {
            self.read.lock().unwrap().push(*group);
        }
    }

    fn block_on<T>(f: impl std::future::Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(f)
    }

    #[test]
    fn a_typed_reply_goes_to_its_chat_then_reads_it() {
        let (family, book_club) = (GroupId([1; 32]), GroupId([2; 32]));
        let c = FakeClient::default();
        assert_eq!(block_on(send_reply(&c, &book_club.to_base64(), "see you there")), None);
        assert_eq!(*c.sent.lock().unwrap(), [(book_club, "see you there".to_string())]);
        assert_eq!(*c.read.lock().unwrap(), [book_club], "read after sending, as on the phones");
        assert!(!c.sent.lock().unwrap().iter().any(|(g, _)| *g == family));
    }

    #[test]
    fn a_reply_that_fails_says_why_in_a_notification() {
        let g = GroupId([3; 32]).to_base64();
        let c = FakeClient { fail: Some(guild_core::ClientError::Slowmode { wait: 30 }), ..Default::default() };
        let t = block_on(send_reply(&c, &g, "too soon")).expect("a notification says why");
        assert_eq!(t.title, "Couldn’t send your reply");
        assert_eq!(t.body, moderation::error_text(&guild_core::ClientError::Slowmode { wait: 30 }));
        assert_eq!(t.group.as_deref(), Some(g.as_str()), "a click opens the chat");
        assert_eq!(t.tag, format!("reply-failed:{g}"), "core's tag: beside the chat's, not in its place");
        assert!(c.read.lock().unwrap().is_empty(), "still unread");
        // Mark as Read stays; no Reply that would fail the same way.
        assert_eq!(actions(&t).into_iter().map(|a| a.id.to_string()).collect::<Vec<_>>(), [MARK_READ]);

        let no_send = FakeClient { fail: Some(guild_core::ClientError::NoSend), ..Default::default() };
        let t = block_on(send_reply(&no_send, &g, "hello")).unwrap();
        assert_eq!(t.body, "You don't have permission to send messages in this channel.");
        let t = block_on(send_reply(&FakeClient::default(), "not a group", "hello")).unwrap();
        assert_eq!(t.title, "Couldn’t send your reply");
    }

    /// The real client, on the demo network: the reply lands in the chat
    /// it came from, and that chat is read.
    #[test]
    fn a_reply_lands_in_the_demo_chat_and_reads_it() {
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
        rt.block_on(async {
            let demo = guild_core::demo::start(None, false).await.unwrap();
            let you = &demo.you;
            let family = || you.channels(HOME).categories.into_iter().flat_map(|c| c.channels).find(|c| c.name == "Family").expect("the demo's Family group");
            let start = Instant::now();
            while family().unread == 0 && start.elapsed() < crate::test_wait::WAIT {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            assert!(family().unread > 0, "Family starts unread");
            let group = family().group;
            assert_eq!(send_reply(you, &group, "sunday works").await, None);
            // Ours, not merely the newest: the demo stamps its last Family
            // messages a few ms ahead, so a quick reply can sort before them.
            let last = you
                .messages(&group_id(&group).unwrap(), 10, None)
                .into_iter()
                .rev()
                .find(|m| m.body == "sunday works")
                .expect("the reply is in the chat");
            assert_eq!(last.author.as_str(), you.me().0.as_str());
            assert!(last.sending.is_none(), "sent by the time it says so");
            assert_eq!(family().unread, 0);
        });
    }

    /// One that fails on its way stays in the chat as a failed row, with
    /// Retry, and the notification that says so opens that chat.
    #[test]
    fn a_reply_that_fails_on_its_way_stays_in_the_chat() {
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
        rt.block_on(async {
            let demo = guild_core::demo::start(None, false).await.unwrap();
            let you = &demo.you;
            let family = you.channels(HOME).categories.into_iter().flat_map(|c| c.channels).find(|c| c.name == "Family").unwrap().group;
            let g = group_id(&family).unwrap();
            demo.network.fail_sends(&you.me(), 1);
            let t = send_reply(you, &family, "sunday works").await.expect("a notification says it didn't go");
            assert_eq!(t.title, "Couldn’t send your reply");
            assert!(t.body.contains("connection lost"), "{}", t.body);
            assert_eq!(t.group.as_deref(), Some(family.as_str()), "a click opens the chat");
            let row = you.messages(&g, 5, None).into_iter().find(|m| m.body == "sunday works").expect("a row in the chat");
            assert!(row.sending.as_ref().is_some_and(|s| s.failed()), "failed, with Retry");
            you.retry_send(&g, row.sent_at).unwrap();
            let start = Instant::now();
            while you.messages(&g, 5, None).iter().any(|m| m.sending.is_some()) && start.elapsed() < crate::test_wait::WAIT {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            assert!(you.messages(&g, 5, None).iter().any(|m| m.body == "sunday works" && m.sending.is_none()));
        });
    }
}
