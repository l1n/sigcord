//! Older messages. We show the newest page of a channel; scrolling to the
//! top shows more of what this device has, and once the oldest shown is
//! history someone shared when we joined, asks for the page before it.

use super::*;
use guild_core::chat_pages::message::WORDS as W;

/// How many messages a page is, here and in what members share (core's,
/// the phone's too).
pub(super) const PAGE: usize = guild_core::limits::MESSAGE_PAGE;
/// How long to wait for a page before saying that's all (core's).
const WAIT: Duration = Duration::from_secs(guild_core::limits::HISTORY_WAIT_SECS);
/// How long "That's everything shared so far" stays.
const SHOW_DONE: Duration = Duration::from_secs(6);

/// An ask for older history, and when.
pub(super) struct OlderAsk {
    group: String,
    /// The oldest message we had when we asked.
    before: u64,
    at: Instant,
}

/// Which message the "shared from before you joined" divider goes above:
/// it heads the run of shared messages that ends with the newest one.
pub(super) fn divider_at(msgs: &[MessageView]) -> Option<usize> {
    let end = msgs.iter().rposition(|m| m.imported)?;
    Some(msgs[..=end].iter().rposition(|m| !m.imported).map_or(0, |i| i + 1))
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
        if self.messages.len() >= self.held.limit {
            self.held.limit += PAGE;
            self.reload_messages();
            cx.notify();
            return;
        }
        let Some(oldest) = self.messages.first() else { return };
        if self.selected_server == HOME || !oldest.imported {
            return;
        }
        let group = self.selected_group.clone().unwrap_or_default();
        if self.older.as_ref().is_some_and(|o| o.group == group && o.at.elapsed() < WAIT + SHOW_DONE) {
            return;
        }
        let before = oldest.sent_at;
        // Room for the whole page when it comes.
        self.held.limit = self.messages.len() + PAGE;
        let c = self.client.clone();
        let h = self.rt.spawn(async move { c.load_older_history(&g, before).await });
        cx.spawn(async move |this, cx| {
            let asked = match h.await {
                Ok(Ok(asked)) => asked,
                _ => return,
            };
            // Not asked (that page was asked for lately and nothing came):
            // straight to "that's everything".
            let at = if asked { Instant::now() } else { Instant::now().checked_sub(WAIT).unwrap_or_else(Instant::now) };
            let _ = this.update(cx, |this, cx| {
                this.older = Some(OlderAsk { group, before, at });
                cx.notify();
            });
            // Redraw when the wait is up, and when the note goes.
            for d in if asked { vec![WAIT, SHOW_DONE] } else { vec![SHOW_DONE] } {
                cx.background_executor().timer(d).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            }
        })
        .detach();
    }

    /// A page came in: more room for it, and the note goes.
    pub(super) fn older_arrived(&mut self) {
        let Some(o) = &self.older else { return };
        if self.selected_group.as_deref() == Some(o.group.as_str()) && self.messages.first().is_some_and(|m| m.sent_at < o.before) {
            self.older = None;
        }
    }

    /// The note above the messages while we wait, or once nothing came.
    pub(super) fn render_older_note(&self) -> Option<AnyElement> {
        let o = self.older.as_ref().filter(|o| self.selected_group.as_deref() == Some(o.group.as_str()))?;
        let waited = o.at.elapsed();
        let (icon, text) = if waited < WAIT {
            ("loader", W.asking_older)
        } else if waited < WAIT + SHOW_DONE {
            ("clock", W.all_shared)
        } else {
            return None;
        };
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
                        .child(tw::icon(icon, px(14.)).text_color(t::muted()))
                        .child(text.text()),
                )
                .into_any_element(),
        )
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
