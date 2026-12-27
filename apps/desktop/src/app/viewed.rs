//! "Viewed" or "Played" under our view-once media and voice messages once
//! someone has opened or played them (see DESIGN.md, Viewed receipts). In
//! a group it says who; the tooltip names everyone, as Signal's message
//! details list them under "Viewed by".

use super::*;

impl GuildApp {
    pub(super) fn viewed_mark(&self, ix: usize, m: &MessageView, cx: &mut Context<Self>) -> Option<AnyElement> {
        let v = m.viewed.as_ref()?;
        let tip = format!("{} by {}", if v.played { "Played" } else { "Viewed" }, v.by.join(", "));
        Some(
            div()
                .id(("viewed-mark", ix))
                .mt_0p5()
                .flex()
                .items_center()
                .gap_1()
                .text_xs()
                .text_color(t::muted())
                .tooltip_text(tip.clone())
                .when(v.people.len() > 1, |d| {
                    let m = m.clone();
                    d.cursor_pointer().says(tip).on_click(cx.listener(move |this, _, w, cx| this.open_people(m.clone(), people::What::Viewers, None, w, cx)))
                })
                .child(tw::icon(if v.played { "headphones" } else { "eye" }, px(12.)).text_color(t::muted()))
                .child(SharedString::from(v.label.clone()))
                .into_any_element(),
        )
    }
}
