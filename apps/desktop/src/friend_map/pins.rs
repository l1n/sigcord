//! Everyone on the map: faces with their words, several at one spot, and
//! those off its edge. Who gathers, where the words go and who's at the
//! edge are core's (guild_core::map_stage); this draws them.

use crate::app::TooltipText as _;
use crate::says::Says as _;
use super::*;
use guild_core::map_stage::look::{self, Battery, Look};
use guild_core::map_stage::{Edge, Side, Spot, ME};

/// Faces, across, without their rings. Core leaves room for these.
const FACE: f32 = 54.;
const CHOSEN: f32 = 68.;
const GATHERED: f32 = 46.;
/// A ring, both sides.
const RING: f32 = 7.;
/// How wide a pin's words may be.
const WORDS_W: f32 = 156.;
const EDGE_FACE: f32 = 34.;

/// Which picture goes with what someone's doing, for core's name for it.
pub(super) fn doing_icon(icon: &str) -> &'static str {
    match icon {
        "home" | "friend_home" => "house",
        "work" => "briefcase",
        "place" | "spot" => "map-pin",
        "walking" => "footprints",
        "cycling" => "bike",
        "driving" => "car",
        "train" => "train-front",
        "plane" => "plane",
        "with" | "met" => "users",
        "on_my_way" | "trip" => "navigation",
        "arriving" | "arrived" => "flag",
        "offline" => "cloud-off",
        "approximate" => "circle-dashed",
        "frozen" => "snowflake",
        "ghost" => "ghost",
        _ => "info",
    }
}

/// A pin's ring: grey when stale, green when live, else by mode (plain,
/// the theme's strongest text colour, when precise). Their story unseen,
/// it's ours to open: the accent.
pub(super) fn ring_color(f: &FriendView) -> Rgba {
    if f.story.unseen > 0 {
        t::accent()
    } else if f.stale {
        t::faint()
    } else if f.live {
        t::green()
    } else {
        match f.mode.as_str() {
            "approximate" => t::warning(),
            "frozen" => t::link(),
            _ => t::text_strong(),
        }
    }
}

pub(super) fn lifted<E: Styled>(e: E, blur: f32) -> E {
    e.shadow(vec![BoxShadow { color: hsla(0., 0., 0., 0.35), offset: point(px(0.), px(2.)), blur_radius: px(blur), spread_radius: px(0.), inset: false }])
}

pub(super) fn ringed(face: Div, color: Rgba) -> Div {
    lifted(div().p(px(RING / 2.)).rounded_full().bg(color), 8.).child(face)
}

/// Low or charging; core says when there's one at all.
pub(super) fn battery(b: &Battery) -> Div {
    let ink = if b.low { t::on_fill() } else { t::text_strong() };
    div()
        .px_1()
        .rounded(px(8.))
        .border_1()
        .border_color(t::chat())
        .bg(if b.low { t::danger() } else { t::menu() })
        .text_size(px(10.))
        .font_weight(FontWeight::BOLD)
        .text_color(ink)
        .flex()
        .items_center()
        .gap_0p5()
        .when(b.charging, |d| d.child(tw::icon("zap", px(9.)).text_color(ink)))
        .child(SharedString::from(b.text.clone()))
}

/// What they're doing, on their face, where there's no room for the words.
fn doing_mark(f: &FriendView) -> Option<Div> {
    let s = f.status.as_ref()?;
    Some(
        div()
            .absolute()
            .left(px(-4.))
            .bottom(px(-4.))
            .size(px(21.))
            .rounded_full()
            .border_2()
            .border_color(t::menu())
            .bg(t::text_strong())
            .flex()
            .items_center()
            .justify_center()
            .child(tw::icon(doing_icon(s.icon), px(12.)).text_color(t::menu())),
    )
}

