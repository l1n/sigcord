//! Closest friends, and what friends listen to. This computer can't see
//! what's playing, so it shows theirs and sends none, as an iPhone.

use crate::says::{Says as _, Words as _};
use super::*;
use gpui_kit::component::switch::Switch;

impl MapScreen {
    pub(super) fn render_closest(&mut self, cx: &mut Context<Self>) -> Div {
        let v = self.client.map_closest();
        let on = v.on;
        let mut col = div().flex().flex_col().gap_2().child(note(v.intro)).child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().flex_1().min_w_0().text_color(t::text_strong()).words(v.switch))
                .child(div().debug_selector(|| "map-closest-on".into()).child(Switch::new("map-closest-on").accessibility_label(v.switch).checked(on).on_click(cx.listener(|s, on: &bool, _, cx| {
                    s.client.map_set_closest(*on);
                    s.reload(cx);
                })))),
        );
        if on && v.friends.is_empty() {
            col = col.child(note(v.empty));
        }
        for (i, f) in v.friends.into_iter().enumerate() {
            let face = self.face(&f.aci, &f.name, 32., cx);
            col = col.child(self.person_line(("map-closest", i), face, &f.aci, &f.name, None, cx).debug_selector(move || format!("map-closest-{i}")));
        }
        col
    }

    pub(super) fn render_listening(&mut self, cx: &mut Context<Self>) -> Div {
        let v = self.client.map_listening();
        let mut col = div().flex().flex_col().gap_1().child(note(v.cannot));
        if v.rows.is_empty() {
            col = col.child(note(v.nobody));
        }
        for (i, r) in v.rows.into_iter().enumerate() {
            let face = self.face(&r.aci, &r.name, 32., cx);
            col = col.child(self.person_line(("map-listening", i), face, &r.aci, &r.name, r.line, cx).debug_selector(move || format!("map-listening-{i}")));
        }
        col
    }

    /// Someone in a list; a click goes to them, if they're on the map.
    fn person_line(&self, id: (&'static str, usize), face: Div, aci: &Aci, name: &str, line: Option<String>, cx: &mut Context<Self>) -> Stateful<Div> {
        let there = self.friend(&aci.0).is_some();
        let who = aci.clone();
        div()
            .id(id)
            .flex()
            .items_center()
            .gap_2()
            .p_1()
            .rounded(px(8.))
            .child(face)
            .child(div().flex_1().min_w_0().child(div().truncate().text_color(t::text_strong()).child(SharedString::from(name.to_string()))).children(line.map(note)))
            .when(there, |d| d.cursor_pointer().hover(|s| s.bg(t::hover_strong())).says(name.to_string()).on_click(cx.listener(move |s, _, _, cx| s.select(Some(who.clone()), cx))))
    }
}
