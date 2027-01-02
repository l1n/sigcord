//! What's thrown on the map: a burst's emoji or stickers fly from the
//! pointer to a friend's pin, or from theirs to ours, which gives way under
//! each; and what friends send, with its answers. How a burst is counted
//! and sent, and every word, are core's (guild_core::friend_map::shape).
//! With reduced motion nothing flies: the count alone shows.

use crate::says::Says as _;
use super::pins::lifted;
use super::*;
use guild_core::friend_map::shape::{Answer, AskKind, AskView, Burst, BurstArt, BurstView};
use guild_core::friend_map::stickers::{Art, ShelfArt};
use guild_core::friend_map::waiting::waiting;
use guild_core::map_stage::look::WORDS;
use guild_core::map_stage::{Frame, Spot, ME};
use std::collections::HashSet;

/// How long one's in the air, bounces off, and how long the count stays.
const FLIGHT: f64 = 620.0;
const BOUNCE: f64 = 320.0;
const LINGER: f64 = 1500.0;
/// A pin gives way under a hit for this long.
const GIVE: f64 = 300.0;
/// More than this in the air says nothing more to the eye; the count does.
const MOST: usize = 24;
const SIZE: f32 = 30.0;

/// For core, one after another: a count never overtakes the one before it.
pub(super) enum Told {
    Tap(Aci, BurstArt),
    End(Aci),
}

/// Where something's thrown from.
pub(super) enum Start {
    Pointer(f64, f64),
    Pin(String),
}

struct Mote {
    art: ShelfArt,
    from: Start,
    to: String,
    start: f64,
    /// To the side of the straight way, in pixels.
    bend: f64,
}

/// A held button: whose, and the clock that adds to it.
struct Hold {
    who: Aci,
    _clock: Task<()>,
}

pub(super) struct Bursts {
    told: tokio::sync::mpsc::UnboundedSender<Told>,
    motes: Vec<Mote>,
    /// By pin: its count, and since when.
    counts: HashMap<String, (String, f64)>,
    /// When each was last buzzed.
    hits: HashMap<String, f64>,
    hold: Option<Hold>,
    /// How much of each friend's burst has been shown.
    seen: HashMap<(String, u32), u32>,
    /// Rows put away until the map's next opened.
    away: HashSet<String>,
    /// The rows waiting behind the first are shown.
    all: bool,
    thrown: u32,
}

fn ask_key(a: &AskView) -> String {
    // Not translated: a key.
    format!("ask {} {:?} {}", a.aci.0, a.kind, a.at)
}

fn burst_key(b: &BurstView) -> String {
    // Not translated: a key.
    format!("burst {} {}", b.aci.0, b.id)
}

fn art_of(art: Option<&ShelfArt>) -> BurstArt {
    match art.map(|a| a.art()) {
        None => BurstArt::Buzz,
        Some(Art::Emoji(e)) => BurstArt::Emoji(e),
        Some(Art::Sticker(s)) => BurstArt::Sticker(s),
    }
}

/// Where something thrown is, `t` ms after it left: an arc to the pin, then
/// a small bounce off it. With how much of it shows; None: it's done.
fn flight(from: (f64, f64), to: (f64, f64), bend: f64, t: f64) -> Option<((f64, f64), f32)> {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let far = dx.hypot(dy).max(1.0);
    if t <= FLIGHT {
        let p = (t / FLIGHT).clamp(0.0, 1.0);
        let arc = (p * std::f64::consts::PI).sin();
        let up = far.min(260.0) * 0.28;
        return Some(((from.0 + dx * p - dy / far * bend * arc, from.1 + dy * p + dx / far * bend * arc - up * arc), 1.0));
    }
    let s = t - FLIGHT;
    if s > BOUNCE {
        return None;
    }
    let q = s / 1000.0;
    let away = if dx > 0.0 { -1.0 } else { 1.0 };
    Some(((to.0 + away * 90.0 * q, to.1 - 120.0 * q + 700.0 * q * q), (1.0 - s / BOUNCE) as f32))
}

