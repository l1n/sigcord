//! The lock in a window: drawn instead of the app, which isn't there to be
//! painted, read out, focused, clicked, dropped on or typed in. The keys go
//! no further than here.

use super::{drawn, locked, the, Lock};
use crate::theme as t;
use crate::twemoji as tw;
use gpui_kit::base::{Root, RootPlugin};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use guild_core::app_lock::Do;

/// One to a window, made with it.
pub struct Gate {
    lock: Option<Entity<Lock>>,
    me: WeakEntity<Gate>,
    /// The lock's own buttons have had the keyboard, and what had it before
    /// them: for after.
    had: Option<Option<FocusHandle>>,
    /// What had it as the lock came down. A dialog takes the keyboard from
    /// the box in it as that stops being drawn, so by the time of `had` it
    /// may be the dialog's, and what's typed after would go nowhere.
    before: Option<FocusHandle>,
    locked: bool,
    _subs: Vec<Subscription>,
}

impl Gate {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let lock = the(cx);
        let (win, me) = (window.window_handle(), cx.weak_entity());
        let mut subs = vec![cx.intercept_keystrokes(move |ev, window, cx| {
            if locked() && window.window_handle() == win {
                let _ = me.update(cx, |g, cx| g.key(&ev.keystroke, window, cx));
            }
        })];
        if let Some(l) = &lock {
            subs.push(cx.observe_in(l, window, |g, _, window, cx| g.turned(window, cx)));
        }
        // A window that comes later is kept out of pictures as the rest are.
        cx.defer(|_| super::keep_private());
        Gate { lock, me: cx.weak_entity(), had: None, before: None, locked: locked(), _subs: subs }
    }

    fn turned(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let was = std::mem::replace(&mut self.locked, locked());
        if self.locked && !was {
            // Its picture would go on being drawn, over the lock.
            cx.stop_active_drag(window);
            self.before = window.focused(cx);
        } else if was && !self.locked {
            let had = self.had.take();
            match self.before.take().map(Some).or(had) {
                Some(Some(had)) => window.focus(&had, cx),
                Some(None) => window.blur(cx),
                None => {}
            }
        }
        cx.notify();
    }

    /// Before the keyboard goes to a button of the lock's.
    fn remember(&mut self, window: &Window, cx: &App) {
        self.had.get_or_insert_with(|| window.focused(cx));
    }

    /// Quit and Hide work; Tab and Enter are the lock's; no other key
    /// reaches anything.
    fn key(&mut self, k: &Keystroke, window: &mut Window, cx: &mut Context<Self>) {
        let ours: [Box<dyn Action>; 2] = [Box::new(crate::Quit), Box::new(crate::HideApp)];
        let bound = |a: &Box<dyn Action>| cx.key_bindings().borrow().bindings_for_action(&**a).any(|b| b.match_keystrokes(std::slice::from_ref(k)) == Some(false));
        if ours.iter().any(bound) {
            return;
        }
        match k.key.as_str() {
            "tab" => {
                self.remember(window, cx);
                if k.modifiers.shift {
                    window.focus_prev(cx)
                } else {
                    window.focus_next(cx)
                }
            }
            // The button that has the keyboard hears its own.
            "enter" | "space" if self.had.as_ref().is_some_and(|had| window.focused(cx).is_some_and(|now| Some(&now) != had.as_ref())) => return,
            "enter" => cx.defer(unlock),
            _ => {}
        }
        cx.stop_propagation();
    }
}

/// Where these words are drawn, for a screen reader too: GPUI tells it of no
/// text by itself.
pub(crate) fn said(id: &'static str, words: impl Into<SharedString>) -> Stateful<Div> {
    div().id(id).role(Role::Label).aria_value(words)
}

fn unlock(cx: &mut App) {
    if let Some(l) = the(cx) {
        l.update(cx, |l, cx| l.tell(Do::Unlock, cx));
    }
}

impl Render for Gate {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

impl RootPlugin for Gate {
    fn decorate(&self, surface: AnyElement, root: &Root, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Some(lock) = self.lock.as_ref().filter(|_| locked()) else { return surface };
        let (screen, app) = {
            let l = lock.read(cx);
            (l.view.screen.clone(), l.app.as_ref().and_then(|a| a.upgrade()))
        };
        let Some(screen) = screen else { return surface };
        // On the screen once the frame after this one begins.
        window.on_next_frame(|window, _| window.on_next_frame(|_, _| drawn()));
        // In the app's own window alone; its title bar is ours to draw, and
        // empty now.
        let app = app.filter(|a| a.entity_id() == root.view().entity_id());
        let bar = app.as_ref().map(|_| div().absolute().top_0().left_0().w_full().child(crate::app::title_bar::bare(window).bg(t::chat())));
        let call = app.and_then(|a| {
            let c = a.read(cx).lock_call()?;
            Some(crate::app::locking::call_card(&a, c))
        });
        let me = self.me.clone();
        div()
            .id("app-lock")
            .debug_selector(|| "app-lock".into())
            .relative()
            .size_full()
            .bg(t::chat())
            .text_color(t::text())
            .occlude()
            .capture_any_mouse_down(move |_, window, cx| {
                let _ = me.update(cx, |g, cx| g.remember(window, cx));
            })
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_10()
            .children(bar)
            .children(call)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_3()
                    .child(tw::icon("lock", px(40.)).text_color(t::faint()))
                    .child(said("app-lock-title", screen.title).text_size(px(24.)).font_weight(FontWeight::BOLD).text_color(t::text_strong()).child(screen.title))
                    .child(said("app-lock-line", screen.line.clone()).max_w(px(420.)).text_center().text_color(t::muted()).debug_selector(|| "app-lock-line".into()).child(screen.line))
                    .child(div().pt_2().debug_selector(|| "app-unlock".into()).child(Button::new("app-unlock").primary().label(screen.button).on_click(|_, _, cx| unlock(cx)))),
            )
            .into_any_element()
    }
}
