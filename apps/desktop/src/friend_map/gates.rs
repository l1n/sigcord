//! Our rules by place and by closeness (guild_core::friend_map::gates): their
//! page in the map's settings, their part of someone's share editor, and what
//! to choose before a trip they'd hide part of. Core has the words and says
//! what holds.

use super::*;
use gpui_kit::component::switch::Switch;
use guild_core::friend_map::gates::{AreaView, Choice, City, Instead, PersonRules, Spot, TripAsk};

fn instead(id: &str) -> Option<Instead> {
    match id {
        "approximate" => Some(Instead::Approximate),
        "nothing" => Some(Instead::Nothing),
        _ => None,
    }
}

fn city(id: &str) -> City {
    match id {
        "off" => City::Off,
        "approximate" => City::Approximate,
        "nothing" => City::Nothing,
        _ => City::Usual,
    }
}

impl MapScreen {
    /// Core's choices in a row; `id` names them for the tests.
    fn render_choices(&self, id: String, choices: Vec<Choice>, cx: &mut Context<Self>, pick: impl Fn(&mut Self, &'static str, &mut Context<Self>) + Clone + 'static) -> Div {
        let mut row = div().flex().flex_wrap().gap_1();
        for (i, c) in choices.into_iter().enumerate() {
            let (pick, name) = (pick.clone(), format!("{id}-{}", c.id));
            row = row.child(
                div().debug_selector(move || name.clone()).child(
                    Button::new(SharedString::from(format!("{id}{i}")))
                        .small()
                        .label(SharedString::from(c.label))
                        .when(c.chosen, |b| b.primary())
                        .when(!c.chosen, |b| b.outline())
                        .on_click(cx.listener(move |s, _, _, cx| pick(s, c.id, cx))),
                ),
            );
        }
        row
    }

    fn switch_close(&mut self, who: Aci, on: bool, cx: &mut Context<Self>) {
        let c = self.client.clone();
        self.run(cx, async move { c.map_close(&who, on).await; Ok(()) }, |_, _, _| {});
    }

    /// Those ticked as close friends in the open picker, once one is.
    pub(super) fn close_ticked(&mut self, who: &Aci, cx: &mut Context<Self>) {
        if let Some(on) = self.close_pick.as_ref().map(|to| to.contains(who)) {
            self.switch_close(who.clone(), on, cx);
        }
    }

    /// In someone's share editor: a close friend or not, what they get in
    /// another city, and what a rule makes of it now.
    pub(super) fn render_person_rules(&mut self, who: &Aci, share: &Share, cx: &mut Context<Self>) -> Option<Div> {
        let v = self.client.map_person_rules(who, share, None);
        if !v.shown {
            return None;
        }
        let aci = who.clone();
        let close = div()
            .flex()
            .items_center()
            .gap_2()
            .child(div().flex_1().min_w_0().text_sm().child(v.close.label))
            .child(div().debug_selector(|| "map-close-friend".into()).child(Switch::new("map-close-friend").checked(v.close.on).on_click(cx.listener(move |s, on: &bool, _, cx| s.switch_close(aci.clone(), *on, cx)))));
        let mut col = div().pt_1().flex().flex_col().gap_1().child(close).child(note(v.close.note));
        if v.city_shown {
            let (aci, share, close) = (who.clone(), share.clone(), v.close.on);
            col = col.child(div().pt_1().text_sm().child(v.city.label)).child(self.render_choices("map-person-city".into(), v.city.choices, cx, move |s, id, cx| {
                let (c, who, share) = (s.client.clone(), aci.clone(), share.clone());
                let rules = PersonRules { close, city: city(id) };
                s.run(cx, async move { c.map_share_as(&who, share, Some(rules)).await }, |_, _, _| {});
            }));
            col = col.child(note(v.city.note));
        }
        Some(col.children(v.now.map(|now| div().debug_selector(|| "map-rule-now".into()).child(note(now).text_color(t::text_strong())))))
    }

    pub(super) fn render_gates(&mut self, cx: &mut Context<Self>) -> Div {
        let v = self.view.gates.clone();
        let mut col = div().debug_selector(|| "map-gates".into()).flex().flex_col().gap_1().child(note(v.intro)).children(v.note.map(|n| note(n).text_color(t::text_strong())));
        col = col.child(section(v.close_title.to_uppercase())).child(note(v.close_note));
        if self.close_pick.is_some() {
            col = col.child(self.render_ticks(cx)).child(div().flex().child(Button::new("map-close-done").small().primary().label(WORDS.close).on_click(cx.listener(|s, _, _, cx| {
                s.close_pick = None;
                cx.notify();
            }))));
        } else {
            if v.close.is_empty() {
                col = col.child(note(v.close_nobody));
            }
            for p in &v.close {
                let face = self.face(&p.aci, &p.name, 24.0, cx);
                let name = p.name.clone();
                col = col.child(div().debug_selector(move || format!("map-close-{name}")).flex().items_center().gap_2().py_1().child(face).child(div().flex_1().min_w_0().truncate().text_color(t::text_strong()).child(SharedString::from(p.name.clone()))));
            }
            let close: BTreeSet<Aci> = v.close.iter().map(|p| p.aci.clone()).collect();
            col = col.child(div().flex().child(div().debug_selector(|| "map-close-add".into()).child(Button::new("map-close-add").small().outline().label(v.close_add).on_click(cx.listener(move |s, _, _, cx| {
                s.close_pick = Some(close.clone());
                cx.notify();
            })))));
        }
        col = col.child(section(v.areas_title.to_uppercase())).child(note(v.areas_note));
        if v.areas.is_empty() {
            col = col.child(note(v.areas_empty));
        }
        for (i, a) in v.areas.into_iter().enumerate() {
            col = col.child(self.render_area(i, a, v.size_label, cx));
        }
        col.child(section(v.city.label.to_uppercase()))
            .child(note(v.city_for))
            .child(self.render_choices("map-city".into(), v.city.choices, cx, |s, id, cx| {
                let c = s.client.clone();
                s.run(cx, async move { c.map_city(instead(id)).await; Ok(()) }, |_, _, _| {});
            }))
            .child(note(v.city.note))
    }

    fn render_area(&mut self, i: usize, a: AreaView, size_label: &'static str, cx: &mut Context<Self>) -> Div {
        let Some(spot) = a.id.map(Spot::Area).or(a.place.map(Spot::Place)) else { return div() };
        let set = |spot: Spot, radius: Option<u32>, show: Option<Instead>| {
            move |s: &mut Self, cx: &mut Context<Self>| {
                let (c, spot) = (s.client.clone(), spot.clone());
                s.run(cx, async move { c.map_area(&spot, radius, show).await }, |s, _, _| s.said = None);
            }
        };
        let (to, now) = (spot.clone(), instead(a.show));
        let mut col = div()
            .py_1()
            .flex()
            .flex_col()
            .gap_1()
            .child(div().flex().items_center().gap_2().child(tw::icon(place_icon(a.kind), px(16.)).text_color(t::muted())).child(div().min_w_0().truncate().text_color(t::text_strong()).child(SharedString::from(a.name))))
            .child(self.render_choices(format!("map-area-{i}"), a.choices, cx, move |s, id, cx| set(to.clone(), None, instead(id))(s, cx)));
        if !a.sizes.is_empty() {
            let mut sizes = div().flex().flex_wrap().items_center().gap_1().child(note(size_label));
            for (j, z) in a.sizes.into_iter().enumerate() {
                let change = set(spot.clone(), Some(z.radius_m), now);
                sizes = sizes.child(
                    Button::new(SharedString::from(format!("map-area-size-{i}-{j}"))).xsmall().label(SharedString::from(z.label)).when(z.chosen, |b| b.primary()).when(!z.chosen, |b| b.ghost()).on_click(cx.listener(move |s, _, _, cx| change(s, cx))),
                );
            }
            col = col.child(sizes);
        }
        col
    }

    /// Before setting out: whether to show those our rules hold it from the
    /// whole way.
    pub(super) fn render_trip_ask(&self, ask: TripAsk, cx: &mut Context<Self>) -> Div {
        div()
            .debug_selector(|| "map-trip-ask".into())
            .pt_2()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().text_color(t::text_strong()).font_weight(FontWeight::SEMIBOLD).child(SharedString::from(ask.title)))
            .child(note(ask.text))
            .child(div().debug_selector(|| "map-trip-keep".into()).child(Button::new("map-trip-keep").w_full().small().primary().label(ask.keep).on_click(cx.listener(|s, _, _, cx| s.set_off(false, cx)))))
            .child(div().debug_selector(|| "map-trip-open".into()).child(Button::new("map-trip-open").w_full().small().outline().label(ask.open).on_click(cx.listener(|s, _, _, cx| s.set_off(true, cx)))))
            .child(Button::new("map-trip-ask-cancel").w_full().small().ghost().label(ask.cancel).on_click(cx.listener(|s, _, _, cx| {
                s.trip_ask = None;
                cx.notify();
            })))
    }
}
