//! Notification profiles (docs/design/notification-profiles.md): the page
//! of our own status's menu that turns one on, the sign by our name while
//! one is, and in Settings the list, one's page and its name. Which is on
//! and what it holds back are core's (`guild_core::notify_profiles`), and
//! so is every word here; what's pressed gives core back its `Op`.

use super::server_folders::Swatches;
use super::*;
use gpui_kit::component::button::*;
use gpui_kit::component::input::Input;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable as _, Sizable as _, WindowExt as _};
use guild_core::notify_profiles::page::{self, Allowed, List, Naming, Page, Place, Press, Row, Suggested};
use guild_core::notify_profiles::{Op, Schedule};
use guild_core::lang;

/// The status menu's part of it.
#[derive(Default)]
pub(super) struct Menu {
    /// Its page of profiles is open in place of the statuses.
    pub(super) open: bool,
    /// The profile whose times to turn it on for show.
    times: Option<String>,
}

fn clock24() -> bool {
    crate::local_time::clock24()
}

/// A profile's emoji on its colour, as Signal draws it.
fn badge(emoji: &str, color: u32, size: f32) -> Div {
    let mut bg = rgb(color);
    bg.a = 0.3;
    div().size(px(size)).flex_none().rounded_full().bg(bg).flex().items_center().justify_center().child(tw::emoji(emoji, px(size * 0.55)))
}

/// Under its name: when it's on.
fn when(r: &Row) -> String {
    lang::facts([r.from.clone().unwrap_or_default(), r.line.clone()])
}

/// Its name, and under it when it's on.
fn named(r: &Row) -> Div {
    div()
        .flex_1()
        .min_w(px(0.))
        .child(div().text_color(t::text_strong()).child(tw::line(&r.name, px(16.))))
        .child(div().text_xs().text_color(if r.on { t::green() } else { t::muted() }).child(SharedString::from(when(r))))
}

fn heading(text: &str) -> Div {
    div().pt_4().pb_1().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(text.to_uppercase())
}

impl GuildApp {
    /// Do what was pressed. The profile that made, if it did.
    pub(super) fn change_profile(&mut self, op: &Op, cx: &mut Context<Self>) -> Option<String> {
        let made = self.client.change_notify_profile(op);
        cx.notify();
        match made {
            Ok(made) => made,
            Err(e) => {
                self.notify_error(moderation::error_text(&e), cx);
                None
            }
        }
    }

