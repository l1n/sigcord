//! Videos and GIFs in the chat and the viewer (see DESIGN.md, Videos and
//! GIFs), played by our own player (player.rs), as Signal plays them:
//!
//! * A GIF (Signal sends one as a silent MP4, flagged; or a GIF file sent
//!   as a picture) loops, muted, in the chat while it's on screen; at most
//!   [`MAX_GIFS`] at once, the rest show their first frame. Under Reduce Motion each shows its first frame with
//!   ▶ until clicked. A click on a playing one opens it in the viewer.
//! * A video shows its first frame, its length and ▶; a click opens the
//!   viewer, where it plays with sound and controls (play/pause, a seek bar,
//!   the time, mute), as Signal Desktop's lightbox does.
//! * A view-once video plays once in the locked viewer (view_once.rs).
//!
//! The player reads a copy in our private data (`Client::play_file`), never
//! one the sender named. Nothing goes to the system's player unless the
//! person asks ("Open in your video player", ordinary videos only). A
//! player exists only while its video is shown: an inline GIF's goes soon
//! after it leaves the screen, the viewer's when it moves on or closes.

use super::stickers::{decode_art, StickerArt};
use super::*;
use crate::player::{self, Player, Probe};
use guild_core::desktop_os::DesktopOs;
use guild_core::media::{play_kind, Play};
use std::cell::RefCell;
use std::rc::Rc;
use guild_core::chat_pages::media::{self as pages, WORDS as W};

/// Inline GIFs playing at once, at most; others show their first frame.
pub(super) const MAX_GIFS: usize = 4;
/// A GIF not drawn on screen for this long lets its player go.
const GONE_AFTER: Duration = Duration::from_millis(400);
/// The ticker stops once nothing has been on screen for this long.
const IDLE_AFTER: Duration = Duration::from_secs(2);
/// Redraws while something plays (frames are pulled as the chat draws).
const TICK: Duration = Duration::from_millis(33);
/// Posters are made at most this big (a 2× screen's thumbnail).
const POSTER_PX: (u32, u32) = (800, 600);
/// A GIF file's frames are decoded at most this big (its longer side).
const GIF_PX: u32 = 640;
/// GIF files' decoded frames kept; those drawn longest ago go first.
const GIF_ART_BUDGET: usize = 64 << 20;

pub(super) enum File {
    Loading,
    Ready(PathBuf),
    Failed,
}

pub(super) enum Info {
    Loading,
    Ready(Arc<VideoInfo>),
    /// Why, for the person where our player says (core's words).
    Failed(String),
}

/// What a video file is, once read: its upright size, length and poster.
pub(super) struct VideoInfo {
    pub(super) dims: (u32, u32),
    pub(super) duration: Option<f64>,
    turned: bool,
    /// Its first frame, as a file (100 KB, where its pixels are 2 MB).
    poster: Option<Held>,
}

/// A GIF file's frames (decoded as a sticker's are, stickers.rs).
enum Art {
    Loading,
    Ready(Arc<StickerArt>, Instant),
    Failed,
}

/// An inline GIF playing: its player (none for a GIF file, whose frames
/// are ours), when it started and when it was last on screen.
struct Live {
    player: Option<Player>,
    /// The pixels its pictures are made at.
    size: Option<(u32, u32)>,
    epoch: Instant,
    seen: Instant,
}

/// The viewer's video: which item, its player, and its seek bar's place.
pub(super) struct Showing {
    key: String,
    pub(super) player: Player,
    /// The size its frames are made at.
    size: Option<(u32, u32)>,
    /// It's drawn bigger than that, at this size since then ([`outgrown`]).
    grown: Option<((u32, u32), Instant)>,
    /// The last frame before it was opened again, till the new one's first.
    was: Option<player::Frame>,
    /// A view-once video: no controls; it ends the view at its end.
    once: bool,
    gif: bool,
    bar: Rc<RefCell<Option<Bounds<Pixels>>>>,
    scrubbing: bool,
}

impl Showing {
    fn frame(&mut self) -> Option<player::Frame> {
        let now = self.player.frame();
        if now.is_some() {
            self.was = None;
        }
        now.or_else(|| self.was.clone())
    }
}

#[derive(Default)]
pub(super) struct Playback {
    files: HashMap<String, File>,
    infos: HashMap<String, Info>,
    art: HashMap<String, Art>,
    art_bytes: usize,
    gifs: HashMap<String, Live>,
    /// GIFs started by a click under Reduce Motion.
    started: HashSet<String>,
    /// Inline GIFs drawn on screen: when, and the pixels they're drawn at
    /// (each GIF's watcher fills this in as the chat paints).
    seen: Rc<RefCell<HashMap<String, Drawn>>>,
    pub(super) showing: Option<Showing>,
    ticking: bool,
    /// Watching the window go to the background (once).
    watching: bool,
    /// Screenshots: Reduce Motion on or off, whatever the Mac's is.
    motion_override: Option<bool>,
    last_seen: Option<Instant>,
}

/// Which inline GIFs get a player now and which let theirs go: those on
/// screen keep theirs; more start, most recently seen first, up to `max`;
/// the rest stop. `can_play`: its file is in and motion allows it.
pub(super) fn plan_gifs(seen: &HashMap<String, Instant>, live: &HashSet<String>, can_play: impl Fn(&str) -> bool, now: Instant, max: usize) -> (Vec<String>, Vec<String>) {
    let on = |k: &str| seen.get(k).is_some_and(|t| now.saturating_duration_since(*t) < GONE_AFTER);
    let mut stop: Vec<String> = live.iter().filter(|k| !on(k) || !can_play(k)).cloned().collect();
    stop.sort();
    let mut kept = live.len() - stop.len();
    let mut want: Vec<(&String, &Instant)> = seen.iter().filter(|(k, _)| !live.contains(*k) && on(k) && can_play(k)).collect();
    want.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    let mut start = vec![];
    for (k, _) in want {
        if kept >= max {
            break;
        }
        start.push(k.clone());
        kept += 1;
    }
    (start, stop)
}

/// An inline GIF as last drawn: when, at how many pixels, and the video's own
/// size that came from, None if it wasn't known yet (a square then).
type Drawn = (Instant, (u32, u32), Option<(u32, u32)>);

