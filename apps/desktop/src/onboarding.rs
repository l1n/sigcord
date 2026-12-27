//! Onboarding (Discord's "Channels & Roles"): the question editor an admin
//! uses from server settings, and the member's flow, one question per
//! step, picking answers that give roles and follow opt-in channels.

use crate::app::GuildApp;
use crate::says::{Says as _, Words as _};
use crate::theme as t;
use crate::twemoji as tw;
use gpui_kit::component::button::*;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{Disableable as _, Sizable as _, WindowExt as _};
use gpui_kit::prelude::*;
use gpui_kit::*;
use guild_core::views::{OnboardingQuestionView, OnboardingView};
use guild_core::{ChannelId, OnboardingOption, OnboardingQuestion, RoleId, ServerId};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

/// Core's limits, which it checks when the onboarding is saved.
pub const MAX_QUESTIONS: usize = guild_core::manifest::ONBOARDING_MAX_QUESTIONS;
pub const MAX_OPTIONS: usize = guild_core::manifest::ONBOARDING_MAX_OPTIONS;

#[track_caller]
fn label(s: &'static str) -> Div {
    div().pt_3().pb_1().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(s)
}

fn input(window: &mut Window, cx: &mut App, placeholder: &str, value: &str) -> Entity<InputState> {
    let (placeholder, value) = (placeholder.to_string(), value.to_string());
    cx.new(|cx| {
        let mut s = InputState::new(window, cx).placeholder(placeholder);
        if !value.is_empty() {
            s.set_value(value, window, cx);
        }
        s
    })
}

fn text(e: &Entity<InputState>, cx: &App) -> String {
    e.read(cx).value().trim().to_string()
}

fn pick_chip(id: impl Into<ElementId>, text: String, on: bool, color: Option<u32>) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap_1()
        .px_2()
        .py_0p5()
        .rounded(px(12.))
        .border_1()
        .border_color(if on { t::accent() } else { t::border() })
        .when(on, |d| d.bg(t::selected()))
        .cursor_pointer()
        .text_xs()
        .text_color(if on { t::text_strong() } else { t::muted() })
        .when_some(color, |d, c| d.child(div().size(px(8.)).rounded_full().bg(rgb(c))))
        .child(SharedString::from(text.clone()))
        .says_on(text, on)
}

// ---------------------------------------------------------- the editor

struct OptRow {
    id: String,
    label: Entity<InputState>,
    emoji: Entity<InputState>,
    desc: Entity<InputState>,
    roles: BTreeSet<RoleId>,
    channels: BTreeSet<ChannelId>,
}

/// One question: its title, one-or-many, required, and its answers.
pub struct QuestionForm {
    id: String,
    title: Entity<InputState>,
    multiple: bool,
    required: bool,
    options: Vec<OptRow>,
    /// Roles an answer may give (no powers beyond @everyone's): id, name, colour.
    roles: Vec<(RoleId, String, u32)>,
    /// Opt-in channels an answer may follow.
    channels: Vec<(ChannelId, String)>,
    error: Option<String>,
}

impl QuestionForm {
    fn add_option(&mut self, o: Option<&OnboardingOption>, window: &mut Window, cx: &mut App) {
        self.options.push(OptRow {
            id: o.map(|o| o.id.clone()).unwrap_or_default(),
            label: input(window, cx, "Answer, e.g. Astrophotography", o.map(|o| o.label.as_str()).unwrap_or("")),
            emoji: input(window, cx, "🙂", o.and_then(|o| o.emoji.as_deref()).unwrap_or("")),
            desc: input(window, cx, "Description (optional)", o.map(|o| o.description.as_str()).unwrap_or("")),
            roles: o.map(|o| o.roles.iter().cloned().collect()).unwrap_or_default(),
            channels: o.map(|o| o.channels.iter().cloned().collect()).unwrap_or_default(),
        });
    }

    fn question(&self, cx: &App) -> Result<OnboardingQuestion, String> {
        let title = text(&self.title, cx);
        if title.is_empty() {
            return Err("Give the question a title.".into());
        }
        let options: Vec<OnboardingOption> = self
            .options
            .iter()
            .filter(|o| !text(&o.label, cx).is_empty())
            .map(|o| OnboardingOption {
                id: o.id.clone(),
                label: text(&o.label, cx),
                description: text(&o.desc, cx),
                emoji: Some(text(&o.emoji, cx)).filter(|e| !e.is_empty()),
                roles: o.roles.iter().cloned().collect(),
                channels: o.channels.iter().cloned().collect(),
            })
            .collect();
        if options.is_empty() {
            return Err("Add at least one answer.".into());
        }
        if options.len() > MAX_OPTIONS {
            return Err(format!("At most {MAX_OPTIONS} answers to a question."));
        }
        Ok(OnboardingQuestion { id: self.id.clone(), title, multiple: self.multiple, required: self.required, options })
    }
}

