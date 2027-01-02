//! Discord's ways through a channel's history: the red "NEW" line above
//! the first message that was unread when the channel was opened (which
//! opens there), the bar over the messages ("4 new messages since
//! 10:15 PM", Mark As Read), Jump to Present when scrolled up or when newer
//! messages come in below, and a reply's quote taking you to its original.
//!
//! Core finds the first unread message (`Client::unread_marker`) and how
//! far back a message is (`Client::message_depth`); the line stays where it
//! was until the channel is left, as Discord's does.

use super::*;
use guild_core::engine::unread::UnreadMarker;

/// Read messages kept above the first unread one, and above a message
/// jumped to (core's, the phone's too).
pub(super) const CONTEXT: usize = guild_core::present::CONTEXT;
/// How long a jump's note ("Original message was deleted") stays.
const NOTE: Duration = Duration::from_secs(4);
/// The narrowest the unread bar's words wrap to beside its button: with
/// less, the button goes under them.
const WORDS_LEAST: f32 = 170.;
/// Jump to Present's bar: how far up from the bottom of the messages, and
/// how high.
const PRESENT_BOTTOM: f32 = 8.;
const PRESENT_HIGH: f32 = 30.;

#[cfg(test)]
mod present_ui_tests;

#[derive(Default)]
pub(super) struct Jumps {
    /// The open channel's unread marker as it was when opened: kept until
    /// we leave the channel.
    pub visit: Option<Visit>,
    /// Messages from others that came in below while scrolled up.
    pub unseen: usize,
    /// A jump's note, and when it was shown.
    pub note: Option<(String, Instant)>,
    /// Where the list should scroll at its next draw. The last ask in a
    /// frame wins, so a jump right after opening a channel isn't undone by
    /// the open's scroll to the bottom.
    pub want: Option<Want>,
    /// Jump to Present's bar is drawn in the chat this frame (render_chat
    /// says, before the toasts are placed: they keep above it).
    pub present_up: bool,
    /// The chat waits for its newest message to be read (reading.rs).
    pub waiting: super::reading::Waiting,
    /// The message `want` went to, kept at the top (hold.rs).
    pub hold: hold::Hold,
    /// The reader's place, scrolled up (place.rs).
    pub place: place::Place,
}

pub(super) struct Visit {
    pub group: String,
    pub marker: UnreadMarker,
    /// Mark As Read (or Esc) put the bar away; the line stays.
    pub dismissed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Want {
    Bottom,
    /// A list child (see `item_of`), to the top.
    Item(usize),
}

/// Where a reply's original is among the shown messages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum QuoteJump {
    Here(usize),
    /// Shown as "This message was deleted.": nothing to see there.
    Deleted,
    /// Not among them (further back, or gone).
    Elsewhere,
}

pub(super) fn find_quote(msgs: &[MessageView], author: &str, sent_at: u64) -> QuoteJump {
    match msgs.iter().position(|m| m.sent_at == sent_at && m.author == author) {
        Some(ix) if msgs[ix].deleted => QuoteJump::Deleted,
        Some(ix) => QuoteJump::Here(ix),
        None => QuoteJump::Elsewhere,
    }
}

/// The thread panel's child for message `i`: the root, then a "N messages"
/// line, then the rest.
pub(super) fn thread_item(i: usize) -> usize {
    if i == 0 {
        0
    } else {
        i + 1
    }
}

/// And the message such a child is of.
pub(super) fn thread_message(item: usize) -> usize {
    item.saturating_sub(1)
}

/// What the Jump to Present bar says, if it shows: core's rule and words,
/// the phone's too.
pub(super) fn present_label(from_bottom: f32, view_height: f32, unseen: usize) -> Option<String> {
    guild_core::present::present_label(from_bottom, view_height, unseen)
}

