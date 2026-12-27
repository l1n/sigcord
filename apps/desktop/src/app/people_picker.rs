//! Picking someone from a list with a search over it: the one widget for
//! New Group, Introduce to… and the friend map's "Share with someone…",
//! On My Way and stickers.
//! Whom it offers and what a search finds are core's; what a click does is
//! the dialog's.

use super::*;
use gpui_kit::component::input::Input;

/// The search box, then the people (`rows`, each a [`person_row`]) in a
/// list that scrolls; `empty` in its place when a search finds no one.
pub fn picker(id: &'static str, search: &Entity<InputState>, rows: Vec<AnyElement>, empty: Option<&'static str>) -> Div {
    let list = div()
        .id(id)
        .max_h(px(240.))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap_0p5()
        .children(empty.map(|e| div().py_6().flex().justify_center().text_color(t::muted()).words(e)))
        .children(rows);
    div().flex().flex_col().gap_2().child(Input::new(search)).child(list)
}

/// One person: their picture, their name, and under it what tells them
/// from someone of the same name, where core gives one.
pub fn person_row(id: impl Into<ElementId>, face: Div, name: &str, detail: Option<&str>) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(40.))
        .px_2()
        .flex()
        .flex_none()
        .items_center()
        .gap_3()
        .rounded(px(4.))
        .cursor_pointer()
        .hover(|s| s.bg(t::hover_strong()))
        .child(face)
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .child(div().text_color(t::text_strong()).font_weight(FontWeight::MEDIUM).child(tw::line(name, px(16.))))
                .children(detail.map(|d| div().text_xs().text_color(t::muted()).truncate().child(SharedString::from(d.to_string())))),
        )
        .says(guild_core::spoken::line([name.to_string(), detail.unwrap_or_default().to_string()]))
}

/// At a row's end, where several can be picked: whether this one is.
pub fn tick(on: bool) -> Div {
    div()
        .size(px(20.))
        .flex_none()
        .rounded(px(4.))
        .border_1()
        .border_color(if on { t::accent() } else { t::faint() })
        .when(on, |d| d.bg(t::accent()).flex().items_center().justify_center().child(tw::icon("check", px(14.)).text_color(t::on_accent())))
}
