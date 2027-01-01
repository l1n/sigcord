//! Which rows of a list of messages are made (docs/design/chat-list.md):
//! those in view, a screenful either way, and the few that something out of
//! sight needs. A frame made all that were held, up to 600 in a chat and
//! any number in a thread, and took as long as that. Where the others are
//! there's an empty box as high as they were, or as rows here are if they
//! were never made. The rest of the app asks the list of any of them all
//! the same (`Scroll`), and one that turns out higher or lower than its box
//! moves nothing in view (place.rs).

use super::*;
use std::cell::{Cell, RefCell};
use std::ops::{Deref, DerefMut, Range};
use std::rc::Rc;

/// Messages, shared by whoever draws them: a frame copied each.
#[derive(Clone, Default)]
pub(super) struct Shared(Rc<Vec<MessageView>>);

impl Shared {
    fn same(&self, other: &Shared) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl From<Vec<MessageView>> for Shared {
    fn from(messages: Vec<MessageView>) -> Self {
        Shared(Rc::new(messages))
    }
}

impl Deref for Shared {
    type Target = Vec<MessageView>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl DerefMut for Shared {
    fn deref_mut(&mut self) -> &mut Self::Target {
        Rc::make_mut(&mut self.0)
    }
}

impl<'a> IntoIterator for &'a Shared {
    type Item = &'a MessageView;
    type IntoIter = std::slice::Iter<'a, MessageView>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

/// Which message a row is, or which other thing (`HEAD` and so on): two of
/// a kind would only be taken for as high as each other.
pub(super) type Key = u64;
/// The chat's words over its first message.
pub(super) const HEAD: Key = 1;
/// The line over what was shared from before we joined.
pub(super) const DIVIDER: Key = 2;
/// A thread's line under its first message.
pub(super) const COUNT: Key = 3;

pub(super) fn key(m: &MessageView) -> Key {
    let mut end = [0; 8];
    let author = m.author.as_bytes();
    let n = author.len().min(8);
    end[..n].copy_from_slice(&author[author.len() - n..]);
    m.sent_at.rotate_left(20) ^ u64::from_le_bytes(end)
}

/// The lowest a message is, one line under another: rows never made count
/// as no more than this towards filling the view.
const LEAST: f32 = 24.;
/// What one never made is taken for before any was.
const GUESS: f32 = 48.;
/// A run of messages on one card is made whole, up to so many more.
const CARD: usize = 40;
/// Close enough: positions are sums of parts of a pixel.
pub(super) const SAME: Pixels = px(0.01);

/// A row, where it was last drawn or would have been.
#[derive(Clone, Copy, Debug, Default)]
struct Item {
    key: Key,
    /// From the row above it to its top.
    lead: f32,
    high: f32,
    /// How wide the list was as it was made; 0: it wasn't.
    wide: f32,
    /// From the list's top to its own, unscrolled.
    top: f32,
    /// In the last draw it was made.
    made: bool,
}

impl Item {
    fn slot(&self) -> f32 {
        self.lead + self.high
    }
}

/// Rows from `at`, whose top is `y` under the view's, that fill a view
/// `high`, and as much either way. At an end of the list the view shows
/// more of the other side.
fn around(items: &[Item], at: usize, y: f32, high: f32, wide: f32) -> Range<usize> {
    let least = |i: usize| if items[i].wide == wide { items[i].slot() } else { items[i].slot().min(LEAST) };
    let (mut from, mut to) = (at, at);
    let (mut up, mut down) = (y, high - y);
    loop {
        while up > 0. && from > 0 {
            from -= 1;
            up -= least(from);
        }
        while down > 0. && to < items.len() {
            down -= least(to);
            to += 1;
        }
        if down > 0. && from > 0 {
            up = up.max(0.) + down;
            down = 0.;
        } else if up > 0. && to < items.len() {
            down = down.max(0.) + up;
            up = 0.;
        } else {
            break;
        }
    }
    let mut more = high;
    while more > 0. && from > 0 {
        from -= 1;
        more -= items[from].slot();
    }
    let mut more = high;
    while more > 0. && to < items.len() {
        more -= items[to].slot();
        to += 1;
    }
    from..to
}

/// Overlapping and touching ones as one, in order.
fn merged(mut ranges: Vec<Range<usize>>) -> Vec<Range<usize>> {
    ranges.retain(|r| !r.is_empty());
    ranges.sort_by_key(|r| r.start);
    let mut out: Vec<Range<usize>> = vec![];
    for r in ranges {
        match out.last_mut().filter(|l| r.start <= l.end) {
            Some(l) => l.end = l.end.max(r.end),
            None => out.push(r),
        }
    }
    out
}

/// Rows next to each other, all made or none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Run {
    Made(Range<usize>),
    Not(Range<usize>),
}

/// Where the list was sent since it was last drawn.
#[derive(Clone, Copy, Default)]
struct Sent {
    /// A row, and whether to the top or only into view.
    row: Option<(usize, bool)>,
    /// After that, and instead of it.
    end: bool,
}

/// What a part of the list is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Is {
    /// A row.
    Made,
    /// The box of some that aren't.
    Empty,
    /// One's, with its room above it as its own margin.
    StandIn,
}

/// A part of the list in this draw, and where it's laid out.
struct Part {
    rows: Range<usize>,
    is: Is,
    layout: Rc<Cell<Option<LayoutId>>>,
}

#[derive(Default)]
struct List {
    of: Shared,
    /// Rows that aren't messages: where, and which.
    others: Vec<(usize, Key)>,
    items: Vec<Item>,
    /// As last drawn.
    wide: f32,
    window: Size<Pixels>,
    carded: bool,
    sent: Sent,
    parts: Vec<Part>,
    /// How wide the words on each message's card are (chat_style/cards.rs).
    cards: Rc<RefCell<HashMap<Key, Pixels>>>,
    /// The files of all it holds were asked for (downloads.rs), at this turn.
    files: Option<u64>,
    /// Rows made in the last draw.
    made: usize,
    /// Draws that had a box in view.
    bare: usize,
}

/// A list of messages' scrolling: GPUI's, but for its rows, which here are
/// all there are, made or not.
#[derive(Clone, Default)]
pub(crate) struct Scroll {
    gpui: ScrollHandle,
    list: Rc<RefCell<List>>,
}

impl Scroll {
    /// For the element that scrolls.
    pub(super) fn handle(&self) -> &ScrollHandle {
        &self.gpui
    }