/// After the messages are read again: whether to stay with the newest.
/// At the bottom, in a chat just opened, or after our own message: yes.
/// Scrolled up while others post: no (Jump to Present offers it).
pub(super) fn follow(at_bottom: bool, fresh: bool, newest_changed: bool, newest_mine: bool) -> bool {
    at_bottom || fresh || (newest_changed && newest_mine)
}

/// Messages from others after `last` (the newest before), for the count of
/// what came in below.
pub(super) fn new_below(msgs: &[MessageView], last: Option<(&str, u64)>) -> usize {
    let Some((a, t)) = last else { return 0 };
    msgs.iter().rev().take_while(|m| (m.author.as_str(), m.sent_at) != (a, t)).filter(|m| !m.is_me).count()
}

/// The list shows a number of the newest messages, so while new ones come
/// in below, the oldest shown falls off the top and everything moves up a
/// row. Scrolled up and staying put, that message (`first`, the oldest
/// before) is the one to keep showing; None if it's still shown or the
/// list is following anyway.
pub(super) fn fell_off(first: Option<&(String, u64)>, msgs: &[MessageView], staying: bool) -> Option<(String, u64)> {
    let (a, t) = first.filter(|_| staying)?;
    (!msgs.iter().any(|m| m.author == *a && m.sent_at == *t)).then(|| (a.clone(), *t))
}

impl GuildApp {
    /// The channel was just opened: take its unread marker before reading
    /// the messages marks it read, and show enough messages to reach it.
    /// A new visit, so a chat marked unread is read now (core's
    /// `open_chat`; DESIGN.md, Navigation: Mark Unread).
    pub(super) fn take_marker(&mut self) {
        self.jumps = Jumps::default();
        let (Some(g), Some(group)) = (self.selected_gid(), self.selected_group.clone()) else { return };
        let Some(marker) = self.client.open_chat(&g) else {
            // Nothing unread: it may open where we left it (spots.rs).
            self.recall_spot();
            return;
        };
        self.reach(marker.depth, marker.sent_at);
        self.jumps.visit = Some(Visit { group, marker, dismissed: false });
    }

    /// Open the channel just read at its NEW line, else where we left it,
    /// else at the bottom.
    pub(super) fn open_scroll(&mut self) {
        let want = match self.new_line_at() {
            Some(ix) => Want::Item(self.item_of(ix)),
            None => self.spot_want().unwrap_or(Want::Bottom),
        };
        self.jumps.want = Some(want);
    }

    /// We acted in the open chat since it opened (sent, reacted, voted,
    /// edited, here or on another device): it's read, so the NEW line and
    /// the bar go, as Discord's do (guild-core's `engine/acted.rs`).
    pub(super) fn forget_marker_on_act(&mut self) {
        let Some(g) = self.selected_gid() else { return };
        let here = self.jumps.visit.as_ref().filter(|v| self.selected_group.as_deref() == Some(v.group.as_str()));
        if here.is_some_and(|v| self.client.acted_in(&g) > v.marker.acted) {
            self.jumps.visit = None;
        }
    }

    /// Which shown message the NEW line goes above.
    pub(super) fn new_line_at(&self) -> Option<usize> {
        let v = self.jumps.visit.as_ref().filter(|v| self.selected_group.as_deref() == Some(v.group.as_str()))?;
        self.messages.iter().position(|m| m.sent_at == v.marker.sent_at && m.author == v.marker.author)
    }

    /// Mark As Read on the bar, or Esc: read, and the bar goes.
    pub(super) fn dismiss_unread(&mut self, cx: &mut Context<Self>) {
        if let Some(v) = self.jumps.visit.as_mut() {
            v.dismissed = true;
        }
        if let Some(g) = self.selected_gid() {
            self.client.mark_read(&g);
        }
        cx.notify();
    }

    pub(super) fn jump_to_present(&mut self, cx: &mut Context<Self>) {
        self.to_newest();
        self.jumps.want = Some(Want::Bottom);
        self.jumps.unseen = 0;
        cx.notify();
    }