impl Bursts {
    pub(super) fn new(client: Client, rt: &Rt, cx: &mut Context<MapScreen>) -> Self {
        let (told, mut taps) = tokio::sync::mpsc::unbounded_channel::<Told>();
        let (back, mut heard) = tokio::sync::mpsc::unbounded_channel();
        rt.spawn(async move {
            while let Some(t) = taps.recv().await {
                match t {
                    Told::Tap(who, art) => {
                        let r = client.map_burst(&who, art, 1).await;
                        let _ = back.send((who, r));
                    }
                    Told::End(who) => client.map_burst_end(&who).await,
                }
            }
        });
        cx.spawn(async move |this, cx| {
            while let Some((who, r)) = heard.recv().await {
                if this.update(cx, |s: &mut MapScreen, cx| s.counted(who, r, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        Bursts { told, motes: vec![], counts: HashMap::new(), hits: HashMap::new(), hold: None, seen: HashMap::new(), away: HashSet::new(), all: false, thrown: 0 }
    }

    pub(super) fn end(&mut self) {
        if let Some(h) = self.hold.take() {
            let _ = self.told.send(Told::End(h.who));
        }
    }

    /// Something's in the air, or on its way out.
    pub(super) fn busy(&mut self, now: f64) -> bool {
        self.motes.retain(|m| now - m.start < FLIGHT + BOUNCE);
        self.counts.retain(|_, (_, at)| now - *at < LINGER);
        self.hits.retain(|_, at| now - *at < GIVE);
        !self.motes.is_empty() || !self.counts.is_empty() || !self.hits.is_empty()
    }
}

impl MapScreen {
    /// How far a pin has given way under what hit it last.
    pub(super) fn gives(&self, s: &Spot, now: f64) -> (f64, f64) {
        if self.still {
            return (0.0, 0.0);
        }
        let here = |k: &str| s.keys.iter().any(|x| x == k);
        let landed = self.bursts.motes.iter().filter(|m| here(&m.to)).map(|m| m.start + FLIGHT);
        let buzzed = self.bursts.hits.iter().filter(|(k, _)| here(k)).map(|(_, at)| *at);
        let Some(at) = landed.chain(buzzed).filter(|at| (0.0..GIVE).contains(&(now - at))).max_by(f64::total_cmp) else { return (0.0, 0.0) };
        let t = (now - at) / GIVE;
        ((t * 22.0).sin() * 5.0 * (1.0 - t), (t * 14.0).sin() * 3.0 * (1.0 - t))
    }

    /// One at `who`, of `art` (None: a buzz), from the pointer at `from`.
    pub(super) fn throw(&mut self, who: &Aci, art: Option<ShelfArt>, from: (f64, f64), cx: &mut Context<Self>) {
        let _ = self.bursts.told.send(Told::Tap(who.clone(), art_of(art.as_ref())));
        self.toss(art, Start::Pointer(from.0, from.1), who.0.clone(), 0.0);
        cx.notify();
    }

    fn toss(&mut self, art: Option<ShelfArt>, from: Start, to: String, after: f64) {
        let start = self.now() + after;
        let Some(art) = art else {
            self.bursts.hits.insert(to, start);
            return;
        };
        if self.still || self.bursts.motes.len() >= MOST {
            return;
        }
        // Each a little to one side of the last.
        self.bursts.thrown = self.bursts.thrown.wrapping_add(1);
        let bend = [18.0, -26.0, 40.0, -10.0, 30.0, -44.0][self.bursts.thrown as usize % 6];
        self.bursts.motes.push(Mote { art, from, to, start, bend });
    }

    /// Pressed: one at once, then, held, one every `hold_ms`.
    fn press(&mut self, who: Aci, art: Option<ShelfArt>, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.bursts.end();
        let from = self.local(at);
        self.throw(&who, art.clone(), from, cx);
        let (first, every) = (Duration::from_millis(self.view.burst_rules.press_ms), Duration::from_millis(self.view.burst_rules.hold_ms.max(16)));
        let to = who.clone();
        let clock = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(first).await;
            while this.update(cx, |s, cx| s.throw(&to, art.clone(), from, cx)).is_ok() {
                cx.background_executor().timer(every).await;
            }
        });
        self.bursts.hold = Some(Hold { who, _clock: clock });
    }

    fn let_go(&mut self, cx: &mut Context<Self>) {
        self.bursts.end();
        cx.notify();
    }

    fn counted(&mut self, who: Aci, r: Result<Burst, guild_core::ClientError>, cx: &mut Context<Self>) {
        match r {
            Ok(b) => {
                let now = self.now();
                self.bursts.counts.insert(who.0, (b.counter, now));
                if b.full {
                    self.bursts.end();
                }
            }
            // Refused, in core's words: say it once, and stop a hold.
            Err(e) => {
                self.bursts.end();
                self.say(e.user_text(guild_core::ids::now_ms()));
            }
        }
        cx.notify();
    }

    /// What friends have thrown since we last looked, spread out, so it
    /// arrives as it was thrown and not in a clump.
    pub(super) fn rain(&mut self) {
        let theirs: Vec<BurstView> = self.view.bursts.iter().filter(|b| !b.mine).cloned().collect();
        self.bursts.seen.retain(|(aci, id), _| theirs.iter().any(|b| b.aci.0 == *aci && b.id == *id));
        let now = self.now();
        for b in theirs {
            let seen = self.bursts.seen.insert((b.aci.0.clone(), b.id), b.count).unwrap_or(0);
            let more = b.count.saturating_sub(seen);
            if more == 0 {
                continue;
            }
            self.bursts.counts.insert(ME.into(), (b.counter.clone(), now));
            if b.kind == "buzz" {
                self.toss(None, Start::Pin(b.aci.0.clone()), ME.into(), 0.0);
                continue;
            }
            let gap = (1000.0 / more as f64).clamp(16.0, 140.0);
            for i in 0..more.min(MOST as u32) {
                self.toss(b.art.clone(), Start::Pin(b.aci.0.clone()), ME.into(), gap * i as f64);
            }
        }
    }

    /// Where a pin is now; one that isn't on the map, the middle of it.
    fn pin_at(&self, key: &str, frame: &Frame, w: f64, h: f64) -> (f64, f64) {
        let spot = frame.spots.iter().find(|s| s.keys.iter().any(|k| k == key)).map(|s| (s.x, s.y));
        spot.or_else(|| frame.edges.iter().find(|e| e.keys.iter().any(|k| k == key)).map(|e| (e.x, e.y))).unwrap_or((w / 2.0, h / 2.0))
    }

    pub(super) fn render_flying(&mut self, frame: &Frame, w: f64, h: f64, now: f64, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = vec![];
        for i in 0..self.bursts.motes.len() {
            let m = &self.bursts.motes[i];
            if now < m.start {
                continue;
            }
            let from = match &m.from {
                Start::Pointer(x, y) => (*x, *y),
                Start::Pin(key) => self.pin_at(key, frame, w, h),
            };
            let Some(((x, y), shown)) = flight(from, self.pin_at(&m.to, frame, w, h), m.bend, now - m.start) else { continue };
            let art = m.art.clone();
            let art = self.sticker_art(&art.emoji, &art.files, &art.sticker, SIZE, cx);
            out.push(div().absolute().left(px(x as f32 - SIZE / 2.)).top(px(y as f32 - SIZE / 2.)).opacity(shown).child(art).into_any_element());
        }
        for (key, (count, at)) in &self.bursts.counts {
            let (x, y) = self.pin_at(key, frame, w, h);
            let shown = ((LINGER - (now - at)) / 350.0).clamp(0.0, 1.0) as f32;
            out.push(
                div()
                    .absolute()
                    .left(px(x as f32 + 18.))
                    .top(px(y as f32 - 48.))
                    .opacity(shown)
                    .child(lifted(div().px_2().rounded(px(11.)).bg(t::accent()), 6.).text_color(t::on_accent()).font_weight(FontWeight::BOLD).child(SharedString::from(count.clone())))
                    .into_any_element(),
            );
        }
        out
    }

    /// Buzz and the favourites, to click fast or hold.
    pub(super) fn render_throw(&mut self, f: &FriendView, cx: &mut Context<Self>) -> Option<Div> {
        if !f.play.burst && !f.play.buzz {
            return None;
        }
        let rules = self.view.burst_rules.clone();
        let mut row = div().flex().flex_wrap().items_center().gap_1();
        let mut all: Vec<Option<ShelfArt>> = if f.play.buzz { vec![None] } else { vec![] };
        if f.play.burst {
            all.extend(rules.quick.iter().cloned().map(Some));
        }
        for (i, art) in all.into_iter().enumerate() {
            let what = match &art {
                None => div().px_1().flex().items_center().gap_1().child(tw::icon("vibrate", px(18.)).text_color(t::on_accent())).child(WORDS.buzz.text()).into_any_element(),
                Some(a) => self.sticker_art(&a.emoji, &a.files, &a.sticker, 24., cx),
            };
            let (who, buzz) = (f.aci.clone(), art.is_none());
            row = row.child(
                div()
                    .id(("map-throw", i))
                    .debug_selector(move || format!("map-throw-{i}"))
                    .h(px(36.))
                    .min_w(px(36.))
                    .px_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(18.))
                    .cursor_pointer()
                    .map(|d| if buzz { d.bg(t::accent()).text_color(t::on_accent()) } else { d.bg(t::chip()).hover(|s| s.bg(t::hover_strong())) })
                    .child(what)
                    .on_mouse_down(MouseButton::Left, cx.listener(move |m, e: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        m.press(who.clone(), art.clone(), e.position, cx);
                    }))
                    .on_mouse_up(MouseButton::Left, cx.listener(|m, _: &MouseUpEvent, _, cx| m.let_go(cx)))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(|m, _: &MouseUpEvent, _, cx| m.let_go(cx))),
            );
        }
        Some(div().flex().flex_col().gap_1().child(row).child(note(rules.hint)))
    }

