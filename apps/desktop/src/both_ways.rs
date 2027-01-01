//! Text that goes both ways, drawn (docs/design/right-to-left.md): GPUI puts
//! the pieces in rows, as it does for all other text, and core says in what
//! order those of each row stand.

use gpui_kit::*;
use guild_core::bidi::Line;
use std::ops::Range;

/// A line of text, up to its line break, over as many rows as it takes.
pub struct BothWays {
    line: Line,
    pieces: Vec<AnyElement>,
    /// All on one row, cut off at its edge.
    one_row: bool,
}

/// `pieces` are `line`'s, drawn, none of them with a margin: they're put
/// side by side by how wide each is.
pub fn rows(line: Line, pieces: Vec<AnyElement>) -> BothWays {
    BothWays { line, pieces, one_row: false }
}

/// On one row, from the left edge (a name in a list, a preview).
pub fn row(line: Line, pieces: Vec<AnyElement>) -> BothWays {
    BothWays { line, pieces, one_row: true }
}

/// Which of `at`, each where GPUI put it, are on a row together.
fn rows_of(at: &[Bounds<Pixels>]) -> Vec<Range<usize>> {
    let mut rows: Vec<Range<usize>> = vec![];
    for (i, b) in at.iter().enumerate() {
        let goes_on = i > 0 && b.left() > at[i - 1].right() - px(0.5) && b.top() < at[i - 1].bottom();
        match rows.last_mut().filter(|_| goes_on) {
            Some(row) => row.end = i + 1,
            None => rows.push(i..i + 1),
        }
    }
    rows
}

impl BothWays {
    /// How far each piece is to be moved from where GPUI put it.
    fn moves(&self, at: &[Bounds<Pixels>], within: Bounds<Pixels>) -> Vec<Pixels> {
        let mut moves = vec![px(0.); at.len()];
        for row in rows_of(at) {
            let wide = row.clone().fold(px(0.), |w, i| w + at[i].size.width);
            // One row that's too long shows its start.
            let right = self.line.from_right && (!self.one_row || wide > within.size.width);
            let mut x = if right { within.right() - wide } else { within.left() };
            for i in self.line.from_left(row) {
                moves[i] = x - at[i].left();
                x += at[i].size.width;
            }
        }
        moves
    }
}

impl Element for BothWays {
    type RequestLayoutState = Vec<LayoutId>;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, Vec<LayoutId>) {
        let ids: Vec<LayoutId> = self.pieces.iter_mut().map(|p| p.request_layout(window, cx)).collect();
        let flex = || Style { display: Display::Flex, align_items: Some(AlignItems::Center), ..Default::default() };
        let all = |w: f32| Length::from(DefiniteLength::from(relative(w)));
        if self.one_row {
            let mut style = flex();
            style.min_size.width = px(0.).into();
            return (window.request_layout(style, ids.iter().copied(), cx), ids);
        }
        // A word, its marks and the space after it are on one row.
        let mut words = vec![];
        let mut from = 0;
        for to in 1..=ids.len() {
            if self.line.pieces.get(to).is_some_and(|p| p.goes_on || p.space) {
                continue;
            }
            words.push(match &ids[from..to] {
                [one] => *one,
                more => {
                    let mut style = Style { flex_shrink: 0., ..flex() };
                    style.max_size.width = all(1.);
                    window.request_layout(style, more.iter().copied(), cx)
                }
            });
            from = to;
        }
        let mut style = Style { flex_wrap: FlexWrap::Wrap, ..flex() };
        style.size.width = all(1.);
        (window.request_layout(style, words, cx), ids)
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, ids: &mut Vec<LayoutId>, window: &mut Window, cx: &mut App) {
        let at: Vec<Bounds<Pixels>> = ids.iter().map(|id| window.layout_bounds(*id)).collect();
        // One after another as they're read: that's Tab's order, and a
        // screen reader's.
        let moves = self.moves(&at, bounds);
        for (piece, x) in self.pieces.iter_mut().zip(moves) {
            window.with_element_offset(point(x, px(0.)), |window| piece.prepaint(window, cx));
        }
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut Vec<LayoutId>, _: &mut (), window: &mut Window, cx: &mut App) {
        for piece in &mut self.pieces {
            piece.paint(window, cx);
        }
    }
}
