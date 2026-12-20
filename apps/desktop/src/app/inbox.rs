//! Discord's inbox of recent mentions (Ctrl/⌘+I, or the button at the
//! channel header's right): messages that mention us or reply to us, from
//! every server and chat, newest first. Unread ones (after where their
//! chat was read to) are marked; Mark all read reads their chats; Jump
//! opens the chat at the message, as a pin's Jump does, or its thread.
//!
//! Core finds them ([`guild_core::engine::inbox`]), so the phone's list
//! agrees, and the mention badges count what's unread here.

use super::*;
use guild_core::engine::inbox::{InboxItem, MentionKind};

/// Mentions listed (as on the phone).
const LIMIT: usize = 100;

#[derive(Default)]
pub struct Inbox {
    pub items: Vec<InboxItem>,
    pub loading: bool,
    seq: u64,
}

/// Unread mentions everywhere, as the rail badges them: the inbox
/// button's count.
pub(super) fn badge(servers: &[ServerView]) -> u32 {
    servers.iter().map(|s| s.mentions).sum()
}

/// Where a mention was: "#general · Night Owls", "#general › Plans · Night
/// Owls", or a Home chat's name.
pub(super) fn place_line(it: &InboxItem) -> String {
    place(&it.chat, &it.chat_kind, it.thread_name.as_deref(), it.server_name.as_deref())
}

fn place(chat: &str, kind: &str, thread: Option<&str>, server: Option<&str>) -> String {
    let chat = match kind {
        "text" | "announcement" | "forum" | "media" => format!("#{chat}"),
        _ => chat.to_string(),
    };
    let chat = match thread {
        Some(t) => format!("{chat} › {t}"),
        None => chat,
    };
    match server {
        Some(s) => format!("{chat} · {s}"),
        None => chat,
    }
}

/// Said beside the place for mentions that aren't of us by name.
pub(super) fn kind_note(k: MentionKind) -> Option<&'static str> {
    match k {
        MentionKind::Me => None,
        MentionKind::Role => Some("your role"),
        MentionKind::Everyone => Some("@everyone"),
        MentionKind::Reply => Some("replied to you"),
    }
}

impl GuildApp {
    pub(super) fn toggle_inbox(&mut self, cx: &mut Context<Self>) {
        if self.nav.inbox.take().is_none() {
            self.pins_open = false;
            self.threads_open = false;
            self.nav.inbox = Some(Inbox { loading: true, ..Default::default() });
            self.reload_inbox(cx);
        }
        cx.notify();
    }

    /// Open or close the inbox (the screenshots).
    #[allow(dead_code)]
    pub fn debug_inbox(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.nav.inbox.is_some() != open {
            self.toggle_inbox(cx);
        }
    }

    /// Whether the open inbox has read its mentions (the screenshots).
    #[allow(dead_code)]
    pub fn debug_inbox_loaded(&self) -> bool {
        self.nav.inbox.as_ref().is_some_and(|i| !i.loading)
    }

    pub(super) fn close_inbox(&mut self, cx: &mut Context<Self>) {
        if self.nav.inbox.take().is_some() {
            cx.notify();
        }
    }

