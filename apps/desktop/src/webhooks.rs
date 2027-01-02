//! Incoming webhooks (Discord's Integrations → Webhooks): other services
//! post into a channel through a member's always-on guild-admind, which
//! holds the URL. Made here, the URL shows once, with Copy.

use crate::app::GuildApp;
use crate::says::{Says as _, Words as _};
use crate::theme as t;
use crate::twemoji as tw;
use gpui_kit::component::button::*;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Sizable as _, WindowExt as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use guild_core::button_words::{CANCEL, DONE};
use guild_core::server_words::webhooks as words;
use guild_core::views::{WebhookHostView, WebhookView};
use guild_core::{Aci, ChannelId, ServerId};

/// `{base_url}/api/webhooks/{id}/{token}`.
pub fn url(base_url: &str, id: &str, token: &str) -> String {
    format!("{}/api/webhooks/{id}/{token}", base_url.trim_end_matches('/'))
}

/// A webhook's avatar: its initial on the app color.
pub fn face(name: &str, size: f32) -> Div {
    let initial: String = name.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "?".into());
    div()
        .size(px(size))
        .flex_none()
        .rounded_full()
        .bg(t::accent())
        .flex()
        .items_center()
        .justify_center()
        .text_color(t::on_accent())
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(size * 0.42))
        .words(initial)
}

/// Discord's small "APP" tag beside a webhook's name.
pub fn app_tag() -> Div {
    div().flex_none().px(px(4.)).rounded(px(3.)).bg(t::accent()).text_size(px(10.)).font_weight(FontWeight::BOLD).text_color(t::on_accent()).child(words::WORDS.tag.text())
}

/// The settings list: each webhook, where it posts, who hosts it.
pub fn list(app: &Entity<GuildApp>, sid: &ServerId, hooks: &[WebhookView], cx: &App) -> Div {
    let _ = cx;
    let mut list = div().flex().flex_col().gap_1();
    for (i, w) in hooks.iter().enumerate() {
        let (app, sid, id, name) = (app.clone(), sid.clone(), w.id.clone(), w.name.clone());
        list = list.child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .px_2()
                .py_1p5()
                .rounded(px(4.))
                .hover(|s| s.bg(t::hover_strong()))
                .child(face(&w.name, 32.))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .child(div().flex().items_center().gap_1p5().text_color(t::text_strong()).font_weight(FontWeight::MEDIUM).words_line(&w.name, px(16.)).child(app_tag()))
                        // Core's words, the phone's too.
                        .child(div().text_xs().text_color(t::muted()).words(guild_core::lang::facts([&w.line, &w.made_by]))),
                )
                .child(Button::new(("webhook-delete", i)).small().danger().label(words::WORDS.delete_short.text()).on_click(move |_, w, cx| {
                    // Core's question, the phone's too.
                    let (app, sid, id) = (app.clone(), sid.clone(), id.clone());
                    crate::forms::confirm_asked(w, cx, guild_core::asks::delete_webhook_confirm(&name), None, move |_, cx| {
                        let (sid, id) = (sid.clone(), id.clone());
                        app.update(cx, |a, cx| a.run(cx, move |c| async move { c.delete_webhook(&sid, &id).await }));
                    });
                })),
        );
    }
    if hooks.is_empty() {
        list = list.child(div().py_4().flex().flex_col().items_center().gap_2().text_color(t::muted()).child(tw::icon("webhook", px(36.)).text_color(t::faint())).words(words::WORDS.none.text()));
    }
    list
}

enum Step {
    Editing(Option<String>),
    Creating,
    /// Made: the URL, shown this once.
    Made { url: String, copied: bool },
}

pub struct NewWebhook {
    app: Entity<GuildApp>,
    sid: ServerId,
    name: Entity<InputState>,
    channels: Vec<(ChannelId, String)>,
    hosts: Vec<WebhookHostView>,
    channel: usize,
    host: usize,
    step: Step,
    _sub: Subscription,
}

