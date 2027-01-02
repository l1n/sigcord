//! What a menu or panel drawn over the rest needs for the keyboard
//! (docs/design/screen-readers.md, The desktop): opened from the keyboard or
//! with a screen reader on, the keyboard goes into it, and Tab, ↑ and ↓ stay
//! there; Esc closes it; and once it's gone, the keyboard goes back to where
//! it was. With the mouse alone nothing changes.

use gpui_kit::component::WindowExt as _;
use gpui_kit::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The key context of one, which `keys.rs` asks after.
// Not translated: a name for the program.
pub const CONTEXT: &str = "Popup";

actions!(popup, [ClosePopup]);

/// Its Esc: a binding, as a dialog's is, so that in a dialog it's the
/// popup's first.
pub fn keys() -> [KeyBinding; 1] {
    [KeyBinding::new("escape", ClosePopup, Some(CONTEXT))]
}

thread_local! {
    /// Where the keyboard was when each open one took it, the newest last.
    static BACK: RefCell<Vec<WeakFocusHandle>> = const { RefCell::new(Vec::new()) };
    /// The next to open is asked for by a key, though it opens as if by the
    /// mouse (the menu key): for how many frames that's so.
    static ASKED: Cell<u8> = const { Cell::new(0) };
    /// Where the keyboard goes into each one that's drawn in this frame and
    /// keeps Tab in it, the one on top last. Every window's are here, and any
    /// window's next frame clears them: if a call's or a picture's draws just
    /// as one panel takes another's place, the keyboard goes back to where it
    /// was before they opened, and the way back is used up.
    static OPEN: RefCell<Vec<WeakFocusHandle>> = const { RefCell::new(Vec::new()) };
}

pub trait Closes: Sized {
    /// Instead of `on_mouse_down_out`: `close` is for a press outside it,
    /// and for Esc.
    fn closes(self, close: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static) -> Self;
    /// One a press outside leaves open: `close` is for Esc.
    fn closes_on_esc(self, close: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static) -> Self;
    /// One whose Esc is caught before it gets here (keys.rs).
    fn over(self) -> Self;
}

impl Closes for Stateful<Div> {
    fn closes(self, close: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static) -> Self {
        let close = Rc::new(close);
        let by_key = close.clone();
        self.on_mouse_down_out(move |ev, window, cx| close(ev, window, cx)).closes_on_esc(move |ev, window, cx| by_key(ev, window, cx))
    }

    fn closes_on_esc(self, close: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static) -> Self {
        self.over().on_action(move |_: &ClosePopup, window, cx| close(&MouseDownEvent::default(), window, cx))
    }

    fn over(self) -> Self {
        // Its stops are together, whatever's drawn between them. And a press
        // is its own, not what's under it too.
        self.occlude().role(Role::Group).aria_label(guild_core::tr!("Menu", in "what a screen reader calls a menu or a panel that opened")).key_context(CONTEXT).tab_group().child(Start { of: "popup-start".into(), stays: true })
    }
}

/// First in what opens beside the rest, called `of` (a person's card): the
/// keyboard goes there too and comes back, but Tab goes on past its end.
pub fn beside(of: impl Into<ElementId>) -> impl IntoElement {
    Start { of: of.into(), stays: false }
}

/// Where the keyboard goes in: before the first stop, and there from the
/// first time the popup is drawn until the last.
#[derive(IntoElement)]
struct Start {
    of: ElementId,
    stays: bool,
}

impl RenderOnce for Start {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let stays = self.stays;
        let start = window.use_keyed_state(self.of, cx, |window, cx| {
            // (Before all of a popup's, which are a group.)
            let start = cx.focus_handle().tab_index(if stays { -1 } else { 0 }).tab_stop(false);
            let asked = ASKED.take() > 0;
            if asked || by_keyboard(window) {
                let was = window.focused(cx).map(|f| f.downgrade());
                BACK.with_borrow_mut(|b| {
                    if !inside(window) {
                        b.clear();
                    }
                    b.extend(was);
                });
                let start = start.clone();
                // Once it's drawn: there's nothing to go to before.
                window.defer(cx, move |window, cx| go_in(&start, asked, stays, window, cx));
            }
            start
        });
        let start = start.read(cx).clone();
        if stays {
            OPEN.with_borrow_mut(|o| o.push(start.downgrade()));
        }
        div().absolute().track_focus(&start)
    }
}

