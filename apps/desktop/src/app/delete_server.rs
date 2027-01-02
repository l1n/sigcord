//! Delete Server, the owner's alone, as in Discord: the last item of
//! Server Settings' sidebar, in red (settings.rs), then core's question
//! (`asks::delete_server_confirm`, the phone's too) with the server's
//! name to type before its red button works (`asks::typed_matches`).
//! Core deletes it (`Client::delete_server`); the server leaves the list
//! and `on_changes` takes us Home. See DESIGN.md, Deleting a server.

use super::*;
use std::cell::Cell;
use std::rc::Rc;

/// A type-to-confirm question that's open: its box, whether the last press
/// found the wrong words, and the press itself (for the tests and shots).
#[derive(Clone)]
#[allow(dead_code)] // read only by the tests and the shots
pub(crate) struct TypedAsk {
    pub input: Entity<InputState>,
    pub wrong: Rc<Cell<bool>>,
    pub press: Rc<dyn Fn(&mut Window, &mut App)>,
}

impl GuildApp {
    /// Delete Server, after its question, for the open server.
    pub(crate) fn confirm_delete_server(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<TypedAsk> {
        let sid = self.server_id()?;
        let ask = guild_core::asks::delete_server_confirm(&self.server_name());
        let app = cx.entity();
        Some(type_to_confirm(window, cx, ask, move |_, cx| {
            let sid = sid.clone();
            app.update(cx, |a, cx| a.run(cx, move |c| async move { c.delete_server(&sid).await }));
        }))
    }
}

/// Core's question whose red button works only once its `expect` is
/// typed: pressed with anything else, it stays open with `wrong` under
/// the box. `on_ok` runs once it's right, and it closes.
pub(crate) fn type_to_confirm(window: &mut Window, cx: &mut App, ask: guild_core::asks::TypeToConfirm, on_ok: impl Fn(&mut Window, &mut App) + 'static) -> TypedAsk {
    use gpui_kit::component::button::*;
    use gpui_kit::component::WindowExt as _;
    let input = cx.new(|cx| InputState::new(window, cx));
    let wrong = Rc::new(Cell::new(false));
    let press: Rc<dyn Fn(&mut Window, &mut App)> = {
        let (input, wrong, expect) = (input.clone(), wrong.clone(), ask.expect.clone());
        Rc::new(move |w, cx| {
            if guild_core::asks::typed_matches(&expect, &input.read(cx).value()) {
                on_ok(w, cx);
                w.close_dialog(cx);
            } else {
                wrong.set(true);
                w.refresh();
            }
        })
    };
    let (i, bad, go) = (input.clone(), wrong.clone(), press.clone());
    window.open_dialog(cx, move |d, _, _| {
        let go = go.clone();
        d.title(SharedString::from(ask.title.clone()))
            .w(px(440.))
            .child(div().text_color(t::text()).words(ask.body.clone()))
            .child(div().pt_4().pb_1().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(guild_core::lang::capitals(&ask.label).into_owned()))
            .child(Input::new(&i).aria_label(ask.label.clone()))
            .children(bad.get().then(|| div().pt_1().text_xs().text_color(t::danger_text()).words(ask.wrong.clone())))
            .footer(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .pt_3()
                    .child(Button::new("cancel").ghost().label(guild_core::button_words::CANCEL.text()).on_click(|_, w, cx| w.close_dialog(cx)))
                    .child(
                        Button::new("ok")
                            .with_variant(if ask.danger { ButtonVariant::Danger } else { ButtonVariant::Primary })
                            .label(SharedString::from(ask.action.clone()))
                            .on_click(move |_, w, cx| go(w, cx)),
                    ),
            )
    });
    TypedAsk { input, wrong, press }
}