    pub(super) fn offset(&self) -> Point<Pixels> {
        self.gpui.offset()
    }

    pub(super) fn set_offset(&self, to: Point<Pixels>) {
        self.gpui.set_offset(to);
    }

    pub(super) fn max_offset(&self) -> Point<Pixels> {
        self.gpui.max_offset()
    }

    pub(super) fn bounds(&self) -> Bounds<Pixels> {
        self.gpui.bounds()
    }

    pub(super) fn scroll_to_bottom(&self) {
        self.list.borrow_mut().sent.end = true;
    }

    pub(super) fn scroll_to_item(&self, row: usize) {
        self.list.borrow_mut().sent.row = Some((row, false));
    }

    pub(super) fn scroll_to_top_of_item(&self, row: usize) {
        self.list.borrow_mut().sent.row = Some((row, true));
    }

    /// Where a row was last drawn, or would have been, unscrolled.
    pub(super) fn bounds_for_item(&self, row: usize) -> Option<Bounds<Pixels>> {
        let (list, view) = (self.list.borrow(), self.gpui.bounds());
        let i = list.items.get(row)?;
        Some(Bounds { origin: point(view.left(), view.top() + px(i.top)), size: size(px(list.wide), px(i.high)) })
    }

    /// The row at the top of the view, and how far under that its own is.
    pub(super) fn logical_scroll_top(&self) -> (usize, Pixels) {
        let (list, top) = (self.list.borrow(), -self.gpui.offset().y);
        let row = list.items.iter().position(|i| px(i.top + i.high) > top + SAME).unwrap_or(list.items.len().saturating_sub(1));
        (row, list.items.get(row).map_or(px(0.), |i| px(i.top) - top))
    }

    /// The message row `row` shows.
    pub(super) fn message(&self, row: usize) -> Option<usize> {
        self.list.borrow().message(row)
    }

    /// That message, as last drawn.
    pub(super) fn whose(&self, row: usize) -> Option<(String, u64)> {
        let list = self.list.borrow();
        let m = list.of.get(list.message(row)?)?;
        Some((m.author.clone(), m.sent_at))
    }