    fn jump_to_new_line(&mut self, cx: &mut Context<Self>) {
        let Some(v) = self.jumps.visit.as_ref() else { return };
        // Not held any more, maybe.
        let line = self.selected_gid().map(|group| MessageRef { group, author: Aci(v.marker.author.clone()), sent_at: v.marker.sent_at });
        if let Some((line, depth)) = line.filter(|_| self.new_line_at().is_none()).and_then(|l| Some((l.sent_at, self.client.message_depth(&l)?))) {
            self.reach(depth, line);
            self.reload_messages();
        }
        if let Some(ix) = self.new_line_at() {
            self.jumps.want = Some(Want::Item(self.item_of(ix)));
        }
        cx.notify();
    }

    pub(super) fn jump_note(&mut self, text: &str, cx: &mut Context<Self>) {
        self.jumps.note = Some((text.to_string(), Instant::now()));
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(NOTE).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }

    /// Scroll to a message in the open channel and flash it, showing more
    /// of the channel first if it's further back. False if the channel
    /// doesn't show it. A card's video is at its card.
    pub(super) fn reveal(&mut self, target: &MessageRef) -> bool {
        let target = &self.client.row_of(target);
        let find = |msgs: &[MessageView]| msgs.iter().position(|m| m.sent_at == target.sent_at && m.author == target.author.0);
        let mut found = find(&self.messages);
        if found.is_none() && self.selected_gid() == Some(target.group) {
            if let Some(depth) = self.client.message_depth(target) {
                self.reach(depth, target.sent_at);
                self.reload_messages();
                found = find(&self.messages);
            }
        }
        let Some(ix) = found else { return false };
        self.jumps.want = Some(Want::Item(self.item_of(ix)));
        self.flash = Some((target.clone(), Instant::now()));
        true
    }

    /// A reply's quote was clicked: go to the original, in the channel or
    /// in the open thread.
    pub(super) fn jump_to_quote(&mut self, author: String, sent_at: u64, in_thread: bool, cx: &mut Context<Self>) {
        let gone = guild_core::chat_pages::message::WORDS.original_deleted.text();
        if in_thread {
            let Some(t) = self.thread.as_ref() else { return };
            let Ok(group) = group_id(&t.group) else { return };
            let sent_at = self.client.row_of(&MessageRef { group, author: Aci(author.clone()), sent_at }).sent_at;
            match find_quote(&t.messages, &author, sent_at) {
                QuoteJump::Here(i) => {
                    t.scroll.scroll_to_top_of_item(thread_item(i));
                    t.hold.to(&author, sent_at);
                    self.flash = Some((MessageRef { group, author: Aci(author), sent_at }, Instant::now()));
                }
                _ => self.jump_note(gone, cx),
            }
            cx.notify();
            return;
        }
        let Some(group) = self.selected_gid() else { return };
        let target = self.client.row_of(&MessageRef { group, author: Aci(author), sent_at });
        let (author, sent_at) = (target.author.0.clone(), target.sent_at);
        let shown = match find_quote(&self.messages, &author, sent_at) {
            QuoteJump::Elsewhere => {
                // Further back: show more of the channel, then look again.
                if let Some(depth) = self.client.message_depth(&target) {
                    self.reach(depth, sent_at);
                    self.reload_messages();
                }
                find_quote(&self.messages, &author, sent_at)
            }
            q => q,
        };
        match shown {
            QuoteJump::Here(_) => {
                self.reveal(&target);
            }
            _ => self.jump_note(gone, cx),
        }
        cx.notify();
    }

    /// Click the quote on the newest message whose text has `body` (the
    /// shots do).
    #[allow(dead_code)]
    pub fn debug_jump_to_quote(&mut self, body: &str, cx: &mut Context<Self>) {
        let q = self.messages.iter().rev().find(|m| m.body.contains(body)).and_then(|m| m.quote.clone());
        if let Some(q) = q {
            self.jump_to_quote(q.author, q.sent_at, false, cx);
        }
    }

