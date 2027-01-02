//! Older messages. We show the newest page of a channel; scrolling to the
//! top shows more of what this device has, and then asks for what others
//! may have from before it. Whether anyone may is core's to say
//! (`guild_core::above`): the channel's welcome heads the list only where
//! it's known to begin.

use super::*;
use guild_core::above::Top;

/// How many messages a page is, here and in what members share (core's,
/// the phone's too).
pub(super) const PAGE: usize = guild_core::limits::MESSAGE_PAGE;

/// Which message the "shared from before you joined" divider goes above:
/// it heads the run of shared messages that ends with the newest one.
pub(super) fn divider_at(msgs: &[MessageView]) -> Option<usize> {
    let end = msgs.iter().rposition(|m| m.imported)?;
    Some(msgs[..=end].iter().rposition(|m| !m.imported).map_or(0, |i| i + 1))
}

/// What heads a chat that may not begin here: a line, or nothing while
/// older ones of ours are still to show.
pub(super) fn not_the_start(top: Option<&Top>) -> AnyElement {
    let Some((line, asking)) = top.and_then(|t| Some((t.line?, t.asking))) else { return div().into_any_element() };
    let line = div()
        .debug_selector(|| "older-line".into())
        .flex()
        .items_center()
        .gap_1p5()
        .text_sm()
        .text_color(t::muted())
        .child(tw::icon(if asking { "loader" } else { "clock" }, px(14.)).text_color(t::muted()))
        .child(line);
    div().px_4().pt_8().pb_4().flex().justify_center().child(chat_style::cards::line(line)).into_any_element()
}

/// The list's child that shows message `ix`: the header is the first, and
/// the divider one more.
pub(super) fn item_at(ix: usize, divider_at: Option<usize>) -> usize {
    ix + 1 + usize::from(divider_at.is_some_and(|d| d <= ix))
}

/// And the message such a child is of; None for the header and the divider.
pub(super) fn message_of(item: usize, divider_at: Option<usize>) -> Option<usize> {
    let ix = item.checked_sub(1)?;
    match divider_at {
        Some(d) if ix == d => None,
        Some(d) if ix > d => Some(ix - 1),
        _ => Some(ix),
    }
}

impl GuildApp {
    /// The list child that shows message `ix`: child 0 is the channel's
    /// welcome header, and the shared-history divider takes a slot too.
    pub(super) fn item_of(&self, ix: usize) -> usize {
        item_at(ix, divider_at(&self.messages))
    }

    /// Scrolled up to the top of the messages.
    pub(super) fn at_top(&mut self, cx: &mut Context<Self>) {
        let Some(g) = self.selected_gid() else { return };
        // More of what we have first.
        if self.more_above() {
            self.held.limit += PAGE;
            self.reload_messages();
        } else {
            // Room for the whole page when it comes.
            self.held.limit = self.messages.len() + PAGE;
            self.above = self.client.reached_top(&g);
        }
        cx.notify();
    }

    /// There may be older ones here than the list holds.
    fn more_above(&self) -> bool {
        self.messages.len() >= self.held.limit
    }

    /// What heads the list: None while there's more here to show.
    pub(super) fn top(&self) -> Option<Top> {
        (!self.more_above()).then(|| self.above.top())
    }

    /// Scroll to the top as if by hand (the shots do).
    #[allow(dead_code)]
    pub fn debug_at_top(&mut self, cx: &mut Context<Self>) {
        self.scroll.set_offset(point(px(0.), px(0.)));
        self.at_top(cx);
    }

    /// Measuring (shots/chat_load.rs): how many messages the list holds, the
    /// chat's or the open thread's.
    #[allow(dead_code)]
    pub fn debug_held(&self, thread: bool) -> usize {
        match thread {
            true => self.thread.as_ref().map_or(0, |t| t.messages.len()),
            false => self.messages.len(),
        }
    }

    /// What's read from core again when a message comes.
    #[allow(dead_code)]
    pub fn debug_reload(&mut self, cx: &mut Context<Self>) {
        self.reload_messages();
        self.reload_thread();
        cx.notify();
    }

    /// The keyboard in the open thread's message box, or the chat's.
    #[allow(dead_code)]
    pub fn debug_focus_box(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.thread.as_ref().map_or(&self.composer, |t| &t.composer).clone();
        input.update(cx, |s, cx| s.focus(window, cx));
    }
}
