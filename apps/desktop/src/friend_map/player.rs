//! Someone's last 24 hours on the map: a moment at a time, the map going to
//! each, a journey drawn as they go along it. ←/→ go back and on, Escape
//! leaves, and a reply goes to our chat with them. The moments and their
//! words are core's (guild_core::friend_map::story).

use crate::says::{Says as _, Words as _};
use super::panel::GAP;
use super::pins::{doing_icon, lifted, ringed};
use super::*;
use guild_core::map_stage::look::WORDS;

/// How long each shows, and how long a journey is drawn for.
const EACH: f64 = 6000.0;
const DRAWN: f64 = 2200.0;
/// The words' card: its width, and about its height.
const CARD: f64 = 460.0;
pub(super) const TALL: f64 = 236.0;

pub(super) struct Player {
    pub(super) view: StoryView,
    pub(super) at: usize,
    /// Shown for this long before `since`; None: paused.
    ran: f64,
    since: Option<f64>,
    /// When the map set off for it.
    began: f64,
}

impl Player {
    fn elapsed(&self, now: f64) -> f64 {
        self.ran + self.since.map_or(0.0, |s| now - s)
    }
}

/// `part` of a way, from its start, and where that ends.
fn along(way: &[(f64, f64)], part: f64) -> (Vec<(f64, f64)>, Option<(f64, f64)>) {
    let steps: Vec<f64> = way.windows(2).map(|p| (p[1].0 - p[0].0).hypot(p[1].1 - p[0].1)).collect();
    let mut left = steps.iter().sum::<f64>() * part.clamp(0.0, 1.0);
    let mut out: Vec<(f64, f64)> = way.first().copied().into_iter().collect();
    for (p, step) in way.windows(2).zip(steps) {
        if left <= 0.0 {
            break;
        }
        let t = if step > 0.0 { (left / step).min(1.0) } else { 1.0 };
        out.push((p[0].0 + (p[1].0 - p[0].0) * t, p[0].1 + (p[1].1 - p[0].1) * t));
        left -= step;
    }
    let end = out.last().copied();
    (out, end)
}

impl MapScreen {
    /// Play it, from `at` or the first we haven't seen.
    pub(super) fn play(&mut self, view: StoryView, at: Option<usize>, cx: &mut Context<Self>) {
        let at = at.unwrap_or_else(|| view.items.iter().position(|i| !i.seen).unwrap_or(0));
        self.come_back_here();
        let now = self.now();
        (self.picked, self.trip_pick) = (None, None);
        self.stickers.close();
        self.player = Some(Player { view, at: 0, ran: 0.0, since: Some(now), began: now });
        self.play_at(at, cx);
    }

    fn play_at(&mut self, at: usize, cx: &mut Context<Self>) {
        let now = self.now();
        let Some(p) = self.player.as_mut() else { return };
        (p.at, p.ran, p.began) = (at, 0.0, now);
        p.since = p.since.map(|_| now);
        if let Some(i) = p.view.items.get(at) {
            if let Some(who) = &p.view.aci {
                self.client.map_story_seen(who, Some(&i.id));
            }
            self.acts.push(Act::Go { lat: i.lat, lon: i.lon, zoom: Some(if i.path.len() > 1 { 14.8 } else { 16.0 }) });
        }
        cx.notify();
    }

    /// On or back; on from the last, it's over.
    pub(super) fn play_step(&mut self, by: i32, cx: &mut Context<Self>) {
        let Some(p) = &self.player else { return };
        match p.at as i32 + by {
            n if n < 0 => self.play_at(0, cx),
            n if n as usize >= p.view.items.len() => {
                self.stop_playing(cx);
            }
            n => self.play_at(n as usize, cx),
        }
    }

    /// False: nothing was playing.
    pub(super) fn stop_playing(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(p) = self.player.take() else { return false };
        // Back to whoever's card it was opened from.
        if let Some(who) = self.selected.clone().filter(|w| p.view.aci.as_ref() == Some(w)) {
            self.story = Some(self.client.map_story(Some(&who)));
            self.acts.push(Act::Follow { key: Some(who.0) });
        }
        self.reload(cx);
        true
    }

