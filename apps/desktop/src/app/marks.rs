//! Small markers: pinned messages, disappearing timers (on messages and in
//! the channel header) and the view-once placeholder.

use super::*;
use guild_core::fmt::short_duration;

/// A disappearing message's tooltip, worked out when it shows (core's
/// words, as the phone's).
fn timer_tip(expires_at: Option<u64>, expires_in: Option<u32>) -> String {
    guild_core::fmt::expiry_tip(expires_at, expires_in, crate::local_time::now_ms())
}

impl GuildApp {
    /// The pin and timer glyphs after a message's time (or its text, when
    /// it continues a group).
    pub(super) fn message_marks(&mut self, ix: usize, m: &MessageView) -> Vec<AnyElement> {
        let mut v = vec![];
        if m.deleted {
            return v;
        }
        if m.pinned {
            v.push(div().id(("mark-pin", ix)).flex_none().ml_1().tooltip_text(guild_core::chat_pages::message::WORDS.pinned.text()).child(tw::icon("pin", px(14.)).text_color(t::faint())).into_any_element());
        }
        if m.expires_at.is_some() || m.expires_in.is_some() {
            let (at, secs) = (m.expires_at, m.expires_in);
            v.push(
                div()
                    .id(("mark-timer", ix))
                    .flex_none()
                    .ml_1()
                    .tooltip(move |_, cx| cx.new(|_| TextTip(timer_tip(at, secs).into())).into())
                    .child(tw::icon("timer", px(14.)).text_color(t::faint()))
                    .into_any_element(),
            );
        }
        v
    }
}

/// The channel header's disappearing-messages timer, where we can't
/// change it here: `note` says how long and what would let us, from core
/// (`ChannelView::timer_note`).
pub(super) fn disappearing_badge(secs: u32, note: String) -> Stateful<Div> {
    div()
        .id("disappearing")
        .flex_none()
        .flex()
        .items_center()
        .gap_1()
        .px_2()
        .py_0p5()
        .rounded(px(4.))
        .bg(t::hover_strong())
        .text_sm()
        .text_color(t::text())
        .tooltip_text(note)
        .child(tw::icon("timer", px(16.)).text_color(t::muted()))
        .child(SharedString::from(short_duration(secs as u64)))
}
