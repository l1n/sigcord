//! Verify, for a message held up by Signal's spam check (see DESIGN.md,
//! Spam checks). Signal's captcha opens in the default browser, as Signal
//! Desktop's does; its last step is a `signalcaptcha://` link, which is
//! pasted here. sigcord doesn't claim that scheme: Signal Desktop does,
//! and while two apps declare it, macOS may hand Signal Desktop's own
//! answers to the wrong one.
//!
//! The demo never opens Signal's page: its check is a box in the dialog.

use super::*;
use gpui_kit::component::button::*;
use gpui_kit::component::{Disableable as _, WindowExt as _};
use guild_core::challenge::{answered, not_verified, parse_captcha, Challenge, CAPTCHA_URL, DEMO_ANSWER, NOT_ASKING, NOT_NOW, VERIFY_TEXT, VERIFY_TITLE};
use guild_core::tr;

pub struct VerifyView {
    client: Client,
    rt: Rt,
    demo: bool,
    challenge: Option<Challenge>,
    paste: Entity<InputState>,
    /// Signal's page was opened in the browser.
    opened: bool,
    busy: bool,
    /// After an answer: what happened, and whether it went wrong.
    status: Option<(String, bool)>,
}

impl VerifyView {
    fn new(client: Client, rt: Rt, demo: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let paste = cx.new(|cx| InputState::new(window, cx).placeholder("signalcaptcha://…"));
        cx.observe(&paste, |_, _, cx| cx.notify()).detach();
        let challenge = client.challenge();
        VerifyView { client, rt, demo, challenge, paste, opened: false, busy: false, status: None }
    }

    /// Signal's page, in the browser.
    fn open_page(&mut self, cx: &mut Context<Self>) {
        if self.demo {
            return;
        }
        cx.open_url(CAPTCHA_URL);
        self.opened = true;
        cx.notify();
    }

    fn answer(&mut self, link: String, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(ch) = self.challenge.clone().or_else(|| self.client.challenge()) else {
            self.status = Some((NOT_ASKING.text().into(), true));
            cx.notify();
            return;
        };
        if parse_captcha(&link).is_none() {
            self.status = Some((tr!("That isn't the check's answer: it's the signalcaptcha:// link the page opens at the end.").into(), true));
            cx.notify();
            return;
        }
        self.busy = true;
        self.status = None;
        cx.notify();
        let client = self.client.clone();
        let h = self.rt.spawn(async move { client.answer_challenge(&ch.token, &link).await });
        cx.spawn(async move |this, cx| {
            let r = crate::outcome::of(h.await);
            let _ = this.update(cx, |v, cx| {
                v.busy = false;
                if r.is_ok() {
                    v.challenge = None;
                }
                // Core's words, the phone's too.
                v.status = Some(match r {
                    Ok(n) => (answered(n), false),
                    Err(e) => (not_verified(&e), true),
                });
                cx.notify();
            });
        })
        .detach();
    }

    /// The pasted link can go: its Submit isn't disabled.
    fn ready(&self, cx: &App) -> bool {
        !self.busy && !self.paste.read(cx).value().trim().is_empty()
    }

    /// Submit, and Enter in the box.
    fn submit(&mut self, cx: &mut Context<Self>) {
        let link = self.paste.read(cx).value().trim().to_string();
        self.answer(link, cx);
    }

    fn done(&self) -> bool {
        self.status.as_ref().is_some_and(|(_, err)| !err)
    }
}

