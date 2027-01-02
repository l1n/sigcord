//! The app without a mouse (docs/design/screen-readers.md, The desktop).
//! Tab goes through every control and F6 from part to part of the window;
//! on a control ↑ and ↓ go to the next, Enter and Space press it, Shift+F10
//! opens what a right click does and Esc goes back to the message box. A
//! message is one stop, and its buttons, links and reactions are stops while
//! the keyboard is on it.

use super::keys::{Focus, KeyState, Nav};
use super::*;
use crate::popup;
use gpui_kit::component::WindowExt as _;

/// The key context of each part of the window, for `keys.rs`: a control in
/// one has the keyboard, not nothing.
// Not translated: a name for the program.
pub const CONTEXT: &str = "Part";

/// The parts F6 goes through, in its order. One that isn't drawn is skipped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// A call ringing us.
    Ring,
    Rail,
    Channels,
    Messages,
    /// The message box itself.
    Composer,
    /// The call, or the friend map, in the chat's place.
    Stage,
    /// The members, a thread or what search found.
    Side,
}

const PARTS: [Part; 7] = [Part::Ring, Part::Rail, Part::Channels, Part::Messages, Part::Composer, Part::Stage, Part::Side];

/// A message with the keyboard on it or in it. In a thread's panel too: its
/// first message is in the chat as well.
type Row = (String, u64, bool);

#[derive(Default)]
pub(super) struct ByKeyboard {
    /// Where each part starts; the messages, where they end: the newest is
    /// the one to go to.
    starts: Vec<(Part, FocusHandle)>,
    rows: std::collections::HashMap<Row, FocusHandle>,
    /// The one it's in, as this frame is drawn.
    row: Option<Row>,
    /// And the one it goes back to once what it opened (a menu, a question)
    /// is closed.
    from: Option<Row>,
    lost: Option<Subscription>,
}

/// What a key does here, if `keys.rs` has no other use for it.
pub(super) fn route(k: &Keystroke, st: &KeyState) -> Option<Nav> {
    let m = &k.modifiers;
    let bare = !m.control && !m.alt && !m.platform && !m.function;
    let key = k.key.as_str();
    if key == "f6" && bare {
        return Some(Nav::Part { forward: !m.shift });
    }
    // Tab leaves the message box, unless its list of names or commands has it.
    if key == "tab" && bare && matches!(st.focus, Focus::Composer { popup: false, .. }) {
        return Some(Nav::Leave { forward: !m.shift });
    }
    if st.focus != Focus::Control {
        // From a search box in a popup, on to what it found.
        return (key == "tab" && bare && st.focus == Focus::Field && st.popup).then_some(Nav::Around { forward: !m.shift });
    }
    let popup = st.popup;
    // macOS's own ⌃↩, and the key Windows' keyboards have.
    let menu = (key == "f10" && m.shift && bare) || (key == "menu" && bare) || (st.mac && key == "enter" && m.control && !m.alt && !m.platform && !m.shift);
    match key {
        _ if menu => Some(Nav::Menu),
        "tab" if bare && popup => Some(Nav::Around { forward: !m.shift }),
        "up" | "down" if bare && !m.shift => Some(Nav::Step { forward: key == "down" }),
        "left" | "right" if bare && !m.shift && popup => Some(Nav::Around { forward: key == "right" }),
        "left" | "right" if bare && !m.shift && st.handle => Some(Nav::Widen { right: key == "right" }),
        "left" | "right" if bare && !m.shift => Some(Nav::Leave { forward: key == "right" }),
        // Its own Esc closes a popup, and what's open goes first.
        "escape" if bare && !m.shift && !popup && st.composer && !st.inbox && !st.media => Some(Nav::FocusComposer),
        _ => None,
    }
}

impl GuildApp {
    /// Marks the start of a part (the messages: their end) for F6.
    pub(super) fn part(&mut self, part: Part, cx: &mut Context<Self>) -> Div {
        let at = match self.nav.by_keyboard.starts.iter().find(|(p, _)| *p == part) {
            Some((_, at)) => at.clone(),
            None => {
                let at = cx.focus_handle();
                self.nav.by_keyboard.starts.push((part, at.clone()));
                at
            }
        };
        div().absolute().track_focus(&at)
    }

