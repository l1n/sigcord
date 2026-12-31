//! A jump's message stays at the top of its list while what's above it
//! settles (docs/design/notifications.md, What a tap opens). A picture
//! whose size nobody said is a box of our own till it's here, then its own
//! height, and the list keeps its place in pixels: it slid to another
//! message under the one gone to. So it's put back, in the draw that would
//! move it, until something else scrolls the list.

use super::rows::Scroll;
use super::*;
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Default)]
struct Held {
    author: String,
    sent_at: u64,
    /// Its child of the list, as last drawn.
    item: usize,
    /// Where the list was then; None before the jump is drawn.
    at: Option<Pixels>,
}

/// One list's: the chat's (`Jumps`), or the open thread's.
#[derive(Clone, Default)]
pub(super) struct Hold(Rc<RefCell<Option<Held>>>);

impl Hold {
    /// The list was sent to this message.
    pub(super) fn to(&self, author: &str, sent_at: u64) {
        *self.0.borrow_mut() = Some(Held { author: author.into(), sent_at, ..Default::default() });
    }

    /// The list is at a jump's message, or on its way.
    pub(super) fn held(&self) -> bool {
        self.0.borrow().is_some()
    }

    pub(super) fn release(&self) {
        *self.0.borrow_mut() = None;
    }

    /// Drawing the list: its message to the top again, unless the list has
    /// been scrolled since, or the message (`item` finds it) is gone.
    pub(super) fn keep(&self, scroll: &Scroll, item: impl FnOnce(&str, u64) -> Option<usize>) {
        let mut held = self.0.borrow_mut();
        let Some(h) = held.as_mut() else { return };
        // To the last bit: a trackpad begins a scroll by less than a pixel.
        let still = h.at.is_none_or(|y| y == scroll.offset().y);
        match item(&h.author, h.sent_at).filter(|_| still) {
            Some(i) => {
                h.item = i;
                scroll.scroll_to_top_of_item(i);
            }
            None => *held = None,
        }
    }

    /// Goes after the list, in the same parent: notes where it ended up.
    /// Anywhere else than its message (sent to the bottom in this draw),
    /// it's let go.
    pub(super) fn after(&self, scroll: &Scroll) -> impl IntoElement {
        let (held, scroll) = (self.0.clone(), scroll.clone());
        canvas(
            move |_, _, _| {
                let mut held = held.borrow_mut();
                let Some(h) = held.as_mut() else { return };
                let y = scroll.offset().y;
                // As far as the list goes, for one near its end.
                let there = scroll.bounds_for_item(h.item).is_some_and(|b| ((scroll.bounds().top() - b.top()).clamp(-scroll.max_offset().y, px(0.)) - y).abs() < px(1.));
                match there {
                    true => h.at = Some(y),
                    false => *held = None,
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_0()
    }
}