    // -------------------------------------------------- what friends send

    pub(super) fn ask(&mut self, who: Aci, kind: AskKind, cx: &mut Context<Self>) {
        let c = self.client.clone();
        self.run(cx, async move { c.map_ask(&who, kind).await }, |s, said, _| s.say(said));
    }

    fn answer(&mut self, a: &AskView, answer: Answer, cx: &mut Context<Self>) {
        let (c, who, kind) = (self.client.clone(), a.aci.clone(), a.kind);
        let to = who.clone();
        self.run(cx, async move { c.map_answer(&to, kind, answer).await }, move |s, r, cx| {
            if let Some(said) = r.said {
                s.say(said);
            }
            if r.open_share {
                s.share_with(&who, cx);
            }
        });
    }

    /// One row a friend, whatever they've sent: asks to answer first.
    fn incoming(&self) -> Vec<(Option<AskView>, Option<BurstView>)> {
        let away = |key: String| self.bursts.away.contains(&key);
        let asks = self.view.asks.iter().filter(|a| !a.mine && !a.answers.is_empty() && !away(ask_key(a)));
        let mut rows: Vec<(Option<AskView>, Option<BurstView>)> = vec![];
        for a in asks {
            if !rows.iter().any(|(r, _)| r.as_ref().is_some_and(|r| r.aci == a.aci)) {
                rows.push((Some(a.clone()), None));
            }
        }
        for b in self.view.bursts.iter().filter(|b| !b.mine && !away(burst_key(b))) {
            let of = |r: &(Option<AskView>, Option<BurstView>)| r.0.as_ref().map(|a| &a.aci).or(r.1.as_ref().map(|b| &b.aci)) == Some(&b.aci);
            match rows.iter_mut().find(|r| of(r)) {
                Some(r) if r.1.is_none() => r.1 = Some(b.clone()),
                Some(_) => {}
                None => rows.push((None, Some(b.clone()))),
            }
        }
        rows
    }