    /// The messages as last drawn, top to bottom: their row, where its top
    /// is under the view's, and whether they were made.
    pub(super) fn drawn(&self, mut see: impl FnMut(usize, Key, Pixels, Pixels, bool) -> bool) {
        let (list, moved) = (self.list.borrow(), self.gpui.offset().y);
        for (row, i) in list.items.iter().enumerate() {
            if list.others.iter().any(|o| o.0 == row) {
                continue;
            }
            if !see(row, i.key, px(i.top) + moved, px(i.high), i.made) {
                break;
            }
        }
    }

    /// How wide the words on the messages' cards are.
    pub(super) fn cards(&self) -> Rc<RefCell<HashMap<Key, Pixels>>> {
        self.list.borrow().cards.clone()
    }

    /// Whether the files of all it holds are still to be asked for.
    pub(super) fn files_wanted(&self, turn: u64) -> bool {
        self.list.borrow_mut().files.replace(turn) != Some(turn)
    }

    /// Now of these messages, with `others` between them.
    pub(super) fn hold(&self, of: &Shared, others: Vec<(usize, Key)>) {
        self.list.borrow_mut().hold(of, others);
    }

    /// Now of these rows, which aren't a chat's messages (long.rs).
    pub(super) fn hold_keys(&self, keys: &[Key]) {
        let mut list = self.list.borrow_mut();
        if !list.items.iter().map(|i| &i.key).eq(keys) {
            list.put(keys.iter().copied());
        }
    }

    /// The row of `was`, which was `near`.
    pub(super) fn find(&self, was: Key, near: usize) -> Option<usize> {
        let list = self.list.borrow();
        list.items.get(near).filter(|i| i.key == was).map(|_| near).or_else(|| list.items.iter().position(|i| i.key == was))
    }

    /// Which rows to make: round the row that stays (`mark`: which, and how
    /// far under the view's top), or where the list was sent; `end`: it's at
    /// its newest. `keep`: these messages too. `joined`: a row that shares
    /// its card with the one above.
    pub(super) fn plan(&self, mark: Option<(usize, Pixels)>, end: bool, keep: Vec<Range<usize>>, joined: Option<&dyn Fn(usize) -> bool>, window: &Window) -> Vec<Run> {
        let mut list = self.list.borrow_mut();
        let (n, room) = (list.items.len(), window.viewport_size());
        // The list is never higher than the window. One that changed size
        // may have changed every row's.
        let wide = if list.window == room { list.wide } else { -1. };
        list.window = room;
        // On cards, or off them, every row is of another height.
        if std::mem::replace(&mut list.carded, joined.is_some()) != joined.is_some() {
            list.items.iter_mut().for_each(|i| i.wide = 0.);
        }
        let high = f32::from(room.height);
        let at = |i: usize, y: f32| around(&list.items, i, y, high, wide);
        let mut made = vec![];
        let sent = list.sent;
        let row = sent.row.filter(|r| r.0 < n && !sent.end);
        if sent.end || (end && row.is_none()) {
            made.push(at(n, high));
        }
        if let Some((i, _)) = row {
            made.push(at(i, 0.));
        }
        if !sent.end && row.is_none_or(|r| !r.1) {
            made.push(match mark {
                Some((i, y)) => at(i, f32::from(y)),
                None => {
                    let end = list.items.last().map_or(0., |i| i.top + i.high);
                    let top = f32::from(-self.gpui.offset().y).min(end - high).max(0.);
                    let i = list.items.iter().position(|i| i.top + i.high > top).unwrap_or(n);
                    at(i, list.items.get(i).map_or(high, |i| i.top - top))
                }
            });
        }
        // The first and the newest: Tab comes in at one, F6 at the other.
        let first = list.others.first().filter(|o| o.0 == 0).map_or(0, |_| 1);
        made.push(first..(first + 1).min(n));
        made.push(n.saturating_sub(1)..n);
        made.extend(list.others.iter().map(|o| o.0..o.0 + 1));
        made.extend(keep.into_iter().map(|r| r.start.min(n)..r.end.min(n)));
        let mut made = merged(made);
        if let Some(joined) = joined {
            for r in &mut made {
                let (from, to) = (r.start.saturating_sub(CARD), (r.end + CARD).min(n));
                while r.start > from && joined(r.start) {
                    r.start -= 1;
                }
                while r.end < to && joined(r.end) {
                    r.end += 1;
                }
            }
            made = merged(made);
        }
        list.parts.clear();
        list.made = made.iter().map(|r| r.len()).sum();
        let mut runs = vec![];
        let mut next = 0;
        for r in made {
            if next < r.start {
                runs.push(Run::Not(next..r.start));
            }
            next = r.end;
            runs.push(Run::Made(r));
        }
        if next < n {
            runs.push(Run::Not(next..n));
        }
        runs
    }

