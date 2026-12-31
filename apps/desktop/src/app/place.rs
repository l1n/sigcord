//! Scrolled up, what's read stays where it is, whatever comes or changes
//! height above it (docs/design/navigation.md, Keeping your place): a
//! picture nobody said the size of, a preview, a line taken away. GPUI
//! keeps a list's place in pixels from its first row, so all of it slid.
//! The phone's rule (`_Keeper` in mobile/app/lib/jump.dart): it's the first
//! row edge under the top of the view that stays.
//!
//! The list is moved between its layout and its drawing, so no frame shows
//! it slid. A jump just made is hold.rs's. At the newest messages they're
//! what stays: also when the view gets shorter under them, as a reply's
//! line comes over the box.

use super::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// A message, by its author and when it was sent.
type Key = (String, u64);

/// A row to stay with, and how far under the view's top its own is.
struct Mark {
    key: Key,
    y: Pixels,
    /// Its place in this draw's layout, once it's asked for.
    layout: Rc<Cell<Option<LayoutId>>>,
}

#[derive(Default)]
struct Inner {
    /// The messages the last draw had, by their child of the list.
    drawn: Vec<(usize, Key)>,
    /// Those in view, the topmost first: the next may be deleted.
    marks: Vec<Mark>,
    /// At the newest: the view's height then.
    newest: Option<Pixels>,
}

/// One list's: the chat's (`Jumps`), or the open thread's.
#[derive(Clone, Default)]
pub(super) struct Place(Rc<RefCell<Inner>>);

/// Close enough: positions are sums of parts of a pixel.
const SAME: Pixels = px(0.01);

impl Place {
    /// Before its rows are made: where the reader is, from the last draw
    /// and what's been scrolled since. Not at the newest messages. `held`:
    /// the list is sent somewhere, or kept there (hold.rs).
    pub(super) fn note(&self, scroll: &ScrollHandle, at_newest: bool, held: bool) {
        let mut p = self.0.borrow_mut();
        let drawn = std::mem::take(&mut p.drawn);
        let (view, moved) = (scroll.bounds(), scroll.offset().y);
        p.newest = (at_newest && !held).then_some(view.size.height);
        p.marks = drawn
            .into_iter()
            .filter(|_| !at_newest)
            .filter_map(|(item, key)| {
                let y = scroll.bounds_for_item(item)?.top() + moved - view.top();
                (y > -SAME && y < view.size.height).then(|| Mark { key, y, layout: Default::default() })
            })
            .collect();
    }

    /// The message being read: the topmost whose row begins in view, or
    /// the one that fills it. None before anything's drawn.
    pub(super) fn reading(&self, scroll: &ScrollHandle) -> Option<Key> {
        let (view, moved) = (scroll.bounds(), scroll.offset().y);
        let mut above = None;
        for (item, key) in &self.0.borrow().drawn {
            let y = scroll.bounds_for_item(*item)?.top() + moved - view.top();
            if y > -SAME {
                return if y < view.size.height || above.is_none() { Some(key.clone()) } else { above };
            }
            above = Some(key.clone());
        }
        above
    }

    /// The row of `m`, the list's child `item`.
    pub(super) fn row(&self, item: usize, m: &MessageView, row: AnyElement) -> AnyElement {
        let mut p = self.0.borrow_mut();
        let key = (m.author.clone(), m.sent_at);
        let mark = p.marks.iter().find(|x| x.key == key).map(|x| x.layout.clone());
        p.drawn.push((item, key));
        match mark {
            Some(layout) => Marked { row, layout }.into_any_element(),
            None => row,
        }
    }

    /// The list of those rows.
    pub(super) fn list(&self, scroll: &ScrollHandle, list: impl IntoElement) -> AnyElement {
        Kept { list: list.into_any_element(), scroll: scroll.clone(), place: self.clone() }.into_any_element()
    }
}

/// A row that says where it's laid out.
struct Marked {
    row: AnyElement,
    layout: Rc<Cell<Option<LayoutId>>>,
}

/// The list, scrolled by what its first marked row moved.
struct Kept {
    list: AnyElement,
    scroll: ScrollHandle,
    place: Place,
}

impl Element for Marked {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let id = self.row.request_layout(window, cx);
        self.layout.set(Some(id));
        (id, ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        self.row.prepaint(window, cx);
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        self.row.paint(window, cx);
    }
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
        let mark = self.place.0.borrow().marks.iter().find_map(|m| Some((m.y, m.layout.get()?)));
        if let Some((y, id)) = mark {
            // Laid out as if not scrolled at all.
            let top = window.layout_bounds(id).top() - bounds.top();
            let at = self.scroll.offset();
            // Asked for in this draw (a jump, the bottom), the list's own
            // scrolling comes after this, and wins.
            if (top + at.y - y).abs() > SAME {
                self.scroll.set_offset(point(at.x, (y - top).min(px(0.))));
            }
        }
        if self.place.0.borrow().newest.is_some_and(|h| (h - bounds.size.height).abs() > SAME) {
            self.scroll.scroll_to_bottom();
        }
        self.list.prepaint(window, cx);
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        self.list.paint(window, cx);
    }
}
