//! Bots' forms (Discord's modals). A bot opens one in answer to a command
//! or a button; it shows here as a dialog of text boxes, and the answers go
//! sealed to the bot. Closing it any way but Submit puts it away.

use super::*;
use gpui_kit::component::input::{Input, InputEvent, Textarea, TextareaState};
use gpui_kit::component::button::*;
use gpui_kit::component::WindowExt as _;
use guild_core::modal::ModalField;
use guild_core::views::ModalView;
use std::collections::BTreeMap;

/// A box's longest answer when the bot sets none: core's, which it checks.
const MAX_VALUE: u32 = guild_core::modal::MAX_VALUE as u32;

enum Field {
    Line(Entity<InputState>),
    Para(Entity<TextareaState>),
}

impl Field {
    fn text(&self, cx: &App) -> String {
        match self {
            Field::Line(e) => e.read(cx).value().to_string(),
            Field::Para(e) => e.read(cx).value().to_string(),
        }
    }
}

pub struct BotForm {
    view: ModalView,
    fields: Vec<Field>,
    error: Option<String>,
    sending: bool,
    /// Submitted (or put away): nothing to do when it closes.
    answered: bool,
    client: Client,
    rt: Rt,
    _subs: Vec<Subscription>,
}

impl Drop for BotForm {
    /// Closed without Submit: tell core so it stops waiting.
    fn drop(&mut self) {
        if !self.answered {
            let (c, id) = (self.client.clone(), self.view.id.clone());
            self.rt.spawn(async move { c.submit_modal(&id, None).await });
        }
    }
}

/// What a box says about its length: "12/4000" (only with a limit).
pub(super) fn count_text(field: &ModalField, len: usize) -> Option<(String, bool)> {
    (field.max > 0).then(|| (format!("{len}/{}", field.max), len > field.max as usize))
}

impl BotForm {
    fn new(view: ModalView, client: Client, rt: Rt, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut fields = vec![];
        let mut subs = vec![];
        for f in &view.fields {
            let placeholder = f.placeholder.clone();
            if f.long {
                let e = cx.new(|cx| TextareaState::new(window, cx).placeholder(placeholder).auto_grow(3, 8));
                subs.push(cx.subscribe_in(&e, window, |_, _, _: &InputEvent, _, cx| cx.notify()));
                fields.push(Field::Para(e));
            } else {
                let e = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
                subs.push(cx.subscribe_in(&e, window, |_, _, _: &InputEvent, _, cx| cx.notify()));
                fields.push(Field::Line(e));
            }
        }
        BotForm { view, fields, error: None, sending: false, answered: false, client, rt, _subs: subs }
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sending {
            return;
        }
        let values: BTreeMap<String, String> = self.view.fields.iter().zip(&self.fields).map(|(f, b)| (f.id.clone(), b.text(cx).trim().to_string())).collect();
        let (c, id) = (self.client.clone(), self.view.id.clone());
        let h = self.rt.spawn(async move { c.submit_modal(&id, Some(values)).await });
        self.sending = true;
        self.error = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let r = h.await;
            let _ = this.update_in(cx, |f, window, cx| {
                f.sending = false;
                match r {
                    Ok(Ok(())) => {
                        f.answered = true;
                        window.close_dialog(cx);
                    }
                    Ok(Err(guild_core::ClientError::Invalid(why))) => f.error = Some(sentence(&why)),
                    Ok(Err(e)) => f.error = Some(sentence(&e.to_string())),
                    Err(e) => f.error = Some(sentence(&e.to_string())),
                }
                cx.notify()
            });
        })
        .detach();
    }

    /// Fill box `n` (the shots do).
    #[allow(dead_code)]
    pub fn debug_fill(&mut self, n: usize, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        match self.fields.get(n) {
            Some(Field::Line(e)) => e.update(cx, |s, cx| s.set_value(text.to_string(), window, cx)),
            Some(Field::Para(e)) => e.update(cx, |s, cx| s.set_value(text.to_string(), window, cx)),
            None => {}
        }
        cx.notify();
    }
    #[allow(dead_code)]
    pub fn debug_submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.submit(window, cx);
    }
}

#[cfg(test)]
impl BotForm {
    /// Its first box, if that's a one-line one.
    pub(super) fn first_line(&self) -> Option<Entity<InputState>> {
        match self.fields.first() {
            Some(Field::Line(e)) => Some(e.clone()),
            _ => None,
        }
    }
    pub(super) fn error_text(&self) -> Option<String> {
        self.error.clone()
    }
}

/// Core's reasons are lower-case fragments; show them as a sentence.
fn sentence(s: &str) -> String {
    let mut c = s.chars();
    let mut out: String = c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default();
    if !out.ends_with(['.', '!', '?']) {
        out.push('.');
    }
    out
}

