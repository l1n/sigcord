//! Messages on cards, where a chat's wallpaper is as it is
//! (docs/design/chat-colours.md, Cards): one card behind each run of
//! messages by one person, as wide as the widest of them. Each message
//! paints its own part of it, as they're the list's own children (a jump
//! goes to one): what's widest is known once all are laid out, and they're
//! painted after that.

use super::*;
use std::cell::RefCell;
use std::rc::Rc;

/// The corners, and round what's in it.
const ROUND: Pixels = px(14.);
const PAD: Pixels = px(8.);

/// A draw's cards.
pub(in crate::app) struct Cards {
    color: Rgba,
    /// How far right each reaches.
    right: Rc<RefCell<Vec<Pixels>>>,
}

/// A message's part of one.
pub(in crate::app) struct Row {
    color: Rgba,
    right: Rc<RefCell<Vec<Pixels>>>,
    run: usize,
    first: bool,
    last: bool,
}

/// What a message's part of its card has over it: that it mentions us, or
/// was jumped to; that the pointer's on it; the mention's bar.
#[derive(Clone, Copy)]
pub(in crate::app) struct Tints {
    pub bg: Option<Rgba>,
    pub hover: Rgba,
    pub bar: Option<Rgba>,
}

impl Cards {
    pub(in crate::app) fn new(color: Rgba) -> Cards {
        Cards { color, right: Default::default() }
    }

    /// The next message's: the `first` of a run, and the `last`.
    pub(in crate::app) fn row(&mut self, first: bool, last: bool) -> Row {
        let mut right = self.right.borrow_mut();
        if first || right.is_empty() {
            right.push(px(0.));
        }
        Row { color: self.color, right: self.right.clone(), run: right.len() - 1, first, last }
    }
}

impl Row {
    /// `content` on it, in the message's `row`.
    pub(in crate::app) fn holds(self, row: Stateful<Div>, tints: Tints, content: Div) -> Stateful<Div> {
        let Row { color, right, run, first, last } = self;
        let widest = right.clone();
        let measure = canvas(
            move |b, _, _| {
                let mut right = widest.borrow_mut();
                right[run] = right[run].max(b.right());
            },
            |_, _, _, _| {},
        );
        let card = canvas(
            // Laid over nothing: only to know whether the pointer's there.
            |b, window, _| window.insert_hitbox(b, HitboxBehavior::Normal),
            move |b, hitbox, window, _| {
                // To whole pixels of the screen, where the next part begins:
                // two see-through edges would show as a line.
                let by = window.scale_factor();
                let snap = |y: Pixels| px((f32::from(y) * by).round() / by);
                let (top, bottom) = (snap(b.top()), snap(b.bottom()));
                let whole = Bounds::from_corners(point(b.left(), top), point(right.borrow()[run], bottom));
                let round = |on: bool| if on { ROUND } else { px(0.) };
                let corners = Corners { top_left: round(first), top_right: round(first), bottom_left: round(last), bottom_right: round(last) };
                let tint = if hitbox.is_hovered(window) { Some(tints.hover) } else { tints.bg };
                for c in [Some(color), tint].into_iter().flatten() {
                    window.paint_quad(gpui_kit::fill(whole, c).corner_radii(corners));
                }
                if let Some(c) = tints.bar {
                    let inset = |on: bool| if on { ROUND / 2. } else { px(0.) };
                    let bar = Bounds::from_corners(point(b.left() + px(3.), top + inset(first)), point(b.left() + px(6.), bottom - inset(last)));
                    window.paint_quad(gpui_kit::fill(bar, c).corner_radii(px(1.5)));
                }
            },
        );
        row.pl(PAD)
            // Drawn again as the pointer comes and goes.
            .hover(|s| s)
            .child(div().debug_selector(|| "message-card".into()).absolute().top_0().bottom_0().left(PAD).right_0().child(card.size_full()))
            .child(
                content
                    .relative()
                    .self_start()
                    .max_w_full()
                    .flex()
                    .flex_col()
                    .pl_1()
                    .pr_3()
                    .pt(if first { PAD } else { px(2.) })
                    .pb(if last { PAD } else { px(2.) })
                    .child(measure.absolute().inset_0()),
            )
    }
}

/// The chat's own words over its first message.
pub(in crate::app) fn welcome(d: Div) -> Div {
    match t::card() {
        Some(c) => div().flex().flex_col().p_2().child(d.self_start().max_w_full().pt_4().pr_6().rounded(ROUND).bg(c)),
        None => d,
    }
}

/// A line across the messages: NEW, what's from before we joined.
pub(in crate::app) fn line(d: Div) -> Div {
    match t::card() {
        Some(c) => d.px_3().py_1().rounded_full().bg(c),
        None => d,
    }
}
