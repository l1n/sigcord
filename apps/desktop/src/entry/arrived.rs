//! A link code from our own phone, large, over whatever is open
//! (docs/design/linking.md, A computer shows the code). Only one core told
//! us of (`Change::LinkCode`): our own, sent to Note to Self, and still
//! good. It goes by itself when it's over.

use super::{button, code, left, line, ringed, steps, title, Kind, Look};
use crate::says::Words as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use guild_core::entry::{arrived, Line, Span};
use std::rc::Rc;
use std::time::Duration;

pub struct Arrived {
    modules: Rc<(usize, Vec<bool>)>,
    until: u64,
    focus: FocusHandle,
    /// What had the keyboard before, and gets it back.
    before: Option<FocusHandle>,
    /// Where it's drawn, once it is.
    window: Option<AnyWindowHandle>,
}

pub struct Over;

impl EventEmitter<Over> for Arrived {}

impl Arrived {
    /// None for what can't be drawn as a code.
    pub fn new(url: &str, until: u64, cx: &mut App) -> Option<Entity<Arrived>> {
        let modules = crate::link::qr_modules(url).ok()?;
        Some(cx.new(|cx| {
            cx.spawn(async move |this, cx| loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let Ok(over) = this.update(cx, |a: &mut Arrived, cx| {
                    cx.notify();
                    a.over().then_some(a.window)
                }) else {
                    break;
                };
                let Some(drawn) = over else { continue };
                let closed = drawn.and_then(|w| w.update(cx, |_, window, cx| this.update(cx, |a, cx| a.close(window, cx))).ok());
                if closed.is_none() {
                    let _ = this.update(cx, |_, cx| cx.emit(Over));
                }
                break;
            })
            .detach();
            Arrived { modules: Rc::new(modules), until, focus: cx.focus_handle(), before: None, window: None }
        }))
    }

    fn over(&self) -> bool {
        guild_core::ids::now_ms() >= self.until
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Unless they've gone on to something else meanwhile.
        if let Some(f) = self.before.take().filter(|_| self.focus.contains_focused(window, cx)) {
            window.focus(&f, cx);
        }
        cx.emit(Over);
    }
}

impl Render for Arrived {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.window.replace(window.window_handle()).is_none() {
            self.before = window.focused(cx);
            window.focus(&self.focus, cx);
        }
        // Over the app, so dark or light as its theme is.
        let look = Look::new(crate::theme::is_dark());
        let a = arrived();
        let quiet = |s: &str, bold| Line(vec![Span { text: s.into(), bold }]);
        let room = crate::app::title_bar::room(window).size;
        let side = (f32::from(room.height) - 190.).clamp(180., 280.);
        // Side by side, or in a narrow window the code above its words.
        let narrow = room.width < px(700.);
        ringed(&look, || {
            let careful = div().debug_selector(|| "code-careful".into()).words_as(&a.careful, line(&quiet(&a.careful, true), 13., 18., &look));
            // In sight without a wheel, however small the window.
            let (first, last) = if narrow { (Some(careful), None) } else { (None, Some(careful)) };
            let words = div()
                .when(!narrow, |d| d.flex_1().min_w(px(240.)))
                .flex()
                .flex_col()
                .gap(px(13.))
                .child(title(&a.title, 24., &look))
                .child(div().words_as(&a.says, line(&quiet(&a.says, false), 15., 21., &look)))
                .child(steps(&a.steps, &look))
                .child(div().flex().child(left(self.until, guild_core::ids::now_ms(), look)))
                .child(div().flex_1())
                .children(last)
                .child(button("code-close", &a.close, Kind::Other, &look, cx.listener(|a, _, window, cx| a.close(window, cx))));
            div()
                .absolute()
                .inset_0()
                .occlude()
                .bg(rgba(0x00000080))
                .flex()
                .items_center()
                .justify_center()
                .p(px(16.))
                .child(
                    div()
                        .id("code-here")
                        .debug_selector(|| "code-here".into())
                        .role(Role::Dialog)
                        .aria_label(a.title.clone())
                        .track_focus(&self.focus)
                        // Its keys are in app/keys.rs.
                        .key_context(crate::popup::CONTEXT)
                        .w(px(740.))
                        .max_w_full()
                        .max_h_full()
                        .overflow_y_scroll()
                        .p(px(24.))
                        .rounded(px(26.))
                        .bg(look.back())
                        .border_1()
                        .border_color(look.rule())
                        .shadow_lg()
                        .child(
                            div()
                                .flex()
                                .when(narrow, |d| d.flex_col())
                                .items_stretch()
                                .gap(px(if narrow { 14. } else { 26. }))
                                .children(first)
                                .child(div().flex().items_center().justify_center().child(code(Some(self.modules.clone()), side, look)))
                                .child(words),
                        ),
                )
        })
    }
}
