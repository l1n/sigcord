//! The call view. A 1:1 call with video shows at the top of its chat: their
//! video big, ours small, the controls under it. A group call shows as tiles
//! (Discord's voice view): in the main area for a voice channel or a call
//! link, at the top of a group chat. Someone presenting is shown big, with
//! everyone else in a strip. Reactions float up over whoever sent them; the
//! soundboard's sounds play when they arrive (Signal's apps show the emoji).

use super::*;
use guild_core::chat_pages::calls::{self, WORDS};
use guild_core::calls::{GroupCallPhase, VideoFrom};
use guild_core::capture::{share_heading, share_note};
use guild_core::soundboard;
use gpui_kit::component::button::*;
use gpui_kit::component::Sizable as _;
use video::{Capture, Feed};

/// How long a reaction floats.
pub(super) const REACTION_FOR: Duration = Duration::from_millis(3000);
const GAP: f32 = 8.;
const STRIP_W: f32 = 160.;
const STRIP_H: f32 = 90.;
/// The call view at the top of a chat.
const TOP_H: f32 = 340.;
const CONTROLS_H: f32 = 72.;

/// The reaction bar or the soundboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tray {
    Reactions,
    Sounds,
    /// Discord's activity shelf: apps' activities to start, and running ones.
    Activities,
}

/// A reaction floating up.
pub(super) struct Floating {
    pub id: u64,
    pub who: Aci,
    pub value: String,
    pub at: Instant,
}

/// Someone's tile.
struct Tile {
    who: Aci,
    name: String,
    muted: bool,
    /// Ours only: Signal's calls don't say whether others deafened.
    deafened: bool,
    /// Their video, when on.
    feed: Option<Feed>,
    presenting: bool,
    hand: bool,
}

/// 16:9 tiles as big as fit `n` in `w`×`h`, `gap` apart: columns, width,
/// height.
pub(super) fn fit_tiles(n: usize, w: f32, h: f32, gap: f32) -> (usize, f32, f32) {
    let n = n.max(1);
    let mut best = (1, 0f32, 0f32);
    for cols in 1..=n {
        let rows = n.div_ceil(cols);
        let cw = (w - gap * (cols - 1) as f32) / cols as f32;
        let ch = (h - gap * (rows - 1) as f32) / rows as f32;
        let tw = cw.min(ch * 16. / 9.).max(0.);
        if tw > best.1 {
            best = (cols, tw, tw * 9. / 16.);
        }
    }
    best
}

/// The biggest box of a `pw`×`ph` picture's shape in `w`×`h`.
fn fit_picture(pw: f32, ph: f32, w: f32, h: f32) -> (f32, f32) {
    if pw <= 0. || ph <= 0. {
        return (w, h);
    }
    let by = (w / pw).min(h / ph);
    (pw * by, ph * by)
}

/// A soundboard sound, out loud. The app only calls this when sounds are
/// on (not for the screenshots).
fn play_sound(emoji: &str) {
    let Some(ix) = soundboard::SOUNDS.iter().position(|s| s.emoji == emoji) else { return };
    // Not translated: a file's name.
    play_wav(&format!("sound-{ix}.wav"), || soundboard::wav(emoji));
}

/// A sound out loud (sound.rs: macOS's `afplay`, Linux's player program,
/// Windows' PlaySound): a WAV kept in the temp folder as `name`, made by
/// `make` the first time. Tests never make a
/// sound; callers check that sounds are on (they're off for the
/// screenshots).
pub(super) fn play_wav(name: &str, make: impl FnOnce() -> Option<Vec<u8>>) {
    #[cfg(not(test))]
    {
        let path = std::env::temp_dir().join("signal-guilds-sounds").join(name);
        if !guild_core::files::exists(&path) {
            let Some(wav) = make() else { return };
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if std::fs::write(&path, wav).is_err() {
                return;
            }
        }
        crate::sound::play_wav(&path);
    }
    #[cfg(test)]
    let _ = (name, make);
}

/// The green ring round a tile whose person is talking.
pub(super) fn speaking_ring() -> Div {
    div().absolute().top_0().left_0().size_full().rounded(px(8.)).border_2().border_color(t::green())
}

/// "LIVE", Discord's red pill for someone streaming.
pub(super) fn live_badge(small: bool) -> Div {
    div()
        .flex_none()
        .px(px(if small { 4. } else { 6. }))
        .h(px(if small { 16. } else { 20. }))
        .rounded(px(4.))
        .bg(rgb(0xda373c))
        .flex()
        .items_center()
        .text_size(px(if small { 10. } else { 12. }))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(0xffffff))
        .words(WORDS.live.text())
}

/// How a round call button looks.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Look {
    Plain,
    /// On (the camera, a screen share, an open tray).
    Lit,
    /// Our microphone off.
    Off,
    Leave,
    /// Can't be used now.
    Resting,
}