    /// Apply the scroll asked for since the last draw (see [`Jumps::want`]),
    /// and forget what came in below once we're back at the bottom. Whether
    /// there was one.
    pub(super) fn apply_scroll(&mut self) -> bool {
        let want = self.jumps.want.take();
        let moved = want.is_some();
        match want {
            Some(Want::Bottom) => {
                self.jumps.hold.release();
                self.scroll.scroll_to_bottom();
            }
            Some(Want::Item(i)) => {
                self.scroll.scroll_to_top_of_item(i);
                match spots::message_at(i, self.messages.len(), |ix| self.item_of(ix)).map(|ix| &self.messages[ix]) {
                    Some(m) => self.jumps.hold.to(&m.author, m.sent_at),
                    None => self.jumps.hold.release(),
                }
            }
            None => {
                if self.is_at_bottom() {
                    self.jumps.unseen = 0;
                }
            }
        }
        self.jumps.hold.keep(&self.scroll, |author, at| self.messages.iter().position(|m| m.sent_at == at && m.author == author).map(|ix| self.item_of(ix)));
        moved
    }

    /// The unread bar is up, above the messages.
    pub(super) fn unread_bar_up(&self) -> bool {
        self.jumps.visit.as_ref().is_some_and(|v| !v.dismissed && self.selected_group.as_deref() == Some(v.group.as_str()))
    }