/// The New Webhook dialog: name, channel, host; then the URL, once.
pub fn open_new(app: Entity<GuildApp>, sid: ServerId, channels: Vec<(ChannelId, String)>, hosts: Vec<WebhookHostView>, window: &mut Window, cx: &mut App) -> Entity<NewWebhook> {
    let name = cx.new(|cx| InputState::new(window, cx).placeholder(words::WORDS.name_hint.text()));
    let form = cx.new(|cx| {
        let sub = cx.subscribe(&name, |_, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                cx.notify()
            }
        });
        NewWebhook { app, sid, name: name.clone(), channels, hosts, channel: 0, host: 0, step: Step::Editing(None), _sub: sub }
    });
    let (f, f2, f3) = (form.clone(), form.clone(), form.clone());
    let submit = crate::forms::Submit::new(move |w, cx| f2.update(cx, |f, cx| f.create(w, cx))).when(move |cx| f3.read(cx).ready(cx));
    let enter = submit.on_enter(&name, window, cx);
    window.open_dialog(cx, move |d, _, cx| {
        let _ = &enter;
        let made = matches!(f.read(cx).step, Step::Made { .. });
        let footer = if made {
            div().flex().justify_end().pt_3().child(Button::new("webhook-done").primary().label(DONE.text()).on_click(|_, w, cx| w.close_dialog(cx)))
        } else {
            div()
                .flex()
                .justify_end()
                .gap_2()
                .pt_3()
                .child(Button::new("webhook-cancel").ghost().label(CANCEL.text()).on_click(|_, w, cx| w.close_dialog(cx)))
                .child(submit.on(Button::new("webhook-create").primary().label(words::WORDS.create.text()), cx))
        };
        d.title(if made { words::WORDS.ready } else { words::WORDS.new }.text()).w(px(500.)).child(f.clone()).footer(footer)
    });
    name.update(cx, |s, cx| s.focus(window, cx));
    form
}

impl NewWebhook {
    fn ready(&self, cx: &App) -> bool {
        matches!(self.step, Step::Editing(_)) && !self.name.read(cx).value().trim().is_empty() && !self.hosts.is_empty() && !self.channels.is_empty()
    }

    pub fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.ready(cx) {
            return;
        }
        let name = self.name.read(cx).value().trim().to_string();
        let (Some((cid, _)), Some(host)) = (self.channels.get(self.channel).cloned(), self.hosts.get(self.host).cloned()) else { return };
        let (c, rt) = {
            let a = self.app.read(cx);
            (a.client.clone(), a.rt.clone())
        };
        let sid = self.sid.clone();
        let aci = Aci(host.aci.clone());
        let h = rt.spawn(async move { c.create_webhook(&sid, &cid, &name, &aci).await });
        self.step = Step::Creating;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let r = h.await;
            let _ = this.update(cx, |f, cx| {
                f.step = match crate::outcome::of(r) {
                    Ok((id, token)) => Step::Made { url: url(&host.base_url, &id, &token), copied: false },
                    Err(why) => Step::Editing(Some(why)),
                };
                cx.notify()
            });
        })
        .detach();
    }

    /// Create Webhook hasn't been pressed yet.
    #[cfg(test)]
    pub fn untouched(&self) -> bool {
        matches!(self.step, Step::Editing(None))
    }

    /// The URL just made (the shots post to it).
    #[allow(dead_code)]
    pub fn debug_url(&self) -> Option<String> {
        match &self.step {
            Step::Made { url, .. } => Some(url.clone()),
            _ => None,
        }
    }

    /// Fill in the name (the shots do).
    #[allow(dead_code)]
    pub fn debug_name(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.name.update(cx, |s, cx| s.set_value(name.to_string(), window, cx));
    }

    fn chips(&self, id: &'static str, items: Vec<String>, picked: usize, cx: &mut Context<Self>, set: fn(&mut Self, usize)) -> Div {
        let mut row = div().flex().flex_wrap().gap_1p5();
        for (i, label) in items.into_iter().enumerate() {
            let on = i == picked;
            row = row.child(
                div()
                    .id((id, i))
                    .px_2p5()
                    .py_1()
                    .rounded(px(14.))
                    .border_1()
                    .border_color(if on { t::accent() } else { t::border() })
                    .when(on, |d| d.bg(t::selected()))
                    .text_sm()
                    .text_color(if on { t::text_strong() } else { t::text() })
                    .cursor_pointer()
                    .hover(|s| s.bg(t::hover_strong()))
                    .child(tw::line(&label, px(16.)))
                    .says_tab(label, on)
                    .on_click(cx.listener(move |f, _, _, cx| {
                        set(f, i);
                        cx.notify()
                    })),
            );
        }
        row
    }
}