fn round_btn(id: &'static str, icon: &'static str, tip: impl Into<SharedString>, look: Look) -> Stateful<Div> {
    let (bg, hover, fg) = match look {
        Look::Plain | Look::Resting => (rgb(0x2b2d31), rgb(0x3a3c42), rgb(0xf2f3f5)),
        Look::Lit => (rgb(0xf2f3f5), rgb(0xdbdee1), rgb(0x111214)),
        Look::Off => (rgb(0x3a1f22), rgb(0x4a2629), rgb(0xf23f43)),
        Look::Leave => (rgb(0xda373c), rgb(0xa12828), rgb(0xffffff)),
    };
    let tip: SharedString = tip.into();
    div()
        .id(id)
        .size(px(48.))
        .flex_none()
        .rounded_full()
        .bg(bg)
        .flex()
        .items_center()
        .justify_center()
        .says_tip(tip)
        .when(look != Look::Resting, |d| d.cursor_pointer().hover(move |s| s.bg(hover)))
        .when(look == Look::Resting, |d| d.opacity(0.4))
        .child(tw::icon(icon, px(22.)).text_color(fg))
}

impl GuildApp {
    /// Reactions in the group call we're in: they float; sounds play.
    pub(super) fn on_call_reactions(&mut self, group: GroupId, reactions: Vec<(Aci, String)>, cx: &mut Context<Self>) {
        if !self.call.state.live.as_ref().is_some_and(|l| l.group == group) {
            return;
        }
        for (who, value) in reactions {
            // Deafened: the soundboard is silent too, as the call is.
            if self.call.sounds && !self.deafened() && soundboard::is_sound(&value) {
                play_sound(&value);
            }
            self.call.reaction_seq += 1;
            self.call.reactions.push(Floating { id: self.call.reaction_seq, who, value, at: Instant::now() });
        }
        // A dozen at most at once.
        let n = self.call.reactions.len();
        if n > 12 {
            self.call.reactions.drain(..n - 12);
        }
        cx.notify();
    }

    /// Floated long enough: gone.
    pub(super) fn expire_reactions(&mut self, cx: &mut Context<Self>) {
        let n = self.call.reactions.len();
        self.call.reactions.retain(|r| r.at.elapsed() < REACTION_FOR);
        if self.call.reactions.len() != n {
            cx.notify();
        }
    }

    /// A reaction or a sound, for everyone in the call (ours comes back to
    /// us as theirs do).
    pub(super) fn react_in_call(&mut self, value: &str, cx: &mut Context<Self>) {
        self.call.tray = None;
        let v = value.to_string();
        self.engine_do(|e| e.react(&v));
        cx.notify();
    }

    fn toggle_tray(&mut self, tray: Tray, cx: &mut Context<Self>) {
        self.call.tray = if self.call.tray == Some(tray) { None } else { Some(tray) };
        if self.call.tray == Some(Tray::Activities) {
            self.call.shelf = match self.call_chat() {
                Some(g) => (self.client.activities_here(&g), self.client.running_activities(&g)),
                None => Default::default(),
            };
        }
        cx.notify();
    }

    /// The chat of the call we're in: the group's, or the 1:1's.
    pub(super) fn call_chat(&self) -> Option<GroupId> {
        self.call.state.live.as_ref().map(|g| g.group).or_else(|| self.call.state.direct.live.as_ref().and_then(|l| guild_core::ids::dm_group(&l.peer)))
    }