    /// The bar over the messages: "4 new messages since 10:15 PM", Mark As
    /// Read. A click on it goes back to the NEW line.
    pub(super) fn render_unread_bar(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let v = self.jumps.visit.as_ref().filter(|v| !v.dismissed && self.selected_group.as_deref() == Some(v.group.as_str()))?;
        // Core's words (vectors/unread_bar.json), as on the phone.
        let (lt, m) = (crate::local_time::local, &v.marker);
        let text = guild_core::when::unread_bar(m.count as usize, m.more, lt(m.sent_at), lt(notify::now_ms()), crate::local_time::clock24());
        Some(
            div()
                .id("unread-bar")
                .debug_selector(|| "unread-bar".into())
                .flex_none()
                .mx_4()
                .mt_1()
                .px_3()
                .py(px(2.))
                .min_h(px(28.))
                // Its words are never cut: since when is at their end, which
                // is what a cut would take. They wrap beside the button, or
                // over it where there's no room for both.
                .flex()
                .flex_wrap()
                .items_center()
                .justify_end()
                .gap_x_2()
                .rounded(px(6.))
                .bg(t::accent())
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t::on_accent())
                .cursor_pointer()
                .hover(|s| s.bg(t::accent_hover()))
                .says(text.clone())
                .on_click(cx.listener(|this, _, _, cx| this.jump_to_new_line(cx)))
                .child(div().flex_1().min_w(px(WORDS_LEAST)).debug_selector(|| "unread-bar-words".into()).child(SharedString::from(text)))
                .child(
                    div()
                        .id("unread-mark-read")
                        .debug_selector(|| "unread-bar-read".into())
                        .flex()
                        .items_center()
                        .gap_1()
                        .flex_none()
                        .cursor_pointer()
                        .hover(|s| s.underline())
                        .child(guild_core::app_words::MARK_READ.text())
                        .child(tw::icon("check-check", px(16.)).text_color(t::on_accent()))
                        .says(guild_core::app_words::MARK_READ.text())
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.dismiss_unread(cx);
                        })),
                )
                .into_any_element(),
        )
    }

    /// How far up from the window's bottom Jump to Present's bar reaches,
    /// while the chat shows it: toasts float above it (notify.rs,
    /// render_toasts), never over its words.
    pub(super) fn present_bar_top(&self, window: &Window) -> Option<f32> {
        let above = window.viewport_size().height - self.scroll.bounds().bottom();
        self.jumps.present_up.then(|| f32::from(above) + PRESENT_BOTTOM + PRESENT_HIGH)
    }

    /// How far up from the window's bottom what's under the messages
    /// reaches (the composer, a reply's or files' bar over it, the typing
    /// line), while the list is drawn: toasts rest above it, as the phone's
    /// notices do (notify.rs, render_toasts).
    pub(super) fn composer_top(&self, window: &Window) -> Option<f32> {
        let list = self.scroll.bounds();
        (self.nav.spots.drawn.is_some() && list.size.height > px(0.)).then(|| f32::from(window.viewport_size().height - list.bottom()))
    }

    /// Discord's bar above the composer while scrolled up: "You're viewing
    /// older messages" or "3 new messages", and Jump to Present.
    pub(super) fn render_present_bar(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (off, max, view) = (self.scroll.offset(), self.scroll.max_offset(), self.scroll.bounds());
        // (The end of what's held isn't the newest: held.rs.)
        let from_newest = if self.more_below() { f32::MAX } else { f32::from(max.y + off.y) };
        let label = present_label(from_newest, f32::from(view.size.height), self.jumps.unseen)?;
        Some(
            div()
                .absolute()
                .bottom(px(PRESENT_BOTTOM))
                .left(px(16.))
                .right(px(16.))
                .child(
                    div()
                        .id("present-bar")
                        .debug_selector(|| "present-bar".into())
                        .px_3()
                        .h(px(PRESENT_HIGH))
                        .flex()
                        .items_center()
                        .gap_2()
                        .rounded(px(6.))
                        .bg(t::accent())
                        .shadow_md()
                        .text_sm()
                        .text_color(t::on_accent())
                        .cursor_pointer()
                        .hover(|s| s.bg(t::accent_hover()))
                        .says(guild_core::app_words::JUMP_TO_PRESENT.text())
                        .on_click(cx.listener(|this, _, _, cx| this.jump_to_present(cx)))
                        .child(div().flex_1().min_w(px(0.)).child(tw::line(&label, px(16.))))
                        .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).child(guild_core::app_words::JUMP_TO_PRESENT.text()))
                        .child(tw::icon("arrow-down", px(16.)).text_color(t::on_accent())),
                )
                .into_any_element(),
        )
    }

    /// A jump's note, floating over the top of the messages for a moment.
    pub(super) fn render_jump_note(&self) -> Option<AnyElement> {
        let (text, at) = self.jumps.note.as_ref().filter(|(_, at)| at.elapsed() < NOTE)?;
        let _ = at;
        Some(
            div()
                .absolute()
                .top(px(10.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .px_3()
                        .py_1p5()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .rounded_full()
                        .bg(t::sidebar())
                        .border_1()
                        .border_color(t::border())
                        .shadow_md()
                        .text_sm()
                        .text_color(t::text())
                        .child(tw::icon("message-square-x", px(14.)).text_color(t::muted()))
                        .child(SharedString::from(text.clone())),
                )
                .into_any_element(),
        )
    }
}

