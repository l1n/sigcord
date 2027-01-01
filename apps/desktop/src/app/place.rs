//! Scrolled up, what's read stays where it is, whatever comes or changes
//! height above it (docs/design/navigation.md, Keeping your place): a
//! picture nobody said the size of, a preview, a line taken away. GPUI
//! keeps a list's place in pixels from its first row, so all of it slid.
//! The phone's rule (`_Keeper` in mobile/app/lib/jump.dart): it's the first
//! row edge under the top of the view that stays.
//!
//! The list is moved between its layout and its drawing, so no frame shows
//! it slid. So too as rows out of sight are made, and aren't as high as they
//! were taken for (rows.rs). A jump just made is hold.rs's. At the newest
//! messages they're what stays: also when the view gets shorter under them,
//! as a reply's line comes over the box.

use super::rows::{Key, Run, Scroll, SAME};
use super::*;
use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

/// A row to stay with, which it was, and how far under the view's top its
/// own is.
struct Mark {
    key: Key,
    row: usize,
    y: Pixels,
}

#[derive(Default)]
struct Inner {
    /// The messages in view, the one to stay with first: it may be deleted.
    marks: Vec<Mark>,
    /// The first of them that's still there, by its row in this draw.
    stays: Option<(usize, Pixels)>,
    /// At the newest: the view's height then.
    newest: Option<Pixels>,
}

/// One list's: the chat's (`Jumps`), or the open thread's.
#[derive(Clone, Default)]
pub(super) struct Place(Rc<RefCell<Inner>>);

impl Place {
    /// Before its rows are made: where the reader is, from the last draw
    /// and what's been scrolled since. Not at the newest messages. `held`:
    /// the list is sent somewhere, or kept there (hold.rs).
    pub(super) fn note(&self, scroll: &Scroll, at_newest: bool, held: bool) {
        let mut p = self.0.borrow_mut();
        let high = scroll.bounds().size.height;
        p.newest = (at_newest && !held).then_some(high);
        p.marks.clear();
        if at_newest {
            return;
        }
        // Scrolled more than a screenful at once, some in view were never
        // made: one that has been seen stays, if there is one.
        let (mut seen, mut unseen, mut fills) = (vec![], vec![], None);
        scroll.drawn(|row, key, y, tall, made| {
            if y >= high {
                return false;
            }
            let mark = Mark { key, row, y };
            if y > -SAME {
                if made { &mut seen } else { &mut unseen }.push(mark);
            } else if y + tall > SAME {
                fills = Some(mark);
            }
            true
        });
        p.marks = seen;
        p.marks.append(&mut unseen);
        // One higher than the view, with no other's top in it.
        p.marks.extend(fills);
    }

    /// The same for a list whose newest are at its top (long.rs): there,
    /// the top is what stays.
    pub(super) fn note_from_top(&self, scroll: &Scroll) {
        let top = scroll.offset().y > -SAME;
        self.note(scroll, top, top);
    }

    /// The message being read: the topmost whose row begins in view, or
    /// the one that fills it. None before anything's drawn.
    pub(super) fn reading(&self, scroll: &Scroll) -> Option<(String, u64)> {
        let high = scroll.bounds().size.height;
        let mut at = None;
        scroll.drawn(|row, _, y, _, _| {
            if y > -SAME {
                if y < high || at.is_none() {
                    at = Some(row);
                }
                return false;
            }
            at = Some(row);
            true
        });
        scroll.whose(at?)
    }

    /// Which of its rows to make, now that it holds this draw's messages
    /// (`Scroll::hold`); `keep` and `joined` are `Scroll::plan`'s.
    pub(super) fn runs(&self, scroll: &Scroll, keep: Vec<Range<usize>>, joined: Option<&dyn Fn(usize) -> bool>, window: &Window) -> Vec<Run> {
        let mut p = self.0.borrow_mut();
        p.stays = p.marks.iter().find_map(|m| Some((scroll.find(m.key, m.row)?, m.y)));
        scroll.plan(p.stays, p.newest.is_some(), keep, joined, window)
    }

    /// The list of those rows.
    pub(super) fn list(&self, scroll: &Scroll, list: impl IntoElement) -> AnyElement {
        Kept { list: list.into_any_element(), scroll: scroll.clone(), place: self.clone() }.into_any_element()
    }
}

/// The list, scrolled by what the row that stays moved.
struct Kept {
    list: AnyElement,
    scroll: Scroll,
    place: Place,
}

impl Element for Kept {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        (self.list.request_layout(window, cx), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        // Asked for in this draw (a jump, the bottom), the list's own
        // scrolling comes after this, and wins.
        let longer = self.scroll.laid_out(bounds, window);
        let at = self.scroll.offset();
        let (stays, newest) = {
            let p = self.place.0.borrow();
            (p.stays, p.newest)
        };
        if let Some((row, y)) = stays {
            // Laid out as if not scrolled at all.
            let top = self.scroll.bounds_for_item(row).map_or(y - at.y, |b| b.top() - self.scroll.bounds().top());
            if (top + at.y - y).abs() > SAME {
                self.scroll.set_offset(point(at.x, (y - top).min(px(0.))));
            }
        } else if newest.is_some() && longer != px(0.) && !self.scroll.is_sent() {
            // As far from the newest as it was.
            self.scroll.set_offset(point(at.x, (at.y - longer).min(px(0.))));
        }
        if newest.is_some_and(|h| (h - bounds.size.height).abs() > SAME) {
            self.scroll.scroll_to_bottom();
        }
        self.scroll.go();
        self.list.prepaint(window, cx);
        self.scroll.check(window);
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        self.list.paint(window, cx);
    }
}
