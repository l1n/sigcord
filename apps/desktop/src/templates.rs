//! Server templates: the settings page that copies or saves one, and
//! "Create from template" in the add-server flow (paste or open a file,
//! name it, create; every channel's Signal group is made one by one).

use crate::app::GuildApp;
use crate::media;
use crate::theme as t;
use crate::twemoji as tw;
use gpui_kit::component::button::*;
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::{Disableable as _, WindowExt as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use guild_core::template::Template;
use std::time::{Duration, Instant};

/// A file name for a server's template.
pub fn file_name(server: &str) -> String {
    let base: String = server.chars().map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
    let base = base.split('-').filter(|s| !s.is_empty()).collect::<Vec<_>>().join("-");
    format!("{}-template.json", if base.is_empty() { "server" } else { &base })
}

enum Step {
    Editing,
    /// Making the Signal groups: since when, and how many.
    Creating(Instant, usize),
    Failed(String),
}

pub struct TemplateForm {
    app: Entity<GuildApp>,
    json: Entity<TextareaState>,
    name: Entity<InputState>,
    parsed: Option<Result<Template, String>>,
    step: Step,
    _subs: Vec<Subscription>,
}

impl TemplateForm {
    fn reparse(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.json.read(cx).value().trim().to_string();
        let before = self.parsed.as_ref().and_then(|p| p.as_ref().ok()).map(|t| t.name.clone());
        self.parsed = (!text.is_empty()).then(|| Template::parse(&text));
        // The name follows the template's until it's edited.
        if let Some(Ok(t)) = &self.parsed {
            let typed = self.name.read(cx).value().trim().to_string();
            if typed.is_empty() || before.as_deref() == Some(typed.as_str()) {
                let n = t.name.clone();
                self.name.update(cx, |s, cx| s.set_value(n, window, cx));
            }
        }
        cx.notify();
    }

    fn open_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = crate::dialogs::choose(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("Open Template".into()) }, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let text = std::fs::read_to_string(&path).map_err(|e| format!("Couldn't read {}: {e}", path.display()));
            let _ = this.update_in(cx, |f, w, cx| match text {
                Ok(text) => {
                    f.json.update(cx, |s, cx| s.set_value(text, w, cx));
                    f.reparse(w, cx);
                }
                Err(e) => {
                    f.parsed = Some(Err(e));
                    cx.notify()
                }
            });
        })
        .detach();
    }

    pub fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Ok(t)) = &self.parsed else { return };
        let channels = t.channels.len().max(1);
        let json = self.json.read(cx).value().to_string();
        let name = self.name.read(cx).value().trim().to_string();
        self.step = Step::Creating(Instant::now(), channels);
        let h = self.app.update(cx, |a, _| {
            let c = a.client.clone();
            a.rt.spawn(async move { c.create_server_from_template(&json, Some(&name)).await })
        });
        // Tick the elapsed time while Signal makes the groups.
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            let going = this.update(cx, |f, cx| {
                cx.notify();
                matches!(f.step, Step::Creating(..))
            });
            if !matches!(going, Ok(true)) {
                break;
            }
        })
        .detach();
        let app = self.app.clone();
        cx.spawn_in(window, async move |this, cx| {
            let res = h.await;
            let _ = this.update_in(cx, |f, w, cx| match res {
                Ok(Ok(sid)) => {
                    w.close_dialog(cx);
                    app.update(cx, |a, cx| a.select_server(sid.0, cx));
                }
                Ok(Err(e)) => {
                    f.step = Step::Failed(e.to_string());
                    cx.notify()
                }
                Err(e) => {
                    f.step = Step::Failed(e.to_string());
                    cx.notify()
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// Name the new server (the shots do; people type it).
    #[allow(dead_code)]
    pub fn set_name(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let name = name.to_string();
        self.name.update(cx, |s, cx| s.set_value(name, window, cx));
        cx.notify();
    }

    /// Show the progress line as if creating (the mock is too quick to
    /// catch it otherwise).
    #[allow(dead_code)]
    pub fn debug_creating(&mut self, cx: &mut Context<Self>) {
        let n = self.parsed.as_ref().and_then(|p| p.as_ref().ok()).map(|t| t.channels.len().max(1)).unwrap_or(1);
        self.step = Step::Creating(Instant::now() - Duration::from_secs(4), n);
        cx.notify();
    }

    fn ready(&self) -> bool {
        matches!(self.parsed, Some(Ok(_))) && !matches!(self.step, Step::Creating(..))
    }
}

impl Render for TemplateForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let label = |s: &'static str| div().pt_3().pb_1().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).child(s);
        let parsed: AnyElement = match &self.parsed {
            None => div().pt_1().text_xs().text_color(t::faint()).child("Paste a template someone shared, or open a .json file.").into_any_element(),
            Some(Err(e)) => div().pt_1().text_xs().text_color(t::danger_text()).child(SharedString::from(e.clone())).into_any_element(),
            Some(Ok(t)) => div()
                .pt_1()
                .flex()
                .items_center()
                .gap_1p5()
                .text_xs()
                .text_color(t::green())
                .child(tw::icon("circle-check", px(12.)).text_color(t::green()))
                .child(SharedString::from(format!("{} — {}", t.name, t.summary())))
                .into_any_element(),
        };
        let progress: Option<AnyElement> = match &self.step {
            Step::Editing => None,
            Step::Creating(since, n) => {
                let secs = since.elapsed().as_secs();
                Some(
                    div()
                        .mt_3()
                        .p_3()
                        .rounded(px(6.))
                        .bg(t::sidebar())
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(tw::icon("loader", px(18.)).text_color(t::link()))
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .child(div().text_sm().text_color(t::text_strong()).child(SharedString::from(format!("Creating {n} Signal group{} for the channels…", if *n == 1 { "" } else { "s" }))))
                                .child(div().text_xs().text_color(t::muted()).child(SharedString::from(format!("Each channel is its own Signal group, made one at a time. {secs}s so far.")))),
                        )
                        .into_any_element(),
                )
            }
            Step::Failed(e) => Some(div().mt_3().text_sm().text_color(t::danger_text()).child(SharedString::from(format!("Couldn't create the server: {e}"))).into_any_element()),
        };
        div()
            .flex()
            .flex_col()
            .child(div().text_sm().text_color(t::muted()).child("A template brings channels, categories, roles, permissions, AutoMod and rules. Not members, messages or emoji."))
            .child(
                div()
                    .pt_3()
                    .pb_1()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).child("TEMPLATE"))
                    .child(Button::new("open-template").ghost().label("Open File…").on_click(cx.listener(|f, _, w, cx| f.open_file(w, cx)))),
            )
            .child(div().h(px(150.)).child(Textarea::new(&self.json).h_full()))
            .child(parsed)
            .child(label("SERVER NAME"))
            .child(Input::new(&self.name))
            .children(progress)
    }
}