/// Who's there and what they say, on a plate that reads over any map.
fn words(s: &Spot, wide: f32, tall: f32, name: String, line: Option<(Option<&'static str>, String)>) -> Div {
    let name = div().max_w_full().truncate().font_weight(FontWeight::BOLD).text_color(t::text_strong()).child(SharedString::from(name));
    let plate = |d: Div| d.max_w_full().px_1p5().rounded(px(8.)).bg(alpha(t::menu(), 0.94));
    let (x, y) = (s.x as f32, s.y as f32);
    if s.side == Side::On {
        // Hemmed in: the name across the photo's foot, no wider than it is.
        let at = div().absolute().left(px(x - wide / 2.)).top(px(y + tall / 2. - 18.)).w(px(wide)).flex().justify_center();
        return at.child(plate(div()).text_size(px(11.)).line_height(px(16.)).child(name));
    }
    let said = plate(div())
        .flex()
        .flex_col()
        .map(|d| match s.side {
            Side::Right => d.items_start(),
            Side::Left => d.items_end(),
            _ => d.items_center(),
        })
        .text_size(px(13.))
        .line_height(px(17.))
        .child(name)
        .children(line.map(|(icon, text)| {
            div()
                .max_w_full()
                .flex()
                .items_center()
                .gap_1()
                .text_size(px(11.5))
                .line_height(px(17.))
                .text_color(t::text())
                .children(icon.map(|i| tw::icon(i, px(11.)).text_color(t::muted())))
                .child(div().min_w_0().truncate().child(SharedString::from(text)))
        }));
    let at = div().absolute().w(px(WORDS_W)).flex();
    let level = |d: Div| d.top(px(y - 40.)).h(px(80.)).items_center();
    match s.side {
        // Up from the photo's top: a box that ends there.
        Side::Above => at.left(px(x - WORDS_W / 2.)).top(px(y - tall / 2. - 4. - 60.)).h(px(60.)).items_end().justify_center(),
        Side::Right => level(at).left(px(x + wide / 2. + 5.)).justify_start(),
        Side::Left => level(at).left(px(x - wide / 2. - 5. - WORDS_W)).justify_end(),
        _ => at.left(px(x - WORDS_W / 2.)).top(px(y + tall / 2. + 3.)).justify_center(),
    }
    .child(said)
}

impl MapScreen {
    /// Our own face, or our dot's worth of one, edged in our colour.
    fn our_face(&mut self, size: f32, cx: &mut Context<Self>) -> Div {
        let me = self.client.me();
        let name = self.client.display_name(&me);
        let face = self.face(&me, &name, size, cx);
        lifted(div().p(px(3.)).rounded_full().bg(t::accent()), 6.).child(face)
    }

    pub(super) fn friend(&self, key: &str) -> Option<&FriendView> {
        self.view.friends.iter().find(|f| f.aci.0 == key)
    }

    /// A way to go or to look, for each face that has one.
    pub(super) fn marks(&self, spots: &[Spot], edges: &[Edge]) -> paint::Marks {
        let mut m = paint::Marks::default();
        for s in spots {
            if let Some(from) = s.from {
                m.threads.push((from, (s.x, s.y)));
            }
            if let (Some(turn), Some(f)) = (s.heading, self.friend(&s.keys[0])) {
                let size = if self.selected.as_ref() == Some(&f.aci) { CHOSEN } else { FACE };
                m.arrows.push(paint::Arrow { x: s.x, y: s.y, radius: size as f64 / 2.0 + 5.0, turn, color: ring_color(f) });
            }
        }
        for e in edges {
            m.arrows.push(paint::Arrow { x: e.x, y: e.y, radius: EDGE_FACE as f64 / 2.0 + 3.0, turn: e.turn, color: t::menu() });
        }
        m
    }

    pub(super) fn render_spots(&mut self, spots: &[Spot], now: f64, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let ms = guild_core::ids::now_ms();
        let mut out = vec![];
        for s in spots {
            let given = self.gives(s, now);
            let mut s = s.clone();
            (s.x, s.y) = (s.x + given.0, s.y + given.1);
            if s.keys.len() == 1 && s.keys[0] == ME {
                // Not for clicking: a sticker under it still is.
                let face = self.our_face(42., cx);
                out.push(div().absolute().debug_selector(|| "map-me".into()).left(px(s.x as f32 - 24.)).top(px(s.y as f32 - 24.)).child(face).into_any_element());
                continue;
            }
            let who: Vec<FriendView> = s.keys.iter().filter_map(|k| self.friend(k)).cloned().collect();
            if who.is_empty() {
                continue;
            }
            let looks: Vec<Look> = who.iter().map(|f| look::friend(f, ms)).collect();
            let line = |f: &FriendView, l: &Look| l.pin.clone().map(|p| (f.status.as_ref().map(|s| doing_icon(s.icon)), p));
            let (photo, wide, tall, name, said) = if s.keys.len() == 1 {
                let f = &who[0];
                let size = if self.selected.as_ref() == Some(&f.aci) { CHOSEN } else { FACE };
                let face = self.face(&f.aci, &f.name, size, cx);
                let photo = div()
                    .relative()
                    .child(ringed(face, ring_color(f)))
                    .children(looks[0].battery.as_ref().map(|b| div().absolute().right(px(-8.)).map(|d| if s.side == Side::On { d.top(px(-4.)) } else { d.bottom(px(-2.)) }).child(battery(b))))
                    .when(!s.line, |d| d.children(doing_mark(f)));
                (photo, size + RING, size + RING, f.name.clone(), line(f, &looks[0]).filter(|_| s.line))
            } else {
                let me = s.keys.iter().any(|k| k == ME);
                // Two stand side by side; more overlap.
                let n = who.len() + me as usize;
                let step = if n == 2 { 42. } else { 28. };
                let shown = who.len().min(if me { 2 } else { 3 });
                let faces = shown + me as usize;
                let rest = n - faces;
                let wide = GATHERED + RING + step * (faces - 1 + (rest > 0) as usize) as f32;
                let mut photo = div().relative().w(px(wide)).h(px(GATHERED + RING));
                if rest > 0 {
                    let more = lifted(div().size(px(GATHERED + RING)).rounded_full().bg(t::menu()).border_2().border_color(t::text_strong()), 6.)
                        .flex()
                        .items_center()
                        .justify_center()
                        .pl_3()
                        .font_weight(FontWeight::BOLD)
                        .text_color(t::text_strong())
                        .child(SharedString::from(format!("+{rest}")));
                    photo = photo.child(div().absolute().left(px(step * faces as f32)).top_0().child(more));
                }
                if me {
                    let ours = self.our_face(GATHERED, cx);
                    photo = photo.child(div().absolute().left(px(step * shown as f32)).top_0().child(ours));
                }
                // The first over the rest.
                for i in (0..shown).rev() {
                    let f = &who[i];
                    let face = self.face(&f.aci, &f.name, GATHERED, cx);
                    photo = photo.child(
                        div()
                            .absolute()
                            .left(px(step * i as f32))
                            .top_0()
                            .child(ringed(face, ring_color(f)))
                            // With one friend their line is written out below.
                            .when(who.len() > 1, |d| d.children(doing_mark(f)))
                            .children(looks[i].battery.as_ref().map(|b| div().absolute().left(px(-8.)).top(px(-4.)).child(battery(b)))),
                    );
                }
                let mut names: Vec<&str> = if me { vec![look::WORDS.you.text()] } else { vec![] };
                names.extend(who.iter().map(|f| f.name.as_str()));
                let said = if who.len() == 1 { line(&who[0], &looks[0]).filter(|_| s.line) } else { None };
                (photo, wide, GATHERED + RING, look::together(&names), said)
            };
            // With us alone, theirs is the only card there is.
            let one = (who.len() == 1).then(|| who[0].aci.clone());
            let selector = if s.keys.len() == 1 { format!("map-pin-{}", who[0].name) } else { format!("map-together-{}", s.keys.len()) };
            let id = SharedString::from(format!("map-spot-{}", s.keys.join(" ")));
            // Who's here and what each is doing, room for it on the map or not.
            let mut names: Vec<&str> = if s.keys.iter().any(|k| k == ME) { vec![look::WORDS.you.text()] } else { vec![] };
            names.extend(who.iter().map(|f| f.name.as_str()));
            let said_of = look::spot(&names, &who.iter().zip(&looks).map(|(f, l)| (f.name.as_str(), l.line.as_str())).collect::<Vec<_>>());
            out.push(words(&s, wide, tall, name, said).into_any_element());
            let keys = s.keys.clone();
            out.push(
                div()
                    .id(ElementId::Name(id))
                    .debug_selector(move || selector.clone())
                    .absolute()
                    .left(px(s.x as f32 - wide / 2.))
                    .top(px(s.y as f32 - tall / 2.))
                    .w(px(wide))
                    .h(px(tall))
                    .cursor_pointer()
                    .child(photo)
                    // Not occluding: the wheel over a face still zooms.
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .says(said_of)
                    .on_click(cx.listener(move |m, _, window, cx| {
                        window.blur(cx);
                        match &one {
                            Some(who) => m.select(Some(who.clone()), cx),
                            None => m.act(Act::Open { keys: keys.clone() }, cx),
                        }
                    }))
                    .into_any_element(),
            );
        }
        out
    }

    /// Friends off the map: a face, which way (marks), and how far.
    pub(super) fn render_edges(&mut self, edges: &[Edge], cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = vec![];
        for e in edges {
            let Some(f) = self.friend(&e.keys[0]).cloned() else { continue };
            let face = self.face(&f.aci, &f.name, EDGE_FACE, cx);
            let names: Vec<String> = e.keys.iter().filter_map(|k| self.friend(k)).map(|f| f.name.clone()).collect();
            let names = look::together(&names.iter().map(|n| n.as_str()).collect::<Vec<_>>());
            let (keys, name) = (e.keys.clone(), f.name.clone());
            out.push(
                div()
                    .id(ElementId::Name(format!("map-edge-{}", f.aci.0).into()))
                    .debug_selector(move || format!("map-edge-{name}"))
                    .absolute()
                    .left(px(e.x as f32 - 32.))
                    .top(px(e.y as f32 - 32.))
                    .size(px(64.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .child(lifted(div().p(px(3.)).rounded_full().bg(t::menu()), 5.).child(face))
                    .child(
                        div().absolute().bottom(px(3.)).left_0().right_0().flex().justify_center().child(
                            div().px_1p5().rounded(px(8.)).bg(t::menu()).text_size(px(10.)).font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).child(SharedString::from(e.away.clone())),
                        ),
                    )
                    .when(e.keys.len() > 1, |d| {
                        d.child(
                            div()
                                .absolute()
                                .right(px(6.))
                                .top(px(6.))
                                .size(px(17.))
                                .rounded_full()
                                .bg(t::accent())
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(10.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(t::on_accent())
                                .child(SharedString::from(e.keys.len().to_string())),
                        )
                    })
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .tooltip_text(names.clone())
                    .says(guild_core::spoken::line([names, e.away.clone()]))
                    .on_click(cx.listener(move |m, _, _, cx| match &keys[..] {
                        [_] => m.select(Some(f.aci.clone()), cx),
                        _ => m.act(Act::Fit { keys: keys.clone() }, cx),
                    }))
                    .into_any_element(),
            );
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::doing_icon;
    use core::prelude::v1::test;

    #[test]
    fn every_status_has_a_picture() {
        for icon in ["home", "work", "place", "friend_home", "spot", "walking", "cycling", "driving", "train", "plane", "with", "on_my_way", "arriving", "offline", "approximate", "frozen", "ghost", "trip", "arrived", "met"] {
            assert_ne!(doing_icon(icon), "info", "{icon}");
        }
    }
}
