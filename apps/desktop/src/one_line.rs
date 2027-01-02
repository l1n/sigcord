//! A line of text with emoji among it, on one row: cut with "…" where there's
//! no room for the rest. GPUI cuts plain text so by itself, but a row of text
//! and pictures it only clips, in the middle of a letter.

use gpui_kit::*;
use std::borrow::Cow;

/// No window is wide enough for more, and each letter is shaped.
const LONGEST: usize = 600;

/// `text` on one line: a line break is a space.
pub fn flat(text: &str) -> Cow<'_, str> {
    let cut = text.char_indices().nth(LONGEST).map(|(at, _)| at);
    if cut.is_none() && !text.contains(['\n', '\r']) {
        return text.into();
    }
    let mut out = text[..cut.unwrap_or(text.len())].split(['\n', '\r']).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ");
    if cut.is_some() {
        out.truncate(out.trim_end().len());
        out.push('…');
    }
    out.into()
}

pub enum Piece {
    Text(SharedString),
    /// A name.
    Bold(SharedString),
    /// An emoji's picture.
    Whole(AnyElement),
}

pub struct OneLine {
    /// Each drawn, and its words if it's text, or a name.
    pieces: Vec<(AnyElement, Option<(SharedString, bool)>)>,
    /// What's drawn in the place of the first piece without room.
    cut: Option<AnyElement>,
}

pub fn row(pieces: impl IntoIterator<Item = Piece>) -> OneLine {
    let words = |text: SharedString, bold| (ink(div(), bold).flex_none().whitespace_nowrap().child(text.clone()).into_any_element(), Some((text, bold)));
    let pieces = pieces.into_iter().map(|p| match p {
        Piece::Text(text) => words(text, false),
        Piece::Bold(text) => words(text, true),
        Piece::Whole(e) => (e, None),
    });
    OneLine { pieces: pieces.collect(), cut: None }
}

fn ink(d: Div, bold: bool) -> Div {
    match bold {
        true => d.font_weight(FontWeight::SEMIBOLD).text_color(crate::theme::text_strong()),
        false => d,
    }
}

/// Which of the pieces `wide`, one after another, is the first without room
/// in `room` for itself and the "…" after it, and where it starts. None: all
/// fit.
fn first_out(wide: &[Pixels], room: Pixels, dots: Pixels) -> Option<(usize, Pixels)> {
    let all = wide.iter().fold(px(0.), |sum, w| sum + *w);
    if all <= room + px(0.5) {
        return None;
    }
    let mut x = px(0.);
    for (i, w) in wide.iter().enumerate() {
        if x + *w + dots > room {
            return Some((i, x));
        }
        x += *w;
    }
    None
}

impl Element for OneLine {
    type RequestLayoutState = Vec<LayoutId>;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, Vec<LayoutId>) {
        let ids: Vec<LayoutId> = self.pieces.iter_mut().map(|(p, _)| p.request_layout(window, cx)).collect();
        let mut style = Style { display: Display::Flex, align_items: Some(AlignItems::Center), ..Default::default() };
        style.min_size.width = px(0.).into();
        (window.request_layout(style, ids.iter().copied(), cx), ids)
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, ids: &mut Vec<LayoutId>, window: &mut Window, cx: &mut App) {
        // With its margins, an emoji is wider than it's drawn: to where the
        // next begins.
        let at: Vec<Bounds<Pixels>> = ids.iter().map(|id| window.layout_bounds(*id)).collect();
        let wide: Vec<Pixels> = at.iter().enumerate().map(|(i, b)| at.get(i + 1).map_or(b.right(), |next| next.left()) - b.left()).collect();
        let (style, size) = (window.text_style(), window.text_style().font_size.to_pixels(window.rem_size()));
        let dots = window.text_system().shape_line("…".into(), size, &[style.to_run("…".len())], None).width;
        if let Some((i, x)) = first_out(&wide, bounds.size.width, dots) {
            let (text, bold) = self.pieces[i].1.clone().unwrap_or_default();
            // GPUI cuts it: with a "…" of its own in any case, as there's
            // more after it.
            let room = (bounds.size.width - x).max(px(0.));
            let words = SharedString::from(format!("{text}…"));
            let mut cut = ink(div(), bold).debug_selector(|| "one-line-cut".into()).w(room).truncate().child(words).into_any_element();
            self.pieces.truncate(i);
            let top = bounds.center().y - window.line_height() / 2.;
            cut.prepaint_as_root(point(bounds.left() + x, top), size_of(room), window, cx);
            self.cut = Some(cut);
        }
        for (piece, _) in &mut self.pieces {
            piece.prepaint(window, cx);
        }
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut Vec<LayoutId>, _: &mut (), window: &mut Window, cx: &mut App) {
        for (piece, _) in &mut self.pieces {
            piece.paint(window, cx);
        }
        if let Some(cut) = &mut self.cut {
            cut.paint(window, cx);
        }
    }
}

fn size_of(wide: Pixels) -> Size<AvailableSpace> {
    size(AvailableSpace::Definite(wide), AvailableSpace::MinContent)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn a_line_is_one_line() {
        assert_eq!(flat("see you there"), "see you there");
        assert_eq!(flat("see\nyou\r\n\nthere"), "see you there");
        let long = "owl ".repeat(400);
        assert_eq!(flat(&long).chars().count(), LONGEST);
        assert!(flat(&long).ends_with("owl…"));
    }

    #[test]
    fn what_has_no_room_is_cut() {
        let wide = [px(50.), px(16.), px(50.)];
        assert_eq!(first_out(&wide, px(116.), px(8.)), None);
        assert_eq!(first_out(&wide, px(115.), px(8.)), Some((2, px(66.))));
        // The "…" itself has room too.
        assert_eq!(first_out(&wide, px(70.), px(8.)), Some((1, px(50.))));
        assert_eq!(first_out(&wide, px(20.), px(8.)), Some((0, px(0.))));
    }

    struct At(Pixels, &'static str);
    impl Render for At {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let line = crate::twemoji::line(self.1, px(14.));
            div().text_xs().child(div().debug_selector(|| "box".into()).w(self.0).child(div().flex().child(div().debug_selector(|| "line".into()).min_w(px(0.)).child(line))))
        }
    }

    /// At every width: the whole line, or one that ends in "…" inside it.
    #[gpui_kit::test]
    fn a_line_with_emoji_says_it_goes_on(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let (view, cx) = cx.add_window_view(|_, _| At(px(2000.), "An owl 🦉 by the harbour 🌊 and another on the lighthouse"));
        let drawn = |cx: &mut VisualTestContext, wide: Pixels| {
            view.update(cx, |v, cx| {
                v.0 = wide;
                cx.notify();
            });
            cx.run_until_parked();
            (cx.debug_bounds("line").unwrap(), cx.debug_bounds("one-line-cut"))
        };
        let (whole, cut) = drawn(cx, px(2000.));
        assert!(cut.is_none() && whole.size.width > px(100.), "{whole:?}");
        let mut cuts = 0;
        for w in (30..f32::from(whole.size.width.ceil()) as u32).step_by(7) {
            let (line, cut) = drawn(cx, px(w as f32));
            let cut = cut.unwrap_or_else(|| panic!("nothing says it goes on at {w}"));
            assert!(cut.left() >= line.left() && cut.right() <= line.left() + px(w as f32 + 0.5), "{w}: {cut:?} in {line:?}");
            assert!(cut.size.width > px(5.), "{w}: room for the dots");
            cuts += 1;
        }
        assert!(cuts > 5);
    }
}
