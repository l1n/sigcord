//! What a screen reader and the keyboard need of a control drawn by hand
//! (docs/design/screen-readers.md, The desktop): a name, a role, a place in
//! Tab's order, and a line round it while the keyboard is on it. GPUI gives
//! a bare `div` with an `on_click` none of them; its own buttons and boxes
//! have them.
//!
//! `says` goes last, just before `on_click`: the line takes the corners set
//! so far, and is drawn over what's inside.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::hash::{Hash as _, Hasher as _};

/// How much of it the controls made meanwhile get ([`meanwhile`]).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum How {
    /// Name, role, and a stop for Tab.
    Whole,
    /// No stop of its own: the row it's in is the stop.
    Named,
    /// Nothing: it isn't in sight.
    Not,
}

thread_local! {
    static HOW: Cell<How> = const { Cell::new(How::Whole) };
    /// What the keyboard was last on, so it's brought into sight once and
    /// not each time it's drawn.
    static SHOWN: RefCell<Option<WeakFocusHandle>> = const { RefCell::new(None) };
    /// How often the same words were drawn since [`afresh`].
    static SAID: RefCell<HashMap<u64, u32>> = RefCell::default();
    /// Where that is, for the menu key.
    static AT: Cell<Option<Bounds<Pixels>>> = const { Cell::new(None) };
    /// The next control's ([`mark`]).
    static MARKS: Cell<u32> = const { Cell::new(0) };
    /// How many lines there are since [`afresh`]: one at most.
    static LINES: Cell<usize> = const { Cell::new(0) };
    /// The line's colour, where the theme's wouldn't show ([`ringed`]).
    static RING: Cell<Option<Rgba>> = const { Cell::new(None) };
}

/// Draw with `how` for every [`Says`] under it.
pub fn meanwhile<R>(how: How, draw: impl FnOnce() -> R) -> R {
    let _until = for_now(how);
    draw()
}

/// Controls made by `draw` get their line in `colour`: on a screen with
/// colours of its own (entry.rs).
pub fn ringed<R>(colour: Rgba, draw: impl FnOnce() -> R) -> R {
    let was = RING.replace(Some(colour));
    let r = draw();
    RING.set(was);
    r
}

/// The same, until what it gives is dropped.
pub fn for_now(how: How) -> ForNow {
    ForNow(HOW.replace(how))
}

pub struct ForNow(How);

impl Drop for ForNow {
    fn drop(&mut self) {
        HOW.set(self.0);
    }
}

/// Where the control with the keyboard was drawn, if it's one of these.
pub fn focused_at(window: &Window, cx: &App) -> Option<Bounds<Pixels>> {
    let now = window.focused(cx)?;
    SHOWN.with(|s| s.borrow().as_ref().is_some_and(|s| *s == now)).then(|| AT.get())?
}

pub trait Says: Sized {
    /// A button called `name`. A name that's shown goes without its icons;
    /// one that isn't, in core's words where core has them.
    fn says(self, name: impl Into<SharedString>) -> Self;
    /// The same, for a control whose tooltip is its name.
    fn says_tip(self, name: impl Into<SharedString>) -> Self;
    /// One of several, `on` or not: a tab, a channel, a server.
    fn says_tab(self, name: impl Into<SharedString>, on: bool) -> Self;
    /// A button that's on or off.
    fn says_on(self, name: impl Into<SharedString>, on: bool) -> Self;
    /// A row or picture that isn't a button but is a stop.
    fn says_row(self, role: Role, name: impl Into<SharedString>) -> Self;
    /// Shown while the mouse is over `group`, or the keyboard is on it: not
    /// `invisible`, which GPUI gives no stop. Before `says`.
    fn shows_over(self, group: impl Into<SharedString>) -> Self;
}

impl Says for Stateful<Div> {
    fn says(self, name: impl Into<SharedString>) -> Self {
        self.says_row(Role::Button, name)
    }

    fn says_tip(self, name: impl Into<SharedString>) -> Self {
        use crate::app::TooltipText as _;
        let name: SharedString = name.into();
        self.tooltip_text(name.clone()).says(name)
    }

    fn says_tab(self, name: impl Into<SharedString>, on: bool) -> Self {
        self.says_row(Role::Tab, name).aria_selected(on)
    }