/// "Create from template", from the add-server flow.
pub fn open_from_template(app: Entity<GuildApp>, json: Option<String>, window: &mut Window, cx: &mut App) -> Entity<TemplateForm> {
    let area = cx.new(|cx| {
        let mut s = TextareaState::new(window, cx).placeholder("{ \"template\": 1, \"name\": … }");
        if let Some(j) = &json {
            s.set_value(j.clone(), window, cx);
        }
        s
    });
    let name = cx.new(|cx| InputState::new(window, cx).placeholder("Server name"));
    let form = cx.new(|cx| {
        let sub = cx.subscribe_in(&area, window, |f: &mut TemplateForm, _, ev: &InputEvent, w, cx| {
            if let InputEvent::Change = ev {
                f.reparse(w, cx);
            }
        });
        TemplateForm { app, json: area.clone(), name, parsed: None, step: Step::Editing, _subs: vec![sub] }
    });
    if json.is_some() {
        form.update(cx, |f, cx| f.reparse(window, cx));
    }
    let f2 = form.clone();
    window.open_dialog(cx, move |d, _, cx| {
        let ready = f2.read(cx).ready();
        let f3 = f2.clone();
        d.title("Create from Template").w(px(520.)).child(f2.clone()).footer(
            div()
                .flex()
                .justify_end()
                .gap_2()
                .pt_3()
                .child(Button::new("tpl-cancel").ghost().label("Cancel").on_click(|_, w, cx| w.close_dialog(cx)))
                .child(Button::new("tpl-create").primary().label("Create Server").disabled(!ready).on_click(move |_, w, cx| f3.update(cx, |f, cx| f.create(w, cx)))),
        )
    });
    form
}

/// The settings page's body (a summary and the JSON), and the JSON.
pub fn settings_body(app: &Entity<GuildApp>, sid: &guild_core::ServerId, cx: &mut App) -> (AnyElement, Option<String>) {
    let json = app.read(cx).client.export_template(sid);
    let body: AnyElement = match &json {
        Err(e) => div().text_sm().text_color(t::danger_text()).child(SharedString::from(e.to_string())).into_any_element(),
        Ok(j) => {
            let summary_line = Template::parse(j).map(|t| t.summary()).unwrap_or_default();
            let preview: String = j.lines().take(40).collect::<Vec<_>>().join("\n");
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(div().flex().items_center().gap_2().text_sm().text_color(t::text_strong()).child(tw::icon("layout-template", px(16.)).text_color(t::muted())).child(SharedString::from(summary_line)))
                .child(
                    div()
                        .id("template-json")
                        .max_h(px(260.))
                        .overflow_y_scroll()
                        .p_3()
                        .rounded(px(6.))
                        .bg(t::input_bg())
                        .text_xs()
                        .font_family(crate::theme::MONO)
                        .text_color(t::muted())
                        .child(SharedString::from(preview)),
                )
                .into_any_element()
        }
    };
    (body, json.ok())
}

/// Ask where to save the template, then write it.
pub fn save_as(json: String, server: &str, cx: &mut App) {
    let rx = crate::dialogs::save(&media::downloads_dir(), Some(&file_name(server)), cx);
    cx.spawn(async move |_| {
        if let Ok(Ok(Some(path))) = rx.await {
            match std::fs::write(&path, json) {
                Ok(()) => crate::dialogs::saved(&path),
                Err(e) => tracing::error!("couldn't save template to {}: {e}", path.display()),
            }
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::file_name;

    #[test]
    fn names_files() {
        assert_eq!(file_name("Night Owls HQ"), "night-owls-hq-template.json");
        assert_eq!(file_name("🌙"), "server-template.json");
    }
}
