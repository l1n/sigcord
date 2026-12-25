//! "How Ada sees you": our own pin exactly as core sends it to that friend,
//! alone on the map, with what their card of us says.

use super::card::fact_icon;
use super::panel::GAP;
use super::pins::{doing_icon, ringed};
use super::*;

impl MapScreen {
    pub(super) fn see_as(&mut self, who: &Aci, cx: &mut Context<Self>) {
        self.come_back_here();
        self.to_page(Tab::SeenAs, cx);
        let seen = self.client.map_seen_as(who, None);
        if let Some((lat, lon)) = seen.pin.as_ref().and_then(|p| p.lat.zip(p.lon)) {
            let zoom = if seen.pin.as_ref().is_some_and(|p| p.mode == "approximate") { 12.2 } else { 15.6 };
            self.act(Act::Go { lat, lon, zoom: Some(zoom) }, cx);
        }
        self.seen = Some(seen);
        cx.notify();
    }

    /// Us, where they see us.
    pub(super) fn render_seen_pin(&mut self, cam: &Camera, w: f64, h: f64, cx: &mut Context<Self>) -> Option<AnyElement> {
        let pin = self.seen.as_ref()?.pin.clone()?;
        let (x, y) = cam.to_screen(pin.lat?, pin.lon?, w, h);
        let me = self.client.me();
        let name = self.client.display_name(&me);
        let face = self.face(&me, &name, 52., cx);
        let ring = match pin.mode.as_str() {
            "approximate" => t::warning(),
            "frozen" => t::link(),
            _ => t::text_strong(),
        };
        let status = pin.status.as_ref().map(|s| {
            div().px_1p5().rounded(px(8.)).bg(alpha(t::menu(), 0.94)).text_size(px(11.5)).text_color(t::text()).flex().items_center().gap_1().child(tw::icon(doing_icon(s.icon), px(11.)).text_color(t::muted())).child(div().min_w_0().truncate().child(SharedString::from(s.line.clone())))
        });
        Some(
            div()
                .debug_selector(|| "map-seen-pin".into())
                .absolute()
                .left(px(x as f32 - 100.))
                .top(px(y as f32 - 30.))
                .w(px(200.))
                .flex()
                .flex_col()
                .items_center()
                .gap_1()
                .child(ringed(face, ring))
                .children(status)
                .into_any_element(),
        )
    }

    /// Where they've no pin of us, the map says so in its middle.
    pub(super) fn render_unseen(&self, w: f64) -> Option<Div> {
        let s = self.seen.as_ref()?;
        if s.pin.as_ref().is_some_and(|p| p.lat.is_some()) {
            return None;
        }
        let left = (panel::width(w) + 2.0 * GAP) as f32;
        Some(
            div()
                .absolute()
                .left(px(left))
                .right_0()
                .top_0()
                .bottom_0()
                .bg(alpha(t::input_bg(), 0.93))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_2()
                .child(tw::icon(if s.pin.is_some() { "ghost" } else { "eye-off" }, px(44.)).text_color(t::muted()))
                .child(div().text_color(t::text()).child(SharedString::from(s.line.clone()))),
        )
    }

    pub(super) fn render_seen_page(&mut self, cx: &mut Context<Self>) -> Div {
        let Some(s) = self.seen.clone() else { return div() };
        let words = self.view.play_words;
        let mut col = div().debug_selector(|| "map-seen".into()).flex().flex_col().gap_2().child(div().text_color(t::text_strong()).font_weight(FontWeight::SEMIBOLD).child(SharedString::from(s.line.clone())));
        if let Some(p) = &s.pin {
            if let Some(x) = &p.status {
                col = col.child(div().flex().items_center().gap_2().child(tw::icon(doing_icon(x.icon), px(14.)).text_color(t::muted())).child(div().min_w_0().text_sm().child(SharedString::from(x.line.clone())))).children(x.aside.clone().map(note));
            }
            for x in &p.facts {
                col = col.child(div().flex().items_center().gap_2().child(tw::icon(fact_icon(x.icon), px(14.)).text_color(t::muted())).child(div().text_sm().child(SharedString::from(x.text.clone()))));
            }
        }
        let who = s.aci.clone();
        let change = Button::new("map-seen-change").small().primary().label(words.change).on_click(cx.listener(move |m, _, _, cx| {
            if m.view.source {
                m.share_with(&who, cx);
            } else {
                m.to_page(Tab::Sharing, cx);
            }
        }));
        let story = s.story.clone();
        let story = (!story.items.is_empty()).then(|| div().debug_selector(|| "map-seen-story".into()).child(Button::new("map-seen-story").small().outline().label(words.your_story).on_click(cx.listener(move |m, _, _, cx| m.play(story.clone(), Some(0), cx)))));
        col.child(div().pt_1().flex().flex_wrap().gap_2().child(div().debug_selector(|| "map-seen-change".into()).child(change)).children(story))
    }
}