    fn says_on(self, name: impl Into<SharedString>, on: bool) -> Self {
        self.says(name).aria_toggled(on.into())
    }

    fn says_row(self, role: Role, name: impl Into<SharedString>) -> Self {
        let how = HOW.get();
        if how == How::Not {
            return self;
        }
        let named = self.role(role).aria_label(name);
        if how == How::Named {
            return named;
        }
        stop(named)
    }

    fn shows_over(self, group: impl Into<SharedString>) -> Self {
        self.opacity(0.).group_hover(group, |s| s.opacity(1.))
    }
}

/// What a row's own button does and to whom: "Add, Ada". Tab stops at the
/// button, not at the name beside it.
pub fn of(does: &str, whose: &str) -> String {
    guild_core::spoken::line([does.to_string(), whose.to_string()])
}

/// Words outside any button, which GPUI tells a screen reader nothing of:
/// `words` draws them just as `child` does and has them read too. Inside a
/// button or a row, whose name says it all, `child` is right: a second
/// reading of the same words helps nobody.
pub trait Words: ParentElement + Sized {
    #[track_caller]
    fn words(self, words: impl Into<SharedString>) -> Self {
        let words = words.into();
        if HOW.get() != How::Whole || words.trim().is_empty() {
            return self.child(words);
        }
        self.child(Text::new(words_id(&words), words))
    }

    /// The same for a line that may have emoji in it (`twemoji::line`).
    #[track_caller]
    fn words_line(self, words: &str, size: Pixels) -> Self {
        self.words_as(words, crate::twemoji::line(words, size))
    }

    /// `drawn`, which reads as `words`.
    #[track_caller]
    fn words_as(self, words: &str, drawn: Div) -> Self {
        if HOW.get() != How::Whole || words.trim().is_empty() {
            return self.child(drawn);
        }
        self.child(drawn.id(words_id(words)).role(Role::Label).aria_value(words.to_string()))
    }
}

impl<T: ParentElement> Words for T {}

/// Words are told apart by where they're written, what they say and, in a
/// list whose rows say the same ("Animated"), which of them these are.
#[track_caller]
fn words_id(words: &str) -> ElementId {
    let mut id = std::hash::DefaultHasher::new();
    (std::panic::Location::caller(), words).hash(&mut id);
    let nth = SAID.with_borrow_mut(|said| {
        let nth = said.entry(id.finish()).or_insert(0u32);
        *nth += 1;
        *nth
    });
    nth.hash(&mut id);
    ElementId::Integer(id.finish())
}

/// The window is being drawn afresh: the same words get the same places.
pub fn afresh() {
    SAID.with_borrow_mut(|said| said.clear());
    LINES.set(0);
}

#[cfg(test)]
pub fn lines() -> usize {
    LINES.get()
}

/// Buttons that show while the mouse is over `group`, or the keyboard is on
/// one of them. Not `invisible`, which GPUI gives no stop.
pub fn shy(id: impl Into<ElementId>, group: impl Into<SharedString>, buttons: Div) -> Shy {
    Shy { id: id.into(), group: group.into(), buttons }
}

#[derive(IntoElement)]
pub struct Shy {
    id: ElementId,
    group: SharedString,
    buttons: Div,
}

impl RenderOnce for Shy {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let on = window.use_keyed_state(self.id, cx, |_, cx| cx.focus_handle());
        let on = on.read(cx).clone();
        let shown = on.contains_focused(window, cx);
        let group = self.group;
        self.buttons
            .track_focus(&on)
            .on_any_mouse_down(|_, window, _| window.prevent_default())
            .when(!shown, |d| d.opacity(0.).group_hover(group, |s| s.opacity(1.)))
    }
}

/// A place in Tab's order. A press of the mouse leaves the keyboard where it
/// was, as GPUI's own buttons do: with the message box.
fn stop(mut d: Stateful<Div>) -> Stateful<Div> {
    let shy = d.style().opacity == Some(0.);
    let mark = mark();
    let mut d = d.tab_index(0).focus(|s| if shy { s.text_bg(mark).opacity(1.) } else { s.text_bg(mark) }).on_any_mouse_down(|_, window, _| window.prevent_default());
    let corners = d.style().corner_radii.clone();
    d.child(line(mark, corners))
}