    /// `row`, made.
    pub(super) fn made(&self, row: usize, el: AnyElement) -> AnyElement {
        self.part(row..row + 1, Is::Made, el)
    }

    /// The box where `rows` would be.
    pub(super) fn empty(&self, rows: Range<usize>) -> AnyElement {
        let high: f32 = self.list.borrow().items[rows.clone()].iter().map(Item::slot).sum();
        self.part(rows, Is::Empty, div().flex_none().h(px(high)).into_any_element())
    }

    /// The box where `row` would be, with something of it for a screen
    /// reader.
    pub(super) fn stands_in(&self, row: usize, el: impl FnOnce(Pixels, Pixels) -> AnyElement) -> AnyElement {
        let i = self.list.borrow().items[row];
        self.part(row..row + 1, Is::StandIn, el(px(i.lead), px(i.high)))
    }

    fn part(&self, rows: Range<usize>, is: Is, el: AnyElement) -> AnyElement {
        let layout: Rc<Cell<Option<LayoutId>>> = Rc::default();
        self.list.borrow_mut().parts.push(Part { rows, is, layout: layout.clone() });
        Placed { el, layout }.into_any_element()
    }

    /// The list is laid out in `bounds`, and not drawn yet: how high its
    /// rows are after all. How much further down that put the last of those
    /// that were already made, other than by their own changes.
    pub(super) fn laid_out(&self, bounds: Bounds<Pixels>, window: &mut Window) -> Pixels {
        let mut list = self.list.borrow_mut();
        let list = &mut *list;
        let wide = f32::from(bounds.size.width);
        if list.wide != wide {
            list.cards.borrow_mut().clear();
        }
        list.wide = wide;
        let bottom = |i: &Item| i.top + i.high;
        let seen = list.items.iter().rposition(|i| i.made).map(|i| (i, bottom(&list.items[i])));
        // Those last seen a draw ago, which changed: that's no guess gone
        // wrong, as one out of sight is that has changed since it was made.
        let (mut changed, mut above) = (0., 0.);
        for part in &list.parts {
            let Some(id) = part.layout.get() else { continue };
            let at = window.layout_bounds(id);
            let (top, end) = (f32::from(at.top() - bounds.top()), f32::from(at.bottom() - bounds.top()));
            if part.is == Is::Made {
                let i = part.rows.start;
                let item = &mut list.items[i];
                let was = item.slot();
                let known = item.made && item.wide == wide;
                *item = Item { key: item.key, lead: top - above, high: end - top, wide, top, made: true };
                if known && seen.is_some_and(|(s, _)| i <= s) {
                    changed += item.slot() - was;
                }
            } else {
                let mut y = if part.is == Is::StandIn { above } else { top };
                for item in &mut list.items[part.rows.clone()] {
                    item.top = y + item.lead;
                    item.made = false;
                    y = item.top + item.high;
                }
            }
            above = end;
        }
        seen.map_or(px(0.), |(i, was)| px(bottom(&list.items[i]) - was - changed))
    }

    /// Whether it was sent somewhere, for this draw.
    pub(super) fn is_sent(&self) -> bool {
        let sent = self.list.borrow().sent;
        sent.end || sent.row.is_some()
    }

    /// To where it was sent, as it's about to be drawn: GPUI has what's in
    /// the list for its rows.
    pub(super) fn go(&self) {
        let mut list = self.list.borrow_mut();
        let sent = std::mem::take(&mut list.sent);
        if let Some((row, top)) = sent.row {
            if let Some(at) = list.parts.iter().position(|p| p.rows.contains(&row)) {
                if top { self.gpui.scroll_to_top_of_item(at) } else { self.gpui.scroll_to_item(at) }
            }
        }
        if sent.end {
            self.gpui.scroll_to_bottom();
        }
    }

    /// Drawn: a box in view (rows got lower all at once) is filled in the
    /// next frame.
    pub(super) fn check(&self, window: &Window) {
        let mut list = self.list.borrow_mut();
        let top = f32::from(-self.gpui.offset().y);
        let bottom = top + f32::from(self.gpui.bounds().size.height);
        let same = f32::from(SAME);
        let bare = list.parts.iter().filter(|p| p.is != Is::Made).any(|p| {
            let (first, last) = (&list.items[p.rows.start], &list.items[p.rows.end - 1]);
            first.top - first.lead < bottom - same && last.top + last.high > top + same
        });
        if bare {
            list.bare += 1;
            window.request_animation_frame();
        }
    }

