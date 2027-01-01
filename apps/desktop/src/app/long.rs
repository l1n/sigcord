//! The lists beside a chat that can be long, pins and a forum's posts: only
//! the rows near the view are made, as the chat's are (rows.rs), and an empty
//! box stands for the others (docs/design/chat-list.md, The other lists).

use super::place::Place;
use super::rows::{Key, Run, Scroll};
use super::*;
use std::hash::{Hash as _, Hasher as _};

/// Between two rows, as `gap_2`: under each, so that a box of rows is as
/// high as they are.
pub(super) const GAP: f32 = 8.;

/// One list's rows and where it's scrolled to.
#[derive(Default)]
pub(super) struct Long {
    /// Which it lists, a chat's: another's starts at its top.
    of: String,
    scroll: Scroll,
    place: Place,
}

/// The row of what has this id.
pub(super) fn key(id: &str) -> Key {
    let mut h = std::hash::DefaultHasher::new();
    id.hash(&mut h);
    // Clear of the chat's own lines (rows::HEAD and so on).
    h.finish() | 1 << 63
}

impl Long {
    /// `list` with a row for each of `keys`, made by `row`: those near the
    /// view, and the one with the keyboard with the next either way, for
    /// Tab. All of them for a screen reader, which goes through them.
    pub(super) fn draw(
        &mut self, of: &str, list: Stateful<Div>, keys: &[Key], window: &Window, cx: &mut Context<GuildApp>, mut row: impl FnMut(usize, &mut Context<GuildApp>) -> AnyElement,
    ) -> AnyElement {
        if self.of != of {
            *self = Long { of: of.into(), ..Default::default() };
        }
        let keep = if window.is_a11y_active() { Some(0..keys.len()) } else { with_keyboard(keys, window).map(|i| i.saturating_sub(1)..(i + 2).min(keys.len())) };
        self.place.note_from_top(&self.scroll);
        self.scroll.hold_keys(keys);
        let mut list = list.overflow_y_scroll().track_scroll(self.scroll.handle()).flex().flex_col();
        for run in self.place.runs(&self.scroll, keep.into_iter().collect(), None, window) {
            match run {
                Run::Made(rows) => {
                    for i in rows {
                        let mut on = KeyContext::default();
                        on.set(ROW, keys[i].to_string());
                        let el = div().flex_none().pb(px(GAP)).key_context(on).child(row(i, cx));
                        list = list.child(self.scroll.made(i, el.into_any_element()));
                    }
                }
                Run::Not(rows) => list = list.child(self.scroll.empty(rows)),
            }
        }
        self.place.list(&self.scroll, list)
    }

    #[cfg(test)]
    pub(super) fn debug_scroll(&self) -> &Scroll {
        &self.scroll
    }
}

/// A row says which it is to who asks where the keyboard is, as the parts of
/// the window do (by_keyboard.rs).
const ROW: &str = "row";

fn with_keyboard(keys: &[Key], window: &Window) -> Option<usize> {
    let on: Key = window.context_stack().iter().rev().find_map(|c| c.get(ROW)?.parse().ok())?;
    keys.iter().position(|k| *k == on)
}
