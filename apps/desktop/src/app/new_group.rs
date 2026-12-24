//! New Group and Introduce (see DESIGN.md, Plain Signal groups, Starting
//! one): one dialog, since an introduction is a new group with a message
//! in it. Whom it offers, its words, the suggested name and message, and
//! making it once are core's (`guild_core::new_group`), the phone's too.

use super::*;
use gpui_kit::component::button::*;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::{Disableable as _, Sizable as _, WindowExt as _};
use guild_core::new_group::{introduce_title, new_key, words, ExistingGroup, IntroduceForm, NewGroupAsk, NewGroupMade};
use guild_core::new_message::NewMessagePerson;

impl GuildApp {
    /// New Group's dialog.
    pub(super) fn open_new_group(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<NewGroupForm> {
        self.new_group_form(None, window, cx)
    }

    /// Introduce `who` to…: pick the other person, then confirm.
    pub(super) fn open_introduce(&mut self, who: Aci, window: &mut Window, cx: &mut Context<Self>) -> Entity<NewGroupForm> {
        let name = self.client.display_name(&who);
        self.new_group_form(Some((who, name)), window, cx)
    }

    fn new_group_form(&mut self, introducing: Option<(Aci, String)>, window: &mut Window, cx: &mut Context<Self>) -> Entity<NewGroupForm> {
        let w = words();
        let (app, client, rt) = (cx.entity().downgrade(), self.client.clone(), self.rt.clone());
        let search = forms::input(window, cx, w.search, "");
        let username = forms::input(window, cx, guild_core::new_message::words().username, "");
        let name = forms::input(window, cx, w.name, "");
        let message = cx.new(|cx| TextareaState::new(window, cx).placeholder(w.message).auto_grow(2, 6));
        let form = cx.new(|cx| {
            let subs = vec![
                cx.subscribe(&search, |f: &mut NewGroupForm, _, ev: &InputEvent, cx| {
                    if matches!(ev, InputEvent::Change) {
                        f.load(cx);
                    }
                }),
                cx.subscribe_in(&username, window, |f: &mut NewGroupForm, _, ev: &InputEvent, w, cx| match ev {
                    InputEvent::PressEnter { .. } => f.find(w, cx),
                    InputEvent::Change => {
                        f.lookup = None;
                        cx.notify()
                    }
                    _ => {}
                }),
                cx.subscribe(&name, |_, _, _: &InputEvent, cx| cx.notify()),
                cx.subscribe(&message, |_, _, _: &InputEvent, cx| cx.notify()),
            ];
            let mut f = NewGroupForm {
                app,
                client,
                rt,
                key: new_key(),
                introducing,
                search: search.clone(),
                username,
                name,
                message,
                people: vec![],
                loaded: false,
                picked: vec![],
                finding: false,
                lookup: None,
                photo: None,
                existing: None,
                review: None,
                in_existing: false,
                said: None,
                busy: false,
                _subs: subs,
            };
            f.load(cx);
            f
        });
        let f = form.clone();
        window.open_dialog(cx, move |d, _, cx| d.title(SharedString::from(f.read(cx).title())).w(px(460.)).child(f.clone()));
        search.update(cx, |s, cx| s.focus(window, cx));
        form
    }

    #[allow(dead_code)]
    pub fn debug_new_group(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<NewGroupForm> {
        self.open_new_group(window, cx)
    }

    #[allow(dead_code)]
    pub fn debug_introduce(&mut self, who: Aci, window: &mut Window, cx: &mut Context<Self>) -> Entity<NewGroupForm> {
        self.open_introduce(who, window, cx)
    }
}

pub struct NewGroupForm {
    app: WeakEntity<GuildApp>,
    /// As values, as GroupSettings keeps them (app/plain_group.rs).
    client: Client,
    rt: crate::bridge::Rt,
    /// This form's, so however often it's sent it makes one group.
    key: String,
    /// Whom we're introducing, and their name; None for New Group.
    introducing: Option<(Aci, String)>,
    search: Entity<InputState>,
    username: Entity<InputState>,
    name: Entity<InputState>,
    message: Entity<TextareaState>,
    /// Whom core offers for the search.
    people: Vec<NewMessagePerson>,
    loaded: bool,
    picked: Vec<NewMessagePerson>,
    finding: bool,
    /// What the username search said.
    lookup: Option<String>,
    photo: Option<String>,
    /// New Group: the group we have with just those picked.
    existing: Option<ExistingGroup>,
    /// Introduce, once both are picked: what's confirmed.
    review: Option<IntroduceForm>,
    /// Introduce: post in the group we three have.
    in_existing: bool,
    /// Why it didn't go (core's words).
    said: Option<String>,
    busy: bool,
    _subs: Vec<Subscription>,
}

impl NewGroupForm {
    fn title(&self) -> String {
        match (&self.review, &self.introducing) {
            (Some(r), _) => r.title.clone(),
            (None, Some((_, name))) => introduce_title(name, None),
            (None, None) => words().new_group.into(),
        }
    }

    /// Whom an introduction can't be to.
    fn without(&self) -> Vec<Aci> {
        self.introducing.iter().map(|(a, _)| a.clone()).collect()
    }

    /// Core's people for what's searched.
    fn load(&mut self, cx: &mut Context<Self>) {
        let query = self.search.read(cx).value().to_string();
        let (c, without, asked) = (self.client.clone(), self.without(), query.clone());
        let h = self.rt.spawn(async move { c.group_people(&asked, &without).await });
        cx.spawn(async move |this, cx| {
            let Ok(people) = h.await else { return };
            let _ = this.update(cx, |f, cx| {
                // Unless they've typed on since.
                if f.search.read(cx).value().as_ref() == query.as_str() {
                    (f.people, f.loaded) = (people, true);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Look the username up; found, they're picked.
    pub fn find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = forms::value(&self.username, cx);
        if query.is_empty() || self.finding {
            return;
        }
        let (c, without) = (self.client.clone(), self.without());
        let h = self.rt.spawn(async move { c.find_group_person(&query, &without).await });
        (self.finding, self.lookup) = (true, None);
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let r = h.await;
            let _ = this.update_in(cx, |f, window, cx| {
                f.finding = false;
                match r {
                    Ok(found) => {
                        f.lookup = found.notice;
                        if let Some(p) = found.person {
                            f.username.update(cx, |s, cx| s.set_value("", window, cx));
                            if !f.picked.iter().any(|x| x.aci == p.aci) {
                                f.toggle(p, window, cx);
                            }
                        }
                    }
                    Err(e) => f.lookup = Some(e.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Someone clicked: in or out of the new group, or whom to introduce to.
    pub fn toggle(&mut self, p: NewMessagePerson, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.said = None;
        if self.introducing.is_some() {
            self.picked = vec![p];
            self.ask_introduction(window, cx);
        } else {
            let had = self.picked.len();
            self.picked.retain(|x| x.aci != p.aci);
            if self.picked.len() == had {
                self.picked.push(p);
            }
            let who: Vec<Aci> = self.picked.iter().map(|p| Aci(p.aci.clone())).collect();
            self.existing = self.client.existing_group(&who);
        }
        cx.notify();
    }

    fn ask_introduction(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some((who, _)), Some(other)) = (self.introducing.clone(), self.picked.first().map(|p| Aci(p.aci.clone()))) else { return };
        let c = self.client.clone();
        let h = self.rt.spawn(async move { c.introduce_form(&who, &other).await });
        self.busy = true;
        cx.spawn_in(window, async move |this, cx| {
            let r = h.await;
            let _ = this.update_in(cx, |f, window, cx| {
                f.busy = false;
                match r {
                    Ok(Ok(form)) => {
                        f.key = form.key.clone();
                        f.name.update(cx, |s, cx| s.set_value(form.name.clone(), window, cx));
                        f.message.update(cx, |s, cx| {
                            s.set_value(form.message.clone(), window, cx);
                            s.focus(window, cx);
                        });
                        f.in_existing = form.existing.is_some();
                        f.review = Some(form);
                    }
                    Ok(Err(e)) => f.said = Some(moderation::error_text(&e)),
                    Err(e) => f.said = Some(e.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Back to picking the other person.
    fn back(&mut self, cx: &mut Context<Self>) {
        (self.review, self.said) = (None, None);
        self.picked.clear();
        cx.notify();
    }

    fn pick_photo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some(words().photo.into()) });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let _ = this.update(cx, |f, cx| {
                f.photo = paths.into_iter().next().map(|p| p.to_string_lossy().into_owned());
                cx.notify();
            });
        })
        .detach();
    }

    /// Filled in enough to send (core checks the rest).
    fn ready(&self, cx: &App) -> bool {
        let named = !forms::value(&self.name, cx).is_empty();
        !self.busy
            && !self.picked.is_empty()
            && if self.review.is_some() { !self.message.read(cx).value().trim().is_empty() && (named || self.in_existing) } else { named && self.introducing.is_none() }
    }

    /// The confirm: make it, and open it. The group is made whatever
    /// becomes of this dialog, so what core says of it shows on the app.
    pub fn go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.ready(cx) {
            return;
        }
        let ask = NewGroupAsk {
            key: self.key.clone(),
            title: forms::value(&self.name, cx),
            photo: self.photo.clone(),
            members: self.introducing.iter().map(|(a, _)| a.0.clone()).chain(self.picked.iter().map(|p| p.aci.clone())).collect(),
            message: self.review.is_some().then(|| self.message.read(cx).value().to_string()),
            existing: self.review.as_ref().filter(|_| self.in_existing).and_then(|r| r.existing.as_ref()).map(|e| e.group.clone()),
        };
        let c = self.client.clone();
        let h = self.rt.spawn(async move { c.create_plain_group(&ask).await });
        (self.busy, self.said) = (true, None);
        cx.notify();
        let app = self.app.clone();
        cx.spawn_in(window, async move |this, cx| {
            let r = match h.await {
                Ok(Ok(made)) => Ok(made),
                Ok(Err(e)) => Err(moderation::error_text(&e)),
                Err(e) => Err(e.to_string()),
            };
            let open = this.update_in(cx, |f, window, cx| {
                f.busy = false;
                match &r {
                    Ok(_) => window.close_dialog(cx),
                    Err(e) => f.said = Some(e.clone()),
                }
                cx.notify();
            });
            let _ = app.update(cx, |a, cx| match (r, open.is_ok()) {
                (Ok(NewGroupMade { group, notice }), here) => {
                    if here {
                        a.open_home_chat(group, cx);
                    }
                    if let Some(n) = notice {
                        a.notify_error(n, cx);
                    }
                }
                (Err(e), false) => a.notify_error(e, cx),
                (Err(_), true) => {}
            });
        })
        .detach();
    }

    fn person_row(&self, i: usize, p: &NewMessagePerson, cx: &mut Context<Self>) -> AnyElement {
        let on = self.picked.iter().any(|x| x.aci == p.aci);
        let p2 = p.clone();
        let who = p.name.clone();
        div()
            .id(("ng-row", i))
            .debug_selector(move || format!("ng-row-{who}"))
            .h(px(40.))
            .px_2()
            .flex()
            .flex_none()
            .items_center()
            .gap_3()
            .rounded(px(4.))
            .cursor_pointer()
            .hover(|s| s.bg(t::hover_strong()))
            .child(dm::avatar(&p.aci, &p.name, 28.))
            .child(div().flex_1().min_w(px(0.)).text_color(t::text_strong()).font_weight(FontWeight::MEDIUM).child(tw::line(&p.name, px(16.))))
            .when(self.introducing.is_none(), |d| {
                d.child(
                    div()
                        .size(px(20.))
                        .flex_none()
                        .rounded(px(4.))
                        .border_1()
                        .border_color(if on { t::accent() } else { t::faint() })
                        .when(on, |d| d.bg(t::accent()).flex().items_center().justify_center().child(tw::icon("check", px(14.)).text_color(t::on_accent()))),
                )
            })
            .on_click(cx.listener(move |f, _, w, cx| f.toggle(p2.clone(), w, cx)))
            .into_any_element()
    }

    /// The search, core's people, and the username box.
    fn render_picker(&self, cx: &mut Context<Self>) -> Div {
        let nm = guild_core::new_message::words();
        let mut list = div().id("ng-list").max_h(px(240.)).overflow_y_scroll().flex().flex_col().gap_0p5();
        if self.loaded && self.people.is_empty() {
            list = list.child(div().py_6().flex().justify_center().text_color(t::muted()).child(words().empty));
        }
        for (i, p) in self.people.iter().enumerate() {
            list = list.child(self.person_row(i, p, cx));
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(Input::new(&self.search))
            .child(list)
            .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).child(nm.not_in_contacts.to_uppercase()))
            .child(
                div().flex().items_center().gap_2().child(div().flex_1().min_w(px(0.)).child(Input::new(&self.username))).child(
                    Button::new("ng-find")
                        .label(if self.finding { nm.finding } else { nm.find })
                        .disabled(self.finding || self.username.read(cx).value().trim().is_empty())
                        .on_click(cx.listener(|f, _, w, cx| f.find(w, cx))),
                ),
            )
            .children(self.lookup.clone().map(|s| div().text_xs().text_color(t::danger()).child(SharedString::from(s))))
    }

    /// Those picked, each with a click to take them out again.
    fn render_picked(&self, cx: &mut Context<Self>) -> Div {
        div().flex().flex_wrap().gap_1().children(self.picked.iter().enumerate().map(|(i, p)| {
            let p2 = p.clone();
            forms::chip(("ng-picked", i), "", true)
                .flex()
                .items_center()
                .gap_1()
                .child(tw::line(&p.name, px(14.)))
                .child(tw::icon("x", px(12.)).text_color(t::muted()))
                .on_click(cx.listener(move |f, _, w, cx| f.toggle(p2.clone(), w, cx)))
        }))
    }

    fn render_name(&self, cx: &mut Context<Self>) -> Div {
        let w = words();
        let chosen = self.photo.clone();
        div()
            .flex()
            .items_center()
            .gap_2()
            .children(chosen.clone().map(|p| img(std::path::PathBuf::from(p)).size(px(36.)).flex_none().rounded_full().object_fit(ObjectFit::Cover)))
            .child(div().flex_1().min_w(px(0.)).child(Input::new(&self.name)))
            .child(Button::new("ng-photo").small().ghost().label(if chosen.is_some() { w.change_photo } else { w.photo }).on_click(cx.listener(|f, _, w, cx| f.pick_photo(w, cx))))
            .when(chosen.is_some(), |d| {
                d.child(Button::new("ng-photo-remove").small().ghost().label(w.remove_photo).on_click(cx.listener(|f, _, _, cx| {
                    f.photo = None;
                    cx.notify();
                })))
            })
    }

    // ---- the shots and UI tests

    #[allow(dead_code)]
    pub fn debug_people(&self) -> &[NewMessagePerson] {
        &self.people
    }

    #[allow(dead_code)]
    pub fn debug_review(&self) -> Option<&IntroduceForm> {
        self.review.as_ref()
    }

    #[allow(dead_code)]
    pub fn debug_said(&self) -> Option<&str> {
        self.said.as_deref()
    }

    #[allow(dead_code)]
    pub fn debug_fill(&mut self, name: Option<&str>, message: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(n) = name {
            self.name.update(cx, |s, cx| s.set_value(n.to_string(), window, cx));
        }
        if let Some(m) = message {
            self.message.update(cx, |s, cx| s.set_value(m.to_string(), window, cx));
        }
    }
}

impl Render for NewGroupForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let w = words();
        let mut body = div().flex().flex_col().gap_3();
        let mut foot = div().flex().items_center().justify_end().gap_2().pt_1();
        if let Some(r) = &self.review {
            if let Some(e) = &r.existing {
                body = body.child(Checkbox::new("ng-existing").label(SharedString::from(e.label.clone())).checked(self.in_existing).on_click(cx.listener(|f, on, _, cx| {
                    f.in_existing = *on;
                    cx.notify();
                })));
            }
            body = body.child(div().flex().flex_col().child(forms::label(w.message.to_uppercase())).child(Textarea::new(&self.message)));
            if !self.in_existing {
                body = body.child(self.render_name(cx)).child(div().text_xs().text_color(t::muted()).child(SharedString::from(r.note.clone())));
            }
            foot = foot.child(Button::new("ng-back").ghost().label(w.back).disabled(self.busy).on_click(cx.listener(|f, _, _, cx| f.back(cx)))).child(
                Button::new("ng-go").primary().label(if self.busy { w.introducing } else { w.introduce }).disabled(!self.ready(cx)).on_click(cx.listener(|f, _, w, cx| f.go(w, cx))),
            );
        } else if self.introducing.is_some() {
            body = body.child(self.render_picker(cx));
        } else {
            body = body.child(div().text_xs().text_color(t::muted()).child(w.intro)).child(self.render_name(cx));
            if !self.picked.is_empty() {
                body = body.child(self.render_picked(cx));
            }
            body = body.child(self.render_picker(cx));
            if let Some(e) = &self.existing {
                let g = e.group.clone();
                body = body.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().flex_1().min_w(px(0.)).text_sm().text_color(t::text()).child(tw::line(&e.label, px(14.))))
                        .child(Button::new("ng-open-existing").small().ghost().label(w.open_existing).on_click(cx.listener(move |f, _, window, cx| {
                            window.close_dialog(cx);
                            let _ = f.app.update(cx, |a, cx| a.open_home_chat(g.clone(), cx));
                        }))),
                );
            }
            foot = foot.child(
                Button::new("ng-go").primary().label(if self.busy { w.creating } else { w.create }).disabled(!self.ready(cx)).on_click(cx.listener(|f, _, w, cx| f.go(w, cx))),
            );
        }
        if let Some(e) = self.said.clone() {
            body = body.child(div().text_sm().text_color(t::danger()).child(SharedString::from(e)));
        }
        let footed = self.review.is_some() || self.introducing.is_none();
        body.when(footed, |d| d.child(foot))
    }
}