impl Render for QuestionForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ent = cx.entity();
        let mut opts = div().flex().flex_col().gap_2();
        for (i, o) in self.options.iter().enumerate() {
            let mut roles = div().flex().flex_wrap().gap_1();
            for (k, (rid, name, color)) in self.roles.iter().enumerate() {
                let on = o.roles.contains(rid);
                let rid = rid.clone();
                roles = roles.child(pick_chip(("opt-role", i * 100 + k), name.clone(), on, Some(*color).filter(|c| *c != 0)).on_click(cx.listener(move |f, _, _, cx| {
                    let set = &mut f.options[i].roles;
                    if !set.remove(&rid) {
                        set.insert(rid.clone());
                    }
                    cx.notify()
                })));
            }
            let mut chans = div().flex().flex_wrap().gap_1();
            for (k, (cid, name)) in self.channels.iter().enumerate() {
                let on = o.channels.contains(cid);
                let cid = cid.clone();
                chans = chans.child(pick_chip(("opt-chan", i * 100 + k), format!("#{name}"), on, None).on_click(cx.listener(move |f, _, _, cx| {
                    let set = &mut f.options[i].channels;
                    if !set.remove(&cid) {
                        set.insert(cid.clone());
                    }
                    cx.notify()
                })));
            }
            let small = |s: &'static str| div().pt_1().text_xs().text_color(t::faint()).words(s);
            opts = opts.child(
                div()
                    .p_2()
                    .rounded(px(6.))
                    .bg(t::sidebar())
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().w(px(56.)).flex_none().child(Input::new(&o.emoji).aria_label(format!("Answer {}, emoji", i + 1))))
                            .child(div().flex_1().min_w(px(0.)).child(Input::new(&o.label).aria_label(format!("Answer {}", i + 1))))
                            .child(
                                div()
                                    .id(("opt-remove", i))
                                    .flex_none()
                                    .size(px(28.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(4.))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(t::hover_strong()))
                                    .child(tw::icon("x", px(14.)).text_color(t::muted()))
                                    .says(guild_core::spoken::words().remove.replace("{}", &(i + 1).to_string()))
                                    .on_click(cx.listener(move |f, _, _, cx| {
                                        f.options.remove(i);
                                        cx.notify()
                                    })),
                            ),
                    )
                    .child(Input::new(&o.desc).aria_label(format!("Answer {}, description", i + 1)))
                    .child(small("GIVES ROLES"))
                    .child(if self.roles.is_empty() { small("No roles qualify: only roles without permissions beyond @everyone's can be picked.").into_any_element() } else { roles.into_any_element() })
                    .child(small("FOLLOWS CHANNELS"))
                    .child(if self.channels.is_empty() { small("No opt-in channels yet. Make one opt-in in its channel settings.").into_any_element() } else { chans.into_any_element() }),
            );
        }
        let (ent_m, ent_r) = (ent.clone(), ent.clone());
        div()
            .flex()
            .flex_col()
            .child(label("QUESTION"))
            .child(Input::new(&self.title).aria_label("Question"))
            .child(
                div()
                    .pt_2()
                    .flex()
                    .gap_4()
                    .child(Checkbox::new("q-multiple").label("Allow more than one answer").checked(self.multiple).on_click(move |v, _, cx| {
                        let v = *v;
                        ent_m.update(cx, |f, cx| {
                            f.multiple = v;
                            cx.notify()
                        })
                    }))
                    .child(Checkbox::new("q-required").label("Required before posting").checked(self.required).on_click(move |v, _, cx| {
                        let v = *v;
                        ent_r.update(cx, |f, cx| {
                            f.required = v;
                            cx.notify()
                        })
                    })),
            )
            .child(label("ANSWERS"))
            .child(div().id("q-options").max_h(px(380.)).overflow_y_scroll().child(opts))
            .child(
                div().pt_2().child(Button::new("opt-add").small().label("Add Answer").disabled(self.options.len() >= MAX_OPTIONS).on_click(cx.listener(|f, _, w, cx| {
                    f.add_option(None, w, cx);
                    cx.notify()
                }))),
            )
            .when_some(self.error.clone(), |d, e| d.child(div().pt_2().text_sm().text_color(t::danger_text()).words(e)))
    }
}