    /// Our own status's menu: the row that opens its page of profiles.
    pub(super) fn profiles_row(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = self.client.notify_profile_on(clock24());
        div()
            .id("notify-profiles")
            .debug_selector(|| "notify-profiles".into())
            .mx_1()
            .px_2()
            .py_1p5()
            .rounded(px(4.))
            .flex()
            .items_center()
            .gap_2()
            .cursor_pointer()
            .hover(|s| s.bg(t::hover_strong()))
            .child(tw::icon("moon", px(14.)).text_color(t::muted()))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .child(div().text_sm().text_color(t::text_strong()).child(page::TITLE.text()))
                    .children(on.map(|s| div().text_xs().text_color(t::green()).truncate().child(SharedString::from(lang::facts([&s.name, &s.line]))))),
            )
            .child(tw::icon("chevron-right", px(14.)).text_color(t::muted()))
            .says(page::TITLE.text())
            .on_click(cx.listener(|this, _, _, cx| {
                this.profiles.open = true;
                cx.notify();
            }))
    }

    /// The menu's page of them: a press turns one on or off, and what's
    /// under its arrow turns it on for a while.
    pub(super) fn profiles_menu(&mut self, cx: &mut Context<Self>) -> Div {
        let list = self.client.notify_profiles(clock24());
        let item = |id: SharedString| div().id(id).mx_1().px_2().py_1p5().rounded(px(4.)).flex().items_center().gap_2().cursor_pointer().hover(|s| s.bg(t::hover_strong()));
        let mut rows = div().id("notify-profile-rows").max_h(px(360.)).overflow_y_scroll().flex().flex_col();
        for r in &list.rows {
            let open = self.profiles.times.as_ref() == Some(&r.id);
            let (toggle, id, id2, name) = (r.toggle.clone(), r.id.clone(), r.id.clone(), r.name.clone());
            rows = rows.child(
                item(format!("profile-{}", r.id).into())
                    .debug_selector(move || format!("profile-{name}"))
                    .child(badge(&r.emoji, r.color, 28.))
                    .child(named(r))
                    .when(r.on, |d| d.child(tw::icon("check", px(16.)).text_color(t::text_strong())))
                    .child(
                        div()
                            .id(SharedString::from(format!("profile-times-{}", r.id)))
                            .debug_selector({
                                let name = r.name.clone();
                                move || format!("profile-times-{name}")
                            })
                            .size(px(24.))
                            .rounded(px(4.))
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .hover(|s| s.bg(t::selected()))
                            .child(tw::icon(if open { "chevron-up" } else { "chevron-down" }, px(14.)).text_color(t::muted()))
                            .says(guild_core::spoken::line([page::TITLE.to_string(), r.name.clone()])).aria_expanded(open)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.profiles.times = if this.profiles.times.as_ref() == Some(&id) { None } else { Some(id.clone()) };
                                cx.notify();
                            })),
                    )
                    .says_on(r.name.clone(), r.on)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.change_profile(&toggle, cx);
                    })),
            );
            if !open {
                continue;
            }
            let sub = |i: usize, label: String| item(format!("profile-for-{i}").into()).debug_selector(move || format!("profile-for-{i}")).pl(px(44.)).text_sm().text_color(t::text()).child(SharedString::from(label.clone())).says(label);
            for (i, Press { label, op }) in r.quick.iter().cloned().enumerate() {
                rows = rows.child(sub(i, label).on_click(cx.listener(move |this, _, _, cx| {
                    this.change_profile(&op, cx);
                    this.profiles.times = None;
                })));
            }
            rows = rows.child(sub(r.quick.len(), page::VIEW.text().into()).on_click(cx.listener(move |this, _, w, cx| {
                this.faces.menu = false;
                this.open_profile(&id2, w, cx);
            })));
        }
        div()
            .flex()
            .flex_col()
            .child(
                item("profiles-back".into())
                    .debug_selector(|| "profiles-back".into())
                    .child(tw::icon("arrow-left", px(16.)).text_color(t::muted()))
                    .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).child(SharedString::from(list.title.clone())))
                    .says(guild_core::button_words::BACK.text())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.profiles = Menu::default();
                        cx.notify();
                    })),
            )
            .child(div().mx_2().my_1().h(px(1.)).bg(t::border()))
            .when(list.rows.is_empty(), |d| d.child(div().px_3().py_2().text_sm().text_color(t::muted()).words(list.intro.clone())))
            .child(rows)
            .child(
                item("profile-new".into())
                    .debug_selector(|| "profile-new".into())
                    .child(tw::icon("plus", px(16.)).text_color(t::muted()))
                    .child(div().text_sm().text_color(t::text_strong()).child(SharedString::from(list.new.clone())))
                    .says(list.new)
                    .on_click(cx.listener(|this, _, w, cx| {
                        this.faces.menu = false;
                        this.name_profile(None, w, cx);
                    })),
            )
    }

    /// By our name while one is on: its emoji, and with the mouse on it, till
    /// when. A press goes to where it's turned off.
    pub(super) fn profile_sign(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let s = self.client.notify_profile_on(clock24())?;
        Some(
            div()
                .id("profile-sign")
                .debug_selector(|| "profile-sign".into())
                .flex_none()
                .rounded_full()
                .cursor_pointer()
                .child(badge(&s.emoji, s.color, 26.))
                .says_tip(s.spoken.clone())
                .on_click(cx.listener(|this, ev: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    let closed = this.closed_by_press(ev);
                    this.faces.menu = !this.faces.menu && !closed;
                    this.profiles = Menu { open: true, times: None };
                    cx.notify();
                })),
        )
    }

    /// Its page.
    pub(super) fn open_profile(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> Option<Entity<ProfilePage>> {
        let times = self.client.notify_profile(id, clock24())?.times;
        let app = cx.entity();
        let form = cx.new(|cx| ProfilePage::new(app, id.into(), &times, window, cx));
        let page = form.clone();
        window.open_dialog(cx, move |d, _, _| {
            d.title(page::ONE.text()).w(px(480.)).child(page.clone()).footer(
                div().flex().justify_end().pt_3().child(Button::new("profile-done").primary().label(guild_core::button_words::DONE.text()).on_click(|_, w, cx| w.close_dialog(cx))),
            )
        });
        Some(form)
    }

    /// The box for a new one's name, or for `id`'s.
    pub(super) fn name_profile(&mut self, id: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let s = self.client.notify_profile_naming(id.as_deref());
        let form = cx.new(|cx| NameForm::new(&s, window, cx));
        let (app, form2, new) = (cx.entity(), form.clone(), id.is_none());
        let submit = forms::Submit::new(move |w, cx| {
            let f = form2.read(cx);
            let op = Op::Look { id: id.clone(), name: forms::value(&f.name, cx), emoji: forms::value(&f.emoji, cx), color: Some(f.color.read(cx).on) };
            let done = app.read(cx).client.change_notify_profile(&op);
            match done {
                Err(e) => form2.update(cx, |f, cx| {
                    f.error = Some((moderation::error_text(&e), f.name.read(cx).value().to_string()));
                    cx.notify();
                }),
                Ok(made) => {
                    w.close_dialog(cx);
                    app.update(cx, |a, cx| {
                        cx.notify();
                        // A new one: on to who's allowed, as in Signal.
                        if let Some(id) = made.filter(|_| new) {
                            a.open_profile(&id, w, cx);
                        }
                    });
                }
            }
        });
        let name = form.read(cx).name.clone();
        let enter = submit.on_enter(&name, window, cx);
        window.open_dialog(cx, move |d, _, cx| {
            let _ = &enter;
            d.title(s.title.clone()).w(px(440.)).child(form.clone()).footer(submit.footer(s.save.clone(), cx))
        });
        // After it opened: it remembers what had the focus before.
        name.update(cx, |f, cx| f.focus(window, cx));
    }

    /// The shots: the menu's page of them, one's times open; or closed.
    #[allow(dead_code)]
    pub fn debug_profiles_menu(&mut self, times: Option<&str>, cx: &mut Context<Self>) {
        self.faces.menu = times.is_some();
        let rows = self.client.notify_profiles(clock24()).rows;
        self.profiles = Menu { open: times.is_some(), times: rows.into_iter().find(|r| Some(r.name.as_str()) == times).map(|r| r.id) };
        cx.notify();
    }

    /// The shots: "Work", with some of the demo in it and its schedule on,
    /// and its page open; or the box for a new one.
    #[allow(dead_code)]
    pub fn debug_profile(&mut self, new: bool, window: &mut Window, cx: &mut Context<Self>) -> Option<Entity<ProfilePage>> {
        if new {
            self.name_profile(None, window, cx);
            return None;
        }
        // Not translated: the demo's own profile.
        let had = self.client.notify_profiles(true).rows.into_iter().find(|r| r.name == "Work").map(|r| r.id);
        let id = match had {
            Some(id) => id,
            None => {
                // Not translated: as above.
                let id = self.change_profile(&Op::Look { id: None, name: "Work".into(), emoji: "💪".into(), color: None }, cx)?;
                for q in ["night owls", "linus", "book"] {
                    if let Some(op) = self.client.notify_profile_places(&id, q).into_iter().next().and_then(|a| a.op) {
                        self.change_profile(&op, cx);
                    }
                }
                id
            }
        };
        self.open_profile(&id, window, cx)
    }

    /// The shots: Work on, till it's turned off, or off.
    #[allow(dead_code)]
    pub fn debug_profile_on(&mut self, on: bool, cx: &mut Context<Self>) {
        let row = self.client.notify_profiles(true).rows.into_iter().find(|r| r.name == "Work");
        if let Some(r) = row.filter(|r| r.on != on) {
            self.change_profile(&r.toggle, cx);
        }
    }

    /// A chat's picture, or a server's.
    fn place_face(&mut self, p: &Place, size: f32, cx: &mut Context<Self>) -> Div {
        let middle = || div().size(px(size)).flex_none().flex().items_center().justify_center();
        match (&p.server, &p.group) {
            (Some(_), Some(_)) => middle().child(tw::icon(channel_icons::of(&p.kind, false), px(size * 0.6)).text_color(t::muted())),
            (Some(s), None) => match self.servers.iter().find(|x| x.id == *s) {
                Some(s) => middle().rounded(px(size * 0.3)).bg(t::chat()).text_xs().child(server_folders::face(s, size * 0.6)),
                None => middle().child(tw::icon("server", px(size * 0.6)).text_color(t::muted())),
            },
            (None, Some(g)) => self.chat_face(g, &p.name, false, size, cx),
            // Not known here.
            (None, None) => middle().child(tw::icon("circle-question-mark", px(size * 0.6)).text_color(t::faint())),
        }
    }
}

