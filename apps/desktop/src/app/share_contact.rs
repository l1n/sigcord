//! Sending a contact card (docs/design/contact-cards.md): whom, from the
//! people Signal knows or typed in; then what of theirs goes, with the card
//! as they'll get it. The list, the rows, the preview and every word are
//! core's (`guild_core::share_contact`), the phone's too.

use super::*;
use gpui_kit::component::button::*;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::Input;
use gpui_kit::component::{Disableable as _, WindowExt as _};
use guild_core::new_message::NewMessagePerson;
use guild_core::share_contact::{view, words, Draft, Field, View, EMAIL_MAX, NAME_MAX, NUMBER_MAX};

impl GuildApp {
    /// The ⊕ menu's Contact, in that composer's chat or thread.
    pub(super) fn open_share_contact(&mut self, at: paste::Stage, window: &mut Window, cx: &mut Context<Self>) -> Option<Entity<ShareContact>> {
        let group = self.selected_gid()?;
        let thread = match at {
            paste::Stage::Channel => None,
            paste::Stage::Thread => Some(self.thread.as_ref().map(|t| (t.server.clone(), t.id.clone()))?),
        };
        self.composer_picker = None;
        let w = words();
        let field = |hint: &'static str, max: usize, window: &mut Window, cx: &mut Context<Self>| cx.new(|cx| InputState::new(window, cx).placeholder(hint).validate(move |s, _| s.chars().count() <= max));
        let search = forms::input(window, cx, w.search, "");
        let (name, number, email) = (field(w.name, NAME_MAX, window, cx), field(w.number, NUMBER_MAX, window, cx), field(w.email, EMAIL_MAX, window, cx));
        let (app, client, rt) = (cx.entity().downgrade(), self.client.clone(), self.rt.clone());
        let form = cx.new(|cx| {
            let mut subs = vec![cx.subscribe(&search, |f: &mut ShareContact, _, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    f.load(cx);
                }
            })];
            for i in [&name, &number, &email] {
                subs.push(cx.subscribe_in(i, window, |f: &mut ShareContact, _, ev: &InputEvent, w, cx| match ev {
                    InputEvent::PressEnter { .. } => f.send(w, cx),
                    _ => cx.notify(),
                }));
            }
            let mut f = ShareContact { app, client, rt, at, group, thread, search: search.clone(), name, number, email, people: vec![], loaded: false, fields: None, said: None, busy: false, _subs: subs };
            f.load(cx);
            f
        });
        let f = form.clone();
        window.open_dialog(cx, move |d, _, cx| d.title(f.read(cx).title()).w(px(460.)).child(f.clone()));
        search.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
        Some(form)
    }

    #[allow(dead_code)]
    pub fn debug_share_contact(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Entity<ShareContact>> {
        self.open_share_contact(paste::Stage::Channel, window, cx)
    }
}

pub struct ShareContact {
    app: WeakEntity<GuildApp>,
    /// As values, as New Group keeps them.
    client: Client,
    rt: crate::bridge::Rt,
    /// The composer it's from, whose reply it is if that says one.
    at: paste::Stage,
    /// Where it goes: the chat it was opened over.
    group: GroupId,
    /// Or that server's thread.
    thread: Option<(ServerId, String)>,
    search: Entity<InputState>,
    name: Entity<InputState>,
    number: Entity<InputState>,
    email: Entity<InputState>,
    /// Whom core offers for the search.
    people: Vec<NewMessagePerson>,
    loaded: bool,
    /// Theirs to tick, once someone's picked (or none: typed in); None
    /// while the list shows.
    fields: Option<Vec<Field>>,
    /// Why it didn't go.
    said: Option<String>,
    busy: bool,
    _subs: Vec<Subscription>,
}

