//! A text story's card, as Signal draws it on 720 × 1280 and scales: its
//! background, then the text (59, 42 or 32 px by length; long text on the
//! left) in its style and colour, on a rounded highlight if it has one, and
//! a link's card under it. The composer's preview and the list's
//! thumbnails are the same card, smaller.

use super::*;
use guild_core::stories::{text_layout, Background, TextLayout, TextStory, CARD_W};

fn rgba_of(c: u32) -> Rgba {
    rgba(logic::argb_to_rgba(c))
}

/// The card's background.
pub(super) fn background(b: &Background, d: Div) -> Div {
    match b {
        Background::Color { color } => d.bg(rgba_of(*color)),
        Background::Gradient { colors, positions, angle } => match logic::fill(colors, positions, *angle) {
            logic::Fill::Solid(c) => d.bg(rgba_of(c)),
            logic::Fill::Linear { angle, from, to } => d.bg(linear_gradient(angle, linear_color_stop(rgba_of(from.0), from.1), linear_color_stop(rgba_of(to.0), to.1))),
            logic::Fill::Bands { vertical, bands } => {
                let angle = if vertical { 180. } else { 90. };
                let strip = div().absolute().top_0().left_0().size_full().flex().when(vertical, |d| d.flex_col()).children(bands.into_iter().map(move |b| {
                    let band = div().bg(linear_gradient(angle, linear_color_stop(rgba_of(b.from), 0.), linear_color_stop(rgba_of(b.to), 1.)));
                    if vertical {
                        band.w_full().h(relative(b.size))
                    } else {
                        band.h_full().w(relative(b.size))
                    }
                }));
                d.child(strip)
            }
        },
    }
}

/// A background's round swatch (the composer's): its first and last
/// colours, as GPUI clips no bands to a circle.
pub(super) fn swatch(b: &Background, d: Div) -> Div {
    match b {
        Background::Gradient { colors, angle, .. } if colors.len() >= 2 => {
            d.bg(linear_gradient(*angle as f32, linear_color_stop(rgba_of(colors[0]), 0.), linear_color_stop(rgba_of(colors[colors.len() - 1]), 1.)))
        }
        _ => background(b, d),
    }
}

/// A text story `w` × `h` points. `full`: the viewer's, with its link card.
pub(super) fn text_card(t: &TextStory, layout: Option<&TextLayout>, w: f32, h: f32, full: bool, _cx: &mut App) -> Div {
    let l = layout.cloned().unwrap_or_else(|| text_layout(t));
    let k = w / CARD_W;
    let font = (l.font_px * k).max(2.);
    let words = div()
        .max_w_full()
        .font_family(family(&l.family))
        .when(l.bold, |d| d.font_weight(FontWeight::BOLD))
        .text_size(px(font))
        .line_height(px(font * 1.25))
        .text_color(rgba_of(l.color))
        .when(!l.left, |d| d.text_center())
        .when_some(l.fill, |d, f| d.bg(rgba_of(f)).rounded(px(36. * k)).px(px(28. * k)).py(px(16. * k)))
        .child(SharedString::from(t.text.clone()));
    let link = t.preview.as_ref().filter(|_| full).map(|p| {
        let host = p.url.split("://").nth(1).unwrap_or(&p.url).split('/').next().unwrap_or_default().to_string();
        let title = if p.title.is_empty() { p.url.clone() } else { p.title.clone() };
        let url = p.url.clone();
        div()
            .id("story-link")
            .w(px(w * 0.8))
            .mt(px(48. * k))
            .p_3()
            .rounded(px(12.))
            .bg(rgba(0xffffffe6))
            .text_color(rgb(0x1b1b1b))
            .flex()
            .items_center()
            .gap_2()
            .cursor_pointer()
            .child(tw::icon("link", px(18.)).text_color(rgb(0x5e5e5e)))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .child(div().font_weight(FontWeight::SEMIBOLD).text_sm().truncate().child(SharedString::from(title.clone())))
                    .child(div().text_xs().text_color(rgb(0x5e5e5e)).truncate().child(SharedString::from(host))),
            )
            .says_row(Role::Link, title)
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                cx.open_url(&url);
            })
    });
    background(&t.background, div().relative().w(px(w)).h(px(h)).overflow_hidden()).child(
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .flex_col()
            .justify_center()
            .when(!l.left, |d| d.items_center())
            .px(px(64. * k))
            .py(px(96. * k))
            .child(words)
            .children(link),
    )
}

/// A word in the middle of the card while its picture can't be shown.
pub(super) fn note(text: impl Into<SharedString>, icon: &'static str) -> AnyElement {
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_2()
        .text_color(rgba(0xffffffb3))
        .child(tw::icon(icon, px(28.)).text_color(rgba(0xffffffb3)))
        .child(text.into())
        .into_any_element()
}