/// In Settings: every profile, and what they are.
pub fn settings_section(app: Entity<GuildApp>, list: List) -> Div {
    let mut rows = div().pt_2().flex().flex_col().gap_0p5();
    for r in &list.rows {
        let (app, app2, id, name, toggle) = (app.clone(), app.clone(), r.id.clone(), r.name.clone(), r.toggle.clone());
        rows = rows.child(
            div()
                .id(SharedString::from(format!("profile-row-{}", r.id)))
                .debug_selector(move || format!("profile-row-{name}"))
                .px_2()
                .py_1p5()
                .rounded(px(4.))
                .flex()
                .items_center()
                .gap_3()
                .cursor_pointer()
                .hover(|s| s.bg(t::hover_strong()))
                .child(badge(&r.emoji, r.color, 32.))
                .child(named(r))
                .child(Switch::new(SharedString::from(format!("profile-on-{}", r.id))).accessibility_label(r.name.clone()).flex_none().checked(r.on).on_click(move |_: &bool, _, cx| {
                    app2.update(cx, |a, cx| {
                        a.change_profile(&toggle, cx);
                    })
                }))
                .child(tw::icon("chevron-right", px(16.)).text_color(t::muted()))
                .says(guild_core::spoken::line([r.name.clone(), when(r)]))
                .on_click(move |_, w, cx| {
                    app.update(cx, |a, cx| {
                        a.open_profile(&id, w, cx);
                    })
                }),
        );
    }
    let new = app.clone();
    div()
        .pb_4()
        .flex()
        .flex_col()
        .child(div().text_color(t::text_strong()).words(list.title))
        .child(div().text_sm().text_color(t::muted()).words(list.intro))
        .child(rows)
        .child(div().pt_1().flex().child(div().debug_selector(|| "profile-add".into()).child(Button::new("profile-add").small().label(SharedString::from(list.new)).on_click(move |_, w, cx| {
            new.update(cx, |a, cx| a.name_profile(None, w, cx));
        }))))
        .children(list.notes.into_iter().map(|n| div().pt_2().text_xs().text_color(t::faint()).words(n)))
}