    /// Before the window's drawn: which message has the keyboard in it.
    pub(super) fn note_keyboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        popup::frame();
        self.nav.by_keyboard.row = self.nav.by_keyboard.rows.iter().find(|(_, h)| h.contains_focused(window, cx)).map(|(k, _)| k.clone());
        if self.nav.by_keyboard.row.is_some() {
            self.nav.by_keyboard.from = self.nav.by_keyboard.row.clone();
        } else if !popup::has_way_back() && !window.has_active_dialog(cx) {
            self.nav.by_keyboard.from = None;
        }
        if self.nav.by_keyboard.rows.len() > 1000 {
            let row = self.nav.by_keyboard.from.clone();
            self.nav.by_keyboard.rows.retain(|k, _| Some(k) == row.as_ref());
        }
        if self.nav.by_keyboard.lost.is_none() {
            self.nav.by_keyboard.lost = Some(cx.on_focus_lost(window, Self::keyboard_lost));
        }
    }

    /// What had the keyboard is gone. A message's own button (Retry, once
    /// it's sent): to the message, or, that gone too, to the box under it.
    fn keyboard_lost(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let row = self.nav.by_keyboard.row.take().filter(|_| popup::by_keyboard(window));
        popup::back(window, cx);
        let Some(row) = row.filter(|_| !popup::drawn(window)) else { return };
        if let Some(at) = self.nav.by_keyboard.rows.get(&row) {
            at.focus(window, cx);
        }
        if !popup::drawn(window) {
            match self.thread.as_ref().filter(|_| row.2) {
                Some(t) => t.composer.clone().update(cx, |s, cx| s.focus(window, cx)),
                None if self.nav.composer_live => self.composer.update(cx, |s, cx| s.focus(window, cx)),
                None => {}
            }
        }
    }

    fn row_key(&self, m: &MessageView) -> Row {
        (m.author.clone(), m.sent_at, self.in_thread.is_some())
    }

    /// Rows made though they may be out of sight (rows.rs): the one with the
    /// keyboard, or that it goes back to, and the next stop either way; the
    /// one being edited; and the one the emoji picker hangs from. (What
    /// plays, and every other menu, isn't its row's but the app's.)
    pub(super) fn kept_rows(&self, held: &[MessageView], in_thread: bool, row_of: impl Fn(usize) -> usize) -> Vec<std::ops::Range<usize>> {
        let mut keep = vec![];
        let at = |author: &str, sent_at: u64| held.iter().position(|m| m.sent_at == sent_at && m.author == author);
        let from = self.nav.by_keyboard.from.as_ref().filter(|r| r.2 == in_thread);
        if let Some(ix) = from.and_then(|r| at(&r.0, r.1)) {
            // (A call's line isn't a stop.)
            let stop = |i: &usize| held[*i].call.is_none();
            let (up, down) = ((0..ix).rev().find(stop).unwrap_or(ix), (ix + 1..held.len()).find(stop).unwrap_or(ix));
            keep.push(row_of(up)..row_of(down) + 1);
        }
        for r in self.editing.iter().map(|e| &e.target).chain(&self.picker_for) {
            if let Some(ix) = at(&r.author.0, r.sent_at) {
                keep.push(row_of(ix)..row_of(ix) + 1);
            }
        }
        keep
    }

    /// In place of a message out of sight, while a screen reader is on: the
    /// same stop, saying the same. Gone to, it's the message (`kept_rows`).
    pub(super) fn message_stand_in(&mut self, ix: usize, m: &MessageView, lead: Pixels, high: Pixels, cx: &mut Context<Self>) -> AnyElement {
        let d = div().id(("msg", ix)).flex_none().mt(lead).h(high);
        if m.call.is_some() {
            return d.into_any_element();
        }
        let handle = self.row_handle(m, cx);
        d.track_focus(&handle).role(Role::ListItem).aria_label(says::message(m)).into_any_element()
    }

    /// The keyboard to a message, made or not, as a screen reader takes it
    /// there.
    #[cfg(test)]
    pub(super) fn debug_keyboard_to(&mut self, m: &MessageView, window: &mut Window, cx: &mut Context<Self>) {
        self.row_handle(m, cx).focus(window, cx);
    }

    fn row_handle(&mut self, m: &MessageView, cx: &mut Context<Self>) -> FocusHandle {
        let key = self.row_key(m);
        self.nav.by_keyboard.rows.entry(key).or_insert_with(|| cx.focus_handle().tab_index(0).tab_stop(true)).clone()
    }

    /// The keyboard is on this message or in it: its buttons show and are
    /// stops.
    pub(super) fn keyboard_in(&self, m: &MessageView) -> bool {
        self.nav.by_keyboard.row.as_ref() == Some(&self.row_key(m))
    }

    /// The whole message as one stop, in core's words.
    pub(super) fn message_stop(&mut self, m: &MessageView, row: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        let handle = self.row_handle(m, cx);
        let said = says::message(m);
        says::meanwhile(says::How::Whole, || row.track_focus(&handle).says_row(Role::ListItem, said))
    }

    pub(super) fn go_part(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let was = window.focused(cx);
        let now = self.part_with_keyboard(window, cx);
        let at = now.and_then(|p| PARTS.iter().position(|q| *q == p));
        for i in 1..=PARTS.len() {
            // From nowhere, the first (or last) there is.
            let n = PARTS.len();
            let to = match (at, forward) {
                (Some(at), true) => (at + i) % n,
                (Some(at), false) => (at + n - i) % n,
                (None, true) => i - 1,
                (None, false) => n - i,
            };
            if self.enter_part(PARTS[to], window, cx) {
                return;
            }
        }
        if let Some(was) = was {
            was.focus(window, cx);
        }
    }

    /// Which part the keyboard is in.
    fn part_with_keyboard(&self, window: &Window, cx: &App) -> Option<Part> {
        if self.nav.composer_live && self.composer.read(cx).focus_handle(cx).is_focused(window) {
            return Some(Part::Composer);
        }
        let stack = window.context_stack();
        let part = stack.iter().rev().find_map(|c| c.get("part").cloned())?;
        PARTS.iter().find(|p| part.as_ref() == p.name()).copied()
    }

    /// To the first stop of a part, or to its newest message. False: it
    /// isn't there, or has none.
    fn enter_part(&mut self, part: Part, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if part == Part::Composer {
            if !self.nav.composer_live {
                return false;
            }
            self.composer.update(cx, |s, cx| s.focus(window, cx));
            return true;
        }
        let Some((_, start)) = self.nav.by_keyboard.starts.iter().find(|(p, _)| *p == part) else { return false };
        start.focus(window, cx);
        // Drawn some other time, not now.
        if self.part_with_keyboard(window, cx) != Some(part) {
            return false;
        }
        if part == Part::Messages {
            window.focus_prev(cx);
            // From a button of the newest, if it had the keyboard, to it.
            let row = self.nav.by_keyboard.rows.values().find(|h| h.contains_focused(window, cx)).cloned();
            if let Some(row) = row {
                row.focus(window, cx);
            }
        } else {
            window.focus_next(cx);
        }
        self.part_with_keyboard(window, cx) == Some(part)
    }

    /// ↑ and ↓: to the next control, and from a message to the next one,
    /// not to its buttons.
    pub(super) fn step_control(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        if popup::inside(window) {
            return popup::step(forward, window, cx);
        }
        let row = self.nav.by_keyboard.rows.values().find(|h| h.contains_focused(window, cx)).cloned();
        let was = window.focused(cx);
        loop {
            if forward { window.focus_next(cx) } else { window.focus_prev(cx) }
            let now = window.focused(cx);
            let still_in = row.as_ref().is_some_and(|r| r.contains_focused(window, cx) && !r.is_focused(window));
            if !still_in || now == was {
                break;
            }
        }
    }

    /// What a right click on the focused control opens.
    pub(super) fn menu_by_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = says::focused_at(window, cx) else { return };
        // A message can be taller than the window.
        let at = at.intersect(&Bounds { origin: point(px(0.), px(0.)), size: window.viewport_size() });
        let position = point(at.left() + (at.size.width / 2.).min(px(120.)), at.center().y);
        window.defer(cx, move |window, cx| {
            popup::asked_for(|| {
                let button = MouseButton::Right;
                window.dispatch_event(PlatformInput::MouseDown(MouseDownEvent { button, position, click_count: 1, ..Default::default() }), cx);
                window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { button, position, click_count: 1, ..Default::default() }), cx);
            });
        });
    }
}