    /// Read the open inbox again (core reads each chat's recent history
    /// from disk, so on tokio).
    pub(super) fn reload_inbox(&mut self, cx: &mut Context<Self>) {
        let Some(ib) = self.nav.inbox.as_mut() else { return };
        ib.seq += 1;
        let seq = ib.seq;
        let c = self.client.clone();
        let h = self.rt.spawn(async move { c.inbox(LIMIT).await });
        cx.spawn(async move |this, cx| {
            let items = h.await.unwrap_or_default();
            let _ = this.update(cx, |a, cx| {
                if let Some(ib) = a.nav.inbox.as_mut().filter(|ib| ib.seq == seq) {
                    ib.items = items;
                    ib.loading = false;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn mark_inbox_read(&mut self, cx: &mut Context<Self>) {
        let c = self.client.clone();
        let h = self.rt.spawn(async move { c.mark_inbox_read().await });
        cx.spawn(async move |this, cx| {
            let _ = h.await;
            let _ = this.update(cx, |a, cx| a.reload_inbox(cx));
        })
        .detach();
    }

    /// Jump: to the chat, at the message, flashed; in its thread if it's in
    /// one.
    fn open_mention(&mut self, it: InboxItem, window: &mut Window, cx: &mut Context<Self>) {
        self.nav.inbox = None;
        let Some(target) = self.message_ref(&it.message) else { return };
        self.go_to(it.server.clone(), it.message.group.clone(), it.thread.clone(), window, cx);
        if it.thread.is_none() {
            self.jump_to(&target, cx);
            return;
        }
        // Opening the thread scrolls it to its end this frame; the message
        // is lined up after that.
        cx.on_next_frame(window, move |this, _, cx| {
            let found = this.thread.as_ref().map(|t| unread::find_quote(&t.messages, &target.author.0, target.sent_at));
            match (found, this.thread.as_ref()) {
                (Some(unread::QuoteJump::Here(i)), Some(t)) => {
                    t.scroll.scroll_to_top_of_item(unread::thread_item(i));
                    this.flash = Some((target, Instant::now()));
                }
                _ => this.notify_error("That message isn't in the thread any more.", cx),
            }
            cx.notify();
        });
        cx.notify();
    }

    /// The channel header's inbox button, with the unread mentions.
    pub(super) fn render_inbox_button(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let open = self.nav.inbox.is_some();
        let count = badge(&self.servers);
        let mac = cfg!(target_os = "macos");
        div()
            .relative()
            .flex_none()
            .child(
                Self::icon_btn("inbox-btn", "inbox", if mac { "Inbox (⌘I)" } else { "Inbox (Ctrl+I)" }, false)
                    .when(open, |d| d.bg(t::hover_strong()))
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_inbox(cx))),
            )
            .when(count > 0, |d| {
                d.child(
                    div()
                        .absolute()
                        .top(px(-2.))
                        .right(px(-4.))
                        .min_w(px(16.))
                        .h(px(16.))
                        .px_1()
                        .rounded_full()
                        .bg(t::danger())
                        .text_color(t::on_fill())
                        .text_size(px(10.))
                        .font_weight(FontWeight::BOLD)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(SharedString::from(if count > 99 { "99+".to_string() } else { count.to_string() })),
                )
            })
            .into_any_element()
    }

    /// The inbox, under the header's right end.
    pub(super) fn render_inbox(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (items, loading) = {
            let ib = self.nav.inbox.as_ref()?;
            (ib.items.clone(), ib.loading)
        };
        let unread = items.iter().filter(|i| i.unread).count();
        let mut list = div().id("inbox-list").max_h(px(560.)).overflow_y_scroll().p_2().flex().flex_col().gap_2();
        if loading && items.is_empty() {
            list = list.child(div().py_8().flex().justify_center().text_color(t::muted()).child("Loading…"));
        } else if items.is_empty() {
            list = list.child(
                div()
                    .py_8()
                    .px_6()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_3()
                    .child(div().size(px(64.)).rounded_full().bg(t::chat()).flex().items_center().justify_center().child(tw::icon("at-sign", px(32.)).text_color(t::faint())))
                    .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).child("You're all caught up"))
                    .child(div().text_center().text_sm().text_color(t::muted()).child("Mentions of you, your roles and @everyone, and replies to you, show up here.")),
            );
        }
        for (i, it) in items.into_iter().enumerate() {
            let m = it.message.clone();
            let row_group: SharedString = format!("mention-{i}").into();
            let text = if m.poll.is_none() { self.render_text(&m, cx) } else { vec![] };
            let extra = if let Some(p) = &m.poll {
                Some(format!("Poll: {}", p.question))
            } else if let Some((_, line)) = special::summary(&m) {
                Some(line)
            } else if m.sticker.is_some() {
                Some("Sticker".to_string())
            } else if !m.attachments.is_empty() {
                Some(match m.attachments.len() {
                    1 => m.attachments[0].file_name.clone().unwrap_or_else(|| "1 attachment".into()),
                    n => format!("{n} attachments"),
                })
            } else {
                None
            };
            let place = place_line(&it);
            let note = kind_note(it.kind);
            let fresh = it.unread;
            list = list.child(
                div()
                    .id(("mention", i))
                    .group(row_group.clone())
                    .relative()
                    .p_3()
                    .rounded(px(8.))
                    .bg(if fresh { t::mention_row(false) } else { t::chat() })
                    .border_1()
                    .border_color(t::border())
                    .flex()
                    .flex_col()
                    .gap_1p5()
                    .cursor_pointer()
                    .hover(move |s| s.bg(if fresh { t::mention_row(true) } else { t::hover_strong() }))
                    // Unread: the mention bar, as on a message that mentions us.
                    .when(fresh, |d| d.child(div().absolute().left_0().top_0().bottom_0().w(px(2.)).rounded_l(px(8.)).bg(t::mention_bar())))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .pr_12()
                            .text_xs()
                            .text_color(t::muted())
                            .when(fresh, |d| d.child(div().size(px(8.)).flex_none().rounded_full().bg(t::danger())))
                            .child(div().min_w(px(0.)).font_weight(FontWeight::BOLD).child(tw::line(&place, px(14.))))
                            .children(note.map(|n| div().flex_none().text_color(t::mention_text()).child(n))),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .child(self.row_face(&m, 32., dm::avatar(&m.author, &m.author_name, 32.), cx))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .flex()
                                            .items_baseline()
                                            .gap_2()
                                            .child(webhook_face::row_name(&m))
                                            .child(div().text_xs().text_color(t::faint()).child(SharedString::from(crate::local_time::when_label(m.sent_at)))),
                                    )
                                    .child(div().flex().flex_row().flex_wrap().items_center().text_color(t::text()).children(text))
                                    .children(extra.map(|e| div().pt_0p5().text_xs().text_color(t::muted()).child(tw::line(&e, px(14.))))),
                            ),
                    )
                    .child(
                        div()
                            .absolute()
                            .top(px(8.))
                            .right(px(8.))
                            .px_2()
                            .py_0p5()
                            .rounded(px(4.))
                            .bg(t::hover_strong())
                            .text_xs()
                            .text_color(t::text())
                            .invisible()
                            .group_hover(row_group, |s| s.visible())
                            .child("Jump"),
                    )
                    .on_click(cx.listener(move |this, _, w, cx| this.open_mention(it.clone(), w, cx))),
            );
        }
        let header = div()
            .h(px(48.))
            .px_4()
            .flex()
            .items_center()
            .gap_2()
            .bg(t::rail())
            .rounded_t(px(8.))
            .child(tw::icon("inbox", px(20.)).text_color(t::muted()))
            .child(div().flex_1().font_weight(FontWeight::BOLD).text_color(t::text_strong()).child("Mentions"))
            .when(unread > 0, |d| {
                d.child(
                    div()
                        .id("inbox-read-all")
                        .px_2()
                        .py_1()
                        .flex()
                        .items_center()
                        .gap_1()
                        .rounded(px(4.))
                        .text_xs()
                        .text_color(t::text())
                        .cursor_pointer()
                        .hover(|s| s.bg(t::hover_strong()))
                        .child(tw::icon("check-check", px(14.)).text_color(t::muted()))
                        .child("Mark all read")
                        .on_click(cx.listener(|this, _, _, cx| this.mark_inbox_read(cx))),
                )
            })
            .child(
                div()
                    .id("inbox-close")
                    .size(px(28.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.))
                    .cursor_pointer()
                    .hover(|s| s.bg(t::hover_strong()))
                    .tooltip_text("Close")
                    .child(tw::icon("x", px(18.)).text_color(t::muted()))
                    .on_click(cx.listener(|this, _, _, cx| this.close_inbox(cx))),
            );
        Some(
            div()
                .id("inbox")
                .absolute()
                .top(px(52.))
                .right(px(16.))
                .w(px(480.))
                .rounded(px(8.))
                .bg(t::sidebar())
                .border_1()
                .border_color(t::border())
                .shadow_lg()
                .flex()
                .flex_col()
                .occlude()
                .child(header)
                .child(list)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // gpui's glob exports its own `test`; we want Rust's.
    use core::prelude::v1::test;

    #[test]
    fn where_a_mention_was() {
        assert_eq!(place("general", "text", None, Some("Night Owls")), "#general · Night Owls");
        assert_eq!(place("general", "text", Some("Plans"), Some("Night Owls")), "#general › Plans · Night Owls");
        assert_eq!(place("Book club", "group", None, None), "Book club");
        assert_eq!(place("Ada", "dm", None, None), "Ada");
        assert_eq!(place("Lounge", "voice", None, Some("Night Owls")), "Lounge · Night Owls");
        assert_eq!(kind_note(MentionKind::Me), None);
        assert_eq!(kind_note(MentionKind::Reply), Some("replied to you"));
    }

    #[test]
    fn the_button_counts_mentions_everywhere() {
        let s = |id: &str, mentions: u32, unread: u32| ServerView { id: id.into(), mentions, unread, ..Default::default() };
        assert_eq!(badge(&[s(HOME, 2, 9), s("a", 1, 4), s("b", 0, 3)]), 3, "mentions, not unread messages");
        assert_eq!(badge(&[]), 0);
    }
}
