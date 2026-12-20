//! Notifications. Core picks which new messages deserve one (it applies
//! the mute and level settings and Do Not Disturb, and hides what AutoMod
//! flagged) and folds them as the phone does (guild_core::notify_fold:
//! one per chat, held and counted, bursts as one); here we only show
//! them: as system notifications from an app bundle, else as in-app toasts
//! (macOS refuses notifications to a bare `cargo run` binary). A chat's
//! system notification has Mark as Read, and Reply where we can post. On the Mac (the presage build, the one that's
//! bundled) chats' notifications go through `mac`: Reply is typed in the
//! notification and sent without opening the window, and the sender's
//! picture is attached (`photo`). GPUI's own notifications take buttons
//! but no typed reply and no picture, so elsewhere Reply opens the chat
//! with the composer focused. Also the mute and notification-level menus.

use super::*;
use guild_core::notify_fold::{self, Shown};
use guild_core::views::{Notification, NotifyLevel, NotifySetting};

#[cfg(all(target_os = "macos", feature = "presage"))]
mod mac;
mod photo;

/// How long to gather a burst before folding it (core's, as the phone's).
pub(super) const GATHER: Duration = Duration::from_millis(notify_fold::GATHER_MS);
const TOAST_FOR: Duration = Duration::from_secs(6);

pub(super) const MUTE_FOR: [(&str, Option<u64>); 5] = [
    ("For 15 Minutes", Some(15 * 60_000)),
    ("For 1 Hour", Some(3_600_000)),
    ("For 8 Hours", Some(8 * 3_600_000)),
    ("For 24 Hours", Some(24 * 3_600_000)),
    ("Until I turn it back on", None),
];

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Toast {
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
}

impl From<Shown> for Toast {
    fn from(s: Shown) -> Self {
        let sender = s.messages.last().map(|m| (m.author.clone(), m.name.clone(), m.webhook_avatar.clone()));
        Toast { title: s.title, body: s.body, group: s.group, server: s.server, mention: s.mention, request: s.request, event: s.event, reply: s.reply, sender }
    }
}

/// The system notification's buttons (their action ids).
pub(super) const MARK_READ: &str = "read";
pub(super) const REPLY: &str = "reply";

/// A chat's buttons: Mark as Read, and Reply where we can post.
pub(super) fn actions(toast: &Toast) -> Vec<SystemNotificationAction> {
    if toast.group.is_none() || toast.event.is_some() {
        return vec![];
    }
    let mut v = vec![SystemNotificationAction { id: MARK_READ.into(), label: "Mark as Read".into() }];
    if toast.reply {
        v.push(SystemNotificationAction { id: REPLY.into(), label: "Reply".into() });
    }
    v
}

/// What a click on a system notification asks for.
#[derive(Debug, PartialEq)]
pub(super) enum Press {
    /// The notification itself: open what it's about.
    Open(String),
    /// Mark as Read on a chat's: read it, without bringing the app up.
    MarkRead(String),
    /// Reply on a chat's, with nothing typed: open it, ready to type.
    Reply(String),
    /// A reply typed in a chat's: send it there, without bringing the app
    /// up.
    Send { group: String, text: String },
}

/// `tag` is the chat's group for a chat's notification (see
/// `on_notifications`); `action` the button, if one was pressed; `typed`
/// what was typed in Reply's field (see `take_typed`).
pub(super) fn press(tag: &str, action: Option<&str>, typed: Option<String>) -> Press {
    let chat = tag != "summary" && !tag.starts_with("event:");
    match action {
        Some(MARK_READ) if chat => Press::MarkRead(tag.to_string()),
        Some(REPLY) if chat => match typed {
            Some(text) if !text.trim().is_empty() => Press::Send { group: tag.to_string(), text },
            _ => Press::Reply(tag.to_string()),
        },
        _ => Press::Open(tag.to_string()),
    }
}

/// Replies typed in notifications, by tag, from the moment `mac`'s
/// delegate sees one until GPUI hands us the same response (at once).
static TYPED: std::sync::Mutex<Vec<(String, String, Instant)>> = std::sync::Mutex::new(Vec::new());

#[cfg_attr(not(all(target_os = "macos", feature = "presage")), allow(dead_code))]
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
/// says why: it takes the chat's place, and a click opens the chat.
pub(super) async fn send_reply(c: &impl ReplyTo, group: &str, text: &str) -> Option<Toast> {
    let g = match group_id(group) {
        Ok(g) => g,
        Err(e) => return Some(reply_failed(group, e.to_string())),
    };
    match c.send(g, text.to_string()).await {
        Ok(()) => {
            c.mark_read(&g);
            None
        }
        Err(e) => Some(reply_failed(group, moderation::error_text(&e))),
    }
}