/// The size to open a video of `dims` at: the drawn one, once that has the
/// video's shape. One opened at the square before it stays squeezed.
fn shaped(drawn: Option<&Drawn>, dims: (u32, u32)) -> Option<(u32, u32)> {
    drawn.filter(|d| d.2 == Some(dims)).map(|d| d.1)
}

/// A GIF made at `size` is drawn bigger by now (zoomed in, or on a finer
/// screen): it starts again at the new one, or it would stay blurred.
pub(super) fn outgrown(size: Option<(u32, u32)>, drawn: Option<(u32, u32)>) -> bool {
    size.zip(drawn).is_some_and(|(s, d)| d.0 > s.0 + s.0 / 20)
}

/// How long the viewer's video has been drawn at one bigger size before it's
/// opened again at it: not at every step of a window's edge being dragged.
const GROWN_FOR: Duration = Duration::from_millis(250);

/// "0:01 / 0:04" under the viewer's video.
pub(super) fn time_line(position: f64, duration: Option<f64>) -> String {
    let ms = |s: f64| (s.max(0.) * 1000.) as u64;
    match duration {
        Some(d) => format!("{} / {}", guild_core::media::clock(ms(position.min(d))), guild_core::media::clock(ms(d))),
        None => guild_core::media::clock(ms(position)),
    }
}

/// Why a video isn't playing, `elsewhere` if a button beside it opens it in
/// the system's player: core's words where the player is core's (Linux,
/// Windows). AVFoundation's reasons aren't for people.
fn cant_play(why: Option<&str>, elsewhere: bool) -> String {
    match why.filter(|_| !cfg!(target_os = "macos")) {
        Some(why) if elsewhere => guild_core::lang::sentences([why, guild_core::video_play::elsewhere(DesktopOs::current())]),
        Some(why) => why.into(),
        None => W.not_played.to_string(),
    }
}

/// Where along the seek bar a point is, 0 to 1.
pub(super) fn bar_fraction(x: f32, left: f32, width: f32) -> f32 {
    if width <= 0. {
        return 0.;
    }
    ((x - left) / width).clamp(0., 1.)
}

/// Draw a frame, filling its box.
fn frame_el(f: player::Frame) -> AnyElement {
    #[cfg(target_os = "macos")]
    return surface(f).size_full().into_any_element();
    #[cfg(not(target_os = "macos"))]
    return img(f).size_full().into_any_element();
}

fn badge(text: &'static str) -> Div {
    div().absolute().top(px(6.)).left(px(6.)).px_1().rounded(px(3.)).bg(rgba(0x000000aa)).text_xs().font_weight(FontWeight::BOLD).text_color(t::on_fill()).child(text)
}

fn play_circle(size: f32) -> Div {
    div()
        .size(px(size))
        .rounded_full()
        .bg(rgba(0x000000aa))
        .flex()
        .items_center()
        .justify_center()
        .child(tw::icon("play", px(size * 0.45)).text_color(t::on_fill()))
}

impl GuildApp {
    /// Reduce Motion: GIFs hold still until clicked.
    fn still(&self, cx: &App) -> bool {
        if let Some(on) = self.playback.motion_override {
            return on;
        }
        burst::less_motion(cx)
    }

    /// Deleted from this computer (downloads.rs).
    pub(super) fn forget_played(&mut self, id: &str) {
        let p = &mut self.playback;
        p.files.remove(id);
        p.infos.remove(id);
        p.gifs.remove(id);
        if let Some(Art::Ready(art, _)) = p.art.remove(id) {
            p.art_bytes -= art.bytes;
        }
    }

