//! Calls, as lines in a chat: a small centred note, as in Signal Desktop's
//! call history (no author header, no hover bar, no replies or
//! reactions). 1:1 calls are placed and answered in `call_ui`; a group
//! call's line has Join (`group_call`).

use super::*;
use guild_core::views::CallView;

/// The icon for a call: a camera for video, else a phone that says how it
/// went.
fn icon_of(c: &CallView) -> &'static str {
    match (c.video, c.state.as_str()) {
        (true, "missed") => "video-off",
        (true, _) => "video",
        (false, "missed") => "phone-missed",
        (false, "ringing") => "phone-incoming",
        (false, _) if c.group => "phone-call",
        (false, _) if c.outgoing => "phone-outgoing",
        (false, _) => "phone",
    }
}

/// Core's wording, without its leading 📞 (the line has its own icon).
pub(super) fn call_text(c: &CallView) -> String {
    c.text.trim_start_matches(['📞', '\u{fe0f}']).trim_start().to_string()
}

impl GuildApp {
    pub(super) fn render_call_line(&mut self, ix: usize, m: &MessageView, c: &CallView, cx: &mut Context<Self>) -> AnyElement {
        // A group call under way: join it here (any channel's group can
        // have one; a text channel's shows at the top of the channel). A
        // build that can't call (Windows, signal-cli) leaves it, and one
        // ringing us, to the phone (core's words).
        let joinable = self.call.engine.is_some();
        let join: Option<AnyElement> = match (c.state.as_str(), joinable, group_id(&m.group)) {
            ("started", true, Ok(g)) => {
                let here = self.call.state.live.as_ref().is_some_and(|l| l.group == g);
                let join = div()
                    .id(("call-join", ix))
                    .flex_none()
                    .px_2()
                    .py_0p5()
                    .rounded(px(10.))
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .when(here, |d| d.text_color(t::green()).child("In call"))
                    .when(!here, |d| {
                        d.bg(rgb(0x248046))
                            .text_color(t::on_fill())
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(0x1a6334)))
                            .child("Join")
                            .says("Join")
                            .on_click(cx.listener(move |this, _, _, cx| this.join_group_call(g.clone(), cx)))
                    });
                Some(join.into_any_element())
            }
            (_, true, _) => None,
            (state, false, _) => guild_core::calls::words::on_your_phone(state).map(|w| div().debug_selector(|| "call-elsewhere".into()).flex_none().text_xs().text_color(t::faint()).child(format!("· {w}")).into_any_element()),
        };
        let (color, ring_bg) = match c.state.as_str() {
            "missed" => (t::danger_text(), t::danger_tint()),
            "ringing" => (t::text_strong(), t::accent()),
            _ => (t::muted(), t::hover_strong()),
        };
        let icon_color = match c.state.as_str() {
            "missed" => t::danger_text(),
            "ringing" => t::on_accent(),
            _ => t::muted(),
        };
        let badge = div().size(px(24.)).flex_none().rounded_full().bg(ring_bg).flex().items_center().justify_center().child(tw::icon(icon_of(c), px(14.)).text_color(icon_color));
        // Ringing: the badge breathes, unless motion is reduced.
        let badge: AnyElement = if c.state == "ringing" && !burst::reduced_motion() {
            badge
                .with_animation(("call-ring", ix), Animation::new(Duration::from_millis(1400)).repeat().with_easing(pulsating_between(0.45, 1.0)), |el, d| el.opacity(d))
                .into_any_element()
        } else {
            badge.into_any_element()
        };
        div()
            .id(("call", ix))
            .w_full()
            .py_1()
            .px_4()
            .flex()
            .justify_center()
            .child(
                div()
                    .max_w_full()
                    .flex()
                    .items_center()
                    .gap_2()
                    .pl_1()
                    .pr_3()
                    .py_1()
                    .rounded(px(18.))
                    .bg(t::alone(t::sidebar()))
                    .when(c.state == "ringing", |d| d.border_1().border_color(t::accent()))
                    .child(badge)
                    .child(div().min_w(px(0.)).text_sm().font_weight(FontWeight::MEDIUM).text_color(color).child(tw::line(&call_text(c), px(18.))))
                    .children(join)
                    .child(div().flex_none().text_xs().text_color(t::faint()).child(SharedString::from(crate::local_time::when_label(m.sent_at)))),
            )
            .into_any_element()
    }

    /// A ringing call turns into a missed one after a minute (core decides
    /// when the view is read): read again while one rings.
    pub(super) fn ringing_shown(&self) -> bool {
        self.messages.iter().any(|m| m.call.as_ref().is_some_and(|c| c.state == "ringing"))
    }
}

#[cfg(test)]
mod no_engine_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn icons_and_text() {
        let c = |state: &str, video: bool, group: bool, outgoing: bool, text: &str| CallView { state: state.into(), video, group, outgoing, text: text.into() };
        assert_eq!(icon_of(&c("missed", false, false, false, "")), "phone-missed");
        assert_eq!(icon_of(&c("ringing", true, false, false, "")), "video");
        assert_eq!(icon_of(&c("started", false, true, false, "")), "phone-call");
        assert_eq!(icon_of(&c("unanswered", false, false, true, "")), "phone-outgoing");
        assert_eq!(call_text(&c("missed", false, false, false, "📞 Missed voice call")), "Missed voice call");
        assert_eq!(call_text(&c("started", false, true, false, "Ada started a group call")), "Ada started a group call");
    }
}