#[track_caller]
fn label(text: impl Into<SharedString>) -> Div {
    div().pt_3().pb_1().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(text)
}

impl Render for NewWebhook {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Step::Made { url, copied } = &self.step {
            let (u, copied) = (url.clone(), *copied);
            return div()
                .flex()
                .flex_col()
                .gap_2()
                .child(div().text_sm().text_color(t::text()).words(words::WORDS.ready_note.text()))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().flex_1().min_w(px(0.)).rounded(px(4.)).bg(t::input_bg()).px_2().py_1p5().font_family(crate::theme::MONO).text_xs().text_color(t::text_strong()).words(u.clone()))
                        .child(Button::new("webhook-copy").primary().label(if copied { words::WORDS.copied } else { words::WORDS.copy }.text()).on_click(cx.listener(move |f, _, _, cx| {
                            crate::copied::copy(u.clone(), crate::copied::What::WebhookUrl, cx);
                            if let Step::Made { copied, .. } = &mut f.step {
                                *copied = true;
                            }
                            cx.notify()
                        }))),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .text_xs()
                        .text_color(t::warning())
                        .child(tw::icon("triangle-alert", px(14.)).flex_none())
                        .child(div().flex_1().min_w(px(0.)).words(words::WORDS.once.text())),
                )
                .into_any_element();
        }
        // Core's names: "#general", "Lounge" (webhook_channels).
        let channels = self.channels.iter().map(|(_, n)| n.clone()).collect();
        let hosts: Vec<String> = self.hosts.iter().map(|h| h.name.clone()).collect();
        let host_url = self.hosts.get(self.host).map(|h| h.base_url.clone());
        let mut body = div()
            .flex()
            .flex_col()
            .child(div().text_sm().text_color(t::muted()).words(words::WORDS.about.text()))
            .child(label(words::WORDS.name_heading.text()))
            .child(div().rounded(px(4.)).bg(t::input_bg()).px_2().py_1().child(Input::new(&self.name).aria_label(words::WORDS.name.text()).appearance(false)))
            .child(label(words::WORDS.channel_heading.text()))
            .child(self.chips("webhook-channel", channels, self.channel, cx, |f, i| f.channel = i))
            .child(label(words::WORDS.host_heading.text()));
        if self.hosts.is_empty() {
            body = body.child(div().flex().items_center().gap_2().p_2().rounded(px(6.)).bg(t::sidebar()).text_sm().text_color(t::text()).child(tw::icon("server", px(16.)).flex_none().text_color(t::muted())).child(div().flex_1().min_w(px(0.)).child(words::WORDS.no_hosts.text())));
        } else {
            body = body.child(self.chips("webhook-host", hosts, self.host, cx, |f, i| f.host = i)).children(host_url.map(|u| div().pt_1().text_xs().text_color(t::faint()).words(words::posts_go_to(&u))));
        }
        match &self.step {
            Step::Creating => body = body.child(div().pt_3().text_sm().text_color(t::muted()).words(words::WORDS.creating.text())),
            Step::Editing(Some(err)) => body = body.child(div().pt_3().text_sm().text_color(t::danger()).words(err.clone())),
            _ => {}
        }
        body.into_any_element()
    }
}