impl Part {
    pub(super) fn name(self) -> &'static str {
        match self {
            Part::Ring => "ring",
            Part::Rail => "rail",
            Part::Channels => "channels",
            Part::Messages => "messages",
            Part::Composer => "composer",
            Part::Stage => "stage",
            Part::Side => "side",
        }
    }

    /// The key context of what's drawn as this part.
    pub(super) fn context(self) -> KeyContext {
        let mut c = KeyContext::default();
        c.add(CONTEXT);
        c.set("part", self.name());
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // gpui's glob exports its own.
    use core::prelude::v1::test;

    /// A control has the keyboard, in the main window.
    const ON: KeyState = KeyState { mac: true, focus: Focus::Control, reply: false, dialog: false, inbox: false, media: false, composer: true, call: false, ringing: false, picker: false, thread: false, popup: false, handle: false };

    fn on(key: &'static str, st: KeyState) -> Option<Nav> {
        route(&Keystroke::parse(key).unwrap(), &st)
    }

    #[test]
    fn keys_on_a_control() {
        let st = ON;
        assert_eq!(on("down", st), Some(Nav::Step { forward: true }));
        assert_eq!(on("up", st), Some(Nav::Step { forward: false }));
        assert_eq!(on("right", st), Some(Nav::Leave { forward: true }));
        let handle = KeyState { handle: true, ..st };
        assert_eq!((on("left", handle), on("right", handle)), (Some(Nav::Widen { right: false }), Some(Nav::Widen { right: true })));
        assert_eq!(on("down", handle), Some(Nav::Step { forward: true }), "on from it");
        assert_eq!(on("escape", st), Some(Nav::FocusComposer));
        assert_eq!(on("escape", KeyState { composer: false, ..st }), None, "nowhere to go back to");
        assert_eq!(on("escape", KeyState { inbox: true, ..st }), None, "that closes first");
        assert_eq!(on("enter", st), None, "GPUI's own: a press");
        for (key, mac) in [("shift-f10", true), ("shift-f10", false), ("menu", false), ("ctrl-enter", true)] {
            assert_eq!(on(key, KeyState { mac, ..st }), Some(Nav::Menu), "{key}");
        }
        assert_eq!(on("ctrl-enter", KeyState { mac: false, ..st }), None);
        for m in ["cmd-down", "alt-up", "ctrl-right"] {
            assert_eq!(on(m, st), None, "{m} isn't ours");
        }
    }

    #[test]
    fn keys_in_a_popup_stay_there() {
        let st = KeyState { popup: true, ..ON };
        assert_eq!(on("tab", st), Some(Nav::Around { forward: true }));
        assert_eq!(on("shift-tab", st), Some(Nav::Around { forward: false }));
        assert_eq!(on("left", st), Some(Nav::Around { forward: false }));
        assert_eq!(on("escape", st), None, "its own closes it");
        let search = KeyState { focus: Focus::Field, ..st };
        assert_eq!(on("tab", search), Some(Nav::Around { forward: true }));
        assert_eq!(on("left", search), None, "the caret's");
    }

    #[test]
    fn f6_works_from_anywhere() {
        for focus in [Focus::Nothing, Focus::Field, Focus::Control, Focus::Composer { empty: false, popup: false }] {
            let st = KeyState { focus, ..ON };
            assert_eq!(on("f6", st), Some(Nav::Part { forward: true }), "{focus:?}");
            assert_eq!(on("shift-f6", st), Some(Nav::Part { forward: false }), "{focus:?}");
        }
    }
}