impl Render for VerifyView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let para = |s: &'static str| div().text_sm().text_color(t::text()).words(s);
        let mut body = div().flex().flex_col().gap_3();
        let status = self.status.clone().map(|(text, err)| {
            div().id("verify-status").text_sm().text_color(if err { t::danger_text() } else { t::green() }).words(text)
        });
        if self.done() {
            return body.children(status).into_any_element();
        }
        body = body.child(para(VERIFY_TEXT.text()));
        if self.demo {
            let human = tr!("I'm human", in "a box to tick, in the demo's made-up check");
            // A made-up check: on real Signal, Signal's captcha opens in the browser.
            let check = div()
                .id("verify-demo-check")
                .flex()
                .items_center()
                .gap_3()
                .p_3()
                .rounded(px(8.))
                .border_1()
                .border_color(t::border())
                .bg(t::hover())
                .cursor_pointer()
                .hover(|s| s.bg(t::hover_strong()))
                .child(div().size(px(20.)).rounded(px(4.)).border_2().border_color(t::muted()))
                .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).child(human))
                .child(div().flex_1())
                .child(div().text_xs().text_color(t::faint()).child(tr!("demo check", in "on the demo's made-up check")))
                .says(human)
                .on_click(cx.listener(|v, _, _, cx| v.answer(DEMO_ANSWER.into(), cx)));
            body = body.child(check).child(div().text_xs().text_color(t::faint()).words(
                tr!("The demo makes this check up and sends nothing anywhere. On real Signal, Signal's captcha opens in your browser."),
            ));
        } else {
            body = body
                .child(
                    div().flex().items_center().gap_2().child(
                        Button::new("verify-open")
                            .primary()
                            .label(if self.opened { tr!("Open the Check Again", in "a button: Signal's, that you're human, in the browser") } else { tr!("Open Signal's Check", in "a button: that you're human, in the browser") })
                            .disabled(self.busy)
                            .on_click(cx.listener(|v, _, _, cx| v.open_page(cx))),
                    ),
                )
                .child(div().id("verify-help").text_xs().text_color(t::muted()).words(
                    // For translators: "Open Signal" is a link on Signal's own page, which is in English, and Copy Link the browser's.
                    tr!("After solving it, right-click the “Open Signal” link on the page, choose Copy Link, and paste it here (if your browser offers to open Signal, cancel):"),
                ))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(div().flex_1().min_w(px(0.)).child(Input::new(&self.paste).aria_label(tr!("The copied link", in "a box to paste it in: Signal's check that you're human"))))
                        .child(Button::new("verify-submit").label(tr!("Submit", in "a button: sends the answer of Signal's check that you're human")).disabled(!self.ready(cx)).on_click(cx.listener(|v, _, _, cx| v.submit(cx)))),
                );
        }
        body.when(self.busy, |d| d.child(div().flex().items_center().gap_2().text_sm().text_color(t::muted()).child(crate::invites::spinner()).words(tr!("Checking with Signal…"))))
            .children(status)
            .into_any_element()
    }
}

impl GuildApp {
    /// Verify, from a message the spam check held up.
    pub(super) fn open_verify(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let demo = self.call.capture == super::Capture::MadeUp;
        self.open_verify_as(demo, window, cx);
    }

    fn open_verify_as(&mut self, demo: bool, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.new(|cx| VerifyView::new(self.client.clone(), self.rt.clone(), demo, window, cx));
        let (v, v2) = (view.clone(), view.clone());
        let submit = crate::forms::Submit::new(move |_, cx| v.update(cx, |v, cx| v.submit(cx))).when(move |cx| v2.read(cx).ready(cx));
        let paste = view.read(cx).paste.clone();
        let enter = submit.on_enter(&paste, window, cx);
        window.open_dialog(cx, move |d, _, cx| {
            let _ = &enter;
            let done = view.read(cx).done();
            let close = if done { Button::new("verify-close").primary().label(guild_core::button_words::DONE.text()) } else { Button::new("verify-close").ghost().label(NOT_NOW.text()) };
            d.title(VERIFY_TITLE.text())
                .w(px(460.))
                .child(view.clone())
                .footer(div().flex().justify_end().pt_3().child(close.on_click(|_, w, cx| w.close_dialog(cx))))
        });
    }

    /// The screenshots: Verify, as if pressed.
    #[cfg(feature = "screenshot")]
    pub fn debug_open_verify(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_verify(window, cx);
    }

    /// The screenshots: the dialog as it is on real Signal (nothing is
    /// pressed, so no browser opens).
    #[cfg(feature = "screenshot")]
    pub fn debug_open_verify_as_signal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_verify_as(false, window, cx);
    }
}