    pub(super) fn render_incoming(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let rows = self.incoming();
        let more = waiting(rows.len() as u64).more;
        self.bursts.all &= more.is_some();
        let all = self.bursts.all;
        let shown = if all { rows.len() } else { 1 };
        let mut out: Vec<AnyElement> = vec![];
        for (ask, burst) in rows.into_iter().take(shown) {
            out.push(self.render_from(ask, burst, cx));
        }
        if let Some(more) = more {
            let more = if all { WORDS.close.text().to_string() } else { more };
            out.push(
                div()
                    .id("map-incoming-more")
                    .px_3()
                    .py_1()
                    .rounded(px(14.))
                    .bg(t::menu())
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(t::text_strong())
                    .cursor_pointer()
                    .occlude()
                    .child(SharedString::from(more.clone()))
                    .says(more)
                    .on_click(cx.listener(|m, _, _, cx| {
                        m.bursts.all = !m.bursts.all;
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        out
    }

    fn render_from(&mut self, ask: Option<AskView>, burst: Option<BurstView>, cx: &mut Context<Self>) -> AnyElement {
        let (aci, name, title) = match (&ask, &burst) {
            (Some(a), _) => (a.aci.clone(), a.name.clone(), a.title.clone()),
            (None, Some(b)) => (b.aci.clone(), b.name.clone(), b.line.clone()),
            (None, None) => return div().into_any_element(),
        };
        let face = self.face(&aci, &name, 34., cx);
        let keys: Vec<String> = ask.iter().map(ask_key).chain(burst.iter().map(burst_key)).collect();
        let thrown = burst.as_ref().map(|b| {
            let what = match &b.art {
                Some(a) => self.sticker_art(&a.emoji, &a.files, &a.sticker, 24., cx),
                None => tw::icon("vibrate", px(20.)).text_color(t::accent()).into_any_element(),
            };
            div().flex().items_center().gap_1().child(what).child(div().font_weight(FontWeight::BOLD).text_color(t::text_strong()).child(SharedString::from(b.counter.clone())))
        });
        let answers = ask.as_ref().map(|a| {
            let mut row = div().flex().flex_wrap().gap_1();
            for (i, x) in a.answers.iter().enumerate() {
                let (ask, id) = (a.clone(), x.id);
                let word = x.short.map(String::from).unwrap_or_else(|| x.label.clone());
                let button = Button::new(("map-answer", i)).small().label(word).map(|b| if i == 0 { b.primary() } else { b.ghost() }).on_click(cx.listener(move |m, _, _, cx| m.answer(&ask, id, cx)));
                row = row.child(div().debug_selector(move || format!("map-answer-{i}")).child(button));
            }
            row
        });
        // The same back: a buzz for a buzz, their emoji for an emoji.
        let back = burst.as_ref().filter(|_| ask.is_none()).map(|b| {
            let (who, art, buzz) = (b.aci.clone(), b.art.clone(), b.kind == "buzz");
            div()
                .id("map-burst-back")
                .debug_selector(|| "map-burst-back".into())
                .px_3()
                .h(px(32.))
                .flex()
                .items_center()
                .rounded(px(16.))
                .bg(t::accent())
                .text_color(t::on_accent())
                .cursor_pointer()
                .map(|d| if buzz { d.child(self.view.burst_rules.buzz_back) } else { d.child(tw::icon("reply", px(16.)).text_color(t::on_accent())) })
                .on_mouse_down(MouseButton::Left, cx.listener(move |m, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    m.press(who.clone(), art.clone(), e.position, cx);
                }))
                .on_mouse_up(MouseButton::Left, cx.listener(|m, _: &MouseUpEvent, _, cx| m.let_go(cx)))
                .on_mouse_up_out(MouseButton::Left, cx.listener(|m, _: &MouseUpEvent, _, cx| m.let_go(cx)))
        });
        lifted(div().rounded(px(22.)).bg(t::modal()), 14.)
            .id(ElementId::Name(format!("map-from-{}", aci.0).into()))
            .debug_selector(|| "map-incoming".into())
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .w(px(420.))
            .max_w_full()
            .px_2()
            .py_1p5()
            .flex()
            .items_center()
            .gap_2()
            .child(face)
            .child(div().flex_1().min_w_0().flex().flex_col().gap_1().child(div().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).child(SharedString::from(title))).children(answers))
            .children(thrown)
            .children(back)
            .child(
                div()
                    .id("map-incoming-away")
                    .p_1()
                    .rounded_full()
                    .cursor_pointer()
                    .hover(|s| s.bg(t::hover_strong()))
                    .child(tw::icon("x", px(14.)).text_color(t::muted()))
                    .says_tip(WORDS.close.text())
                    .on_click(cx.listener(move |m, _, _, cx| {
                        m.bursts.away.extend(keys.iter().cloned());
                        cx.notify();
                    })),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn what_flies_lands_on_the_pin_and_goes() {
        let (from, to) = ((100.0, 600.0), (500.0, 200.0));
        assert_eq!(flight(from, to, 30.0, 0.0), Some((from, 1.0)));
        let (at, shown) = flight(from, to, 30.0, FLIGHT).unwrap();
        assert!((at.0 - to.0).abs() < 1e-6 && (at.1 - to.1).abs() < 1e-6 && shown == 1.0);
        // Over the straight way there.
        assert!(flight(from, to, 0.0, FLIGHT / 2.0).unwrap().0 .1 < 400.0);
        assert!(flight(from, to, 30.0, FLIGHT + BOUNCE / 2.0).unwrap().1 < 1.0);
        assert_eq!(flight(from, to, 30.0, FLIGHT + BOUNCE + 1.0), None);
        // Thrown from the pin itself.
        assert!(flight(to, to, 30.0, 100.0).unwrap().0 .0.is_finite());
    }
}