/// The notification for a reply that didn't go: Mark as Read, but no
/// Reply (try again in the app, where it waits with Retry unless it was
/// refused outright).
fn reply_failed(group: &str, why: String) -> Toast {
    Toast { title: "Couldn’t send your reply".into(), body: why, group: Some(group.to_string()), server: None, mention: false, request: false, event: None, reply: false, sender: None }
}

/// Where we can read what's typed in a notification (the Mac, after
/// GPUI's delegate is in place: app.rs calls this right after asking
/// GPUI for responses).
pub(super) fn listen_for_typed_replies() {
    #[cfg(all(target_os = "macos", feature = "presage"))]
    if !mac::install() {
        tracing::info!("typed replies in notifications are off: GPUI's notification delegate isn't in place");
    }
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
    /// may be due), folded by core and shown.
    pub(super) fn on_notifications(&mut self, batch: Vec<Notification>, cx: &mut Context<Self>) {
        let open = if self.window_active { self.selected_group.clone() } else { None };
        let folded = notify_fold::fold(&mut self.notify_fold, batch, open.as_deref(), now_ms());
        if let Some(at) = folded.wake_at {
            let wait = Duration::from_millis(at.saturating_sub(now_ms()));
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                let _ = this.update(cx, |app, cx| app.on_notifications(vec![], cx));
            })
            .detach();
        }
        for toast in folded.shown.into_iter().map(Toast::from) {
            if self.system_notify {
                self.post_system(toast, cx);
            } else {
                self.toasts.push((toast, Instant::now()));
            }
        }
        if self.toasts.len() > 3 {
            let extra = self.toasts.len() - 3;
            self.toasts.drain(..extra);
        }
        cx.notify();
    }

    /// Post to the OS. A chat's goes through `mac` where that's in place
    /// (typed Reply, the sender's picture), anything else through GPUI.
    fn post_system(&self, toast: Toast, cx: &mut Context<Self>) {
        let tag = match (&toast.event, &toast.server, &toast.group) {
            (Some(_), Some(s), _) => format!("event:{s}"),
            (_, _, Some(g)) => g.clone(),
            _ => "summary".into(),
        };
        #[cfg(all(target_os = "macos", feature = "presage"))]
        if toast.group.is_some() && toast.event.is_none() && mac::ready() {
            let note = mac::Note { tag, title: toast.title, body: toast.body, reply: toast.reply, photo: None };
            let (client, svg) = (self.client.clone(), cx.svg_renderer());
            self.rt.spawn(async move {
                // A stranger's photo waits until their request is accepted,
                // as Signal blurs it: their initials until then.
                let photo = match toast.sender {
                    Some((aci, name, picture)) => photo::for_sender(client, svg, aci, name, picture, !toast.request).await,
                    None => None,
                };
                mac::show(mac::Note { photo, ..note });
            });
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
            let failed = h.await.unwrap_or_else(|e| Some(reply_failed(&group, e.to_string())));
            let _ = this.update(cx, |app, cx| match failed {
                // Read now, as on the phones: the notification can go.
                None => {
                    cx.dismiss_system_notification(&group).detach();
                    cx.notify();
                }
                Some(toast) => app.post_system(toast, cx),
            });
        })
        .detach();
    }

    /// A system notification or one of its buttons was clicked.
    pub(super) fn notification_response(&mut self, resp: SystemNotificationResponse, window: &mut Window, cx: &mut Context<Self>) {
        let typed = take_typed(&resp.tag);
        match press(&resp.tag, resp.action_id.as_deref(), typed) {
            Press::Send { group, text } => self.reply_from_notification(group, text, cx),
            Press::MarkRead(group) => {
                if let Ok(g) = group_id(&group) {
                    self.client.mark_read(&g);
                }
                cx.dismiss_system_notification(&group).detach();
                cx.notify();
            }
            Press::Reply(group) => {
                cx.activate(true);
                window.activate_window();
                self.open_notified(&group, cx);
                self.composer.update(cx, |s, cx| s.focus(window, cx));
            }
            Press::Open(tag) => {
                cx.activate(true);
                self.open_notified(&tag, cx);
            }
        }
    }

    /// A system notification was clicked: its tag is the group.
    pub(super) fn open_notified(&mut self, tag: &str, cx: &mut Context<Self>) {
        if tag == "summary" {
            return;
        }
        if let Some(server) = tag.strip_prefix("event:") {
            if server != self.selected_server {
                self.select_server(server.to_string(), cx);
            }
            self.events_pending = true;
            cx.notify();
            return;
        }
        let server = self.client.server_of_group(&match group_id(tag) {
            Ok(g) => g,
            Err(_) => return,
        });
        self.navigate(server.map(|s| s.0), tag.to_string(), cx);
    }

    pub(super) fn expire_toasts(&mut self, cx: &mut Context<Self>) {
        let before = self.toasts.len();
        self.toasts.retain(|(_, at)| at.elapsed() < TOAST_FOR);
        if self.toasts.len() != before {
            cx.notify();
        }
    }

    pub(super) fn render_toasts(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.toasts.is_empty() {
            return None;
        }
        let mut col = div().absolute().bottom(px(88.)).right(px(16.)).w(px(340.)).flex().flex_col().gap_2();
        for (i, (toast, _)) in self.toasts.clone().into_iter().enumerate() {
            let (group, server, event) = (toast.group.clone(), toast.server.clone(), toast.event.is_some());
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
                    .child(div().absolute().left_0().top_0().bottom_0().w(px(4.)).bg(if toast.mention { rich::mention_bar() } else { t::accent() }))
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
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                if i < this.toasts.len() {
                                    this.toasts.remove(i);
                                }
                                cx.notify();
                            })),
                    )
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
                            this.navigate(server.clone(), g, cx);
                        }
                        cx.notify();
                    })),
            );
        }
        Some(col.into_any_element())
    }

    // ------------------------------------------------------------ settings

    fn mute(&mut self, target: &str, dur: Option<Option<u64>>, cx: &mut Context<Self>) {
        let mut s = self.client.notify_setting(target);
        s.muted_until = match dur {
            None => None,
            Some(None) => Some(u64::MAX),
            Some(Some(ms)) => Some(now_ms() + ms),
        };
        self.client.set_notify(target, s);
        self.chan_menu = None;
        self.server_menu = false;
        cx.notify();
    }

    fn set_level(&mut self, target: &str, level: NotifyLevel, cx: &mut Context<Self>) {
        let mut s = self.client.notify_setting(target);
        s.level = level;
        self.client.set_notify(target, s);
        self.chan_menu = None;
        self.server_menu = false;
        cx.notify();
    }

    /// Mute choices and notification levels for a server (its id) or a
    /// channel or chat (its group). `inherit`: the label for following the
    /// server, for server channels.
    pub(super) fn notify_items(&mut self, target: String, noun: &'static str, inherit: Option<&'static str>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let setting = self.client.notify_setting(&target);
        let mut v: Vec<AnyElement> = vec![];
        let item = |id: SharedString, label: SharedString| {
            div()
                .id(id)
                .min_h(px(32.))
                .px_2()
                .py_1()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .rounded(px(4.))
                .text_color(t::text())
                .cursor_pointer()
                .hover(|s| s.bg(t::accent()).text_color(t::on_accent()))
                .child(label)
        };
        let heading = |text: String| div().px_2().pt_1p5().pb_0p5().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).child(SharedString::from(text));
        if muted_now(&setting) {
            let until = match setting.muted_until {
                Some(u64::MAX) | None => "Muted until you turn it back on".to_string(),
                Some(t) => format!("Muted until {}", crate::local_time::when_label(t)),
            };
            let tg = target.clone();
            v.push(
                item(format!("unmute-{target}").into(), format!("Unmute {noun}").into())
                    .child(tw::icon("bell", px(16.)).text_color(t::muted()))
                    .on_click(cx.listener(move |this, _, _, cx| this.mute(&tg, None, cx)))
                    .into_any_element(),
            );
            v.push(div().px_2().pb_1().text_xs().text_color(t::faint()).child(SharedString::from(until)).into_any_element());
        } else {
            v.push(heading(format!("MUTE {}", noun.to_uppercase())).into_any_element());
            for (i, (label, dur)) in MUTE_FOR.iter().enumerate() {
                let (tg, dur) = (target.clone(), *dur);
                v.push(item(format!("mute-{target}-{i}").into(), (*label).into()).on_click(cx.listener(move |this, _, _, cx| this.mute(&tg, Some(dur), cx))).into_any_element());
            }
        }
        v.push(div().h(px(1.)).mx_1().my_1().bg(t::hover_strong()).into_any_element());
        v.push(heading("NOTIFICATIONS".into()).into_any_element());
        let mut levels: Vec<(NotifyLevel, &str)> = vec![];
        if let Some(l) = inherit {
            levels.push((NotifyLevel::Default, l));
        }
        levels.extend([(NotifyLevel::All, "All Messages"), (NotifyLevel::Mentions, "Only @mentions"), (NotifyLevel::Nothing, "Nothing")]);
        // Without a server to follow, Default notifies for everything.
        let current = if inherit.is_none() && setting.level == NotifyLevel::Default { NotifyLevel::All } else { setting.level };
        for (i, (level, label)) in levels.into_iter().enumerate() {
            let tg = target.clone();
            let on = current == level;
            v.push(
                item(format!("level-{target}-{i}").into(), label.into())
                    .child(
                        div()
                            .size(px(16.))
                            .flex_none()
                            .rounded_full()
                            .border_2()
                            .border_color(if on { t::text_strong() } else { t::muted() })
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(on, |d| d.child(div().size(px(6.)).rounded_full().bg(t::text_strong()))),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.set_level(&tg, level, cx)))
                    .into_any_element(),
            );
        }
        v
    }

    /// Right-click on a channel or chat.
    pub(super) fn render_chan_menu(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.chan_menu.clone()?;
        let noun = match menu.kind.as_str() {
            "dm" => "Conversation",
            "group" => "Group",
            _ => "Channel",
        };
        let inherit = menu.in_server.then_some("Use Server Default");
        let items = self.notify_items(menu.group.clone(), noun, inherit, cx);
        // Flags on the chat, from core, say what else its menu has: Mark
        // As Read only with something to read (as the phone's menu).
        let ch = self.tree.categories.iter().flat_map(|c| &c.channels).find(|c| c.group == menu.group).cloned();
        let can_read = ch.as_ref().is_some_and(|c| c.can_mark_read);
        let dm_items = ch.map(|ch| self.dm_menu_items(&ch, &menu.name, cx)).unwrap_or_default();
        let spam_items = self.spam_menu_items(&menu.group, menu.report_spam, cx);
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
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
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
                        .child("Mark As Read")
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
            .children(items)
            .children(dm_items)
            .children(spam_items);
        Some(deferred(anchored().position(menu.at).snap_to_window_with_margin(px(8.)).child(panel)).with_priority(2).into_any_element())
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

    #[test]
    fn a_folded_chat_is_one_toast() {
        let t = coalesce(vec![note("g1", "#general", "Ada", "one", false), note("g1", "#general", "Grace", "two", true)]);
        assert_eq!(t, vec![Toast { title: "#general".into(), body: "Grace: two (+1 more)".into(), group: Some("g1".into()), server: None, mention: true, request: false, event: None, reply: true, sender: Some(("a".into(), "Grace".into(), None)) }]);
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
        assert_eq!(ids(&t[0]), [("read".to_string(), "Mark as Read".to_string()), ("reply".to_string(), "Reply".to_string())]);

        let mut announcements = note("g2", "#news", "Ada", "news", false);
        announcements.can_send = false;
        let t = coalesce(vec![announcements]);
        assert_eq!(ids(&t[0]), [("read".to_string(), "Mark as Read".to_string())], "we can't post there");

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
    fn buttons_route_to_mark_read_reply_or_open() {
        assert_eq!(press("g1", None, None), Press::Open("g1".into()));
        assert_eq!(press("g1", Some(MARK_READ), None), Press::MarkRead("g1".into()));
        assert_eq!(press("g1", Some(REPLY), None), Press::Reply("g1".into()));
        assert_eq!(press("g1", Some("something-else"), None), Press::Open("g1".into()));
        // Only a chat's notification has buttons; anything else just opens.
        assert_eq!(press("summary", Some(MARK_READ), None), Press::Open("summary".into()));
        assert_eq!(press("event:s1", Some(REPLY), None), Press::Open("event:s1".into()));
    }

    #[test]
    fn typed_replies_send_and_nothing_typed_opens() {
        assert_eq!(press("g1", Some(REPLY), Some("on my way".into())), Press::Send { group: "g1".into(), text: "on my way".into() });
        assert_eq!(press("g1", Some(REPLY), Some("  \n".into())), Press::Reply("g1".into()), "nothing to send: open it instead");
        assert_eq!(press("summary", Some(REPLY), Some("hi".into())), Press::Open("summary".into()));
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
        assert_eq!(t.group.as_deref(), Some(g.as_str()), "it replaces the chat's, and a click opens the chat");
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
