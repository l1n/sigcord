//! Messages on cards, where a chat's wallpaper is as it is
//! (docs/design/chat-colours.md, Cards): one card behind each run of
//! messages by one person, as wide as the widest of them. Each message
//! paints its own part of it, as they're the list's own children (a jump
//! goes to one): what's widest is known once all are laid out, and they're
//! painted after that.

use super::super::rows::{self, Key};
use super::*;
use std::cell::RefCell;
use std::rc::Rc;

/// The corners, and round what's in it.
const ROUND: Pixels = px(14.);
const PAD: Pixels = px(8.);

/// A draw's cards.
pub(in crate::app) struct Cards {
    color: Rgba,
    /// How wide each is.
    wide: Rc<RefCell<Vec<Pixels>>>,
    /// How wide each message's words are, kept by the list (rows.rs): one
    /// out of sight isn't made, and may be the widest.
    known: Rc<RefCell<HashMap<Key, Pixels>>>,
}

/// A message's part of one.
pub(in crate::app) struct Row {
    color: Rgba,
    wide: Rc<RefCell<Vec<Pixels>>>,
    known: Rc<RefCell<HashMap<Key, Pixels>>>,
    key: Key,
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
    pub(in crate::app) fn new(color: Rgba, known: Rc<RefCell<HashMap<Key, Pixels>>>) -> Cards {
        Cards { color, wide: Default::default(), known }
    }

    /// The part of `m`, the `first` of a run or the `last`. `unmade`: this
    /// begins a card, with these of its messages not made.
    pub(in crate::app) fn row<'a>(&mut self, m: &MessageView, first: bool, last: bool, unmade: Option<impl Iterator<Item = &'a MessageView>>) -> Row {
        let mut wide = self.wide.borrow_mut();
        if let Some(unmade) = unmade {
            let known = self.known.borrow();
            wide.push(unmade.filter_map(|m| known.get(&rows::key(m)).copied()).fold(px(0.), Pixels::max));
        }
        Row { color: self.color, wide: self.wide.clone(), known: self.known.clone(), key: rows::key(m), run: wide.len().saturating_sub(1), first, last }
    }
}

impl Row {
    /// `content` on it, in the message's `row`.
    pub(in crate::app) fn holds(self, row: Stateful<Div>, tints: Tints, content: Div) -> Stateful<Div> {
        let Row { color, wide, known, key, run, first, last } = self;
        let widest = wide.clone();
        let measure = canvas(
            move |b, _, _| {
                let mut wide = widest.borrow_mut();
                wide[run] = wide[run].max(b.size.width);
                known.borrow_mut().insert(key, b.size.width);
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
                let whole = Bounds::from_corners(point(b.left(), top), point(b.left() + wide.borrow()[run], bottom));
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