/// Discord's red line over the first unread message, "NEW" at its end.
/// The line is the red that reads as text (the fill red is too faint on
/// Ash's chat for a hairline); the tag is the fill with white on it.
pub(super) fn new_line() -> AnyElement {
    chat_style::cards::line(div())
        .id("new-line")
        .debug_selector(|| "new-line".into())
        .mx_4()
        .mt_2()
        .flex()
        .items_center()
        .child(div().flex_1().h(px(1.)).bg(t::danger_text()))
        .child(
            div()
                .px_1()
                .rounded(px(4.))
                .bg(t::danger())
                .text_size(px(10.))
                .font_weight(FontWeight::BOLD)
                .text_color(t::on_fill())
                .child(SharedString::from(guild_core::chat_pages::message::WORDS.new.text().into_owned())),
        )
        .into_any_element()
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    // gpui's glob exports its own `test`; we want Rust's.
    use core::prelude::v1::test;

    pub(in crate::app) fn msg(author: &str, sent_at: u64, me: bool) -> MessageView {
        serde_json::from_value(serde_json::json!({
            "group": "g", "author": author, "author_name": author, "author_color": null, "sent_at": sent_at, "body": "",
            "segments": [], "quote": null, "sticker": null, "attachments": [], "reactions": [], "edited": false, "deleted": false, "is_me": me,
        }))
        .unwrap()
    }

    #[test]
    fn jump_to_present_shows_a_screen_up_or_when_newer_messages_wait_below() {
        assert_eq!(present_label(0., 600., 0), None, "at the bottom");
        assert_eq!(present_label(30., 600., 3), None, "near enough the bottom: they're in view");
        assert_eq!(present_label(300., 600., 0), None, "less than a screen up");
        assert_eq!(present_label(900., 600., 0).as_deref(), Some("You're viewing older messages"));
        assert_eq!(present_label(300., 600., 1).as_deref(), Some("1 new message"));
        assert_eq!(present_label(900., 600., 4).as_deref(), Some("4 new messages"));
    }

    #[test]
    fn new_messages_are_followed_only_from_the_bottom_or_when_ours() {
        assert!(follow(true, false, true, false));
        assert!(follow(false, true, true, false), "a chat just opened starts at the bottom");
        assert!(follow(false, false, true, true), "our own message");
        assert!(!follow(false, false, true, false), "someone else's while scrolled up");
        assert!(!follow(false, false, false, false));
        let msgs = [msg("ada", 1, false), msg("me", 2, true), msg("bo", 3, false), msg("cy", 4, false)];
        assert_eq!(new_below(&msgs, Some(("ada", 1))), 2, "ours doesn't count");
        assert_eq!(new_below(&msgs, Some(("cy", 4))), 0);
        assert_eq!(new_below(&msgs, None), 0);
    }

    #[test]
    fn scrolled_up_the_oldest_shown_is_kept_as_new_ones_come_in() {
        let was = ("ada".to_string(), 1);
        // The newest four, after two came in: Ada's fell off the top.
        let now = [msg("me", 2, true), msg("bo", 3, false), msg("cy", 4, false), msg("dee", 5, false)];
        assert_eq!(fell_off(Some(&was), &now, true), Some(was.clone()));
        assert_eq!(fell_off(Some(&was), &now, false), None, "following: let it go");
        let all = [msg("ada", 1, false), msg("me", 2, true)];
        assert_eq!(fell_off(Some(&was), &all, true), None, "still shown");
        assert_eq!(fell_off(None, &now, true), None);
    }

    #[test]
    fn a_quote_finds_its_original_or_says_why_not() {
        let mut gone = msg("bo", 2, false);
        gone.deleted = true;
        let msgs = [msg("ada", 1, false), gone, msg("cy", 3, false)];
        assert_eq!(find_quote(&msgs, "ada", 1), QuoteJump::Here(0));
        assert_eq!(find_quote(&msgs, "cy", 3), QuoteJump::Here(2));
        assert_eq!(find_quote(&msgs, "bo", 2), QuoteJump::Deleted);
        assert_eq!(find_quote(&msgs, "ada", 3), QuoteJump::Elsewhere, "same time, someone else");
        // The thread panel: the root, its "N messages" line, then replies.
        assert_eq!((thread_item(0), thread_item(1), thread_item(5)), (0, 2, 6));
        assert!((0..9).all(|i| thread_message(thread_item(i)) == i));
    }

    #[test]
    fn a_message_is_found_again_by_its_row() {
        use super::super::older::{item_at, message_of};
        for divider in [None, Some(0), Some(4), Some(8)] {
            assert!((0..9).all(|ix| message_of(item_at(ix, divider), divider) == Some(ix)), "{divider:?}");
            assert_eq!(message_of(0, divider), None);
            assert!(divider.is_none_or(|d| message_of(d + 1, divider).is_none()));
        }
    }
}