impl Render for BotForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = div().flex().flex_col().gap_4().w_full();
        body = body.child(
            div()
                .flex()
                .items_start()
                .gap_2()
                .px_3()
                .py_2()
                .rounded(px(6.))
                .bg(t::sidebar())
                .child(div().pt(px(2.)).child(tw::icon("shield-alert", px(16.)).text_color(t::warning())))
                .child(div().flex_1().min_w(px(0.)).text_sm().text_color(t::text()).child(SharedString::from(format!(
                    "From {}, a bot in {}. Never give a form your Signal PIN or a password.",
                    self.view.bot_name, self.view.server_name
                )))),
        );
        for (i, (f, b)) in self.view.fields.iter().zip(&self.fields).enumerate() {
            let len = b.text(cx).chars().count();
            let count = count_text(f, len).or_else(|| (len > MAX_VALUE as usize).then(|| (format!("{len}/{MAX_VALUE}"), true)));
            let input: AnyElement = match b {
                Field::Line(e) => Input::new(e).into_any_element(),
                Field::Para(e) => Textarea::new(e).into_any_element(),
            };
            body = body.child(
                div()
                    .id(("form-field", i))
                    .flex()
                    .flex_col()
                    .gap_1p5()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(t::muted())
                            .child(SharedString::from(f.label.to_uppercase()))
                            .when(f.required, |d| d.child(div().text_color(t::danger()).child("*"))),
                    )
                    .child(input)
                    .children(count.map(|(text, over)| div().flex().justify_end().text_xs().text_color(if over { t::danger() } else { t::faint() }).child(SharedString::from(text)))),
            );
        }
        if let Some(e) = &self.error {
            body = body.child(div().text_sm().text_color(t::danger()).child(SharedString::from(e.clone())));
        }
        body
    }
}

impl GuildApp {
    /// Bring the client's form requests in: open each as it comes, and any
    /// already waiting.
    pub(super) fn watch_forms(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<ModalView>();
        for m in self.client.modals() {
            let _ = tx.send(m);
        }
        let mut sub = self.client.modal_requests();
        self.rt.spawn(async move {
            loop {
                match sub.recv().await {
                    Ok(m) => {
                        if tx.send(m).is_err() {
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                }
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            while let Some(m) = rx.recv().await {
                if this.update_in(cx, |app, window, cx| app.open_form(m, window, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// Show a bot's form.
    pub(super) fn open_form(&mut self, view: ModalView, window: &mut Window, cx: &mut Context<Self>) -> Entity<BotForm> {
        let title = view.title.clone();
        let (client, rt) = (self.client.clone(), self.rt.clone());
        let form = cx.new(|cx| BotForm::new(view, client, rt, window, cx));
        self.last_form = Some(form.downgrade());
        let (f, f3, f4) = (form.clone(), form.clone(), form.clone());
        let submit = crate::forms::Submit::new(move |w, cx| f3.update(cx, |f, cx| f.submit(w, cx))).when(move |cx| !f4.read(cx).sending);
        // Enter submits a form of one short box.
        let only = match &form.read(cx).fields[..] {
            [Field::Line(e)] => Some(e.clone()),
            _ => None,
        };
        let enter = only.map(|e| submit.on_enter(&e, window, cx));
        window.open_dialog(cx, move |d, _, cx| {
            let _ = &enter;
            let sending = f.read(cx).sending;
            let f2 = f.clone();
            d.title(SharedString::from(title.clone())).w(px(480.)).child(f.clone()).footer(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .pt_3()
                    .child(Button::new("form-cancel").ghost().label("Cancel").on_click(move |_, w, cx| {
                        // Put away now; the dialog closing would too.
                        f2.update(cx, |f, _| f.answered = true);
                        let (c, id, rt) = { let f = f2.read(cx); (f.client.clone(), f.view.id.clone(), f.rt.clone()) };
                        rt.spawn(async move { c.submit_modal(&id, None).await });
                        w.close_dialog(cx)
                    }))
                    .child(submit.on(Button::new("form-submit").primary().label(if sending { "Sending…" } else { "Submit" }), cx)),
            )
        });
        form
    }

    /// How many forms wait for us (the shots check).
    #[allow(dead_code)]
    pub fn debug_forms_waiting(&self) -> usize {
        self.client.modals().len()
    }
    /// The form shown last, if it's still open (the shots fill it in).
    #[allow(dead_code)]
    pub fn debug_last_form(&self) -> Option<Entity<BotForm>> {
        self.last_form.as_ref().and_then(|f| f.upgrade())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn counts_only_with_a_limit() {
        let f = |max| ModalField { id: "a".into(), label: "A".into(), max, ..Default::default() };
        assert_eq!(count_text(&f(0), 12), None);
        assert_eq!(count_text(&f(10), 12), Some(("12/10".into(), true)));
        assert_eq!(count_text(&f(100), 12), Some(("12/100".into(), false)));
        assert_eq!(sentence("what is required"), "What is required.");
    }
}