    /// Start an activity in the call's chat: its line goes there, and (if
    /// `open`) its session opens in the browser.
    pub(super) fn start_activity(&mut self, bot: String, name: String, open: bool, cx: &mut Context<Self>) {
        self.call.tray = None;
        let Some(g) = self.call_chat() else { return };
        let c = self.client.clone();
        let h = self.rt.spawn(async move { c.start_activity(&g, &Aci(bot), &name).await });
        cx.spawn(async move |this, cx| {
            let res = h.await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(Ok(url)) if open => cx.open_url(&url),
                Ok(Ok(_)) => {}
                Ok(Err(e)) => app.notify_error(moderation::error_text(&e), cx),
                Err(e) => app.notify_error(e.to_string(), cx),
            });
        })
        .detach();
        cx.notify();
    }

    /// Open the activity tray (screenshots).
    #[allow(dead_code)]
    pub fn debug_activities(&mut self, cx: &mut Context<Self>) {
        if self.call.tray != Some(Tray::Activities) {
            self.toggle_tray(Tray::Activities, cx);
        }
    }

    /// Start the first activity offered, without opening it (screenshots).
    #[allow(dead_code)]
    pub fn debug_start_activity(&mut self, cx: &mut Context<Self>) {
        if let Some(a) = self.call.shelf.0.first().cloned() {
            self.start_activity(a.bot, a.name, false, cx);
        }
    }

    /// A call over: our video stops, theirs and the reactions go.
    pub(super) fn call_video_over(&mut self, cx: &mut Context<Self>) {
        self.stop_video(cx);
        self.call.video.forget(|f| matches!(f, Feed::Them(_)));
        self.call.tray = None;
        self.call.reactions.clear();
    }

    /// The main area shows the call view (a voice channel's or a call
    /// link's) instead of a chat.
    pub(super) fn call_view_open(&self) -> bool {
        matches!((&self.call.view, &self.call.state.live), (Some(s), Some(l)) if *s == l.group)
    }

    pub(super) fn open_call_view(&mut self, g: GroupId, cx: &mut Context<Self>) {
        // It's in the chat's place, under the map.
        self.map = None;
        self.nav.narrow.put_away();
        self.call.view = Some(g);
        cx.notify();
    }

    /// Everyone in the group call as tiles, us first.
    fn group_tiles(&self) -> Vec<Tile> {
        let Some(l) = self.call.state.live.as_ref() else { return vec![] };
        let me = self.client.me();
        let local = self.call.local.as_ref();
        let mut out = vec![Tile {
            who: me.clone(),
            name: self.client.display_name(&me),
            muted: l.mute.mic_off(),
            deafened: l.mute.deafened(),
            feed: local.map(|_| Feed::Mine),
            presenting: local.is_some_and(|x| x.screen),
            hand: self.call.state.hands.contains(&me),
        }];
        for p in l.people.iter().filter(|p| p.who != me) {
            out.push(Tile {
                who: p.who.clone(),
                name: self.client.display_name(&p.who),
                muted: p.muted,
                deafened: false,
                feed: p.video.then(|| Feed::Them(VideoFrom::Device(p.demux))),
                presenting: p.presenting,
                hand: self.call.state.hands.contains(&p.who),
            });
        }
        out
    }

    /// Reactions floating up from `who`'s tile.
    pub(super) fn render_floats(&self, who: &Aci, rise: f32, cx: &App) -> Option<AnyElement> {
        let theirs: Vec<&Floating> = self.call.reactions.iter().filter(|r| &r.who == who).collect();
        if theirs.is_empty() {
            return None;
        }
        let name = self.client.display_name(who);
        // Reduce Motion (ours, or the Mac's, which GPUI's animations
        // honour by jumping to the end): they stay still, then go.
        let still = burst::reduced_motion() || cx.reduce_motion();
        let mut layer = div().absolute().left_0().bottom(px(34.)).w_full().h(px(0.));
        for r in theirs {
            let off = ((r.id % 3) as f32 - 1.) * 24.;
            let el = div()
                .absolute()
                .left(relative(0.5))
                .ml(px(off - 60.))
                .w(px(120.))
                .flex()
                .flex_col()
                .items_center()
                .gap_0p5()
                .child(tw::emoji(&r.value, px(34.)))
                .child(div().max_w(px(116.)).px_1p5().rounded(px(4.)).bg(rgba(0x000000b0)).text_xs().text_color(rgb(0xffffff)).words_line(&name, px(14.)));
            layer = layer.child(if still {
                el.bottom(px(rise * 0.3)).into_any_element()
            } else {
                el.with_animation(("call-reaction", r.id as usize), Animation::new(REACTION_FOR).with_easing(ease_out_quint()), move |el, d| {
                    el.bottom(px(d * rise)).opacity(if d < 0.7 { 1.0 } else { ((1.0 - d) / 0.3).max(0.0) })
                })
                .into_any_element()
            });
        }
        Some(layer.into_any_element())
    }

    /// Someone's tile: their video, or their face on their colour; their
    /// name, muted and hand; "LIVE" when it's their screen, big.
    fn render_tile(&mut self, tile: &Tile, w: f32, h: f32, big: bool, floats: bool, cx: &mut Context<Self>) -> AnyElement {
        let pic = tile.feed.as_ref().and_then(|f| self.picture(f));
        let tint = avatar_color(&tile.who.0);
        let dark = Rgba { r: tint.r * 0.42, g: tint.g * 0.42, b: tint.b * 0.42, a: 1.0 };
        let mut inner = div().absolute().top_0().left_0().size_full().rounded(px(8.)).overflow_hidden().flex().items_center().justify_center();
        inner = match pic {
            Some(p) => inner.bg(rgb(0x000000)).child(img(p).size_full().object_fit(if tile.presenting { ObjectFit::Contain } else { ObjectFit::Cover })),
            None => {
                let face = self.face(&tile.who.0, &tile.name, (h * 0.38).clamp(24., 96.), cx);
                inner.bg(dark).child(face)
            }
        };
        let small = h < 120.;
        let label = div()
            .absolute()
            .left(px(6.))
            .bottom(px(6.))
            .max_w(px((w - 12.).max(20.)))
            .h(px(if small { 20. } else { 24. }))
            .px_1p5()
            .rounded(px(4.))
            .bg(rgba(0x000000a6))
            .flex()
            .items_center()
            .gap_1()
            .text_xs()
            .text_color(rgb(0xffffff))
            .when(tile.hand, |d| d.child(tw::emoji("✋", px(14.))))
            .when(tile.muted, |d| d.child(tw::icon("mic-off", px(12.)).text_color(rgb(0xf23f43))))
            .when(tile.deafened, |d| d.child(tw::icon("headphone-off", px(12.)).text_color(rgb(0xf23f43))))
            .child(div().min_w(px(0.)).words_line(&tile.name, px(14.)));
        let live = (big && tile.presenting).then(|| div().absolute().top(px(8.)).left(px(8.)).child(live_badge(false)));
        // Talking: Discord's green ring round the tile (not round a screen).
        let ring = (!(big && tile.presenting) && self.talking(&tile.who)).then(speaking_ring);
        let put_out = floats.then(|| self.remove_button(&tile.who, cx)).flatten();
        let floats = if floats { self.render_floats(&tile.who, (h * 0.8).max(110.), cx) } else { None };
        div().group(call_requests::TILE).relative().flex_none().w(px(w)).h(px(h)).child(inner).children(ring).child(label).children(live).children(put_out).children(floats).into_any_element()
    }

    /// The group call's tiles in `w`×`h`: a grid, or someone's screen big
    /// with everyone in a strip under it.
    fn render_tiles(&mut self, w: f32, h: f32, cx: &mut Context<Self>) -> AnyElement {
        let tiles = self.group_tiles();
        let me = self.client.me();
        // Someone else's screen first, else ours.
        let shown = |t: &Tile| t.presenting && t.feed.is_some();
        let presenter = tiles.iter().position(|t| shown(t) && t.who != me).or_else(|| tiles.iter().position(|t| shown(t)));
        let area = div().relative().w(px(w)).h(px(h)).flex().flex_col().items_center().justify_center().gap(px(GAP));
        if let Some(pi) = presenter {
            let big_h = (h - STRIP_H - GAP).max(80.);
            // The tile is the picture's shape, so its labels are on it and
            // not on the black beside it.
            let pic = tiles[pi].feed.as_ref().and_then(|f| self.picture(f)).map(|p| p.size(0));
            let (tw, th) = pic.map_or((w, big_h), |s| fit_picture(s.width.0 as f32, s.height.0 as f32, w, big_h));
            let big = self.render_tile(&tiles[pi], tw, th, true, false, cx);
            let mut strip = div().flex().gap(px(GAP)).justify_center().max_w(px(w)).overflow_hidden();
            for t in &tiles {
                // Their screen is the big one: here, their face.
                let t2 = Tile { feed: if t.presenting { None } else { t.feed.clone() }, presenting: false, ..Tile { who: t.who.clone(), name: t.name.clone(), muted: t.muted, deafened: t.deafened, feed: None, presenting: false, hand: t.hand } };
                strip = strip.child(self.render_tile(&t2, STRIP_W, STRIP_H, false, true, cx));
            }
            return area.child(big).child(strip).into_any_element();
        }
        let (cols, tw, th) = fit_tiles(tiles.len(), w, h, GAP);
        let mut col = area;
        for row in tiles.chunks(cols) {
            let mut r = div().flex().gap(px(GAP)).justify_center();
            for t in row {
                r = r.child(self.render_tile(t, tw, th, true, true, cx));
            }
            col = col.child(r);
        }
        col.into_any_element()
    }

    /// The call's buttons: camera, screen, reactions (and in a group call
    /// the soundboard), mute, leave; the tray above when open. A 1:1 call's
    /// reactions go into our video, so they need it on.
    fn render_controls(&mut self, group: bool, cx: &mut Context<Self>) -> AnyElement {
        let cam = self.call.local.as_ref().is_some_and(|l| !l.screen);
        let screen = self.call.local.as_ref().is_some_and(|l| l.screen);
        let mute = if group { self.call.state.live.as_ref().map(|l| l.mute) } else { self.call.state.direct.live.as_ref().map(|l| l.mute) }.unwrap_or_default();
        let muted = mute.mic_off();
        // A stage's audience sends no video, so has no buttons for it.
        let video = self.call.capture != Capture::None && self.call.state.can_send_video();
        let tray = self.call.tray;
        let stage = if group { self.stage_controls(cx) } else { None };
        let mut row = div().flex().items_center().justify_center().gap_3();
        if video {
            row = row
                .child(round_btn("call-camera", if cam { "video" } else { "video-off" }, if cam { WORDS.camera_off.text() } else { WORDS.camera_on.text() }, if cam { Look::Lit } else { Look::Plain }).on_click(cx.listener(|this, _, _, cx| this.toggle_camera(cx))))
                .child(
                    round_btn("call-screen", if screen { "screen-share-off" } else { "screen-share" }, if screen { WORDS.stop_share.text() } else { WORDS.share.text() }, if screen { Look::Lit } else { Look::Plain })
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_screen(cx))),
                );
        }
        if group {
            row = row
                .child(round_btn("call-react", "party-popper", WORDS.react.text(), if tray == Some(Tray::Reactions) { Look::Lit } else { Look::Plain }).on_click(cx.listener(|this, _, _, cx| this.toggle_tray(Tray::Reactions, cx))))
                .child(round_btn("call-sounds", "music", WORDS.sounds.text(), if tray == Some(Tray::Sounds) { Look::Lit } else { Look::Plain }).on_click(cx.listener(|this, _, _, cx| this.toggle_tray(Tray::Sounds, cx))));
        } else if let Some(r) = guild_core::calls::words::video_react(self.call.state.direct.live.as_ref().is_some_and(|l| l.connected_at.is_some()), video, cam || screen) {
            // Core says when a 1:1 call's reactions are offered, and why
            // they rest.
            row = row.child(match r.hint {
                None => round_btn("call-react", "party-popper", WORDS.react.text(), if tray == Some(Tray::Reactions) { Look::Lit } else { Look::Plain }).on_click(cx.listener(|this, _, _, cx| this.toggle_tray(Tray::Reactions, cx))),
                Some(hint) => round_btn("call-react", "party-popper", hint, Look::Resting),
            });
        }
        row = row.child(
            round_btn("call-activities", "rocket", WORDS.activities.text(), if tray == Some(Tray::Activities) { Look::Lit } else { Look::Plain })
                .on_click(cx.listener(|this, _, _, cx| this.toggle_tray(Tray::Activities, cx))),
        );
        let (hand, mute_btn, leave_btn) = match (group, stage) {
            (true, Some(s)) => (s.hand, s.mute, s.leave),
            _ => {
                let mute = round_btn("call-mic", if muted { "mic-off" } else { "mic" }, if muted { WORDS.unmute.text() } else { WORDS.mute.text() }, if muted { Look::Off } else { Look::Plain }).on_click(cx.listener(move |this, _, _, cx| {
                    if group {
                        this.toggle_group_mute(cx)
                    } else {
                        this.toggle_call_mute(cx)
                    }
                }));
                let leave = round_btn("call-leave", "phone-off", if group { WORDS.leave.text() } else { WORDS.hang_up.text() }, Look::Leave).on_click(cx.listener(move |this, _, _, cx| {
                    if group {
                        this.leave_group_call(cx)
                    } else {
                        this.hang_up(cx)
                    }
                }));
                (None, mute.into_any_element(), leave.into_any_element())
            }
        };
        let deafen_btn = self.can_deafen().then(|| {
            let deaf = mute.deafened();
            let (icon, tip) = deafen::deafen_look(deaf);
            round_btn("call-deafen", icon, tip, if deaf { Look::Off } else { Look::Plain }).on_click(cx.listener(|this, _, _, cx| this.toggle_deafen(cx)))
        });
        row = row.children(hand).child(mute_btn).children(deafen_btn).child(leave_btn);
        let pop = tray.filter(|t| group || *t == Tray::Activities || (*t == Tray::Reactions && (cam || screen))).map(|t| self.render_tray(t, cx));
        div().relative().h(px(CONTROLS_H)).flex_none().flex().items_center().justify_center().child(row).children(pop).into_any_element()
    }

    /// The reaction bar, or the soundboard, above the buttons.
    fn render_tray(&mut self, tray: Tray, cx: &mut Context<Self>) -> AnyElement {
        let card = div().id("call-tray").p_2().rounded(px(8.)).bg(t::menu()).border_1().border_color(t::border()).shadow_lg().occlude();
        let body = match tray {
            Tray::Reactions => {
                let mut row = div().flex().gap_1();
                // The quick reactions, as a message's (DESIGN.md, Recent
                // emoji and quick reactions), less soundboard sounds.
                for (i, e) in self.client.call_reactions().into_iter().enumerate() {
                    row = row.child(
                        div()
                            .id(("call-reaction-pick", i))
                            .size(px(44.))
                            .rounded(px(6.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(t::hover_strong()))
                            .child(tw::emoji(&e, px(28.)))
                            .says(guild_core::spoken::does(guild_core::spoken::Does::ReactWith, &e))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if this.call.state.live.is_some() {
                                    this.react_in_call(&e, cx)
                                } else {
                                    this.react_in_video(&e, cx)
                                }
                            })),
                    );
                }
                card.child(row)
            }
            Tray::Sounds => {
                let mut grid = div().w(px(300.)).flex().flex_wrap().gap_1();
                for (i, s) in soundboard::SOUNDS.iter().enumerate() {
                    let e = s.emoji;
                    grid = grid.child(
                        div()
                            .id(("call-sound", i))
                            .w(px(144.))
                            // A longer language's name wraps in it.
                            .min_h(px(36.))
                            .py_1()
                            .px_2()
                            .rounded(px(6.))
                            .bg(t::hover_strong())
                            .flex()
                            .items_center()
                            .gap_2()
                            .cursor_pointer()
                            .hover(|st| st.bg(t::selected()))
                            .child(tw::emoji(e, px(20.)))
                            .child(div().flex_1().min_w(px(0.)).text_sm().text_color(t::text_strong()).child(s.name.text()))
                            .says(s.name.text())
                            .on_click(cx.listener(move |this, _, _, cx| this.react_in_call(e, cx))),
                    );
                }
                card.child(div().pb_1p5().px_0p5().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(WORDS.sounds_heading.text())).child(grid)
            }
            Tray::Activities => {
                let head = |s: guild_core::chat_pages::Heading| div().pt_1().pb_1p5().px_0p5().text_xs().font_weight(FontWeight::BOLD).text_color(t::muted()).words(s.text());
                let (offered, running) = self.call.shelf.clone();
                let mut col = div().w(px(340.)).flex().flex_col().gap_1();
                if !running.is_empty() {
                    col = col.child(head(WORDS.running));
                    for (i, r) in running.iter().take(3).enumerate() {
                        let url = r.url.clone();
                        col = col.child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .px_2()
                                .py_1p5()
                                .rounded(px(6.))
                                .bg(t::hover_strong())
                                .child(tw::icon("rocket", px(18.)).text_color(t::accent()))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.))
                                        .child(div().text_sm().text_color(t::text_strong()).words_line(&r.name, px(14.)))
                                        .child(div().text_xs().text_color(t::muted()).words_line(&calls::started_by(&r.by_name, &r.host), px(13.))),
                                )
                                .child(Button::new(("activity-running", i)).small().primary().label(guild_core::chat_pages::bots::WORDS.join.text()).on_click(cx.listener(move |_, _, _, cx| cx.open_url(&url)))),
                        );
                    }
                }
                col = col.child(head(WORDS.start));
                if offered.is_empty() {
                    col = col.child(
                        div()
                            .px_0p5()
                            .text_sm()
                            .text_color(t::muted())
                            .words(WORDS.no_activities.text()),
                    );
                }
                for (i, a) in offered.into_iter().enumerate() {
                    let (bot, name) = (a.bot.clone(), a.name.clone());
                    col = col.child(
                        div()
                            .id(("call-activity", i))
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_2()
                            .py_1p5()
                            .rounded(px(6.))
                            .cursor_pointer()
                            .hover(|s| s.bg(t::selected()))
                            .child(div().size(px(32.)).flex_none().rounded(px(6.)).bg(t::accent()).flex().items_center().justify_center().child(tw::icon("rocket", px(18.)).text_color(t::on_accent())))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(t::text_strong()).child(tw::line(&a.name, px(14.))))
                                    .child(div().text_xs().text_color(t::muted()).child(tw::line(&guild_core::lang::facts([&a.app, &a.host]), px(13.)))),
                            )
                            .says_tip(a.url.clone())
                            .on_click(cx.listener(move |this, _, _, cx| this.start_activity(bot.clone(), name.clone(), true, cx))),
                    );
                }
                card.child(col)
            }
        };
        div().absolute().bottom(px(CONTROLS_H - 4.)).left_0().right_0().flex().justify_center().child(body).into_any_element()
    }

    /// The main area's call view: a voice channel's or a call link's.
    pub(super) fn render_call_view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(l) = self.call.state.live.as_ref() else { return div().into_any_element() };
        let g = l.group.clone();
        let connecting = (l.phase != GroupCallPhase::Joined).then(|| guild_core::calls::screen::group_status(&l.phase));
        let link = self.call.links.get(&g).map(|i| i.link.clone());
        let (name, _, _) = self.call_place(&g);
        let w = self.width_there().max(320.);
        let h = f32::from(title_bar::room(window).size.height);
        let stage_kind = self.stage_kind(&g);
        let header = div()
            .h(px(48.))
            .flex_none()
            .px_4()
            .flex()
            .items_center()
            .gap_2()
            .child(tw::icon(if link.is_some() { "link" } else if stage_kind { "radio-tower" } else { "volume-2" }, px(22.)).text_color(t::faint()))
            .child(div().font_weight(FontWeight::BOLD).text_color(t::text_strong()).text_base().words_line(&name, px(18.)))
            .children(connecting.map(|how| div().text_sm().text_color(rgb(0xf0b232)).child(how)))
            .child(div().flex_1())
            .children(self.render_stage_header_tools(&g, cx))
            .child(match link {
                Some(link) => div()
                    .id("stage-copy-link")
                    .h(px(30.))
                    .px_2p5()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .rounded(px(4.))
                    .bg(t::hover_strong())
                    .text_sm()
                    .text_color(t::text())
                    .cursor_pointer()
                    .hover(|s| s.bg(t::selected()))
                    .child(tw::icon("copy", px(16.)).text_color(t::muted()))
                    .child(guild_core::calls::links::WORDS.copy.text())
                    .says(guild_core::calls::links::WORDS.copy.text())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        crate::copied::copy(link.clone(), crate::copied::What::Link, cx);
                        this.show_call_note(guild_core::calls::links::WORDS.copied.text(), cx);
                    }))
                    .into_any_element(),
                None => {
                    let gb = g.to_base64();
                    div()
                        .id("stage-open-chat")
                        .size(px(32.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.))
                        .cursor_pointer()
                        .hover(|s| s.bg(t::hover_strong()))
                        .child(tw::icon("message-circle", px(20.)).text_color(t::muted()))
                        .says_tip(WORDS.open_chat.text())
                        .on_click(cx.listener(move |this, _, _, cx| this.select_channel(gb.clone(), cx)))
                        .into_any_element()
                }
            });
        let tiles_w = w - 32.;
        let tiles_h = (h - 48. - CONTROLS_H - 24.).max(120.);
        let tiles = if stage_kind { self.render_stage_people(tiles_w, tiles_h, cx) } else { self.render_tiles(tiles_w, tiles_h, cx) };
        let controls = self.render_controls(true, cx);
        let asking = self.render_requests(cx);
        div()
            .id("call-view")
            .key_context(by_keyboard::Part::Stage.context())
            .child(self.part(by_keyboard::Part::Stage, cx))
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .flex()
            .flex_col()
            .bg(rgb(0x000000))
            .child(header)
            .children(asking)
            .child(div().flex_1().min_h(px(0.)).px_4().pt_2().flex().items_center().justify_center().overflow_hidden().child(tiles))
            .child(controls)
            .into_any_element()
    }

    /// At the top of a chat: a 1:1 call with video, or the group chat's
    /// call when we're in it.
    pub(super) fn render_call_top(&mut self, ch: &ChannelView, cx: &mut Context<Self>) -> Option<AnyElement> {
        let w = self.width_there().max(320.);
        if ch.kind == "dm" {
            let l = self.call.state.direct.live.as_ref().filter(|l| l.connected_at.is_some())?;
            if dm::dm_peer(&ch.group).as_ref() != Some(&l.peer) || !(l.remote_video || self.call.local.is_some()) {
                return None;
            }
            return Some(self.render_dm_call(w, cx));
        }
        // A group chat's call (or a text channel's, joined from its call
        // line): at the top. Voice and stage channels have their view.
        let g = self.call.state.live.as_ref().map(|l| l.group.clone()).filter(|g| g.to_base64() == ch.group)?;
        if self.call_has_view(&g) {
            return None;
        }
        let tiles = self.render_tiles(w - 32., TOP_H - CONTROLS_H - 16., cx);
        let controls = self.render_controls(true, cx);
        Some(div().id("group-call-top").h(px(TOP_H)).flex_none().flex().flex_col().bg(rgb(0x000000)).child(div().flex_1().min_h(px(0.)).px_4().pt_2().flex().items_center().justify_center().overflow_hidden().child(tiles)).child(controls).into_any_element())
    }

    /// A 1:1 call with video: theirs big (or their face), ours small.
    fn render_dm_call(&mut self, w: f32, cx: &mut Context<Self>) -> AnyElement {
        let Some(l) = self.call.state.direct.live.as_ref() else { return div().into_any_element() };
        let (peer, remote_video, remote_screen, remote_muted) = (l.peer.clone(), l.remote_video, l.remote_screen, l.remote_muted);
        let theirs = if remote_video { self.picture(&Feed::Them(VideoFrom::Peer(peer.clone()))) } else { None };
        let ours = self.call.local.as_ref().map(|_| self.picture(&Feed::Mine));
        let name = self.client.display_name(&peer);
        let fill = || div().absolute().top_0().left_0().size_full().overflow_hidden();
        let main = match theirs {
            Some(p) => fill().child(img(p).size_full().object_fit(ObjectFit::Contain)).into_any_element(),
            None => {
                let face = self.face(&peer.0, &name, 88., cx);
                fill().flex().flex_col().items_center().justify_center().gap_2().child(face).child(div().text_color(t::text_strong()).font_weight(FontWeight::SEMIBOLD).words_line(&name, px(18.))).into_any_element()
            }
        };
        let label = div()
            .absolute()
            .left(px(12.))
            .bottom(px(10.))
            .h(px(24.))
            .px_1p5()
            .rounded(px(4.))
            .bg(rgba(0x000000a6))
            .flex()
            .items_center()
            .gap_1()
            .text_xs()
            .text_color(rgb(0xffffff))
            .when(remote_screen, |d| d.child(live_badge(true)))
            .when(remote_muted, |d| d.child(tw::icon("mic-off", px(12.)).text_color(rgb(0xf23f43))))
            .words_line(&name, px(14.));
        // Ours, small in the corner.
        let pip = ours.map(|p| {
            let (pw, ph) = (192., 108.);
            div()
                .absolute()
                .right(px(16.))
                .bottom(px(12.))
                .w(px(pw))
                .h(px(ph))
                .rounded(px(8.))
                .overflow_hidden()
                .border_2()
                .border_color(rgb(0x1e1f22))
                .bg(rgb(0x2b2d31))
                .flex()
                .items_center()
                .justify_center()
                .child(match p {
                    Some(p) => img(p).size_full().object_fit(ObjectFit::Cover).into_any_element(),
                    None => tw::icon("video", px(22.)).text_color(t::muted()).into_any_element(),
                })
        });
        let area_h = TOP_H - CONTROLS_H;
        let _ = w;
        let controls = self.render_controls(false, cx);
        div()
            .id("dm-call-top")
            .h(px(TOP_H))
            .flex_none()
            .flex()
            .flex_col()
            .bg(rgb(0x000000))
            .child(div().relative().h(px(area_h)).flex_none().overflow_hidden().child(main).child(label).children(pip))
            .child(controls)
            .into_any_element()
    }

    /// What to share: the screens there are and, where our picker has them,
    /// the windows, by name and size.
    pub(super) fn render_screen_picker(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let choices = self.call.picker.clone()?;
        // As many as a small window holds; the rest scroll.
        let mut list = div().id("screen-choices").mt_3().max_h(px(360.)).overflow_y_scroll().flex().flex_col().gap_1p5();
        for (i, c) in choices.iter().enumerate() {
            if let Some(h) = share_heading(&choices, i) {
                list = list.child(div().flex_none().when(i > 0, |d| d.pt_2()).text_xs().font_weight(FontWeight::SEMIBOLD).text_color(t::muted()).child(h));
            }
            let picture = if c.is_window() { "app-window" } else { "monitor" };
            list = list.child(
                div()
                    .id(("screen-choice", i))
                    .flex_none()
                    .h(px(64.))
                    .px_3()
                    .flex()
                    .items_center()
                    .gap_3()
                    .rounded(px(8.))
                    .bg(t::hover_strong())
                    .cursor_pointer()
                    .hover(|s| s.bg(t::selected()))
                    .child(div().size(px(44.)).rounded(px(6.)).bg(t::rail()).flex().items_center().justify_center().child(tw::icon(picture, px(24.)).text_color(t::text())))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .child(div().flex().items_center().gap_2().child(div().text_color(t::text_strong()).font_weight(FontWeight::SEMIBOLD).min_w(px(0.)).child(tw::line(&c.name, px(16.)))).when(c.is_main(), |d| {
                                d.child(div().px_1p5().rounded(px(4.)).bg(t::selected()).text_xs().text_color(t::muted()).child(WORDS.main.text()))
                            }))
                            .child(div().text_xs().text_color(t::muted()).truncate().child(SharedString::from(c.detail()))),
                    )
                    .says(guild_core::spoken::line([c.name.clone(), c.detail()]))
                    .on_click(cx.listener(move |this, _, _, cx| this.choose_screen(i, cx))),
            );
        }
        Some(
            div()
                .id("screen-picker-scrim")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .bg(rgba(0x000000a0))
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                // Spoken: Cancel, in it.
                .on_click(cx.listener(|this, _, _, cx| this.close_screen_picker(cx)))
                .child(
                    div()
                        .id("screen-picker")
                        .w(px(440.))
                        .p_5()
                        .rounded(px(12.))
                        .bg(t::menu())
                        .border_1()
                        .border_color(t::border())
                        .shadow_lg()
                        .occlude()
                        // Spoken: what's in it.
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .child(div().text_lg().font_weight(FontWeight::BOLD).text_color(t::text_strong()).child(WORDS.pick_screen.text()))
                        .child(div().pt_1().text_sm().text_color(t::muted()).child(share_note(&choices)))
                        .children(crate::app_lock::sharing_note(cx).map(|n| div().pt_1().text_sm().text_color(t::muted()).debug_selector(|| "share-hidden".into()).child(n)))
                        .child(list)
                        .child(
                            div().pt_4().flex().justify_end().child(
                                div()
                                    .id("screen-picker-cancel")
                                    .px_3()
                                    .py_1p5()
                                    .rounded(px(4.))
                                    .text_sm()
                                    .text_color(t::text())
                                    .cursor_pointer()
                                    .hover(|s| s.underline())
                                    .child(guild_core::button_words::CANCEL.text())
                                    .says(guild_core::button_words::CANCEL.text())
                                    .on_click(cx.listener(|this, _, _, cx| this.close_screen_picker(cx))),
                            ),
                        ),
                )
                .into_any_element(),
        )
    }

    /// A word about the call ("Ada muted you"), low in the window.
    pub(super) fn render_call_note(&self) -> Option<AnyElement> {
        let (text, _) = self.call.note.as_ref()?;
        // Above the call's buttons and the composer.
        Some(
            div()
                .absolute()
                .bottom(px(96.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .px_4()
                        .py_2()
                        .rounded(px(8.))
                        .bg(t::menu())
                        .border_1()
                        .border_color(t::border())
                        .shadow_lg()
                        .text_sm()
                        .text_color(t::text_strong())
                        .words(text.clone()),
                )
                .into_any_element(),
        )
    }

    /// Video and Screen under the call panel above your name, as Discord's.
    pub(super) fn render_panel_video(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.call.capture == Capture::None || !self.call.state.can_send_video() {
            return None;
        }
        let cam = self.call.local.as_ref().is_some_and(|l| !l.screen);
        let screen = self.call.local.as_ref().is_some_and(|l| l.screen);
        let btn = |id: &'static str, icon: &'static str, label: &'static str, on: bool| {
            div()
                .id(id)
                .flex_1()
                .h(px(32.))
                .flex()
                .items_center()
                .justify_center()
                .gap_1p5()
                .rounded(px(4.))
                .bg(t::hover_strong())
                .text_sm()
                .whitespace_nowrap()
                .font_weight(FontWeight::MEDIUM)
                .text_color(if on { t::green() } else { t::text() })
                .cursor_pointer()
                .hover(|s| s.bg(t::selected()))
                .child(tw::icon(icon, px(16.)).text_color(if on { t::green() } else { t::text() }))
                .child(label)
                .says_on(label, on)
        };
        Some(
            div()
                .flex()
                // Two halves, or one under the other where the words are
                // too long for that.
                .flex_wrap()
                .gap_2()
                .child(btn("panel-video", "video", WORDS.camera.text(), cam).tooltip_text(if cam { WORDS.camera_off.text() } else { WORDS.camera_on.text() }).on_click(cx.listener(|this, _, _, cx| this.toggle_camera(cx))))
                .child(btn("panel-screen", "screen-share", WORDS.screen.text(), screen).tooltip_text(if screen { WORDS.stop_share.text() } else { WORDS.share.text() }).on_click(cx.listener(|this, _, _, cx| this.toggle_screen(cx))))
                .into_any_element(),
        )
    }

    /// React in the call (the shots do).
    #[allow(dead_code)]
    pub fn debug_react(&mut self, value: &str, cx: &mut Context<Self>) {
        self.react_in_call(value, cx);
    }
    #[allow(dead_code)]
    pub fn debug_tray(&mut self, sounds: bool, cx: &mut Context<Self>) {
        self.call.tray = Some(if sounds { Tray::Sounds } else { Tray::Reactions });
        cx.notify();
    }
    /// Open the joined call's view (the shots do).
    #[allow(dead_code)]
    pub fn debug_open_call_view(&mut self, cx: &mut Context<Self>) {
        if let Some(g) = self.call.state.live.as_ref().map(|l| l.group.clone()) {
            if let Some(sid) = self.client.server_of_group(&g) {
                self.navigate(Some(sid.0), g.to_base64(), cx);
            }
            self.open_call_view(g, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn a_screens_tile_is_its_shape() {
        assert_eq!(fit_picture(1280., 800., 960., 600.), (960., 600.));
        assert_eq!(fit_picture(1280., 800., 976., 600.), (960., 600.), "no wider than the picture");
        assert_eq!(fit_picture(400., 100., 800., 600.), (800., 200.), "nor taller");
        assert_eq!(fit_picture(0., 0., 800., 600.), (800., 600.));
    }

    #[test]
    fn tiles_fit() {
        // One: the whole width, at 16:9.
        assert_eq!(fit_tiles(1, 800., 450., 8.), (1, 800., 450.));
        // Two in a wide, short space: side by side.
        let (cols, w, _) = fit_tiles(2, 1000., 400., 8.);
        assert_eq!((cols, w), (2, 496.));
        // Four in a squarer one: two by two.
        assert_eq!(fit_tiles(4, 800., 600., 8.).0, 2);
        // Many: never wider than there's room for.
        let (cols, w, h) = fit_tiles(9, 900., 600., 8.);
        assert!(cols as f32 * w + (cols - 1) as f32 * 8. <= 900.01);
        assert!(9usize.div_ceil(cols) as f32 * h + (9usize.div_ceil(cols) - 1) as f32 * 8. <= 600.01);
    }
}