    fn pause(&mut self, on: bool, cx: &mut Context<Self>) {
        let now = self.now();
        if let Some(p) = self.player.as_mut() {
            p.ran = p.elapsed(now);
            p.since = (!on).then_some(now);
        }
        cx.notify();
    }

    /// Time passes: when the next frame's wanted.
    pub(super) fn play_on(&mut self, now: f64, window: &Window, cx: &mut Context<Self>) -> Option<f64> {
        let typing = self.message.read(cx).focus_handle(cx).is_focused(window);
        let p = self.player.as_mut()?;
        if typing {
            // Held where it is while a reply's written.
            p.ran = p.elapsed(now);
            p.since = p.since.map(|_| now);
        }
        let drawing = !self.still && now - p.began < DRAWN && p.view.items.get(p.at).is_some_and(|i| i.path.len() > 1);
        if p.since.is_some() && !p.view.items.is_empty() && p.elapsed(now) >= EACH {
            self.play_step(1, cx);
            return Some(0.0);
        }
        let p = self.player.as_ref()?;
        if drawing {
            Some(0.0)
        } else {
            // The bar moves on.
            p.since.filter(|_| !typing && !p.view.items.is_empty()).map(|_| 50.0)
        }
    }

    /// The way they went, and who was there.
    pub(super) fn render_moment(&mut self, cam: &Camera, w: f64, h: f64, now: f64, cx: &mut Context<Self>) -> (Vec<(f64, f64)>, Option<AnyElement>) {
        let still = self.still;
        let Some((item, who, name, began)) = self.player.as_ref().and_then(|p| Some((p.view.items.get(p.at)?.clone(), p.view.aci.clone(), p.view.name.clone(), p.began))) else { return (vec![], None) };
        let way: Vec<(f64, f64)> = item.path.iter().map(|p| cam.to_screen(p.0, p.1, w, h)).collect();
        let t = if still { 1.0 } else { ((now - began) / DRAWN).clamp(0.0, 1.0) };
        let eased = if t < 0.5 { 2.0 * t * t } else { 1.0 - (2.0 - 2.0 * t).powi(2) / 2.0 };
        let (drawn, end) = if way.len() > 1 { along(&way, eased) } else { (vec![], None) };
        let (x, y) = end.unwrap_or_else(|| cam.to_screen(item.lat, item.lon, w, h));
        let me = self.client.me();
        let them = who.unwrap_or_else(|| me.clone());
        let mut others: Vec<(Aci, String)> = item.with.iter().map(|p| (p.aci.clone(), p.name.clone())).collect();
        if item.with_us {
            others = vec![(me.clone(), self.client.display_name(&me))];
        }
        others.truncate(2);
        let face = self.face(&them, &name, 52., cx);
        let wide = 59. + 37. * others.len() as f32;
        let mut row = div().absolute().left(px(x as f32 - wide / 2.)).top(px(y as f32 - 30.)).w(px(wide)).h(px(59.)).debug_selector(|| "map-moment".into());
        for (i, (aci, name)) in others.into_iter().enumerate().rev() {
            let face = self.face(&aci, &name, 44., cx);
            row = row.child(div().absolute().left(px(45. + 37. * i as f32)).top(px(4.)).child(ringed(face, t::modal())));
        }
        (drawn, Some(row.child(div().absolute().left_0().top_0().child(ringed(face, t::modal()))).into_any_element()))
    }