/// Edit a question (or write a new one); `on_save` gets it back.
pub fn open_question_editor(
    existing: Option<OnboardingQuestion>,
    roles: Vec<(RoleId, String, u32)>,
    channels: Vec<(ChannelId, String)>,
    on_save: Rc<dyn Fn(OnboardingQuestion, &mut App)>,
    window: &mut Window,
    cx: &mut App,
) {
    let q = existing.clone().unwrap_or_default();
    let title = input(window, cx, "e.g. What brings you here?", &q.title);
    let form = cx.new(|_| QuestionForm { id: q.id.clone(), title, multiple: q.multiple, required: q.required, options: vec![], roles, channels, error: None });
    form.update(cx, |f, cx| {
        for o in &q.options {
            f.add_option(Some(o), window, cx);
        }
        if f.options.is_empty() {
            f.add_option(None, window, cx);
            f.add_option(None, window, cx);
        }
    });
    let heading = if existing.is_some() { "Edit Question" } else { "New Question" };
    window.open_dialog(cx, move |d, _, _| {
        let (f2, save) = (form.clone(), on_save.clone());
        d.title(heading).w(px(560.)).child(form.clone()).footer(
            div().flex().justify_end().gap_2().pt_3().child(Button::new("q-cancel").ghost().label("Cancel").on_click(|_, w, cx| w.close_dialog(cx))).child(
                Button::new("q-save").primary().label("Done").on_click(move |_, w, cx| match f2.read(cx).question(cx) {
                    Ok(q) => {
                        save(q, cx);
                        w.close_dialog(cx);
                    }
                    Err(e) => f2.update(cx, |f, cx| {
                        f.error = Some(e);
                        cx.notify()
                    }),
                }),
            ),
        )
    });
}

// ------------------------------------------------------ the member's flow

/// Discord's onboarding: one question a step, chips to pick, then done.
pub struct OnboardFlow {
    app: Entity<GuildApp>,
    sid: ServerId,
    server: String,
    view: OnboardingView,
    step: usize,
    picks: BTreeMap<String, BTreeSet<String>>,
    error: Option<String>,
    busy: bool,
}

impl OnboardFlow {
    fn question(&self) -> Option<&OnboardingQuestionView> {
        self.view.questions.get(self.step)
    }

    fn last(&self) -> bool {
        self.step + 1 >= self.view.questions.len()
    }

    /// Whether this step may move on.
    fn answered(&self) -> bool {
        self.question().is_none_or(|q| !q.required || self.picks.get(&q.id).is_some_and(|s| !s.is_empty()))
    }

    fn toggle(&mut self, q: &OnboardingQuestionView, option: &str) {
        let set = self.picks.entry(q.id.clone()).or_default();
        if set.contains(option) {
            set.remove(option);
        } else {
            if !q.multiple {
                set.clear();
            }
            set.insert(option.to_string());
        }
        self.error = None;
    }

    /// Pick the current question's `n`th answer (the shots do).
    #[allow(dead_code)]
    pub fn debug_pick(&mut self, n: usize, cx: &mut Context<Self>) {
        if let Some(q) = self.question().cloned() {
            if let Some(o) = q.options.get(n) {
                self.toggle(&q, &o.id.clone());
            }
        }
        cx.notify();
    }

    pub fn back(&mut self, cx: &mut Context<Self>) {
        self.step = self.step.saturating_sub(1);
        cx.notify();
    }

    pub fn next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.last() {
            self.step += 1;
            cx.notify();
            return;
        }
        self.finish(window, cx);
    }

    /// Send the answers (the skipped ones as none).
    pub fn finish(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let answers: BTreeMap<String, Vec<String>> = self.picks.iter().map(|(q, s)| (q.clone(), s.iter().cloned().collect())).collect();
        self.busy = true;
        let sid = self.sid.clone();
        let h = self.app.update(cx, |a, _| {
            let c = a.client.clone();
            a.rt.spawn(async move { c.answer_onboarding(&sid, answers).await })
        });
        let app = self.app.clone();
        cx.spawn_in(window, async move |this, cx| {
            let res = h.await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string()));
            let _ = this.update_in(cx, |f, w, cx| {
                f.busy = false;
                match res {
                    Ok(()) => {
                        w.close_dialog(cx);
                        app.update(cx, |a, cx| a.onboarding_done(cx));
                    }
                    Err(e) => {
                        f.error = Some(e);
                        cx.notify()
                    }
                }
            });
        })
        .detach();
        cx.notify();
    }
}

