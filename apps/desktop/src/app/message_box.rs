//! The box a message is typed in: the channel's composer, a thread's, the
//! one a message is edited in, a story's reply and the friend map's. Enter is the box's
//! owner's (it sends or saves; `sends`), Shift+Enter starts a new line, and
//! the box grows with its text, then scrolls. They were one-line inputs:
//! Shift+Enter did nothing, a paste lost its line breaks, and a message of
//! several lines was edited as one ("Enter and new lines" in
//! docs/design/composing.md).

use super::*;
use gpui_kit::component::input::{InputContent, Textarea, TextareaState};

pub(crate) type MessageBox = TextareaState;

/// It grows this tall, then scrolls.
const MAX_ROWS: usize = 12;

pub(crate) fn new(placeholder: &str, window: &mut Window, cx: &mut App) -> Entity<MessageBox> {
    let placeholder = placeholder.to_string();
    cx.new(|cx| TextareaState::new(window, cx).placeholder(placeholder).auto_grow(1, MAX_ROWS).submit_on_enter(true))
}

/// `content` in place of what's in it, to be typed on from the end (a box
/// of several lines puts the caret at the start).
pub(super) fn put(input: &Entity<MessageBox>, content: impl Into<InputContent>, window: &mut Window, cx: &mut App) {
    input.update(cx, |s, cx| {
        s.set_value(content, window, cx);
        let end = s.value().len();
        s.set_selected_range(end..end, cx);
    });
}

/// Whether `ev` is the Enter that sends: not Shift's, nor the one that ends
/// an input method's composition.
pub(crate) fn sends(input: &Entity<MessageBox>, ev: &InputEvent, cx: &App) -> bool {
    matches!(ev, InputEvent::PressEnter { shift: false, .. }) && !input.read(cx).is_composing()
}

/// Around the box: Enter ends here. The box passes it on after saying it
/// was pressed, and a key nobody takes is typed: a send that's held
/// (slowmode) left a line break in the box. With one line it's 32 px high,
/// as the buttons beside it and the one-line fields are, not 36.
pub(crate) fn frame(field: impl IntoElement) -> Div {
    div().w_full().my(px(-2.)).on_action(|_: &Enter, _, _| {}).child(field)
}

/// Borderless, with mention tokens drawn as Discord's pills.
pub(super) fn draw(input: &Entity<MessageBox>) -> Textarea {
    Textarea::new(input).appearance(false).token(|ctx, _, _| rich::token_pill(ctx.token().label().clone(), ctx.is_selected(), ctx.line_height()))
}