    pub(super) fn render_player(&mut self, w: f64, now: f64, window: &mut Window, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let p = self.player.as_ref()?;
        let (view, at, going, paused) = (p.view.clone(), p.at, (p.elapsed(now) / EACH).clamp(0.0, 1.0) as f32, p.since.is_none());
        let left = panel::width(w) + 2.0 * GAP;
        let wide = CARD.min(w - left - GAP);
        let face_of = view.aci.clone().unwrap_or_else(|| self.client.me());
        let face = self.face(&face_of, &view.name, 32., cx);
        let n = view.items.len();
        let mut bars = div().flex().w_full().gap(px((60. / n.max(1) as f32).min(4.)));
        for i in 0..n {
            let part = if i < at { 1. } else if i == at { going } else { 0. };
            bars = bars.child(div().flex_1().h(px(4.)).rounded(px(2.)).overflow_hidden().bg(alpha(t::text_strong(), 0.2)).child(div().h_full().w(relative(part)).bg(t::accent())));
        }
        let button = |id: &'static str, icon: &'static str| div().id(id).debug_selector(move || id.into()).size(px(28.)).flex().items_center().justify_center().rounded(px(6.)).cursor_pointer().hover(|s| s.bg(t::hover_strong())).child(tw::icon(icon, px(16.)).text_color(t::text()));
        let head = div()
            .flex()
            .items_center()
            .gap_2()
            .child(face)
            .child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::BOLD).text_color(t::text_strong()).words(view.title.clone()))
            .when(n > 0, |d| {
                d.child(button("map-play-back", "chevron-left").says(P.previous.text()).on_click(cx.listener(|s, _, _, cx| s.play_step(-1, cx))))
                    .child(button("map-play-pause", if paused { "play" } else { "pause" }).says(if paused { P.play } else { P.pause }.text()).on_click(cx.listener(move |s, _, _, cx| s.pause(!paused, cx))))
                    .child(button("map-play-on", "chevron-right").says(P.next.text()).on_click(cx.listener(|s, _, _, cx| s.play_step(1, cx))))
            })
            .child(button("map-play-close", "x").says_tip(WORDS.close.text()).on_click(cx.listener(|s, _, _, cx| {
                s.stop_playing(cx);
            })));
        let words = match view.items.get(at) {
            None => div().py_3().text_color(t::text()).words(view.empty.clone().unwrap_or_default()),
            Some(i) => {
                // Still going on: its length says when it began.
                let when = if i.until.is_none() && i.detail.is_some() { String::new() } else { i.when.clone() };
                div()
                    .debug_selector(move || format!("map-moment-{at}"))
                    .flex()
                    .flex_col()
                    .child(div().flex().items_center().gap_1p5().child(tw::icon(doing_icon(i.kind), px(16.)).text_color(t::accent())).child(div().text_sm().text_color(t::muted()).words(when)))
                    .child(div().text_size(px(24.)).line_height(px(28.)).font_weight(FontWeight::EXTRA_BOLD).text_color(t::text_strong()).words(i.line.clone()))
                    .children(i.detail.clone().map(|d| div().text_color(t::text()).words(d)))
            }
        };
        let reply = view.aci.clone().filter(|_| n > 0).map(|who| {
            self.message_for(&who, &view.name, window, cx);
            self.render_message(cx)
        });
        Some(
            lifted(div().rounded(px(16.)).bg(t::modal()), 16.)
                .id("map-player")
                .debug_selector(|| "map-player".into())
                .absolute()
                .left(px(((left + w - wide) / 2.0) as f32))
                .bottom(px(28.))
                .w(px(wide as f32))
                .p_3()
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .flex()
                .flex_col()
                .gap_2()
                .when(n > 0, |d| d.child(bars))
                .child(head)
                .child(words)
                .children(reply)
                .child(note(view.note)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::along;
    use core::prelude::v1::test;

    #[test]
    fn a_way_is_drawn_at_one_pace() {
        let way = [(0.0, 0.0), (10.0, 0.0), (10.0, 30.0)];
        assert_eq!(along(&way, 0.0), (vec![(0.0, 0.0)], Some((0.0, 0.0))));
        assert_eq!(along(&way, 0.5), (vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)], Some((10.0, 10.0))));
        assert_eq!(along(&way, 1.0).0, way);
        // Someone who stood still, and nobody.
        assert_eq!(along(&[(1.0, 1.0), (1.0, 1.0)], 1.0).1, Some((1.0, 1.0)));
        assert_eq!(along(&[], 1.0), (vec![], None));
    }
}