    /// The player's copy of `a`, made on first use (Ok(None) meanwhile).
    fn play_file_of(&mut self, a: &Attachment, cx: &mut Context<Self>) -> Result<Option<PathBuf>, ()> {
        match self.playback.files.get(&a.id) {
            Some(File::Ready(p)) => return Ok(Some(p.clone())),
            Some(File::Loading) => return Ok(None),
            Some(File::Failed) => return Err(()),
            None => {}
        }
        self.playback.files.insert(a.id.clone(), File::Loading);
        let (c, a2, key) = (self.client.clone(), a.clone(), a.id.clone());
        let h = self.rt.spawn(async move { c.play_file(&a2).await });
        cx.spawn(async move |this, cx| {
            let got = h.await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string()));
            let _ = this.update(cx, |app, cx| {
                let state = match got {
                    Ok(p) => File::Ready(p),
                    Err(e) => {
                        tracing::warn!("video fetch failed: {e}");
                        File::Failed
                    }
                };
                app.playback.files.insert(key, state);
                cx.notify();
            });
        })
        .detach();
        Ok(None)
    }

    /// What the file at `path` is (size, length, poster), read once, off
    /// the UI thread.
    fn video_info(&mut self, key: &str, path: &std::path::Path, cx: &mut Context<Self>) -> Result<Option<Arc<VideoInfo>>, ()> {
        match self.playback.infos.get(key) {
            Some(Info::Ready(i)) => return Ok(Some(i.clone())),
            Some(Info::Loading) => return Ok(None),
            Some(Info::Failed(_)) => return Err(()),
            None => {}
        }
        self.playback.infos.insert(key.to_string(), Info::Loading);
        let (key, path) = (key.to_string(), path.to_path_buf());
        cx.spawn(async move |this, cx| {
            let probed = cx.background_executor().spawn(async move { player::probe(&path, POSTER_PX).map(with_poster) }).await;
            let _ = this.update(cx, |app, cx| {
                // A view-once video's frame isn't kept past its view.
                if key.starts_with("once:") && !app.viewing.open.as_ref().and_then(|v| v.once_video()).is_some_and(|p| format!("once:{}", p.display()) == key) {
                    app.playback.infos.remove(&key);
                    return;
                }
                let state = match probed {
                    Ok((p, poster)) => Info::Ready(Arc::new(info_of(p, poster))),
                    Err(e) => {
                        tracing::warn!("video can't be read here: {e}");
                        Info::Failed(e)
                    }
                };
                app.playback.infos.insert(key, state);
                cx.notify();
            });
        })
        .detach();
        Ok(None)
    }

    /// The file and what it is, as far as they've come: Err if either
    /// failed.
    fn video_state(&mut self, a: &Attachment, cx: &mut Context<Self>) -> Result<(Option<PathBuf>, Option<Arc<VideoInfo>>), ()> {
        let Some(path) = self.play_file_of(a, cx)? else { return Ok((None, None)) };
        let info = self.video_info(&a.id, &path, cx)?;
        Ok((Some(path), info))
    }

    /// Whether a video or GIF is here and read, to be drawn; an error if it
    /// can't be played.
    pub(super) fn video_here(&mut self, a: &Attachment, cx: &mut Context<Self>) -> Result<bool, ()> {
        Ok(self.video_state(a, cx)?.1.is_some())
    }

    /// A video's or GIF's first frame and a video's length ("0:12"), for a
    /// small square (chat_media.rs): fetched as in the chat, one that waits
    /// (downloads.rs) only once it has been asked for.
    pub(super) fn video_still(&mut self, a: &Attachment, cx: &mut Context<Self>) -> (Option<pictures::Source>, Option<String>) {
        if !self.comes(a) {
            return (None, None);
        }
        let Ok((_, Some(info))) = self.video_state(a, cx) else { return (None, None) };
        (info.poster.clone().map(Into::into), info.duration.map(|d| guild_core::media::clock((d * 1000.) as u64)))
    }

    /// Why the video at `key` can't play, once it has been read; None
    /// where that isn't known (it couldn't be fetched).
    fn why_not(&self, key: &str) -> Option<&str> {
        match self.playback.infos.get(key) {
            Some(Info::Failed(why)) => Some(why),
            _ => None,
        }
    }

    /// A video shown as a file: why, and a button for the system's player
    /// (an ordinary video's only), where the player is core's.
    pub(super) fn unplayable(&self, id: usize, a: &Attachment, cx: &mut Context<Self>) -> Option<(SharedString, Option<AnyElement>)> {
        let kind = play_kind(a)?;
        let why = self.why_not(&a.id).filter(|_| !cfg!(target_os = "macos"))?;
        let a = a.clone();
        // A browser's would be the Download button beside it again.
        let open = (kind == Play::Video && DesktopOs::current() != DesktopOs::Web).then(|| {
            div()
                .id(("video-elsewhere", id))
                .debug_selector(|| "video-elsewhere".into())
                .size(px(32.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .cursor_pointer()
                .hover(|s| s.bg(t::hover_strong()))
                .child(tw::icon("square-arrow-out-up-right", px(20.)).text_color(t::text()))
                .says_tip(guild_core::video_play::elsewhere_button(DesktopOs::current()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.open_video_elsewhere(a.clone(), cx)
                }))
                .into_any_element()
        });
        Some((why.to_string().into(), open))
    }

    // ------------------------------------------------------------ inline GIFs

    /// Signal's GIF (a looping silent video), inline. None if it can't be
    /// played here: the caller shows it as a file.
    pub(super) fn render_gif_video(&mut self, id: usize, a: Attachment, max: (f32, f32), cx: &mut Context<Self>) -> Option<AnyElement> {
        let (_, info) = self.video_state(&a, cx).ok()?;
        let dims = info.as_ref().map(|i| i.dims).or_else(|| (a.width > 0 && a.height > 0).then_some((a.width, a.height)));
        let frame = self.playback.gifs.get(&a.id).and_then(|l| l.player.as_ref()?.frame());
        let picture = match (frame, info.as_ref().and_then(|i| i.poster.clone())) {
            (Some(f), _) => Some(frame_el(f)),
            (None, Some(p)) => Some(img(p).size_full().into_any_element()),
            (None, None) => None,
        };
        Some(self.gif_tile(id, a, max, dims, picture, cx))
    }

    /// A GIF file sent as a picture, inline, its frames ours (decoded once
    /// at the size drawn, off the UI thread). None if it isn't one we can
    /// read: the caller shows it as a picture.
    pub(super) fn render_gif_image(&mut self, id: usize, a: Attachment, max: (f32, f32), cx: &mut Context<Self>) -> Option<AnyElement> {
        let art = match self.playback.art.get_mut(&a.id) {
            Some(Art::Ready(art, used)) => {
                *used = Instant::now();
                Some(art.clone())
            }
            Some(Art::Failed) => return None,
            Some(Art::Loading) => None,
            None => {
                self.gif_art(&a, cx);
                None
            }
        };
        let dims = art.as_ref().and_then(|art| art.frames.first().map(|f| f.size(0))).map(|s| (s.width.0 as u32, s.height.0 as u32));
        let dims = dims.or_else(|| (a.width > 0 && a.height > 0).then_some((a.width, a.height)));
        let picture = art.map(|art| {
            let at = self.playback.gifs.get(&a.id).map(|l| art.frame_at(l.epoch.elapsed()).0).unwrap_or(0);
            img(ImageSource::Render(art.frames[at].clone())).size_full().into_any_element()
        });
        Some(self.gif_tile(id, a, max, dims, picture, cx))
    }

    /// Fetch and decode a GIF file's frames.
    fn gif_art(&mut self, a: &Attachment, cx: &mut Context<Self>) {
        self.playback.art.insert(a.id.clone(), Art::Loading);
        let (key, h) = (a.id.clone(), self.att_bytes(&AttSrc::Remote(a.clone())));
        cx.spawn(async move |this, cx| {
            let art = match h.await.map_err(|e| e.to_string()).and_then(|r| r) {
                Ok(b) => cx.background_spawn(async move { decode_art(&b, GIF_PX) }).await,
                Err(e) => Err(e),
            };
            let _ = this.update(cx, |app, cx| {
                let state = match art {
                    Ok(art) => {
                        app.playback.art_bytes += art.bytes;
                        Art::Ready(Arc::new(art), Instant::now())
                    }
                    Err(e) => {
                        tracing::warn!("GIF didn't decode: {e}");
                        Art::Failed
                    }
                };
                app.playback.art.insert(key, state);
                app.trim_gif_art(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Over budget: let go of the frames drawn longest ago (not lately, so
    /// none on screen), their GPU copies too.
    fn trim_gif_art(&mut self, cx: &mut Context<Self>) {
        self.gif_art_to(GIF_ART_BUDGET, cx);
    }

    pub(super) fn gif_art_to(&mut self, most: usize, cx: &mut Context<Self>) {
        let p = &mut self.playback;
        while p.art_bytes > most {
            let oldest = p.art.iter().filter_map(|(k, a)| if let Art::Ready(_, used) = a { Some((k.clone(), *used)) } else { None }).min_by_key(|(_, u)| *u);
            let Some((key, used)) = oldest else { break };
            if used.elapsed() < Duration::from_secs(2) {
                break;
            }
            if let Some(Art::Ready(art, _)) = p.art.remove(&key) {
                p.art_bytes -= art.bytes;
                for f in &art.frames {
                    cx.drop_image(f.clone(), None);
                }
            }
        }
    }

    /// An inline GIF: its picture (the frame now, or the first), a GIF
    /// badge, ▶ under Reduce Motion until clicked; a click on a playing
    /// one opens the viewer.
    fn gif_tile(&mut self, id: usize, a: Attachment, max: (f32, f32), dims: Option<(u32, u32)>, picture: Option<AnyElement>, cx: &mut Context<Self>) -> AnyElement {
        let key = a.id.clone();
        let (w, h) = media::fit(dims.unwrap_or((240, 240)), max);
        let still = self.still(cx) && !self.playback.started.contains(&key);
        let picture = picture.unwrap_or_else(|| div().size_full().flex().items_center().justify_center().child(tw::icon("loader", px(24.)).text_color(t::faint())).into_any_element());
        // Note where it's drawn, so it plays only while on screen.
        let seen = self.playback.seen.clone();
        let (k2, vdims) = (key.clone(), dims);
        let watcher = canvas(
            move |bounds, window, _| {
                if window.content_mask().bounds.intersects(&bounds) {
                    let px_size = player::decode_size((f32::from(bounds.size.width), f32::from(bounds.size.height)), window.scale_factor(), vdims);
                    seen.borrow_mut().insert(k2.clone(), (Instant::now(), px_size, vdims));
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        self.ensure_ticker(cx);
        div()
            .id(("gif-play", id))
            .debug_selector(|| "box-gif".into())
            .relative()
            .mt_1()
            .w(px(w))
            .h(px(h))
            .rounded(px(8.))
            .overflow_hidden()
            .bg(t::rail())
            .cursor_pointer()
            .child(picture)
            .child(watcher)
            // Core's rule, the phones' too: none on a tiny one (its `text_xs`).
            .when(guild_core::media::gif_label_fits(w, h, 12.), |d| d.child(badge("GIF")))
            .when(still, |d| {
                d.child(div().absolute().top_0().left_0().size_full().flex().items_center().justify_center().child(play_circle(44.)))
            })
            .says_tip(W.gif_still.text())
            .on_click(cx.listener(move |this, _, window, cx| {
                if this.still(cx) && this.playback.started.insert(a.id.clone()) {
                    this.ensure_ticker(cx);
                    cx.notify();
                    return;
                }
                this.view_attachment(AttSrc::Remote(a.clone()), window, cx);
            }))
            .into_any_element()
    }

    // ------------------------------------------------------------ inline videos

    /// A video in the chat: its first frame, length and ▶; a click opens
    /// the viewer. None if it can't be played here (shown as a file).
    pub(super) fn render_video(&mut self, id: usize, a: Attachment, max: (f32, f32), cx: &mut Context<Self>) -> Option<AnyElement> {
        let (path, info) = self.video_state(&a, cx).ok()?;
        let dims = info.as_ref().map(|i| i.dims).or_else(|| (a.width > 0 && a.height > 0).then_some((a.width, a.height)));
        let (w, h) = media::fit(dims.unwrap_or((320, 180)), max);
        let length = info.as_ref().and_then(|i| i.duration).map(|d| guild_core::media::clock((d * 1000.) as u64));
        let poster = info.as_ref().and_then(|i| i.poster.clone());
        let group: SharedString = format!("video-{id}").into();
        let src = AttSrc::Remote(a.clone());
        let (save_src, open) = (src.clone(), a.clone());
        let loading = path.is_none() || info.is_none();
        let save = div()
            .id(("video-save", id))
            .size(px(32.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .bg(t::chat())
            .border_1()
            .border_color(t::border())
            .cursor_pointer()
            .hover(|s| s.bg(t::hover_strong()))
            .child(tw::icon("download", px(18.)).text_color(t::text()))
            .says_tip(pages::save(&src.name()))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.save_attachment(save_src.clone(), cx)
            }));
        Some(
            div()
                .id(("video", id))
                .debug_selector(|| "box-video".into())
                .group(group.clone())
                .relative()
                .mt_1()
                .w(px(w))
                .h(px(h))
                .rounded(px(8.))
                .overflow_hidden()
                .bg(rgb(0x000000))
                .cursor_pointer()
                .children(poster.map(|p| img(p).size_full()))
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(if loading { div().child(tw::icon("loader", px(28.)).text_color(rgba(0xffffffaa))) } else { play_circle(52.) }),
                )
                .child(
                    div()
                        .absolute()
                        .bottom(px(6.))
                        .left(px(6.))
                        .px_1p5()
                        .rounded(px(4.))
                        .bg(rgba(0x000000aa))
                        .flex()
                        .items_center()
                        .gap_1()
                        .text_xs()
                        .text_color(t::on_fill())
                        .child(tw::icon("film", px(12.)).text_color(t::on_fill()))
                        .child(SharedString::from(length.unwrap_or_else(|| guild_core::chat_pages::media::WORDS.video.text().into()))),
                )
                .child(says::shy(("video-save", id), group, div().absolute().top(px(6.)).right(px(6.)).child(save)))
                .says_tip(format!("{} ({})", src.name(), guild_core::fmt::size_text(src.size())))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.view_attachment(AttSrc::Remote(open.clone()), window, cx);
                }))
                .into_any_element(),
        )
    }

    // ------------------------------------------------------------ ticking

    /// Keep frames coming while something plays or might start.
    pub(super) fn ensure_ticker(&mut self, cx: &mut Context<Self>) {
        self.playback.last_seen = Some(Instant::now());
        if self.playback.ticking {
            return;
        }
        self.playback.ticking = true;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(TICK).await;
            let more = this.update(cx, |app, cx| app.playback_tick(cx)).unwrap_or(false);
            if !more {
                let _ = this.update(cx, |app, _| app.playback.ticking = false);
                break;
            }
        })
        .detach();
    }

    /// The pixels a GIF that's playing is made at.
    #[cfg(test)]
    pub(super) fn gif_made_at(&mut self, id: &str) -> Option<&mut Option<(u32, u32)>> {
        self.playback.gifs.get_mut(id).map(|l| &mut l.size)
    }

    /// One tick: start and stop inline GIFs, keep the viewer's going, and
    /// redraw if anything plays. False: nothing left to do.
    fn playback_tick(&mut self, cx: &mut Context<Self>) -> bool {
        let now = Instant::now();
        let mut redraw = false;
        // The viewer covers the chat: its GIFs stop.
        let covered = self.viewing.open.is_some();
        let still = self.still(cx);
        let seen: HashMap<String, Instant> = if covered { HashMap::new() } else { self.playback.seen.borrow().iter().map(|(k, v)| (k.clone(), v.0)).collect() };
        let drawn = self.playback.seen.clone();
        // (Not at each step of a pane's edge being dragged: a narrow chat's
        // GIFs are as wide as it is.)
        if self.nav.narrow.held.is_none() {
            self.playback.gifs.retain(|k, l| !outgrown(l.size, drawn.borrow().get(k).map(|s| s.1)));
        }
        let live: HashSet<String> = self.playback.gifs.keys().cloned().collect();
        let p = &self.playback;
        let video_in = |k: &str| matches!(p.files.get(k), Some(File::Ready(_))) && matches!(p.infos.get(k), Some(Info::Ready(_)));
        let moving = |k: &str| matches!(p.art.get(k), Some(Art::Ready(a, _)) if a.frames.len() > 1);
        let ready = |k: &str| (video_in(k) || moving(k)) && (!still || p.started.contains(k));
        let (start, stop) = plan_gifs(&seen, &live, ready, now, MAX_GIFS);
        for k in stop {
            self.playback.gifs.remove(&k);
            redraw = true;
        }
        for k in start {
            if matches!(self.playback.art.get(&k), Some(Art::Ready(..))) {
                self.playback.gifs.insert(k, Live { player: None, size: None, epoch: now, seen: now });
                redraw = true;
                continue;
            }
            let Some(File::Ready(path)) = self.playback.files.get(&k) else { continue };
            // Trimmed from the core's budget since: fetched again.
            if !guild_core::files::is_file(path) {
                self.playback.files.remove(&k);
                continue;
            }
            let Some(Info::Ready(info)) = self.playback.infos.get(&k) else { continue };
            let (turned, size) = (info.turned, shaped(self.playback.seen.borrow().get(&k), info.dims));
            if size.is_none() {
                // Just read: drawn in its shape first, and then it starts.
                redraw = true;
                continue;
            }
            match Player::open(path, player::Opts { looping: true, muted: true, size, turned }) {
                Ok(p) => {
                    p.play();
                    self.playback.gifs.insert(k, Live { player: Some(p), size, epoch: now, seen: now });
                    redraw = true;
                }
                Err(e) => {
                    tracing::warn!("GIF won't play: {e}");
                    self.playback.infos.insert(k, Info::Failed(e));
                }
            }
        }
        let mut broke = vec![];
        for (k, l) in self.playback.gifs.iter_mut() {
            if let Some(t) = seen.get(k) {
                l.seen = *t;
            }
            if let Some(p) = &l.player {
                p.tick();
                broke.extend(p.why().map(|why| (k.clone(), why)));
            }
            redraw = true;
        }
        for (k, why) in broke {
            self.playback.gifs.remove(&k);
            self.playback.infos.insert(k, Info::Failed(why));
        }
        self.trim_gif_art(cx);
        if let Some(s) = &self.playback.showing {
            s.player.tick();
            let st = s.player.status();
            // A view-once video ends the view at its end, as on the phones.
            if s.once && st.ended {
                self.close_viewer(cx);
                return false;
            }
            redraw |= st.playing || !st.ready || s.scrubbing || s.player.waiting();
        }
        if redraw {
            cx.notify();
        }
        let recent = self.playback.last_seen.is_some_and(|t| now.saturating_duration_since(t) < IDLE_AFTER);
        !self.playback.gifs.is_empty() || self.playback.showing.is_some() || recent
    }

    // ------------------------------------------------------------ the viewer

    /// The viewer's stage for a video, and its pixels once known; None if
    /// the item isn't a video.
    pub(super) fn viewer_video(&mut self, pic: &viewer::Pic, area: (f32, f32, f32, f32), window: &mut Window, cx: &mut Context<Self>) -> Option<(AnyElement, Option<(u32, u32)>)> {
        let (ax, ay, aw, ah) = area;
        // The viewer's bar has a button for the system's player for these;
        // a story's doesn't.
        let elsewhere = self.viewing.open.is_some() && matches!(pic, viewer::Pic::Video(AttSrc::Remote(a)) if play_kind(a) == Some(Play::Video));
        let (key, path, info, once, gif) = match pic {
            viewer::Pic::Video(src @ AttSrc::Remote(a)) => {
                self.ask_for(src);
                let gif = play_kind(a) == Some(Play::Gif);
                match self.video_state(a, cx) {
                    Ok((p, i)) => (a.id.clone(), p, i, false, gif),
                    Err(()) => return Some((centred_note(cant_play(self.why_not(&a.id), elsewhere), "image-off", area), None)),
                }
            }
            // One waiting to be sent: the person's own file, where it is.
            viewer::Pic::Video(src @ AttSrc::Local(f)) => {
                let key = src.key();
                if !guild_core::files::is_file(&f.path) {
                    return Some((centred_note(cant_play(None, false), "image-off", area), None));
                }
                match self.video_info(&key, &f.path, cx) {
                    Ok(i) => (key, Some(f.path.clone()), i, false, false),
                    Err(()) => return Some((centred_note(cant_play(self.why_not(&key), false), "image-off", area), None)),
                }
            }
            viewer::Pic::OnceVideo(p) => {
                let key = format!("once:{}", p.display());
                match self.video_info(&key, p, cx) {
                    Ok(i) => (key, Some(p.clone()), i, true, false),
                    Err(()) => return Some((centred_note(cant_play(self.why_not(&key), elsewhere), "image-off", area), None)),
                }
            }
            _ => return None,
        };
        let (Some(path), Some(info)) = (path, info) else {
            return Some((centred_note(W.loading.text(), "loader", area), None));
        };
        let (bw, bh) = media::fit(info.dims, (aw, ah - if once || gif { 0. } else { 56. }));
        let size = player::decode_size((bw, bh), window.scale_factor(), Some(info.dims));
        // (Its file may be gone since: then it plays on as it is.)
        let again = self.viewer_video_grown(&key, size, cx) && guild_core::files::is_file(&path);
        if again || self.playback.showing.as_ref().is_none_or(|s| s.key != key) {
            // Trimmed from the core's budget since: fetched again.
            if !once && !guild_core::files::is_file(&path) {
                self.playback.files.remove(&key);
                return Some((centred_note(W.loading.text(), "loader", area), None));
            }
            // Opened again: it goes on from where it is, as it is.
            let before = self.playback.showing.take().filter(|_| again).map(|mut s| (s.player.status(), s.frame(), s.bar, s.scrubbing));
            let muted = before.as_ref().map_or(gif, |b| b.0.muted);
            match Player::open(&path, player::Opts { looping: gif, muted, size: Some(size), turned: info.turned }) {
                Ok(p) => {
                    // As Signal Desktop's lightbox: it plays at once (a GIF
                    // under Reduce Motion waits for ▶).
                    let plays = before.as_ref().map_or(!(gif && self.still(cx)), |b| b.0.playing);
                    if let Some((st, ..)) = &before {
                        p.seek(st.position);
                    }
                    if plays {
                        p.play();
                    }
                    let (was, bar, scrubbing) = before.map_or_else(Default::default, |(_, was, bar, scrubbing)| (was, bar, scrubbing));
                    self.playback.showing = Some(Showing { key: key.clone(), player: p, size: Some(size), grown: None, was, once, gif, bar, scrubbing });
                    self.watch_activation(window, cx);
                }
                Err(e) => {
                    tracing::warn!("video won't play: {e}");
                    return Some((centred_note(cant_play(Some(&e), elsewhere), "image-off", area), None));
                }
            }
            self.ensure_ticker(cx);
        }
        let frame = self.playback.showing.as_mut()?.frame();
        let s = self.playback.showing.as_ref()?;
        if let Some(why) = s.player.why() {
            return Some((centred_note(cant_play(Some(&why), elsewhere), "image-off", area), None));
        }
        let st = s.player.status();
        let picture: AnyElement = match frame {
            Some(f) => frame_el(f),
            None => match info.poster.clone() {
                Some(p) => img(p).size_full().into_any_element(),
                None => div().into_any_element(),
            },
        };
        let top = ay + (ah - bh - if once || gif { 0. } else { 56. }) / 2.;
        let stage = div()
            .id("viewer-video")
            .absolute()
            .left(px(ax + (aw - bw) / 2.))
            .top(px(top))
            .w(px(bw))
            .h(px(bh))
            .bg(rgb(0x000000))
            .child(picture)
            // A click plays or pauses; it never closes the viewer.
            // Spoken: the controls' Play, and Space (viewer.rs).
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                if !once {
                    this.viewer_video_toggle(cx);
                }
            }))
            .when(!st.playing && !once && st.ready, |d| {
                d.child(div().absolute().top_0().left_0().size_full().flex().items_center().justify_center().child(play_circle(64.)))
            });
        let mut out = div().absolute().top_0().left_0().size_full().child(stage);
        if !once && !gif {
            out = out.child(self.viewer_video_controls(st, (ax + (aw - bw.max(360.).min(aw)) / 2., top + bh + 8., bw.max(360.).min(aw)), cx));
        }
        Some((out.into_any_element(), Some(info.dims)))
    }

    /// The viewer's video `key` is drawn at `size` now: bigger than its
    /// frames are made (the app zoomed in, the window made bigger), and for
    /// a moment already? Then it's opened again at that size, or it would
    /// stay blurred.
    fn viewer_video_grown(&mut self, key: &str, size: (u32, u32), cx: &mut Context<Self>) -> bool {
        let Some(s) = self.playback.showing.as_mut().filter(|s| s.key == key) else { return false };
        if !outgrown(s.size, Some(size)) {
            s.grown = None;
            return false;
        }
        if let Some((_, since)) = s.grown.filter(|g| g.0 == size) {
            return since.elapsed() >= GROWN_FOR;
        }
        s.grown = Some((size, Instant::now()));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(GROWN_FOR).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
        false
    }

    /// ▶/❚❚, the time, a seek bar and mute, under the video.
    fn viewer_video_controls(&mut self, st: player::Status, (x, y, w): (f32, f32, f32), cx: &mut Context<Self>) -> AnyElement {
        let Some(s) = self.playback.showing.as_ref() else { return div().into_any_element() };
        let bar = s.bar.clone();
        let frac = st.duration.filter(|d| *d > 0.).map(|d| (st.position / d).clamp(0., 1.) as f32).unwrap_or(0.);
        let btn = |id: &'static str, icon: &'static str, tip: SharedString| {
            div()
                .id(id)
                .size(px(36.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .cursor_pointer()
                .hover(|s| s.bg(rgba(0xffffff22)))
                .says_tip(tip)
                .child(tw::icon(icon, px(20.)).text_color(rgb(0xffffff)))
        };
        let (icon, tip) = if st.playing { ("pause", pages::play_tip(true).into()) } else { ("play", pages::play_tip(false).into()) };
        let silent: Option<SharedString> = s.player.silent().map(Into::into);
        let (mute_icon, mute_tip) = if st.muted { ("volume-x", pages::mute_tip(true).into()) } else { ("volume-2", pages::mute_tip(false).into()) };
        let watcher = {
            let bar = bar.clone();
            canvas(move |bounds, _, _| *bar.borrow_mut() = Some(bounds), |_, _, _, _| {}).absolute().top_0().left_0().size_full()
        };
        let seek_to = move |this: &mut GuildApp, x: Pixels, cx: &mut Context<GuildApp>| {
            let Some(s) = this.playback.showing.as_ref() else { return };
            let Some(b) = *s.bar.borrow() else { return };
            let f = bar_fraction(f32::from(x), f32::from(b.left()), f32::from(b.size.width));
            if let Some(d) = s.player.status().duration {
                s.player.seek(d * f as f64);
            }
            cx.notify();
        };
        div()
            .id("viewer-video-controls")
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(w))
            .h(px(44.))
            .px_2()
            .rounded(px(8.))
            .bg(rgba(0x000000cc))
            .occlude()
            .flex()
            .items_center()
            .gap_2()
            .text_sm()
            .text_color(rgb(0xffffff))
            // Spoken: what's in it.
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(btn("viewer-play", icon, tip).on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.viewer_video_toggle(cx)
            })))
            .child(div().flex_none().min_w(px(84.)).child(SharedString::from(time_line(st.position, st.duration))))
            .child(
                div()
                    .id("viewer-seek")
                    .relative()
                    .flex_1()
                    .h(px(24.))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .child(watcher)
                    .child(
                        div()
                            .w_full()
                            .h(px(4.))
                            .rounded_full()
                            .bg(rgba(0xffffff44))
                            .child(div().h_full().w(relative(frac)).rounded_full().bg(rgb(0xffffff))),
                    )
                    .child(div().absolute().top(px(6.)).left(relative(frac)).ml(px(-6.)).size(px(12.)).rounded_full().bg(rgb(0xffffff)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            if let Some(s) = this.playback.showing.as_mut() {
                                s.scrubbing = true;
                            }
                            seek_to(this, ev.position.x, cx);
                        }),
                    )
                    .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
                        if this.playback.showing.as_ref().is_some_and(|s| s.scrubbing) && ev.dragging() {
                            seek_to(this, ev.position.x, cx);
                        }
                    }))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, _| this.scrub_end()))
                    .on_mouse_up(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, _| this.scrub_end()))
                    // Spoken: ← and → (viewer.rs).
                    .on_click(|_, _, cx| cx.stop_propagation()),
            )
            .child(match silent {
                // Its sound can't play: that's why, not a button.
                Some(why) => btn("viewer-silent", "volume-x", why).cursor_default().opacity(0.6),
                None => btn("viewer-mute", mute_icon, mute_tip).on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.viewer_video_mute(cx)
                })),
            })
            .into_any_element()
    }

    fn scrub_end(&mut self) {
        if let Some(s) = self.playback.showing.as_mut() {
            s.scrubbing = false;
        }
    }

    pub(super) fn viewer_video_toggle(&mut self, cx: &mut Context<Self>) {
        let Some(s) = self.playback.showing.as_ref().filter(|s| !s.once) else { return };
        if s.player.status().playing {
            s.player.pause();
        } else {
            s.player.play();
        }
        self.ensure_ticker(cx);
        cx.notify();
    }

    /// The story viewer's video: where it is, and playing or not
    /// (stories/viewer.rs, whose clock it is).
    pub(super) fn viewer_video_status(&self) -> Option<player::Status> {
        self.playback.showing.as_ref().map(|s| s.player.status())
    }

    pub(super) fn viewer_video_play(&self, on: bool) {
        if let Some(s) = self.playback.showing.as_ref() {
            if on {
                s.player.play();
            } else {
                s.player.pause();
            }
        }
    }

    pub(super) fn viewer_video_mute(&mut self, cx: &mut Context<Self>) {
        let Some(s) = self.playback.showing.as_ref().filter(|s| !s.once && !s.gif) else { return };
        s.player.set_muted(!s.player.status().muted);
        cx.notify();
    }

    /// The viewer closed: its player goes, and the sound with it; nothing
    /// of a view-once video stays (its first frame neither).
    pub(super) fn stop_viewer_video(&mut self, cx: &mut Context<Self>) {
        let Some(s) = self.playback.showing.take() else { return };
        if s.once {
            if let Some(Info::Ready(i)) = self.playback.infos.remove(&s.key) {
                if let Some(p) = &i.poster {
                    pictures::forget(p, cx);
                }
            }
        }
    }

    /// The app going to the background stops the sound (a view-once video
    /// ends its view, as leaving the app does on the phones).
    fn watch_activation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.playback.watching, true) {
            return;
        }
        cx.observe_window_activation(window, |this, window, cx| {
            // The screenshots' window doesn't move, whatever the OS does.
            if window.is_window_active() || ALWAYS_BEHIND.load(std::sync::atomic::Ordering::Relaxed) {
                return;
            }
            match this.playback.showing.as_ref() {
                Some(s) if s.once => this.close_viewer(cx),
                Some(s) => {
                    s.player.pause();
                    cx.notify();
                }
                None => {}
            }
        })
        .detach();
    }

    /// "Open in your video player", asked for: the private copy, as it is
    /// (its name and extension ours, from its type).
    pub(super) fn open_video_elsewhere(&mut self, a: Attachment, cx: &mut Context<Self>) {
        if let Some(s) = self.playback.showing.as_ref() {
            s.player.pause();
        }
        let c = self.client.clone();
        let h = self.rt.spawn(async move { c.play_file(&a).await });
        cx.spawn(async move |this, cx| match crate::outcome::after(W.video_not_opened.text(), h.await) {
            Ok(path) => {
                let _ = cx.update(|cx| crate::dialogs::open(&path, cx));
            }
            Err(why) => {
                let _ = this.update(cx, |app, cx| app.notify_error(why, cx));
            }
        })
        .detach();
    }

    // ------------------------------------------------------------ shots

    /// The viewer on the chat's newest video, playing.
    #[allow(dead_code)]
    pub fn debug_view_last_video(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let last = self.messages.iter().rev().flat_map(|m| m.attachments.iter().rev()).find(|a| play_kind(a) == Some(Play::Video)).cloned();
        if let Some(a) = last {
            self.view_attachment(AttSrc::Remote(a), window, cx);
        }
    }

    /// Whether the viewer's video has a frame up, and where it is.
    #[allow(dead_code)]
    pub fn debug_viewer_video(&self) -> Option<(bool, f64)> {
        let s = self.playback.showing.as_ref()?;
        Some((s.player.frame().is_some(), s.player.status().position))
    }

    /// The viewer's video: where it is, and playing or not.
    #[allow(dead_code)]
    pub fn debug_viewer_status(&self) -> Option<player::Status> {
        self.viewer_video_status()
    }

    /// Why the viewer's video plays without its sound, if it does.
    #[allow(dead_code)]
    pub fn debug_viewer_silent(&self) -> Option<String> {
        self.playback.showing.as_ref()?.player.silent()
    }

    /// Where to click the viewer's seek bar for `along` (0 to 1) of it.
    #[allow(dead_code)]
    pub fn debug_viewer_seek_point(&self, along: f32) -> Option<Point<Pixels>> {
        let b = (*self.playback.showing.as_ref()?.bar.borrow())?;
        Some(point(b.left() + b.size.width * along, b.center().y))
    }

    /// Where the newest video in the chat is drawn, clear of its ▶, its
    /// badge and its button; or the newest GIF.
    #[allow(dead_code)]
    pub fn debug_video_point(&self, gif: bool) -> Option<Point<Pixels>> {
        let want = if gif { Play::Gif } else { Play::Video };
        let ix = self.messages.iter().rposition(|m| m.attachments.iter().any(|a| play_kind(a) == Some(want)))?;
        let b = self.scroll.bounds_for_item(self.item_of(ix))?;
        // After the avatar's column; in the picture with an author's line
        // above it or without. (The row's foot may be under the composer.)
        Some(point(b.left() + px(56. + 8. + 90.), b.top() + self.scroll.offset().y + px(75.)))
    }

    /// Where the one inline GIF playing is, in seconds.
    #[allow(dead_code)]
    pub fn debug_gif_position(&self) -> Option<f64> {
        let mut players = self.playback.gifs.values().filter_map(|l| l.player.as_ref());
        players.next().map(|p| p.status().position)
    }

    /// Inline GIFs playing now.
    #[allow(dead_code)]
    pub fn debug_gifs_playing(&self) -> usize {
        self.playback.gifs.values().filter(|l| l.player.as_ref().is_none_or(|p| p.frame().is_some())).count()
    }

    /// Screenshots: Reduce Motion on or off for the GIFs.
    #[allow(dead_code)]
    pub fn debug_reduce_motion(&mut self, on: Option<bool>, cx: &mut Context<Self>) {
        self.playback.motion_override = on;
        self.playback.started.clear();
        self.ensure_ticker(cx);
        cx.notify();
    }

    /// Hold the viewer's video still (a steady screenshot).
    #[allow(dead_code)]
    pub fn debug_pause_video(&mut self, cx: &mut Context<Self>) {
        if let Some(s) = self.playback.showing.as_ref() {
            s.player.pause();
        }
        cx.notify();
    }
}