    /// How many rows the last draw made, and how many draws had a box in
    /// view since the list was opened (tests and measuring).
    #[allow(dead_code)]
    pub(crate) fn debug_made(&self) -> (usize, usize) {
        let list = self.list.borrow();
        (list.made, list.bare)
    }

    /// As if no row had ever been made.
    #[cfg(test)]
    pub(crate) fn debug_forget(&self) {
        for i in &mut self.list.borrow_mut().items {
            i.wide = 0.;
        }
    }
}

impl List {
    fn message(&self, row: usize) -> Option<usize> {
        let mut before = 0;
        for (at, _) in &self.others {
            if *at == row {
                return None;
            }
            before += usize::from(*at < row);
        }
        Some(row - before)
    }

    fn hold(&mut self, of: &Shared, others: Vec<(usize, Key)>) {
        if self.of.same(of) && self.others == others {
            return;
        }
        let (mut other, mut messages) = (others.iter().peekable(), of.iter());
        let keys = (0..of.len() + others.len()).map_while(|row| match other.next_if(|o| o.0 == row) {
            Some(o) => Some(o.1),
            None => messages.next().map(key),
        });
        self.put(keys);
        (self.of, self.others) = (of.clone(), others);
        self.files = None;
    }

    /// Each row as high as it was, one that's new as the others on average.
    fn put(&mut self, keys: impl Iterator<Item = Key>) {
        let (n, all) = self.items.iter().filter(|i| i.wide > 0. && i.key > COUNT).fold((0, 0.), |(n, all), i| (n + 1, all + i.slot()));
        let guess = if n > 0 { all / n as f32 } else { GUESS };
        let was = std::mem::take(&mut self.items);
        self.items.reserve(keys.size_hint().1.unwrap_or(0));
        // Both are in the same order: the next is most often the next.
        let mut next = 0;
        let mut y = 0.;
        for key in keys {
            let old = was[next..].iter().position(|i| i.key == key).map(|i| next + i);
            let mut item = match old {
                Some(i) => {
                    next = i + 1;
                    was[i]
                }
                None => Item { key, high: guess, ..Default::default() },
            };
            item.top = y + item.lead;
            y = item.top + item.high;
            self.items.push(item);
        }
    }
}

/// A part of the list, which says where it's laid out.
struct Placed {
    el: AnyElement,
    layout: Rc<Cell<Option<LayoutId>>>,
}

impl Element for Placed {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let id = self.el.request_layout(window, cx);
        self.layout.set(Some(id));
        (id, ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        self.el.prepaint(window, cx);
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        self.el.paint(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::super::unread::tests::msg;
    use super::*;
    // gpui's glob exports its own `test`; we want Rust's.
    use core::prelude::v1::test;

    const WIDE: f32 = 800.;

    /// Rows this high, made at that width (0: never).
    fn rows(of: &[(f32, f32)]) -> Vec<Item> {
        let mut top = 0.;
        of.iter()
            .enumerate()
            .map(|(i, &(high, wide))| {
                let item = Item { key: 100 + i as u64, lead: 0., high, wide, top, made: false };
                top += high;
                item
            })
            .collect()
    }

    fn high(items: &[Item], r: Range<usize>) -> f32 {
        items[r].iter().map(Item::slot).sum()
    }

    #[test]
    fn a_view_and_a_screenful_either_way() {
        let items = rows(&[(50., WIDE); 200]);
        // Row 100 at the view's top, a view 500 high: 10 in it, 10 either way.
        assert_eq!(around(&items, 100, 0., 500., WIDE), 90..120);
        // Down in the view a little.
        assert_eq!(around(&items, 100, 120., 500., WIDE), 87..118);
        // Its top out of the view.
        assert_eq!(around(&items, 100, -30., 500., WIDE), 90..121);
        // The end of the list at the view's: the newest.
        assert_eq!(around(&items, 200, 500., 500., WIDE), 180..200);
        assert_eq!(around(&items, 0, 0., 500., WIDE), 0..20);
        assert_eq!(around(&[], 0, 0., 500., WIDE), 0..0);
    }

    #[test]
    fn near_the_end_the_view_shows_more_above() {
        let items = rows(&[(50., WIDE); 200]);
        // A jump to the third from the end can't have it at the top.
        assert_eq!(around(&items, 197, 0., 500., WIDE), 180..200);
        assert_eq!(around(&items, 1, 400., 500., WIDE), 0..20);
        // And a list shorter than the view is made whole.
        assert_eq!(around(&items[..5], 3, 0., 500., WIDE), 0..5);
    }

    /// Never made, a row may be a line high, whatever the others are: the
    /// view is filled all the same.
    #[test]
    fn rows_never_made_count_for_little() {
        for wide in [0., WIDE / 2.] {
            let items = rows(&[(200., wide); 200]);
            let r = around(&items, 100, 0., 500., WIDE);
            assert!((r.end - 100) as f32 * LEAST >= 500., "{r:?}");
            assert!(r.len() < 40, "{r:?}");
        }
        // Lower ones are taken at their word.
        let items = rows(&[(10., 0.); 200]);
        assert!(around(&items, 100, 0., 500., WIDE).end >= 200 - 1);
    }

    #[test]
    fn every_place_in_a_list_is_covered() {
        let of: Vec<(f32, f32)> = (0..300).map(|i| ((i * 37 % 211) as f32 + 12., if i % 5 == 0 { 0. } else { WIDE })).collect();
        let items = rows(&of);
        for at in 0..300 {
            for y in [-10., 0., 77., 499.] {
                let r = around(&items, at, y, 500., WIDE);
                assert!(r.contains(&at), "{at} at {y}: {r:?}");
                assert!(r.start == 0 || high(&items, r.start..at) >= y + 500. - 1., "{at} at {y}: {r:?} above");
                assert!(r.end == 300 || high(&items, at..r.end) >= 500. - y + 500. - 1., "{at} at {y}: {r:?} below");
            }
        }
    }

    #[test]
    fn ranges_are_put_together() {
        assert_eq!(merged(vec![5..9, 0..1, 8..12, 12..13, 20..20, 30..31]), [0..1, 5..13, 30..31]);
        assert!(merged(vec![]).is_empty());
    }

    fn said(at: u64) -> MessageView {
        msg(&format!("{:036}", at % 3), at, false)
    }

    fn held(at: Range<u64>) -> Shared {
        at.map(said).collect::<Vec<_>>().into()
    }

    /// Older ones above, newer below, some gone: each row that's still
    /// there is as high as it was, and stands under what's above it now.
    #[test]
    fn rows_keep_their_heights_as_others_come_and_go() {
        let mut list = List::default();
        list.hold(&held(100..150), vec![(0, HEAD)]);
        assert_eq!(list.items.len(), 51);
        assert_eq!(list.items[1].high, GUESS);
        for (i, item) in list.items.iter_mut().enumerate() {
            (item.high, item.wide) = (20. + i as f32, WIDE);
        }
        let was: HashMap<Key, f32> = list.items.iter().map(|i| (i.key, i.high)).collect();
        let mut now: Vec<MessageView> = (80..160).map(said).collect();
        now.remove(40);
        list.hold(&now.into(), vec![(0, HEAD), (11, DIVIDER)]);
        assert_eq!(list.items.len(), 81);
        assert_eq!((list.items[0].high, list.items[11].key), (20., DIVIDER));
        let mut top = 0.;
        for (row, item) in list.items.iter().enumerate() {
            match was.get(&item.key) {
                Some(high) => assert_eq!((item.high, item.wide), (*high, WIDE), "row {row}"),
                None => assert_eq!(item.wide, 0., "row {row} was never made"),
            }
            assert_eq!(item.top, top, "row {row}");
            top += item.slot();
        }
        // 20 older, then the 50 but one, then 10 newer and the divider.
        assert_eq!(list.items.iter().filter(|i| i.wide > 0.).count(), 50);
        // Others are as high as these are on average.
        assert!((list.items[1].high - 45.5).abs() < 1., "{}", list.items[1].high);
        assert_eq!((list.message(0), list.message(1), list.message(11), list.message(12)), (None, Some(0), None, Some(10)));
    }

    #[test]
    fn two_people_at_once_are_two_messages() {
        let a = msg("a", 5, false);
        assert_ne!(key(&a), key(&msg("b", 5, false)));
        assert_ne!(key(&said(5)), key(&said(6)));
        assert!(key(&a) > COUNT);
    }
}
