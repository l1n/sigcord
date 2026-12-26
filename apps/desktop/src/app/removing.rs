//! People Signal's groups may still hold though they were taken out of the
//! server, on top of the member list until they're out; and on Home, what
//! of our own changes isn't finished (`unfinished::view`). Core says who,
//! where, how it's going and whether Try Again helps (`removals::view`);
//! the phone's removing.dart draws the same.

use super::*;
use gpui_kit::component::button::*;
use gpui_kit::component::Sizable as _;
use guild_core::removals::RemovingView;

impl GuildApp {
    pub(super) fn removing_card(&self, v: &RemovingView, cx: &mut Context<Self>) -> AnyElement {
        let small = |s: &str| div().text_xs().text_color(t::text()).child(SharedString::from(s.to_string()));
        let people = v.people.iter().map(|p| {
            div()
                .pt_1()
                .flex()
                .flex_col()
                .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).child(tw::line(&p.name, px(16.))))
                .child(small(&p.text))
        });
        div()
            .debug_selector(|| "still-being-removed".into())
            .flex_none()
            .mb_2()
            .p_2()
            .rounded(px(6.))
            .bg(t::warning_tint())
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(tw::icon("clock", px(14.)).text_color(t::warning()))
                    .child(div().text_sm().font_weight(FontWeight::BOLD).text_color(t::text_strong()).child(SharedString::from(v.title.clone()))),
            )
            .children(people)
            .children(v.more.as_deref().map(small))
            .child(small(&v.note).pt_1())
            .children(v.retry.clone().map(|label| {
                div().pt_1().flex().debug_selector(|| "retry-removals".into()).child(Button::new("retry-removals").small().primary().label(SharedString::from(label)).on_click(cx.listener(|this, _, _, cx| {
                    match this.server_id() {
                        Some(sid) => this.client.retry_removals(&sid),
                        None => this.client.retry_unfinished(),
                    }
                    cx.notify();
                })))
            }))
            .into_any_element()
    }
}