/// Its first frame made a file, off the UI's thread.
fn with_poster(mut p: Probe) -> (Probe, Option<Vec<u8>>) {
    let poster = p.poster.take().and_then(|(w, h, px)| guild_core::pictures::as_jpeg(w, h, px));
    (p, poster)
}

fn info_of(p: Probe, poster: Option<Vec<u8>>) -> VideoInfo {
    VideoInfo { dims: (p.width.max(1), p.height.max(1)), duration: p.duration, turned: p.turned, poster: poster.map(|j| Held::of(Arc::new(j))) }
}

fn centred_note(text: impl Into<SharedString>, icon: &'static str, (ax, ay, aw, ah): (f32, f32, f32, f32)) -> AnyElement {
    let text: SharedString = text.into();
    div()
        .absolute()
        .left(px(ax))
        .top(px(ay))
        .w(px(aw))
        .h(px(ah))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_2()
        .text_color(rgba(0xffffffaa))
        .child(tw::icon(icon, px(36.)).text_color(rgba(0xffffffaa)))
        .child(text)
        .into_any_element()
}

// The Mac's player needs the window server: its shots try it.
#[cfg(all(test, not(target_os = "macos")))]
mod ui_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn keys(v: &[&str]) -> HashSet<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_gif_is_opened_in_its_own_shape() {
        let (now, wide) = (Instant::now(), (320, 180));
        // Drawn before anything said its size, or by a message that had it wrong.
        assert_eq!(shaped(Some(&(now, (480, 480), None)), wide), None);
        assert_eq!(shaped(Some(&(now, (480, 480), Some((100, 100)))), wide), None);
        assert_eq!(shaped(Some(&(now, (640, 360), Some(wide))), wide), Some((640, 360)));
        assert_eq!(shaped(None, wide), None);
    }

    #[test]
    fn a_gif_zoomed_in_on_is_made_bigger() {
        let at = |percent: u32| Some((400 * percent / 100, 300 * percent / 100));
        assert!(outgrown(at(100), at(110)) && outgrown(at(100), at(200)) && outgrown(at(50), at(67)));
        // Smaller is still sharp, a picture of its own needs nothing.
        assert!(!outgrown(at(100), at(100)) && !outgrown(at(200), at(100)) && !outgrown(at(100), None) && !outgrown(None, at(200)));
    }

    #[test]
    fn gifs_play_on_screen_within_the_budget() {
        let now = Instant::now();
        let ago = |ms: u64| now - Duration::from_millis(ms);
        let seen: HashMap<String, Instant> = [("a", ago(10)), ("b", ago(20)), ("c", ago(30)), ("gone", ago(900))].iter().map(|(k, t)| (k.to_string(), *t)).collect();
        // Nothing playing, room for two: the two seen last start.
        let (start, stop) = plan_gifs(&seen, &keys(&[]), |_| true, now, 2);
        assert_eq!(start, ["a", "b"]);
        assert!(stop.is_empty());
        // One off screen lets its player go; one on screen keeps its own,
        // and the free place goes to the next.
        let (start, stop) = plan_gifs(&seen, &keys(&["gone", "c"]), |_| true, now, 2);
        assert_eq!(stop, ["gone"]);
        assert_eq!(start, ["a"]);
        // Full: nothing more starts, nothing on screen stops.
        let (start, stop) = plan_gifs(&seen, &keys(&["b", "c"]), |_| true, now, 2);
        assert!(start.is_empty() && stop.is_empty());
        // Not ready (no file yet, or Reduce Motion and not clicked).
        let (start, stop) = plan_gifs(&seen, &keys(&["b"]), |k| k != "a" && k != "b", now, 4);
        assert_eq!(start, ["c"]);
        assert_eq!(stop, ["b"]);
    }

    #[test]
    fn the_time_and_the_seek_bar() {
        assert_eq!(time_line(1.2, Some(4.)), "0:01 / 0:04");
        assert_eq!(time_line(9., Some(4.)), "0:04 / 0:04");
        assert_eq!(time_line(65., None), "1:05");
        assert_eq!(bar_fraction(150., 100., 200.), 0.25);
        assert_eq!(bar_fraction(50., 100., 200.), 0.);
        assert_eq!(bar_fraction(400., 100., 200.), 1.);
        assert_eq!(bar_fraction(1., 0., 0.), 0.);
    }
}