/// How a control tells the line inside it that the keyboard is on it: GPUI
/// has no question for that which a child can ask, but text styles reach
/// children. A colour nothing is drawn in, so nothing changes, and each
/// control's its own: a message's reaches the buttons inside it too.
fn mark() -> Hsla {
    let n = MARKS.get();
    MARKS.set((n + 1) % (1 << 20));
    hsla(n as f32 / (1 << 20) as f32, 0.456, 0.789, 0.)
}

/// The line, on while its parent has the keyboard, which also brings it into
/// sight: GPUI moves focus to what's scrolled away and leaves it there.
fn line(mark: Hsla, corners: CornersRefinement<AbsoluteLength>) -> impl IntoElement {
    let colour = RING.get();
    let here = move |window: &Window| window.text_style().background_color == Some(mark);
    canvas(
        move |bounds, window, cx| {
            if !here(window) {
                return;
            }
            AT.set(Some(bounds));
            LINES.set(LINES.get() + 1);
            let now = window.focused(cx);
            let new = SHOWN.with(|s| {
                let mut s = s.borrow_mut();
                let new = now.as_ref().is_some_and(|n| s.as_ref().is_none_or(|s| s != n));
                *s = now.map(|n| n.downgrade());
                new
            });
            if new {
                let sight = window.content_mask().bounds;
                let by = point(into_sight(bounds.left(), bounds.right(), sight.left(), sight.right()), into_sight(bounds.top(), bounds.bottom(), sight.top(), sight.bottom()));
                if by != Point::default() {
                    // The wheel's way, so whatever holds it scrolls and
                    // knows that it did (the chat, at its end or not).
                    window.defer(cx, move |window, cx| {
                        window.dispatch_event(PlatformInput::Scroll(ScrollEvent { position: sight.center(), delta: ScrollDelta::Pixels(by), ..Default::default() }), cx);
                    });
                }
            }
        },
        move |bounds, _, window, _| {
            if !here(window) || !window.last_input_was_keyboard() {
                return;
            }
            // Outside it, or inside where that would be cut off.
            let out = bounds.dilate(LINE);
            let cut = window.content_mask().bounds;
            let fits = out.left() >= cut.left() && out.top() >= cut.top() && out.right() <= cut.right() && out.bottom() <= cut.bottom();
            let rem = window.rem_size();
            let round = |c: &Option<AbsoluteLength>| c.map_or(px(2.), |c| c.to_pixels(rem)) + if fits { LINE } else { px(0.) };
            let corners = Corners { top_left: round(&corners.top_left), top_right: round(&corners.top_right), bottom_right: round(&corners.bottom_right), bottom_left: round(&corners.bottom_left) };
            let at = if fits { out } else { bounds };
            window.paint_quad(quad(at, corners.clamp_radii_for_quad_size(at.size), transparent_black(), LINE, colour.unwrap_or_else(crate::theme::text_strong), BorderStyle::default()));
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

const LINE: Pixels = px(2.);

/// How far to scroll for `from..to` to be in `top..end`, with room for the
/// line. What's longer than its place shows its start.
fn into_sight(from: Pixels, to: Pixels, top: Pixels, end: Pixels) -> Pixels {
    let room = px(8.);
    let too_long = to - from > end - top;
    if from < top || (too_long && from > end - room) {
        top - from + room
    } else if to > end && !too_long {
        end - to - room
    } else {
        px(0.)
    }
}

/// A message as one line, core's: "Ada, 8:55 PM, are you coming?".
pub fn message(m: &guild_core::views::MessageView) -> String {
    use crate::local_time::{clock24, local, now_ms};
    guild_core::spoken::message_line(&m.spoken.who, local(m.sent_at), local(now_ms()), clock24(), &m.spoken.said)
}

#[cfg(test)]
mod tests {
    use super::*;
    // gpui's glob exports its own.
    use core::prelude::v1::test;

    #[test]
    fn only_what_is_out_of_sight_scrolls() {
        let at = |from: f32, to: f32| f32::from(into_sight(px(from), px(to), px(100.), px(500.)));
        assert_eq!(at(100., 140.), 0.);
        assert_eq!(at(460., 500.), 0.);
        assert_eq!(at(60., 100.), 48., "up to it, and a little more");
        assert_eq!(at(480., 520.), -28.);
        assert_eq!(at(120., 900.), 0., "too long, and its start shows");
        assert_eq!(at(600., 1200.), -492., "too long: to its start");
    }
}