/// Nobody's pointing: the last thing used was the keyboard, or it may have
/// been a screen reader, whose press GPUI makes a click of the mouse.
pub fn by_keyboard(window: &Window) -> bool {
    window.last_input_was_keyboard() || window.is_a11y_active()
}

/// Run what opens one, so that it takes the keyboard.
pub fn asked_for(open: impl FnOnce()) {
    ASKED.set(2);
    open();
}

/// A frame is about to be drawn.
pub fn frame() {
    ASKED.set(ASKED.get().saturating_sub(1));
    OPEN.with_borrow_mut(Vec::clear);
}

/// One that's open has where to take the keyboard back to.
pub fn has_way_back() -> bool {
    BACK.with_borrow(|b| !b.is_empty())
}

/// The keyboard is in one.
pub fn inside(window: &Window) -> bool {
    window.context_stack().iter().any(|c| c.contains(CONTEXT))
}

fn go_in(start: &FocusHandle, asked: bool, stays: bool, window: &mut Window, cx: &mut App) {
    // The menu key's press came as the mouse's: a key that does nothing, so
    // the line round what has the keyboard shows again.
    if asked && !window.last_input_was_keyboard() {
        window.dispatch_keystroke(Keystroke { key: "f24".into(), ..Default::default() }, cx);
    }
    // One's own search box may have taken it already.
    if stays && inside(window) {
        return;
    }
    to_first(start, stays, window, cx);
}

fn to_first(start: &FocusHandle, stays: bool, window: &mut Window, cx: &mut App) {
    start.focus(window, cx);
    window.focus_next(cx);
    if stays && !inside(window) {
        start.focus(window, cx);
    }
}

/// To the next stop, or the one before, and round again at the ends.
pub fn step(forward: bool, window: &mut Window, cx: &mut App) {
    let go = |window: &mut Window, cx: &mut App| if forward { window.focus_next(cx) } else { window.focus_prev(cx) };
    go(window, cx);
    // Out of it: on, past all the rest, and in at its other end.
    let left = window.focused(cx);
    while !inside(window) {
        go(window, cx);
        if window.focused(cx) == left {
            break;
        }
    }
}

/// What had the keyboard is gone: back to where it was before that opened,
/// if that's still there. Or only what was in it is gone, and it's still open
/// (another picker in its place): into that, and the way back stays.
pub fn back(window: &mut Window, cx: &mut App) {
    if !by_keyboard(window) {
        return BACK.with_borrow_mut(Vec::clear);
    }
    // An open dialog has taken it by now, if what's gone was in it.
    let taken = window.focused(cx).filter(|_| window.has_active_dialog(cx));
    // GPUI doesn't draw again for focus moved now, and the line wouldn't show.
    window.defer(cx, |window, _| window.refresh());
    let open = OPEN.with_borrow(|o| o.last().and_then(WeakFocusHandle::upgrade));
    while let Some(was) = BACK.with_borrow(|b| b.last().cloned()) {
        if let Some(was) = was.upgrade() {
            was.focus(window, cx);
            if let Some(open) = open.as_ref().filter(|_| drawn(window) && !inside(window)) {
                return to_first(open, true, window, cx);
            }
            if drawn(window) {
                BACK.with_borrow_mut(Vec::pop);
                return;
            }
        }
        BACK.with_borrow_mut(Vec::pop);
    }
    match taken {
        Some(dialog) => dialog.focus(window, cx),
        None => window.blur(cx),
    }
}

/// What has the keyboard is on screen.
pub fn drawn(window: &Window) -> bool {
    window.context_stack().iter().any(|c| c.contains(CONTEXT) || c.contains(crate::app::PART) || c.contains("Input"))
}