/// A profile's name, emoji and colour.
struct NameForm {
    s: Naming,
    name: Entity<InputState>,
    emoji: Entity<InputState>,
    color: Entity<Swatches>,
    /// Why it wasn't taken, and the name that wasn't: gone once it's
    /// another. (The box says it changed after an Enter, too.)
    error: Option<(String, String)>,
    _sub: Subscription,
}

impl NameForm {
    fn new(s: &Naming, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let most = s.max_name;
        let name = events::capped(window, cx, s.name_label.clone(), &s.name, most);
        let emoji = events::capped(window, cx, page::MOON, &s.emoji, 32);
        let color = cx.new(|_| Swatches { colors: s.colors.clone(), on: s.color });
        let _sub = cx.observe(&name, |_, _, cx| cx.notify());
        NameForm { s: s.clone(), name, emoji, color, error: None, _sub }
    }

    fn take(&mut self, s: &Suggested, window: &mut Window, cx: &mut Context<Self>) {
        self.name.update(cx, |f, cx| f.set_value(s.name.clone(), window, cx));
        self.emoji.update(cx, |f, cx| f.set_value(s.emoji.clone(), window, cx));
        cx.notify();
    }
}

impl Render for NameForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let name = self.name.read(cx).value();
        let error = self.error.as_ref().filter(|(_, of)| name == of.as_str()).map(|(e, _)| e.clone());
        let chips = self.s.suggested.clone().into_iter().enumerate().map(|(i, s)| {
            let name = s.name.clone();
            forms::chip(("profile-suggested", i), format!("{} {}", s.emoji, s.name), false)
                .debug_selector(move || format!("profile-suggested-{name}"))
                .on_click(cx.listener(move |f, _, w, cx| f.take(&s, w, cx)))
        });
        let half = |name: &str, field: &Entity<InputState>| div().child(forms::label(name.to_uppercase())).child(Input::new(field).aria_label(name.to_string()));
        div()
            .flex()
            .flex_col()
            .child(div().flex().gap_2().child(half(&self.s.emoji_label, &self.emoji).w(px(72.))).child(half(&self.s.name_label, &self.name).flex_1()))
            .children(error.map(|e| div().debug_selector(|| "profile-name-error".into()).pt_1().text_sm().text_color(t::danger_text()).words(e)))
            .when(!self.s.suggested.is_empty(), |d| d.child(div().pt_3().flex().flex_wrap().gap_1p5().children(chips)))
            .child(forms::label(self.s.color_label.to_uppercase()))
            .child(self.color.clone())
    }
}