impl Render for OnboardFlow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let n = self.view.questions.len().max(1);
        let Some(q) = self.question().cloned() else { return div().words("No questions.").into_any_element() };
        let picked = self.picks.get(&q.id).cloned().unwrap_or_default();
        let mut grid = div().flex().flex_wrap().gap_2();
        for (i, o) in q.options.iter().enumerate() {
            let on = picked.contains(&o.id);
            let gives: Vec<String> = o.roles.iter().map(|r| format!("@{r}")).chain(o.channels.iter().map(|c| format!("#{c}"))).collect();
            let (q2, oid) = (q.clone(), o.id.clone());
            grid = grid.child(
                div()
                    .id(("ob-opt", i))
                    .w(px(244.))
                    .p_3()
                    .rounded(px(8.))
                    .border_2()
                    .border_color(if on { t::accent() } else { t::border() })
                    .bg(if on { t::selected() } else { t::sidebar() })
                    .cursor_pointer()
                    .hover(|s| s.border_color(t::accent()))
                    .flex()
                    .items_start()
                    .gap_2()
                    .when_some(o.emoji.clone(), |d, e| d.child(div().flex_none().child(tw::emoji(&e, px(22.)))))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .gap_0p5()
                            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).child(SharedString::from(o.label.clone())))
                            .when(!o.description.is_empty(), |d| d.child(div().text_xs().text_color(t::muted()).child(SharedString::from(o.description.clone()))))
                            .when(!gives.is_empty(), |d| d.child(div().pt_0p5().text_xs().text_color(t::faint()).child(SharedString::from(gives.join("  "))))),
                    )
                    .child(div().flex_none().size(px(18.)).rounded(px(if q.multiple { 4. } else { 9. })).border_2().border_color(if on { t::accent() } else { t::faint() }).when(on, |d| d.bg(t::accent()).flex().items_center().justify_center().child(tw::icon("check", px(12.)).text_color(t::on_accent()))))
                    .says_on(guild_core::spoken::line([o.label.clone(), o.description.clone()]), on)
                    .on_click(cx.listener(move |f, _, _, cx| {
                        f.toggle(&q2, &oid);
                        cx.notify()
                    })),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(format!("QUESTION {} OF {n}", self.step + 1)))
                    .child(div().flex_1().h(px(4.)).rounded_full().bg(t::hover_strong()).child(div().h_full().w(relative((self.step + 1) as f32 / n as f32)).rounded_full().bg(t::accent()))),
            )
            .child(div().pt_2().text_xl().font_weight(FontWeight::BOLD).text_color(t::text_strong()).words(q.title.clone()))
            .child(div().text_sm().text_color(t::muted()).words(format!(
                "{}{}",
                if q.multiple { "Pick as many as you like." } else { "Pick one." },
                if q.required { " An answer is needed before you can post." } else { "" }
            )))
            .child(div().id("ob-options").pt_2().max_h(px(360.)).overflow_y_scroll().child(grid))
            .when_some(self.error.clone(), |d, e| d.child(div().text_sm().text_color(t::danger_text()).words(e)))
            .child(div().text_xs().text_color(t::faint()).words(format!("Answers give you roles and channels in {}. Change them any time from the server menu: Channels & Roles.", self.server)))
            .into_any_element()
    }
}

/// The member's onboarding for a server, as a dialog.
/// `view` and `server` come from the app: this is opened while it's being
/// updated, so it can't read them itself.
pub fn open_flow(app: Entity<GuildApp>, sid: ServerId, view: OnboardingView, server: String, window: &mut Window, cx: &mut App) -> Entity<OnboardFlow> {
    let picks = view.questions.iter().map(|q| (q.id.clone(), q.options.iter().filter(|o| o.selected).map(|o| o.id.clone()).collect())).collect();
    let flow = cx.new(|_| OnboardFlow { app, sid, server: server.clone(), view, step: 0, picks, error: None, busy: false });
    let f2 = flow.clone();
    window.open_dialog(cx, move |d, _, cx| {
        let f = f2.read(cx);
        let (first, last, answered, busy) = (f.step == 0, f.last(), f.answered(), f.busy);
        let required = f.question().is_some_and(|q| q.required);
        let (b, s, n) = (f2.clone(), f2.clone(), f2.clone());
        d.title(SharedString::from(format!("Welcome to {server}"))).w(px(560.)).child(f2.clone()).footer(
            div()
                .flex()
                .items_center()
                .gap_2()
                .pt_3()
                .when(!first, |d| d.child(Button::new("ob-back").ghost().label("Back").on_click(move |_, _, cx| b.update(cx, |f, cx| f.back(cx)))))
                .child(div().flex_1())
                .when(!required, |d| {
                    d.child(Button::new("ob-skip").ghost().label(if last { "Skip and Finish" } else { "Skip" }).disabled(busy).on_click(move |_, w, cx| {
                        s.update(cx, |f, cx| {
                            if let Some(q) = f.question().map(|q| q.id.clone()) {
                                f.picks.remove(&q);
                            }
                            f.next(w, cx)
                        })
                    }))
                })
                .child(Button::new("ob-next").primary().label(if last { "Finish" } else { "Next" }).disabled(!answered || busy).on_click(move |_, w, cx| n.update(cx, |f, cx| f.next(w, cx)))),
        )
    });
    flow
}