impl ShareContact {
    fn title(&self) -> &'static str {
        if self.fields.is_some() { words().title } else { words().pick }
    }

    /// Core's people for what's searched.
    fn load(&mut self, cx: &mut Context<Self>) {
        let query = self.search.read(cx).value().to_string();
        let (c, asked) = (self.client.clone(), query.clone());
        let h = self.rt.spawn(async move { c.shareable_people(&asked).await });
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

    /// Someone from the list.
    pub fn pick(&mut self, who: Aci, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        let c = self.client.clone();
        let h = self.rt.spawn(async move { c.contact_draft(&who).await });
        cx.spawn_in(window, async move |this, cx| {
            let r = h.await;
            let _ = this.update_in(cx, |f, window, cx| {
                f.busy = false;
                match r {
                    Ok(d) => f.begin(d, window, cx),
                    Err(e) => f.said = Some(e.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// The form, from `d` (empty: typed in).
    pub fn begin(&mut self, d: Draft, window: &mut Window, cx: &mut Context<Self>) {
        for (i, v) in [(&self.name, &d.name), (&self.number, &d.number), (&self.email, &d.email)] {
            i.update(cx, |s, cx| s.set_value(v.clone(), window, cx));
        }
        (self.fields, self.said) = (Some(d.fields), None);
        self.name.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        (self.fields, self.said) = (None, None);
        self.search.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    fn draft(&self, cx: &App) -> Draft {
        let typed = |i: &Entity<InputState>| i.read(cx).value().to_string();
        Draft { name: typed(&self.name), number: typed(&self.number), email: typed(&self.email), fields: self.fields.clone().unwrap_or_default() }
    }

    pub fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let draft = self.draft(cx);
        if self.busy || self.fields.is_none() || draft.card().is_err() {
            return;
        }
        let (c, g, thread) = (self.client.clone(), self.group, self.thread.clone());
        let (in_thread, at) = (thread.is_some(), self.at);
        // (That composer's, if it's still over the same chat.)
        let reply = self.app.read_with(cx, |a, _| a.replying_at(at)).ok().flatten().filter(|r| r.group == g);
        let to = reply.clone();
        let h = self.rt.spawn(async move {
            match thread {
                Some((sid, id)) => c.share_contact_in_thread(&sid, &id, &draft, to.as_ref()).await,
                None => c.share_contact(&g, &draft, to.as_ref()).await,
            }
        });
        (self.busy, self.said) = (true, None);
        let app = self.app.clone();
        cx.spawn_in(window, async move |this, cx| {
            let r = match h.await {
                Ok(Ok(_)) => Ok(()),
                Ok(Err(e)) => Err(moderation::error_text(&e)),
                Err(e) => Err(e.to_string()),
            };
            let here = this.update_in(cx, |f, window, cx| {
                f.busy = false;
                match &r {
                    Ok(()) => window.close_dialog(cx),
                    Err(e) => f.said = Some(e.clone()),
                }
                cx.notify();
            });
            let _ = app.update(cx, |a, cx| {
                if r.is_ok() {
                    a.replied(at, reply, cx);
                }
                match (r, here.is_ok()) {
                    // (A thread goes to its end by itself: reload_thread.)
                    (Ok(()), _) if in_thread => {}
                    (Ok(()), _) => a.to_newest(),
                    (Err(e), false) => a.notify_error(e, cx),
                    (Err(_), true) => {}
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn face(&self, aci: &str, name: &str, size: f32, cx: &mut Context<Self>) -> Div {
        self.app.update(cx, |a, cx| a.face(aci, name, size, cx)).unwrap_or_else(|_| dm::avatar(aci, name, size))
    }

    fn render_list(&self, cx: &mut Context<Self>) -> Div {
        let w = words();
        let rows = self
            .people
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let (aci, who) = (p.aci.clone(), p.name.clone());
                people_picker::person_row(("sc-row", i), self.face(&p.aci, &p.name, 28., cx), &p.name, p.number.as_deref().filter(|n| *n != p.name))
                    .debug_selector(move || format!("sc-row-{who}"))
                    .on_click(cx.listener(move |f, _, w, cx| f.pick(Aci(aci.clone()), w, cx)))
                    .into_any_element()
            })
            .collect();
        let type_in = div()
            .id("sc-type")
            .debug_selector(|| "sc-type".into())
            .px_2()
            .py_1p5()
            .flex()
            .items_center()
            .gap_3()
            .rounded(px(4.))
            .cursor_pointer()
            .hover(|s| s.bg(t::hover_strong()))
            .child(div().size(px(28.)).flex_none().rounded_full().bg(t::chip()).flex().items_center().justify_center().child(tw::icon("pencil", px(15.)).text_color(t::muted())))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(div().text_color(t::text_strong()).font_weight(FontWeight::MEDIUM).child(w.type_in))
                    .child(div().text_xs().text_color(t::muted()).child(w.type_in_note)),
            )
            .says(guild_core::spoken::line([w.type_in.to_string(), w.type_in_note.to_string()]))
            .on_click(cx.listener(|f, _, w, cx| f.begin(Draft::default(), w, cx)));
        people_picker::picker("sc-list", &self.search, rows, (self.loaded && self.people.is_empty()).then_some(w.nobody)).child(div().h(px(1.)).bg(t::border())).child(type_in)
    }

    fn render_form(&self, fields: &[Field], v: View, cx: &mut Context<Self>) -> Div {
        let w = words();
        let mut ticks = div().flex().flex_col().gap_2();
        for (i, r) in v.rows.iter().enumerate() {
            let kind = fields[i].kind;
            ticks = ticks.child(
                div()
                    .debug_selector(move || format!("sc-tick-{kind:?}"))
                    .flex()
                    .flex_col()
                    .child(Checkbox::new(("sc-tick", i)).label(SharedString::from(r.title.clone())).checked(r.on).on_click(cx.listener(move |f, on: &bool, _, cx| {
                        if let Some(x) = f.fields.as_mut().and_then(|l| l.get_mut(i)) {
                            x.on = *on;
                        }
                        cx.notify();
                    })))
                    .child(div().pl(px(26.)).text_xs().text_color(t::muted()).words(r.note.clone())),
            );
        }
        let face = v.photo.as_deref().map(|who| self.face(who, &v.preview.name, 48., cx));
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(div().text_sm().text_color(t::muted()).words(w.note))
            .child(div().flex().flex_col().child(forms::label(w.name.to_uppercase())).child(Input::new(&self.name).aria_label(w.name)))
            .when(!v.rows.is_empty(), |d| d.child(div().flex().flex_col().child(forms::label(w.choose.to_uppercase())).child(ticks)))
            .child(div().flex().flex_col().gap_2().child(Input::new(&self.number)).child(Input::new(&self.email)))
            .child(div().flex().flex_col().child(forms::label(w.preview.to_uppercase())).child(div().debug_selector(|| "sc-preview".into()).child(special::contact_preview(&v.preview, face))))
    }

    #[cfg(test)]
    pub(super) fn debug_view(&self, cx: &App) -> Option<View> {
        self.fields.as_ref().map(|_| view(&self.draft(cx)))
    }

    #[cfg(test)]
    pub(super) fn debug_people(&self) -> &[NewMessagePerson] {
        &self.people
    }

    /// As typed.
    #[allow(dead_code)]
    pub fn debug_fill(&mut self, name: &str, number: &str, email: &str, window: &mut Window, cx: &mut Context<Self>) {
        for (i, v) in [(&self.name, name), (&self.number, number), (&self.email, email)] {
            i.update(cx, |s, cx| s.set_value(v.to_string(), window, cx));
        }
        cx.notify();
    }
}

impl Render for ShareContact {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let said = |why: String, red: bool| div().text_sm().text_color(if red { t::danger_text() } else { t::muted() }).words(why);
        let body = div().flex().flex_col().gap_3();
        let Some(fields) = self.fields.clone() else {
            return body.child(self.render_list(cx)).children(self.said.clone().map(|e| said(e, true)));
        };
        let v = view(&self.draft(cx));
        let refused = v.refused;
        let why = self.said.clone().map(|e| said(e, true)).or(refused.map(|r| said(r.into(), false)));
        body.child(self.render_form(&fields, v, cx)).child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().flex_1().min_w(px(0.)).children(why))
                .child(Button::new("sc-back").ghost().label("Back").on_click(cx.listener(|f, _, w, cx| f.back(w, cx))))
                .child(Button::new("sc-send").debug_selector(|| "sc-send".into()).primary().label(words().send).loading(self.busy).disabled(self.busy || refused.is_some()).on_click(cx.listener(|f, _, w, cx| f.send(w, cx)))),
        )
    }
}