/// One's page: who's allowed, the exceptions and the schedule. What's
/// changed is so at once, here and on our other devices.
pub struct ProfilePage {
    app: Entity<GuildApp>,
    id: String,
    /// Picking who's allowed: the search over them.
    adding: Option<Entity<InputState>>,
    start: Entity<InputState>,
    end: Entity<InputState>,
    error: Option<String>,
    scroll: ScrollHandle,
    _subs: Vec<Subscription>,
    _search: Option<Subscription>,
}

impl ProfilePage {
    fn new(app: Entity<GuildApp>, id: String, times: &page::Times, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (start, end) = (forms::input(window, cx, events::like(9), &times.start.text), forms::input(window, cx, events::like(17), &times.end.text));
        // Typed whole: taken with Enter or on leaving the box.
        let hear = |f: &Entity<InputState>, is_end: bool, cx: &mut Context<Self>| {
            cx.subscribe(f, move |me: &mut ProfilePage, f, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    me.set_time(is_end, &forms::value(&f, cx), cx);
                }
            })
        };
        let _subs = vec![hear(&start, false, cx), hear(&end, true, cx), cx.observe(&app, |_, _, cx| cx.notify())];
        ProfilePage { app, id, adding: None, start, end, error: None, scroll: ScrollHandle::new(), _subs, _search: None }
    }

    fn view(&self, cx: &App) -> Option<Page> {
        self.app.read(cx).client.notify_profile(&self.id, clock24())
    }

    fn does(&mut self, op: &Op, cx: &mut Context<Self>) {
        let done = self.app.read(cx).client.change_notify_profile(op);
        self.error = done.err().map(|e| moderation::error_text(&e));
        self.app.update(cx, |_, cx| cx.notify());
        cx.notify();
    }

    fn set_time(&mut self, is_end: bool, text: &str, cx: &mut Context<Self>) {
        let Some(v) = self.view(cx).filter(|v| v.can_edit) else { return };
        let was = v.times.schedule;
        // One that isn't a time: the box goes back to what it was.
        let Some(m) = events::parse_time(text).map(|(h, m)| h * 60 + m) else { return cx.notify() };
        let schedule = if is_end { Schedule { end: m, ..was } } else { Schedule { start: m, ..was } };
        if schedule != was {
            self.does(&Op::Schedule { id: self.id.clone(), schedule }, cx);
        }
    }

    /// Pick who's allowed, or done with that.
    pub fn pick(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.adding = on.then(|| cx.new(|cx| InputState::new(window, cx).placeholder(page::SEARCH.text())));
        self._search = self.adding.as_ref().map(|s| cx.observe(s, |_, _, cx| cx.notify()));
        if let Some(s) = &self.adding {
            s.update(cx, |s, cx| s.focus(window, cx));
        }
        cx.notify();
    }

    /// The shots: its schedule on, and scrolled to it.
    #[allow(dead_code)]
    pub fn debug_bottom(&mut self, cx: &mut Context<Self>) {
        if let Some(v) = self.view(cx).filter(|v| !v.times.schedule.on) {
            self.does(&v.times.on.op, cx);
        }
        self.scroll.scroll_to_bottom();
        cx.notify();
    }

    fn row(&self, i: usize, a: &Allowed, cx: &mut Context<Self>) -> Stateful<Div> {
        let (place, name, adding) = (a.place.clone(), a.place.name.clone(), self.adding.is_some());
        let face = self.app.update(cx, |app, cx| app.place_face(&place, 28., cx));
        let kind = if adding { "place" } else { "allowed" };
        people_picker::person_row((if adding { "profile-place" } else { "profile-allowed" }, i), face, &place.name, Some(place.under.as_str()).filter(|u| !u.is_empty()))
            .debug_selector({
                let name = name.clone();
                move || format!("{kind}-{name}")
            })
            .map(|d| match a.op.clone() {
                Some(op) if adding => d.child(people_picker::tick(a.on)).aria_toggled(a.on.into()).on_click(cx.listener(move |f, _, _, cx| f.does(&op, cx))),
                // Not the whole row, which would lose one to a stray click.
                Some(op) => d.cursor_default().child(
                    div()
                        .id(("profile-remove", i))
                        .debug_selector(move || format!("remove-{name}"))
                        .cursor_pointer()
                        .child(tw::icon("circle-minus", px(18.)).text_color(t::muted()))
                        .says_tip(guild_core::tr!("Remove", in "a button: somebody or a place, from a notification profile"))
                        .on_click(cx.listener(move |f, _, _, cx| f.does(&op, cx))),
                ),
                None => d.cursor_default(),
            })
    }

    fn switch(&self, id: &'static str, s: &page::Switch, can: bool, cx: &mut Context<Self>) -> Div {
        let op = s.op.clone();
        div()
            .py_1()
            .flex()
            .items_center()
            .gap_4()
            .child(div().flex_1().text_color(t::text_strong()).words(s.label.clone()))
            .child(div().flex_none().debug_selector(move || id.into()).child(Switch::new(id).accessibility_label(s.label.clone()).checked(s.on).disabled(!can).on_click(cx.listener(move |f, _: &bool, _, cx| f.does(&op, cx)))))
    }

    fn picker(&self, title: String, search: &Entity<InputState>, cx: &mut Context<Self>) -> Div {
        let places = self.app.read(cx).client.notify_profile_places(&self.id, &search.read(cx).value());
        let none = places.is_empty().then_some(page::NO_RESULTS.text());
        let rows = places.iter().enumerate().map(|(i, a)| self.row(i, a, cx).into_any_element()).collect();
        let back = div()
            .id("profile-picked")
            .debug_selector(|| "profile-picked".into())
            .pb_2()
            .flex()
            .items_center()
            .gap_2()
            .cursor_pointer()
            .child(tw::icon("arrow-left", px(16.)).text_color(t::muted()))
            .child(div().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).child(SharedString::from(title)))
            .says(guild_core::button_words::BACK.text())
            .on_click(cx.listener(|f, _, w, cx| f.pick(false, w, cx)));
        div()
            .child(back)
            .child(people_picker::picker("profile-places", search, rows, none))
            .children(self.error.clone().map(|e| div().pt_2().text_sm().text_color(t::danger_text()).words(e)))
    }

    fn times(&self, v: &Page, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let s = &v.times;
        // Changed somewhere else, or not a time: what it is, unless it's
        // being typed in.
        for (field, t) in [(&self.start, &s.start), (&self.end, &s.end)] {
            field.update(cx, |f, cx| {
                if !f.focus_handle(cx).is_focused(window) && f.value() != t.text.as_str() {
                    f.set_value(t.text.clone(), window, cx);
                }
            });
        }
        let days = s.days.iter().enumerate().map(|(i, d)| {
            let (op, label) = (d.op.clone(), d.label.clone());
            forms::chip(("profile-day", i), d.label.clone(), d.on)
                .debug_selector(move || format!("profile-day-{label}"))
                .tooltip_text(d.spoken.clone())
                .aria_label(d.spoken.clone())
                .when(v.can_edit, |c| c.on_click(cx.listener(move |f, _, _, cx| f.does(&op, cx))))
        });
        let days = div().pt_1().flex().gap_1().children(days);
        let half = |name: &str, field: &Entity<InputState>| div().flex_1().child(forms::label(name.to_uppercase())).child(Input::new(field).aria_label(name.to_string()).disabled(!v.can_edit));
        div()
            .child(heading(&s.title))
            .child(self.switch("profile-automatic", &s.on, v.can_edit, cx))
            .child(div().text_sm().text_color(t::muted()).words(if s.schedule.on { s.line.clone() } else { s.note.clone() }))
            .when(s.schedule.on, |d| d.child(days).child(div().flex().gap_3().child(half(&s.start.label, &self.start)).child(half(&s.end.label, &self.end))))
    }
}

impl Render for ProfilePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Taller than the window would allow: it scrolls.
        let max_h = (window.viewport_size().height - px(230.)).max(px(240.));
        let body = div().id("profile-page").max_h(max_h).overflow_y_scroll().track_scroll(&self.scroll).pr_1().flex().flex_col();
        // Deleted, here or on another of our devices.
        let Some(v) = self.view(cx) else { return body.child(div().py_4().text_color(t::muted()).words(guild_core::notify_profiles::GONE.text())) };
        if let Some(search) = self.adding.clone() {
            return body.child(self.picker(v.add.clone(), &search, cx));
        }
        let (toggle, id) = (v.row.toggle.clone(), self.id.clone());
        let top = div()
            .flex()
            .items_center()
            .gap_3()
            .child(badge(&v.row.emoji, v.row.color, 44.))
            .child(div().flex_1().min_w(px(0.)).child(named(&v.row)))
            .when(v.can_edit, |d| {
                d.child(div().debug_selector(|| "profile-edit".into()).child(Button::new("profile-edit").small().ghost().label(SharedString::from(v.edit.clone())).on_click(cx.listener(move |f, _, w, cx| {
                    let id = id.clone();
                    f.app.update(cx, |a, cx| a.name_profile(Some(id), w, cx));
                }))))
            })
            .child(div().debug_selector(|| "profile-on".into()).child(Switch::new("profile-on").accessibility_label(v.row.name.clone()).checked(v.row.on).on_click(cx.listener(move |f, _: &bool, _, cx| f.does(&toggle, cx)))));
        let allowed: Vec<_> = v.allowed.iter().enumerate().map(|(i, a)| self.row(i, a, cx)).collect();
        body.child(top)
            .children(v.note.clone().map(|n| div().pt_3().text_sm().text_color(t::muted()).words(n)))
            .children(self.error.clone().map(|e| div().debug_selector(|| "profile-error".into()).pt_2().text_sm().text_color(t::danger_text()).words(e)))
            .child(heading(&v.allowed_title))
            .when(v.allowed.is_empty(), |d| d.child(div().text_sm().text_color(t::muted()).words(v.nobody.clone())))
            .children(allowed)
            .when(v.can_edit, |d| {
                d.child(div().pt_1().flex().child(div().debug_selector(|| "profile-allow".into()).child(Button::new("profile-allow").small().label(SharedString::from(v.add.clone())).on_click(cx.listener(|f, _, w, cx| f.pick(true, w, cx))))))
            })
            .child(heading(&v.exceptions))
            .child(self.switch("profile-calls", &v.calls, v.can_edit, cx))
            .child(self.switch("profile-mentions", &v.mentions, v.can_edit, cx))
            .child(self.times(&v, window, cx))
            .when(v.can_edit, |d| {
                let (q, id) = (v.delete_confirm.clone(), self.id.clone());
                d.child(div().pt_4().flex().child(div().debug_selector(|| "profile-delete".into()).child(Button::new("profile-delete").small().danger().label(SharedString::from(v.delete.clone())).on_click(cx.listener(move |f, _, w, cx| {
                    let (app, id) = (f.app.clone(), id.clone());
                    forms::confirm_asked(w, cx, q.clone(), None, move |w, cx| {
                        app.update(cx, |a, cx| {
                            a.change_profile(&Op::Delete { id: id.clone() }, cx);
                        });
                        // Its page, under the question.
                        w.close_dialog(cx);
                    });
                })))))
            })
    }
}

#[cfg(test)]
mod ui_tests;
