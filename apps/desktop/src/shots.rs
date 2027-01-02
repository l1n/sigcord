//! `--screenshot DIR` (feature `screenshot`): drive the UI through a few
//! states and rasterise each frame off-screen with GPUI's test-support
//! renderer, so it works even when the window is hidden behind others.
//!
//! `SIGNAL_GUILDS_SHOTS_ONLY=GLOB[,GLOB...]` (`./dev shots --only`) saves
//! only the states whose names match (`*`, `?`) and quits once it has them
//! all. Only the parts of the flow those are in play, with what they need
//! (`parts`). The parts kept apart (00, 82link, 83 to 99, `APART`) each
//! start from the demo as it opens, in a run of their own.
//!
//! On a Mac the waits (`settle`, `frames`) take no time of their own: the
//! demo's clock stands while anything is being worked out and runs ahead
//! when nothing is (`clock`). So say how long a person would wait, not how
//! long a busy computer needs; whatever loads is there when it ends.
//! `SIGNAL_GUILDS_SHOTS_CLOCK=real` has them take their time, and measures
//! what the SGPERF lines tell.

use crate::app::GuildApp;
use gpui_kit::*;
use guild_core::Client;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

mod chat_style;
mod entry;
/// What a long chat costs a frame (`SIGNAL_GUILDS_CHAT_LOAD`).
mod chat_load;
#[cfg(target_os = "macos")]
pub mod clock;
/// Waits take their time here.
#[cfg(not(target_os = "macos"))]
pub mod clock {
    pub struct Real;
    pub fn hold() {}
    pub fn start(_: tokio::runtime::Handle) {}
    pub fn held() -> bool {
        false
    }
    pub fn real() -> Real {
        Real
    }
    pub fn whole_minute() {}
    pub fn between_parts() {}
    pub fn skipped() -> std::time::Duration {
        std::time::Duration::ZERO
    }
}
/// What the lists beside a chat cost a frame (`SIGNAL_GUILDS_LIST_LOAD`).
mod list_load;
mod panes;
mod parts;
/// What a chat full of photos costs (`SIGNAL_GUILDS_PICTURE_LOAD`).
mod picture_load;
/// The README's GIFs (`./dev gifs`), on the same demo and renderer.
mod reel;
mod markdown;
mod rtl;
mod zoom;

static BOTS: OnceLock<Vec<Client>> = OnceLock::new();
static NET: OnceLock<guild_core::mock::MockNetwork> = OnceLock::new();
static VANILLA: OnceLock<guild_core::mock::MockBackend> = OnceLock::new();
static CALLS: OnceLock<std::sync::Arc<guild_core::calls::DemoCalls>> = OnceLock::new();

/// The demo's call engine: the shots have someone call us.
pub fn set_demo_calls(c: std::sync::Arc<guild_core::calls::DemoCalls>) {
    let _ = CALLS.set(c);
}

/// Linus, on the regular Signal app: the shots give him a profile photo.
pub fn set_vanilla(b: guild_core::mock::MockBackend) {
    let _ = VANILLA.set(b);
}

/// A small animated emoji (APNG): a star that pulses, `n` frames.
fn apng_star(size: u32, n: u32) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, size, size);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let _ = enc.set_animated(n, 0);
        let _ = enc.set_frame_delay(1, 8);
        let Ok(mut w) = enc.write_header() else { return out };
        let c = size as f32 / 2.;
        for f in 0..n {
            let pulse = 0.62 + 0.3 * ((f as f32 / n as f32) * std::f32::consts::TAU).sin().abs();
            let mut px = vec![0u8; (size * size * 4) as usize];
            for y in 0..size {
                for x in 0..size {
                    let (dx, dy) = (x as f32 - c, y as f32 - c);
                    let (r, a) = ((dx * dx + dy * dy).sqrt() / c, dy.atan2(dx));
                    // A five-pointed star whose points breathe.
                    let edge = pulse * (0.55 + 0.45 * (2.5 * a).cos().abs().powf(3.));
                    if r < edge {
                        let i = ((y * size + x) * 4) as usize;
                        let glow = (1. - r / edge).min(1.);
                        px[i..i + 4].copy_from_slice(&[255, (200. + 55. * glow) as u8, (70. + 150. * glow) as u8, 255]);
                    }
                }
            }
            let _ = w.write_image_data(&px);
        }
        let _ = w.finish();
    }
    out
}

/// The demo's bot members (Ada, Grace), for things only others can send you.
pub fn set_bots(bots: Vec<Client>) {
    let _ = BOTS.set(bots);
}

/// The demo's mock network, for group settings any member could change
/// from the Signal app (the disappearing timer).
pub fn set_network(net: guild_core::mock::MockNetwork) {
    let _ = NET.set(net);
}

/// What a browser's Copy Image puts on the clipboard: the picture and its
/// address (made here; the screenshots never touch the real clipboard).
fn pasted_picture() -> ClipboardItem {
    let png = picture(480, 320, 0x6a8caf, 0xc9d6df, 0xfff3c4, false);
    ClipboardItem { entries: vec![ClipboardEntry::Image(Image::from_bytes(ImageFormat::Png, png)), ClipboardEntry::String(ClipboardString::new("https://example.org/hills.png".into()))] }
}

/// A small landscape picture: sky gradient `top`→`bottom`, a moon or sun,
/// stars and hills.
fn picture(w: u32, h: u32, top: u32, bottom: u32, orb: u32, stars: bool) -> Vec<u8> {
    let ch = |c: u32, s: u32| ((c >> s) & 0xFF) as f32;
    let mut px = vec![0u8; (w * h * 4) as usize];
    let (ox, oy, or) = (w as f32 * 0.72, h as f32 * 0.32, h as f32 * 0.13);
    for y in 0..h {
        for x in 0..w {
            let t = y as f32 / h as f32;
            let mix = |s: u32| (ch(top, s) * (1. - t) + ch(bottom, s) * t) as u8;
            let mut c = [mix(16), mix(8), mix(0)];
            let d = ((x as f32 - ox).powi(2) + (y as f32 - oy).powi(2)).sqrt();
            if d < or {
                c = [ch(orb, 16) as u8, ch(orb, 8) as u8, ch(orb, 0) as u8];
            } else if stars && (x.wrapping_mul(73_856_093) ^ y.wrapping_mul(19_349_663)) % 997 < 2 {
                c = [255, 255, 255];
            }
            let fx = x as f32 / w as f32;
            if (y as f32) > h as f32 * (0.78 - 0.07 * (fx * 9.).sin() - 0.03 * (fx * 23.).cos()) {
                c = [0x14, 0x16, 0x22];
            }
            let i = ((y * w + x) * 4) as usize;
            px[i..i + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
        }
    }
    guild_core::png::encode_rgba(w, h, &px)
}

/// A voice message as phones send one, AAC in MPEG-4 (core's encoder, as
/// Linux and Windows record), `secs` of a hummed tune.
fn voice_note(path: &std::path::Path, secs: f32) {
    let rate = guild_core::voice_note::SAMPLE_RATE as f32;
    let notes = [220.0f32, 247.0, 262.0, 294.0, 262.0, 247.0];
    let tune = |t: f32| {
        let f = notes[((t * 1.5) as usize) % notes.len()];
        let env = (t * 8.).min(1.) * ((secs - t) * 8.).min(1.);
        (t * f * std::f32::consts::TAU).sin() * 0.3 * env
    };
    let n = (secs * rate) as usize;
    if let Err(e) = guild_core::voice_m4a::write(path, n, |from, out| out.iter_mut().enumerate().for_each(|(i, s)| *s = tune((from + i) as f32 / rate))) {
        tracing::warn!("voice note: {e}");
    }
}

/// The `SIGNAL_GUILDS_SHOTS_ONLY` filter: its globs, and the states that
/// match them in the order the run reaches them.
struct Only {
    globs: Vec<String>,
    hits: Vec<&'static str>,
}

static ONLY: OnceLock<Option<Only>> = OnceLock::new();

fn only() -> Option<&'static Only> {
    ONLY.get_or_init(|| {
        let globs: Vec<String> = std::env::var("SIGNAL_GUILDS_SHOTS_ONLY")
            .ok()?
            .split(',')
            .map(|g| g.trim().to_string())
            .filter(|g| !g.is_empty())
            .collect();
        if globs.is_empty() {
            return None;
        }
        // A number or a word of a name does for it: `29`, `polls`.
        let names = all_names();
        let wide = |g: &String| match g.contains(['*', '?']) || names.contains(&g.as_str()) {
            true => g.clone(),
            false if g.starts_with(|c: char| c.is_ascii_digit()) => format!("{g}*"),
            false => format!("*{g}*"),
        };
        let wide: Vec<String> = globs.iter().map(wide).collect();
        let hits = names.iter().copied().filter(|n| wide.iter().any(|g| glob(g, n))).collect();
        Some(Only { globs, hits })
    })
    .as_ref()
}

/// Every state's name in the order the run takes them: the name literals in
/// this file (`NN[letters]-words`), which runs top to bottom.
fn all_names() -> Vec<&'static str> {
    const SRC: &str = include_str!("shots.rs");
    let mut names: Vec<&'static str> = Vec::new();
    for (i, _) in SRC.match_indices('"') {
        let Some(len) = SRC[i + 1..].find('"') else { break };
        let s = &SRC[i + 1..i + 1 + len];
        let b = s.as_bytes();
        let shaped = b.len() > 3
            && b[0].is_ascii_digit()
            && b[1].is_ascii_digit()
            && s[2..].trim_start_matches(|c: char| c.is_ascii_lowercase()).starts_with('-')
            && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-');
        // The real clipboard's paste (93) and secret copy (95) aren't
        // tried on a Mac: its pasteboard is the person's own.
        // Nor is there a system that gives no location (83h) there.
        // The camera and the screen (97) are stand-ins; X11's is Linux's,
        // and Windows shares Wine's screen instead. A Mac has no windows
        // in our picker, only in macOS's.
        let here = !(cfg!(target_os = "macos") && (s.starts_with("83h") || s.starts_with("93") || s.starts_with("95") || s.contains("x11") || s.starts_with("97h")))
            && !(cfg!(windows) && ["97c", "97d", "97e"].iter().any(|n| s.starts_with(n)))
            && !(!cfg!(windows) && s.starts_with("97f"))
            // No App lock on Linux.
            && !(cfg!(target_os = "linux") && s.starts_with("00"));
        if shaped && here && !names.contains(&s) {
            names.push(s);
        }
    }
    names
}

/// The parts kept apart, by their states' numbers, in the order a full run
/// takes them. Each starts from the demo as it opens, so each runs in a
/// copy of this program of its own (`run_apart`), whatever else is asked
/// for. They used to follow the main run, in what it had left: Night Owls
/// renamed and left, so the reports found no server and drew nothing
/// (87*), and groups in common looked for it by its old name (86*).
const APART: [&str; 23] = ["00", "14", "15md", "15rtl", "16wide", "82link", "84", "85", "83", "86", "87", "88", "89", "90", "91", "92", "93", "94", "95", "96", "97", "98", "99"];

fn apart(name: &str) -> bool {
    // The main flow has a 14 of its own, 14-settings-overview.
    APART.iter().any(|p| name.starts_with(p)) && !name.starts_with("14-")
}

/// The states this run has saved, and when it started: it quits once it
/// has every one asked for, in whatever order the run reaches them, and
/// names any it didn't draw (`finish`).
static SAVED: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// As the files' own times count, which know of no time skipped.
static STARTED: OnceLock<SystemTime> = OnceLock::new();

fn files_now() -> SystemTime {
    SystemTime::now() - clock::skipped()
}

/// `*` matches any run of characters, `?` any one.
fn glob(pat: &str, name: &str) -> bool {
    let (p, n) = (pat.as_bytes(), name.as_bytes());
    let (mut pi, mut ni, mut star, mut mark) = (0, 0, None, 0);
    while ni < n.len() {
        if pi < p.len() && (p[pi] == b'?' || p[pi] == n[ni]) {
            pi += 1;
            ni += 1;
        } else if pi < p.len() && p[pi] == b'*' {
            star = Some(pi);
            mark = ni;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ni = mark;
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|c| *c == b'*')
}

fn capture(handle: AnyWindowHandle, path: PathBuf, cx: &mut AsyncApp) -> anyhow::Result<()> {
    let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_string();
    if let Some(only) = only() {
        if !only.hits.contains(&name.as_str()) {
            return Ok(());
        }
    }
    let saved = save(handle, &path, cx);
    if let Err(e) = &saved {
        tracing::error!("SGSHOT not rendered, {name}: {e:#}");
    }
    if let Some(only) = only() {
        let mut done = SAVED.lock().unwrap_or_else(|e| e.into_inner());
        done.push(name);
        if only.hits.iter().all(|h| done.iter().any(|d| d == h)) {
            tracing::info!("SGSHOT rendered all {} state(s)", only.hits.len());
            let _ = cx.update(|cx| cx.quit());
        }
    }
    saved
}

fn save(handle: AnyWindowHandle, path: &std::path::Path, cx: &mut AsyncApp) -> anyhow::Result<()> {
    let img = cx.update_window(handle, |_, window, cx| {
        window.refresh();
        let arena = window.draw(cx);
        let img = rendered(window);
        arena.clear(cx);
        cut_off(path, window, cx);
        img
    })??;
    write_png(&img, path)?;
    tracing::info!("saved {} ({:.3} s in)", path.display(), clock::skipped().as_secs_f64());
    Ok(())
}

/// What can't be got at in the frame just drawn, in another frame of the
/// same, drawn as for a screen reader.
fn cut_off(path: &std::path::Path, window: &mut Window, cx: &mut App) {
    window.debug_a11y_ask(true);
    window.refresh();
    window.draw(cx).clear(cx);
    let tree = window.debug_a11y_tree_json().unwrap_or_default();
    window.debug_a11y_ask(false);
    for c in crate::cut_off::in_tree(&tree) {
        tracing::error!("SGCUT {}: {c}", path.file_stem().unwrap_or_default().to_string_lossy());
    }
}

/// image's own way, `save`, is built with our crates, unoptimised: half a
/// second a picture on a busy computer. This is the system's work but for a
/// few calls.
fn write_png(img: &image::RgbaImage, path: &std::path::Path) -> anyhow::Result<()> {
    let mut png = png::Encoder::new(std::fs::File::create(path)?, img.width(), img.height());
    png.set_color(png::ColorType::Rgba);
    png.set_depth(png::BitDepth::Eight);
    png.set_deflate_compression(png::DeflateCompression::Level(1));
    png.set_filter(png::Filter::Up);
    png.write_header()?.write_image_data(img)?;
    Ok(())
}

/// The frame just drawn, as pixels: GPUI's test-support rasteriser draws
/// it off screen on a Mac and on Windows (Direct3D; `./dev windows shots`
/// runs it under Wine).
#[cfg(not(target_os = "linux"))]
fn rendered(window: &mut Window) -> anyhow::Result<image::RgbaImage> {
    window.render_to_image()
}

/// Linux: GPUI's X11 windows can't draw off screen, so the window is read
/// back from the X server (Xvfb under `./dev linux shots`, where nothing
/// covers it). That's the frame last presented: the flows draw a few
/// frames (`frames`) before each picture, and GPUI presents them as they
/// wait.
#[cfg(target_os = "linux")]
fn rendered(window: &mut Window) -> anyhow::Result<image::RgbaImage> {
    use anyhow::Context as _;
    use x11rb::connection::Connection as _;
    use x11rb::protocol::xproto::{ConnectionExt as _, ImageFormat};
    let (b, scale) = (window.bounds(), window.scale_factor());
    let dev = |p: Pixels| (f32::from(p) * scale).round();
    let (x, y, w, h) = (dev(b.origin.x) as i16, dev(b.origin.y) as i16, dev(b.size.width) as u16, dev(b.size.height) as u16);
    let (conn, screen) = x11rb::connect(None).context("no X display to read the window from")?;
    let root = conn.setup().roots[screen].root;
    let got = conn.get_image(ImageFormat::Z_PIXMAP, root, x, y, w, h, !0)?.reply()?;
    anyhow::ensure!(got.depth == 24 || got.depth == 32, "a {}-bit screen", got.depth);
    // 32 bits a pixel, BGRX in memory.
    let mut px = got.data;
    for p in px.chunks_exact_mut(4) {
        p.swap(0, 2);
        p[3] = 255;
    }
    image::RgbaImage::from_raw(u32::from(w), u32::from(h), px).context("short image from the X server")
}

async fn settle(cx: &mut AsyncApp, ms: u64) {
    cx.background_executor().timer(Duration::from_millis(ms)).await;
}

/// Draw a few frames so freshly requested emoji images fetch, decode and
/// land. The demo runs without live bots here, so nothing else moves.
async fn frames(handle: AnyWindowHandle, cx: &mut AsyncApp) {
    for _ in 0..3 {
        let _ = cx.update_window(handle, |_, w, cx| w.draw(cx).clear(cx));
        settle(cx, 120).await;
    }
}

/// Draw until what a picture is of is there, for what the clock can't see:
/// another program's work, such as the system's video decoder. Meanwhile the
/// time is the computer's. Past half a minute the log says what never came.
async fn until_there(handle: AnyWindowHandle, what: &str, cx: &mut AsyncApp, there: impl Fn(&App) -> bool) {
    let is = |cx: &mut AsyncApp| cx.update(|cx| there(cx));
    if is(cx) {
        return;
    }
    let _real = clock::real();
    let began = Instant::now();
    while !is(cx) {
        if began.elapsed() > Duration::from_secs(30) {
            return tracing::error!("SGSHOT waited 30 s for {what}: it never came");
        }
        let _ = cx.update_window(handle, |_, w, cx| w.draw(cx).clear(cx));
        settle(cx, 20).await;
    }
}

/// Keys pressed in the window, as a person types them ("h i down
/// enter"): through our interceptor, the key bindings and the focused field.
fn press(handle: AnyWindowHandle, keys: &'static str, cx: &mut AsyncApp) {
    for k in keys.split(' ').filter(|k| !k.is_empty()) {
        let Ok(ks) = Keystroke::parse(k) else { continue };
        let _ = cx.update_window(handle, |_, window, cx| {
            window.dispatch_keystroke(ks, cx);
        });
    }
}

/// A perf line for the log (`grep SGPERF apps/desktop/shots.log`).
/// What something costs, into the log, in a run whose waits take their
/// time: `SIGNAL_GUILDS_SHOTS_CLOCK=real ./dev shots --only 12c`.
fn perf(line: &str) {
    if !clock::held() {
        eprintln!("SGPERF {line}");
    }
}

/// This process's CPU time so far (seconds) and resident memory (MB), as
/// `ps` sees them.
fn proc_stats() -> (f64, f64) {
    if clock::held() {
        return (0., 0.);
    }
    let out = std::process::Command::new("/bin/ps").args(["-o", "time=,rss=", "-p", &std::process::id().to_string()]).output();
    let text = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    let mut it = text.split_whitespace();
    let cpu = it.next().map(|t| t.split(':').fold(0.0, |acc, p| acc * 60.0 + p.parse::<f64>().unwrap_or(0.0))).unwrap_or(0.0);
    let rss = it.next().and_then(|r| r.parse::<f64>().ok()).unwrap_or(0.0) / 1024.0;
    (cpu, rss)
}

/// CPU use over `ms` while the window is idle, drawing only when the
/// stickers' clock wakes it, as the platform's frame loop would for a
/// window in front (this one is in the background, where it draws
/// nothing): CPU %, and redraws a second.
async fn woken_cpu(handle: AnyWindowHandle, app: &Entity<GuildApp>, cx: &mut AsyncApp, ms: u64) -> (f64, f64) {
    if clock::held() {
        return (0., 0.);
    }
    let wakes = |cx: &mut AsyncApp| cx.update_window(handle, |_, _, cx| app.read(cx).debug_sticker_stats().0).unwrap_or(0);
    // One draw first: a wake that came before we watched waits on it.
    let _ = cx.update_window(handle, |_, w, cx| w.draw(cx).clear(cx));
    let (c0, _) = proc_stats();
    let t = Instant::now();
    let (mut seen, mut draws) = (wakes(cx), 0u32);
    while t.elapsed() < Duration::from_millis(ms) {
        settle(cx, 8).await;
        let now = wakes(cx);
        if now != seen {
            seen = now;
            draws += 1;
            let _ = cx.update_window(handle, |_, w, cx| w.draw(cx).clear(cx));
        }
    }
    let (c1, _) = proc_stats();
    let secs = t.elapsed().as_secs_f64();
    ((c1 - c0) / secs * 100.0, draws as f64 / secs)
}

/// CPU use while drawing a frame every 1/60 s for `ms`, as the platform's
/// frame loop does for a view that asks for every frame.
async fn redraw_cpu(handle: AnyWindowHandle, cx: &mut AsyncApp, ms: u64) -> f64 {
    if clock::held() {
        return 0.;
    }
    let (c0, _) = proc_stats();
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(ms) {
        let f = Instant::now();
        let _ = cx.update_window(handle, |_, w, cx| w.draw(cx).clear(cx));
        settle(cx, 16u64.saturating_sub(f.elapsed().as_millis() as u64)).await;
    }
    let (c1, _) = proc_stats();
    (c1 - c0) / t.elapsed().as_secs_f64() * 100.0
}

/// One full frame's cost: the quickest of ten draws (others' builds share
/// this machine, so the quickest is the fairest).
async fn frame_ms(handle: AnyWindowHandle, cx: &mut AsyncApp) -> f64 {
    let mut best = f64::MAX;
    for _ in 0..10 {
        let t = Instant::now();
        let _ = cx.update_window(handle, |_, w, cx| w.draw(cx).clear(cx));
        best = best.min(t.elapsed().as_secs_f64() * 1000.0);
    }
    best
}

/// Draw until no more sticker images land for a while: how long that
/// took (ms) and how many there are.
async fn until_images_settle(handle: AnyWindowHandle, app: &Entity<GuildApp>, cx: &mut AsyncApp) -> (u128, usize) {
    let t = Instant::now();
    let (mut last, mut steady, mut at) = (usize::MAX, 0, t.elapsed());
    while steady < 8 && t.elapsed() < Duration::from_secs(20) {
        let _ = cx.update_window(handle, |_, w, cx| w.draw(cx).clear(cx));
        let n = cx.update_window(handle, |_, _, cx| app.read(cx).debug_sticker_images_loaded()).unwrap_or(0);
        if n == last {
            steady += 1;
        } else {
            (last, steady, at) = (n, 0, t.elapsed());
        }
        settle(cx, 25).await;
    }
    (at.as_millis(), last)
}

/// This run's own folder for temporary files.
static TEMP: OnceLock<PathBuf> = OnceLock::new();

/// A folder of this run's own for temporary files. The app keeps some there
/// by their server's or person's id, which are the same in every run
/// (demo::same_each_run): one beside it, a part of this or another
/// checkout's, took them away. Before there's a second thread.
pub fn own_temp() {
    let dir = std::env::temp_dir().join(format!("shots-{}", std::process::id()));
    if let Err(e) = std::fs::create_dir_all(&dir) {
        return eprintln!("shots: no folder of their own for temporary files: {e}");
    }
    for name in if cfg!(windows) { &["TMP", "TEMP"][..] } else { &["TMPDIR"] } {
        std::env::set_var(name, &dir);
    }
    let _ = TEMP.set(dir);
}

/// A window beside the app's, without the person's mouse too.
fn beside<V: 'static>(opened: anyhow::Result<(AnyWindowHandle, Entity<V>)>, cx: &mut AsyncApp) -> anyhow::Result<(AnyWindowHandle, Entity<V>)> {
    if let Ok((handle, _)) = &opened {
        let _ = cx.update_window(*handle, |_, window, cx| crate::real_input::no_mouse(window, cx));
    }
    opened
}

pub fn run(handle: AnyWindowHandle, app: Entity<GuildApp>, dir: PathBuf, cx: &mut App) {
    STARTED.get_or_init(files_now);
    let _ = std::fs::create_dir_all(&dir);
    // Show the super reaction burst even on a Mac with Reduce Motion on
    // (the app honours it otherwise; burst::reduced_motion).
    // Measuring how soon a picture shows, only pictures may change.
    let measuring = std::env::var("SIGNAL_GUILDS_PICTURE_LOAD").is_ok_and(|s| s.split(',').nth(2).is_none_or(|m| m == "0"));
    std::env::set_var("SIGNAL_GUILDS_REDUCE_MOTION", if measuring { "1" } else { "0" });
    if let Some(only) = only() {
        if only.hits.is_empty() {
            eprintln!("no screenshot matches {}; the states are:\n  {}", only.globs.join(","), all_names().join("\n  "));
            std::process::exit(1);
        }
        tracing::info!("rendering {} state(s): {}", only.hits.len(), only.hits.join(" "));
    }
    cx.spawn(async move |cx| {
        let shot = |name: &str| dir.join(format!("{name}.png"));
        let _ = cx.update_window(handle, |_, window, cx| crate::real_input::no_mouse(window, cx));
        // Let the client deliver the seeded history, then let images decode.
        settle(cx, 300).await;
        frames(handle, cx).await;
        frames(handle, cx).await;
        if let Ok(script) = std::env::var("SIGNAL_GUILDS_REEL") {
            return reel::play(&script, handle, app, dir, cx).await;
        }
        if let Ok(spec) = std::env::var("SIGNAL_GUILDS_CHAT_LOAD") {
            return chat_load::run(&spec, handle, app, cx).await;
        }
        if let Ok(n) = std::env::var("SIGNAL_GUILDS_LIST_LOAD") {
            return list_load::run(&n, handle, app, cx).await;
        }
        if let Ok(spec) = std::env::var("SIGNAL_GUILDS_PICTURE_LOAD") {
            return picture_load::run(&spec, handle, app, cx).await;
        }
        if only().is_some_and(|o| o.hits.iter().all(|n| n.starts_with("83"))) {
            friend_map(handle, &app, &shot, cx).await;
            finish(&dir, cx);
            return;
        }
        if only().is_some_and(|o| o.hits.iter().all(|n| n.starts_with("84"))) {
            signal_only(handle, &app, &shot, cx).await;
            finish(&dir, cx);
            return;
        }
        if only().is_some_and(|o| o.hits.iter().all(|n| n.starts_with("85"))) {
            stories(handle, &app, &shot, cx).await;
            finish(&dir, cx);
            return;
        }
        if only().is_some_and(|o| o.hits.iter().all(|n| n.starts_with("86"))) {
            in_common(handle, &app, &shot, cx).await;
            finish(&dir, cx);
            return;
        }
        if only().is_some_and(|o| o.hits.iter().all(|n| n.starts_with("87"))) {
            reports(handle, &app, &shot, cx).await;
            finish(&dir, cx);
            return;
        }
        #[cfg(not(feature = "app-store"))]
        if only().is_some_and(|o| o.hits.iter().all(|n| n.starts_with("88"))) {
            update_cards(handle, &app, &shot, cx).await;
            finish(&dir, cx);
            return;
        }
        if only().is_some_and(|o| o.hits.iter().all(|n| n.starts_with("89"))) {
            sticker_maker(handle, &app, &shot, cx).await;
            finish(&dir, cx);
            return;
        }
        if only().is_some_and(|o| o.hits.iter().all(|n| n.starts_with("90"))) {
            plain_groups(handle, &app, &shot, cx).await;
            finish(&dir, cx);
            return;
        }
        if only().is_some_and(|o| o.hits.iter().all(|n| n.starts_with("91"))) {
            keys_tried(handle, &app, &shot, cx).await;
            finish(&dir, cx);
            return;
        }
        if only().is_some_and(|o| o.hits.iter().all(|n| n.starts_with("92"))) {
            unread_tried(handle, &app, &shot, cx).await;
            finish(&dir, cx);
            return;
        }
        if only().is_some_and(|o| o.hits.iter().all(|n| n.starts_with("93"))) {
            paste_tried(handle, &app, &shot, cx).await;
            finish(&dir, cx);
            return;
        }
        if only().is_some_and(|o| o.hits.iter().all(|n| n.starts_with("94"))) {
            sound_tried(handle, &app, &shot, cx).await;
            finish(&dir, cx);
            return;
        }
        if only().is_some_and(|o| o.hits.iter().all(|n| n.starts_with("95"))) {
            secret_copy_tried(handle, &app, &shot, cx).await;
            finish(&dir, cx);
            return;
        }
        if only().is_some_and(|o| o.hits.iter().all(|n| n.starts_with("96"))) {
            video_tried(handle, &app, &shot, cx).await;
            finish(&dir, cx);
            return;
        }
        if only().is_some_and(|o| o.hits.iter().all(|n| n.starts_with("97"))) {
            capture_tried(handle, &app, &shot, &dir, cx).await;
            finish(&dir, cx);
            return;
        }
        if only().is_some_and(|o| o.hits.iter().all(|n| n.starts_with("98"))) {
            history_card_shown(handle, &app, &shot, cx).await;
            finish(&dir, cx);
            return;
        }
        if only().is_some_and(|o| o.hits.iter().all(|n| n.starts_with("99"))) {
            if !only().is_some_and(|o| o.hits.iter().all(|n| n.contains("-home-"))) {
                emoji_lists(handle, &app, &shot, cx).await;
            }
            home_faces(handle, &app, &shot, cx).await;
            finish(&dir, cx);
            return;
        }
        if only().is_some_and(|o| o.hits.iter().all(|n| n.starts_with("14") && apart(n))) {
            let at = [
                (50, ["14a-zoom-50-chat", "14b-zoom-50-settings", "14c-zoom-50-dialog", "14d-zoom-50-menu", "14e-zoom-50-thread", "14f-zoom-50-viewer", "14g-zoom-50-map"]),
                (150, ["14h-zoom-150-chat", "14i-zoom-150-settings", "14j-zoom-150-dialog", "14k-zoom-150-menu", "14l-zoom-150-thread", "14m-zoom-150-viewer", "14n-zoom-150-map"]),
                (200, ["14o-zoom-200-chat", "14p-zoom-200-settings", "14q-zoom-200-dialog", "14r-zoom-200-menu", "14s-zoom-200-thread", "14t-zoom-200-viewer", "14u-zoom-200-map"]),
            ];
            zoom::shots(handle, &app, at.map(|(percent, names)| (percent, names.map(|n| shot(n)))), cx).await;
            let papers = [
                (50, ["14zf-zoom-50-photo-deep", "14zg-zoom-50-cards", "14zh-zoom-50-picker", "14zi-zoom-50-cards-members"]),
                (150, ["14zj-zoom-150-photo-deep", "14zk-zoom-150-cards", "14zl-zoom-150-picker", "14zm-zoom-150-cards-members"]),
                (200, ["14zn-zoom-200-photo-deep", "14zo-zoom-200-cards", "14zp-zoom-200-picker", "14zq-zoom-200-cards-members"]),
            ];
            zoom::wallpapers(handle, &app, papers.map(|(percent, names)| (percent, names.map(|n| shot(n)))), cx).await;
            let narrow = ["14v-narrow-channels", "14w-narrow-members", "14x-narrow-server-settings", "14y-narrow-switcher", "14z-narrow-search"];
            zoom::narrow(handle, &app, narrow.map(|n| shot(n)), Some(200), cx).await;
            let least = ["14za-least-channels", "14zb-least-members", "14zc-least-server-settings", "14zd-least-switcher", "14ze-least-search"];
            zoom::narrow(handle, &app, least.map(|n| shot(n)), None, cx).await;
            finish(&dir, cx);
            return;
        }
        if only().is_some_and(|o| o.hits.iter().all(|n| n.starts_with("15md"))) {
            let names = ["15md-dark", "15md-dark-spoilers", "15md-dark-end", "15md-light", "15md-wallpaper", "15md-wallpaper-light-cards", "15md-narrow"];
            markdown::shots(handle, &app, names.map(|n| shot(n)), cx).await;
            finish(&dir, cx);
            return;
        }
        if only().is_some_and(|o| o.hits.iter().all(|n| n.starts_with("15rtl"))) {
            let names = ["15rtl-chat", "15rtl-chat-spoilers", "15rtl-chat-end", "15rtl-thread", "15rtl-pins", "15rtl-threads", "15rtl-search", "15rtl-home", "15rtl-typed"];
            rtl::shots(handle, &app, names.map(|n| shot(n)), cx).await;
            finish(&dir, cx);
            return;
        }
        if only().is_some_and(|o| o.hits.iter().all(|n| n.starts_with("16wide"))) {
            let names = ["16wide-usual", "16wide-by-key", "16wide-held", "16wide-widest", "16wide-narrowest", "16wide-narrowest-menu", "16wide-narrowest-member", "16wide-narrowest-voice", "16wide-thread-narrowest", "16wide-thread-widest", "16wide-narrowest-home", "16wide-narrowest-call", "16wide-small-window", "16wide-narrowest-pictures", "16wide-thread-narrowest-pictures", "16wide-search-narrowest", "16wide-search-widest"];
            panes::shots(handle, &app, names.map(|n| shot(n)), cx).await;
            finish(&dir, cx);
            return;
        }
        if only().is_some_and(|o| o.hits.iter().all(|n| n.starts_with("00"))) {
            app_lock_shown(handle, &app, &shot, cx).await;
            finish(&dir, cx);
            return;
        }
        // The way in (shots/entry.rs), with codes that link nothing.
        if only().is_some_and(|o| o.hits.iter().all(|n| n.starts_with("82link"))) {
            entry::shoot(&LINKING, &shot, cx).await;
            entry::code_here(&[("82link-here-light", false), ("82link-here-dark", true)], handle, &app, &shot, cx).await;
            finish(&dir, cx);
            return;
        }
        // Only parts kept apart, more than one: no main run.
        if only().is_some_and(|o| o.hits.iter().all(|n| apart(n))) {
            run_apart(handle, &dir, cx).await;
            finish(&dir, cx);
            return;
        }
        // The main flow, in its parts. What's in one isn't indented, so a
        // part that moves or a new one doesn't touch every line in it.
        use parts::at;
        if at("general", "general", handle, &app, cx).await {
        let _ = capture(handle, shot("01-general"), cx);
        // A bridged Discord author (the demo's Dee): the picture the bridge
        // sent beside their post, and their card.
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_open_webhook_card(guild_core::demo::DEMO_BRIDGED, cx)));
        frames(handle, cx).await;
        let _ = capture(handle, shot("01a-bridged-author"), cx);
        let _ = cx.update(|cx| crate::appearance::choose(crate::appearance::Choice::Theme(crate::theme::ThemeId::Light), cx));
        frames(handle, cx).await;
        let _ = capture(handle, shot("01aa-bridged-author-light"), cx);
        let _ = cx.update(|cx| crate::appearance::choose(crate::appearance::Choice::Theme(crate::theme::DEFAULT), cx));
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_close_webhook_card(cx)));
        }

        // A browser's Copy Image (the picture and its address), pasted: the
        // picture waits above the composer, the address isn't typed.
        if at("pasted", "general", handle, &app, cx).await {
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_paste(&pasted_picture(), false, cx)));
        frames(handle, cx).await;
        frames(handle, cx).await;
        let _ = capture(handle, shot("01b-pasted-picture"), cx);
        // A click on it: full size before it's sent, with Remove.
        let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_view_unsent(0, window, cx)));
        frames(handle, cx).await;
        frames(handle, cx).await;
        let _ = capture(handle, shot("01c-waiting-picture-open"), cx);
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_close_viewer(cx)));
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_unstage(false, cx)));
        }

        // Reaction picker with the server's custom emoji.
        if at("reactions", "general", handle, &app, cx).await {
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_open_picker_on_last(cx)));
        frames(handle, cx).await;
        let _ = capture(handle, shot("02-reaction-picker"), cx);
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_picker_category(1, cx)));
        frames(handle, cx).await;
        let _ = capture(handle, shot("02b-picker-people"), cx);
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_picker_category(0, cx)));
        // Frequently Used once we've used some (a server emoji among them),
        // Signal's quick reactions on the hover bar, Customize Reactions.
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_use_emoji(cx)));
        frames(handle, cx).await;
        let _ = capture(handle, shot("02c-picker-frequently-used"), cx);
        // Search (app/emoji_search.rs), typed into the box the picker gave
        // the keyboard: the results take the tabs' place, the server's own
        // first; → → moves the highlight, and the footer names it. Then the
        // light theme, and Esc clears it (`grep SGKEYS shots.log`).
        press(handle, "s t a r", cx);
        frames(handle, cx).await;
        press(handle, "right right", cx);
        frames(handle, cx).await;
        let state = |cx: &mut AsyncApp| cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_emoji_search_state(window, cx))).unwrap_or_default();
        tracing::info!("SGKEYS reaction picker, typed star, right right: {}", state(cx));
        let _ = capture(handle, shot("02f-reaction-picker-search"), cx);
        let _ = cx.update(|cx| crate::appearance::choose(crate::appearance::Choice::Theme(crate::theme::ThemeId::Light), cx));
        frames(handle, cx).await;
        let _ = capture(handle, shot("02g-reaction-picker-search-light"), cx);
        let _ = cx.update(|cx| crate::appearance::choose(crate::appearance::Choice::Theme(crate::theme::DEFAULT), cx));
        press(handle, "escape", cx);
        frames(handle, cx).await;
        tracing::info!("SGKEYS reaction picker, escape: {}", state(cx));
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_close_picker(cx)));
        frames(handle, cx).await;
        let _ = cx.update_window(handle, |_, window, cx| {
            if let Some(p) = app.read(cx).debug_point_over("Grace", "2am") {
                window.simulate_mouse_move(p, cx);
            }
        });
        frames(handle, cx).await;
        let _ = capture(handle, shot("02d-hover-quick-reactions"), cx);
        let _ = cx.update_window(handle, |_, window, cx| window.simulate_mouse_move(point(px(4.), px(4.)), cx));
        let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_customize_reactions(window, cx)));
        frames(handle, cx).await;
        let _ = capture(handle, shot("02e-customize-reactions"), cx);
        let _ = cx.update_window(handle, |_, window, cx| {
            use gpui_kit::component::WindowExt as _;
            window.close_all_dialogs(cx);
        });
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_open_picker_on_last(cx)));
        }

        // A role-gated channel and a member panel with role toggles.
        if at("member", "general", handle, &app, cx).await {
        let _ = cx.update_window(handle, |_, _, cx| {
            app.update(cx, |a, cx| {
                a.debug_close_picker(cx);
                a.debug_select_channel("mod-chat", cx);
                a.debug_select_member("Ada", cx);
            })
        });
        frames(handle, cx).await;
        let _ = capture(handle, shot("03-mod-chat-member-panel"), cx);
        }

        // Emoji-only messages render jumbo.
        if at("gifs", "general", handle, &app, cx).await {
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_select_channel("memes", cx)));
        frames(handle, cx).await;
        let _ = capture(handle, shot("04-memes"), cx);
        // Grace's GIF: star it, and it's in the composer's GIF picker.
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_save_gif_from("Grace", cx)));
        settle(cx, 600).await;
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_gif_picker(cx)));
        frames(handle, cx).await;
        let _ = capture(handle, shot("75-gif-favourites"), cx);
        // GIF search (the demo's GIPHY is the mock: six owls for anything).
        let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_gif_search("owl", window, cx)));
        settle(cx, 900).await;
        frames(handle, cx).await;
        let _ = capture(handle, shot("75a-gif-search"), cx);
        // With no key, the Search tab says how to turn it on.
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_gif_search_off(cx)));
        frames(handle, cx).await;
        let _ = capture(handle, shot("75b-gif-search-no-key"), cx);
        // Privacy & Safety → GIF search, a key typed (masked).
        let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_gif_settings("q7Rk2mWx9TzPa4Lc8NvB3sYd", window, cx)));
        frames(handle, cx).await;
        let _ = capture(handle, shot("75c-settings-gif-search"), cx);
        let _ = cx.update_window(handle, |_, window, cx| {
            use gpui_kit::component::WindowExt as _;
            window.close_all_dialogs(cx);
        });
        }
        // Settings → Voice & Video: the camera check (made up in the demo,
        // which never opens the camera).
        if at("settings-checks", "memes", handle, &app, cx).await {
        settle(cx, 200).await;
        let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_camera_check(window, cx)));
        settle(cx, 300).await;
        frames(handle, cx).await;
        let _ = capture(handle, shot("75d-settings-camera-check"), cx);
        let _ = cx.update_window(handle, |_, window, cx| {
            use gpui_kit::component::WindowExt as _;
            window.close_all_dialogs(cx);
        });
        // Privacy & Safety → Debug log, at the bottom: its size and last
        // lines (the shots log to a temp folder, never the real one), then
        // Send to Developer's question (the demo has no such button).
        let form = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_debug_log(window, cx))).ok();
        frames(handle, cx).await;
        if let Some(f) = &form {
            let _ = cx.update_window(handle, |_, _, cx| f.update(cx, |f, cx| f.debug_scroll_to_bottom(cx)));
        }
        frames(handle, cx).await;
        let _ = capture(handle, shot("75e-settings-debug-log"), cx);
        if let Some(f) = &form {
            let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_debug_log_send(f, window, cx)));
        }
        frames(handle, cx).await;
        let _ = capture(handle, shot("75f-debug-log-send"), cx);
        let _ = cx.update_window(handle, |_, window, cx| {
            use gpui_kit::component::WindowExt as _;
            window.close_all_dialogs(cx);
        });
        // Help → Debug Log or Ctrl/⌘+Shift+L: the same, in a dialog of its own.
        let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.open_debug_log(window, cx)));
        frames(handle, cx).await;
        let _ = capture(handle, shot("75g-debug-log-dialog"), cx);
        let _ = cx.update_window(handle, |_, window, cx| {
            use gpui_kit::component::WindowExt as _;
            window.close_all_dialogs(cx);
        });
        }
        // A reply's quote takes you to its original, flashed. (04-memes
        // has the NEW line and its bar: #memes is all unread at first.)
        if at("quote-unread", "memes", handle, &app, cx).await {
        let _ = cx.update_window(handle, |_, _, cx| {
            app.update(cx, |a, cx| {
                a.debug_select_channel("general", cx);
                a.debug_jump_to_quote("ship it", cx);
            })
        });
        frames(handle, cx).await;
        let _ = capture(handle, shot("04a-quote-jump"), cx);
        // Mark Unread (DESIGN.md, Navigation: Mark Unread): a message's
        // right-click has it first; marked from Grace's question, the NEW
        // line and bar start there and #general counts again, while open.
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_message_menu_of("2am build", point(px(640.), px(420.)), cx)));
        frames(handle, cx).await;
        let _ = capture(handle, shot("04b-message-menu-mark-unread"), cx);
        let _ = cx.update_window(handle, |_, _, cx| {
            app.update(cx, |a, cx| {
                a.debug_close_menus(cx);
                a.debug_mark_unread("2am build", cx);
            })
        });
        settle(cx, 300).await;
        frames(handle, cx).await;
        let _ = capture(handle, shot("04c-marked-unread"), cx);
        // A channel's menu where there's nothing to read: Mark Unread, the
        // channel bold while nothing in it counts.
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_chan_menu("announcements", point(px(200.), px(150.)), cx)));
        frames(handle, cx).await;
        let _ = capture(handle, shot("04d-channel-menu-mark-unread"), cx);
        let _ = cx.update_window(handle, |_, _, cx| {
            app.update(cx, |a, cx| {
                a.debug_close_menus(cx);
                a.debug_mark_chat_unread("announcements", cx);
            })
        });
        settle(cx, 300).await;
        frames(handle, cx).await;
        let _ = capture(handle, shot("04e-channel-marked-unread"), cx);
        // Each read again by a visit, as the shots after expect.
        let _ = cx.update_window(handle, |_, _, cx| {
            app.update(cx, |a, cx| {
                a.debug_select_channel("announcements", cx);
                a.debug_select_channel("general", cx);
            })
        });
        settle(cx, 300).await;
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_select_channel("memes", cx)));
        }

        // ------------------------------------------- voice channels
        // Ada and Linus sit in Lounge; a peek shows them under it.
        if let Some(calls) = CALLS.get().cloned() {
            if at("voice", "memes", handle, &app, cx).await {
            let lounge = cx.update_window(handle, |_, _, cx| app.read(cx).debug_group_of("Lounge")).ok().flatten();
            let ada = BOTS.get().and_then(|b| b.first()).map(|c| c.me());
            let linus = VANILLA.get().map(guild_core::backend::Backend::me);
            if let (Some(lounge), Some(ada), Some(linus)) = (lounge, ada, linus) {
                calls.seat(&lounge, &ada);
                calls.seat(&lounge, &linus);
                let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_peek_now(cx)));
                settle(cx, 500).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("80-voice-lounge-peek"), cx);
                // Joined: the panel, and everyone in it (Linus muted).
                let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_join_voice("Lounge", cx)));
                settle(cx, 400).await;
                calls.group_join_by(&ada, false);
                calls.group_join_by(&linus, true);
                settle(cx, 300).await;
                frames(handle, cx).await;
                let phase = cx.update_window(handle, |_, _, cx| app.read(cx).debug_group_call_phase()).ok().flatten();
                if phase.as_deref() != Some("Joined") {
                    tracing::error!("shot step join lounge failed: {phase:?}");
                }
                let _ = capture(handle, shot("80a-voice-joined"), cx);
                // The voice view: our camera and Ada's (made up), Linus muted.
                let _ = cx.update_window(handle, |_, _, cx| {
                    app.update(cx, |a, cx| {
                        a.debug_open_call_view(cx);
                        a.debug_camera(cx)
                    })
                });
                calls.group_video_by(&ada, true, false);
                settle(cx, 400).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("80d-voice-view"), cx);
                // Ada talks: a green ring round her tile and her face in
                // the sidebar.
                calls.group_speaking_by(&ada, true);
                settle(cx, 300).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("80l-voice-speaking"), cx);
                calls.group_speaking_by(&ada, false);
                // Grace shares her screen: big, everyone else in a strip.
                if let Some(grace) = BOTS.get().and_then(|b| b.get(1)).map(|g| g.me()) {
                    calls.group_join_by(&grace, false);
                    settle(cx, 100).await;
                    calls.group_video_by(&grace, true, true);
                    settle(cx, 400).await;
                    frames(handle, cx).await;
                    let _ = capture(handle, shot("80e-voice-presenting"), cx);
                    calls.group_video_by(&grace, false, false);
                }
                // Reactions float up over whoever sent them.
                calls.group_react_by(&ada, "👍");
                calls.group_react_by(&linus, "😂");
                let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_react("🎉", cx)));
                settle(cx, 350).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("80f-voice-reactions"), cx);
                // The soundboard (the screenshots never play a sound).
                let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_tray(true, cx)));
                settle(cx, 200).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("80g-voice-soundboard"), cx);
                // Share Screen: which one (the demo's are made up).
                let _ = cx.update_window(handle, |_, _, cx| {
                    app.update(cx, |a, cx| {
                        a.debug_tray(false, cx);
                        a.debug_react("👏", cx);
                        a.debug_share_screen(None, cx)
                    })
                });
                settle(cx, 200).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("80h-screen-picker"), cx);
                let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_share_screen(Some(0), cx)));
                settle(cx, 300).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("80i-voice-sharing-screen"), cx);
                calls.group_video_by(&ada, false, false);
                let _ = cx.update_window(handle, |_, _, cx| {
                    app.update(cx, |a, cx| {
                        a.debug_stop_video(cx);
                        a.debug_leave_voice(cx)
                    })
                });
                settle(cx, 300).await;
            }
            }
            // A new channel can be a voice channel.
            if at("new-voice-channel", "memes", handle, &app, cx).await {
            let form = cx
                .update_window(handle, |_, window, cx| app.update(cx, |a, cx| crate::forms::open_create_channel(cx.entity(), a, window, cx)))
                .ok()
                .flatten();
            if let Some(form) = form {
                let _ = cx.update_window(handle, |_, window, cx| form.update(cx, |f, cx| f.debug_voice("study-hall", window, cx)));
            }
            frames(handle, cx).await;
            let _ = capture(handle, shot("80c-create-voice-channel"), cx);
            let _ = cx.update_window(handle, |_, window, cx| {
                use gpui_kit::component::WindowExt as _;
                window.close_all_dialogs(cx);
            });
            }

            // ------------------------------------------- stage channels
            // Town Hall: we and Ada on stage; Grace's hand is up; Linus,
            // listening, talks, and our app (a moderator's) mutes him.
            if at("stage", "memes", handle, &app, cx).await {
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_create_stage("Town Hall", cx)));
            settle(cx, 1200).await;
            let ada = BOTS.get().and_then(|b| b.first()).map(|c| c.me());
            let grace = BOTS.get().and_then(|b| b.get(1)).map(|g| g.me());
            let linus = VANILLA.get().map(guild_core::backend::Backend::me);
            let me = cx.update_window(handle, |_, _, cx| app.read(cx).client.me()).ok();
            if let (Some(ada), Some(grace), Some(linus), Some(me)) = (ada, grace, linus, me) {
                let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_join_voice("Town Hall", cx)));
                settle(cx, 600).await;
                let _ = cx.update_window(handle, |_, _, cx| {
                    app.update(cx, |a, cx| {
                        a.debug_set_speaker(me.clone(), true, cx);
                        a.debug_set_speaker(ada.clone(), true, cx)
                    })
                });
                settle(cx, 900).await;
                calls.group_join_by(&ada, false);
                calls.group_join_by(&grace, true);
                calls.group_join_by(&linus, false);
                calls.group_hand_by(&grace, true);
                let _ = cx.update_window(handle, |_, _, cx| {
                    app.update(cx, |a, cx| {
                        a.debug_open_call_view(cx);
                        a.debug_group_mute(cx)
                    })
                });
                settle(cx, 300).await;
                // Ada asks us to mute: we are, and say who did.
                calls.group_mute_me_by(&ada);
                settle(cx, 300).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("80j-stage-moderator"), cx);
                // We step down to the audience and raise a hand: a
                // listener's controls (no microphone).
                let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_set_speaker(me.clone(), false, cx)));
                settle(cx, 900).await;
                let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_raise_hand(cx)));
                settle(cx, 300).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("80k-stage-listener"), cx);
                let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_leave_voice(cx)));
                settle(cx, 300).await;
            }
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_select_channel("memes", cx)));
            }
        }

        // Admin dialogs.
        if at("new-channel-role", "memes", handle, &app, cx).await {
        let _ = cx.update_window(handle, |_, window, cx| {
            app.update(cx, |a, cx| {
                crate::forms::open_create_channel(cx.entity(), a, window, cx);
            })
        });
        frames(handle, cx).await;
        let _ = capture(handle, shot("05-create-channel-dialog"), cx);
        let _ = cx.update_window(handle, |_, window, cx| {
            use gpui_kit::component::WindowExt as _;
            window.close_all_dialogs(cx);
            app.update(cx, |a, cx| crate::forms::open_create_role(cx.entity(), a, window, cx))
        });
        frames(handle, cx).await;
        let _ = capture(handle, shot("06-create-role-dialog"), cx);
        }

        // ----------------------------------------------- messages and files
        let Ok((you, rt)) = cx.update_window(handle, |_, _, cx| {
            let a = app.read(cx);
            (a.client.clone(), a.rt.clone())
        }) else {
            return;
        };
        let _ = cx.update_window(handle, |_, window, cx| {
            use gpui_kit::component::WindowExt as _;
            window.close_all_dialogs(cx);
            app.update(cx, |a, cx| a.debug_select_channel("general", cx))
        });
        let ids = cx
            .update_window(handle, |_, _, cx| {
                let a = app.read(cx);
                (a.server_id(), a.debug_group_of("general"), a.debug_member_aci("Linus"), a.debug_member_aci("Ada"), a.debug_channel_id("night-shift"))
            })
            .ok();
        let Some((Some(sid), Some(general), Some(linus), Some(ada), Some(night_cid))) = ids else {
            tracing::error!("demo world missing pieces; skipping the new shots");
            let _ = cx.update(|cx| cx.quit());
            return;
        };
        let files = std::env::temp_dir().join(format!("signal-guilds-shots-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&files);
        let sky = files.join("night-sky.png");
        let dawn = files.join("dawn.png");
        let log = files.join("build-2am.log");
        let _ = std::fs::write(&sky, picture(720, 405, 0x141a46, 0x5a3a86, 0xf5e6a8, true));
        let _ = std::fs::write(&dawn, picture(480, 320, 0xf7b267, 0xf4845f, 0xfff3c4, false));
        let _ = std::fs::write(&log, "02:00 build started\n02:07 all tests passed\n".repeat(400));
        // Linus (regular Signal app) has a profile photo and an About.
        if let (Some(net), Some(v)) = (NET.get(), VANILLA.get()) {
            net.set_profile(v, Some("Fixing bikes, breaking builds."), Some("🚲"), Some(picture(160, 160, 0x2b5876, 0x4e4376, 0xffd166, false)));
        }
        // Sam's ACI, for his profile card at the end.
        let mut sam_aci: Option<String> = None;

        // Files that Signal has deleted (app/files_again.rs): members are
        // asked for them, nobody has them, one in the viewer; and the two
        // switches, on and off.
        if at("files-again", "general", handle, &app, cx).await {
        let light = |on: bool, cx: &mut AsyncApp| {
            let theme = if on { crate::theme::ThemeId::Light } else { crate::theme::DEFAULT };
            let _ = cx.update(|cx| crate::appearance::choose(crate::appearance::Choice::Theme(theme), cx));
        };
        let group = cx.update_window(handle, |_, _, cx| app.read(cx).debug_group_of("general")).ok().flatten();
        if let (Some(net), Some(ada_c), Some(g)) = (NET.get(), BOTS.get().and_then(|b| b.first()), group) {
            let long = 600_000;
            let limits = |nobody| guild_core::files_again::Limits { gather: 100, between: 100, nobody, phone: nobody, phone_first: 50, ..Default::default() };
            you.set_file_limits(limits(long));
            // Until all four boxes say so, however busy the machine is.
            let all_say = async |files: &[guild_core::backend::Attachment], button: bool, cx: &mut AsyncApp| {
                for _ in 0..240 {
                    settle(cx, 250).await;
                    if files.iter().all(|a| you.file_again(&a.id).is_some_and(|v| v.button.is_some() == button)) {
                        return settle(cx, 500).await;
                    }
                }
                tracing::error!("the deleted files never said so");
            };
            let asked = guild_core::demo::deleted::post(net, &ada_c.me(), &g);
            all_say(&asked, false, cx).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("16a-files-asked-for"), cx);
            light(true, cx);
            frames(handle, cx).await;
            let _ = capture(handle, shot("16b-files-asked-for-light"), cx);
            light(false, cx);
            // More of them: a request keeps the wait it began with.
            you.set_file_limits(limits(1_500));
            let gone = guild_core::demo::deleted::post(net, &ada_c.me(), &g);
            all_say(&gone, true, cx).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("16c-files-nobody-has"), cx);
            light(true, cx);
            frames(handle, cx).await;
            let _ = capture(handle, shot("16d-files-nobody-has-light"), cx);
            light(false, cx);
            if let Some(a) = gone.last() {
                let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |app, cx| app.debug_view_file(a, window, cx)));
                frames(handle, cx).await;
                let _ = capture(handle, shot("16e-file-nobody-has-open"), cx);
                let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_close_viewer(cx)));
            }
        }
        let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_data_settings(window, cx)));
        draw_awhile(handle, cx).await;
        let _ = capture(handle, shot("16f-data-settings"), cx);
        you.set_fetch_new(false);
        you.set_share_files(false);
        light(true, cx);
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |_, cx| cx.notify()));
        draw_awhile(handle, cx).await;
        let _ = capture(handle, shot("16g-data-settings-off-light"), cx);
        light(false, cx);
        draw_awhile(handle, cx).await;
        let _ = capture(handle, shot("16h-data-settings-off"), cx);
        you.set_fetch_new(true);
        you.set_share_files(true);
        let _ = cx.update_window(handle, |_, window, cx| {
            use gpui_kit::component::WindowExt as _;
            window.close_all_dialogs(cx);
        });
        }
        // Edit in place.
        if at("edit", "general", handle, &app, cx).await {
        {
            let (you, g) = (you.clone(), general);
            let _ = rt.spawn(async move { you.send_text(&g, "deploying in 5 minutes", None).await }).await;
        }
        frames(handle, cx).await;
        let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_edit_last_own(window, cx)));
        frames(handle, cx).await;
        let _ = capture(handle, shot("08-edit-message"), cx);
        // A picture pasted into the edit: an edit carries text only, so it
        // waits in the composer below as a new message, core's notice says
        // so, and the edit stays open as it was.
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_paste_into_edit(&pasted_picture(), cx)));
        frames(handle, cx).await;
        frames(handle, cx).await;
        let _ = capture(handle, shot("08b-edit-pasted-picture"), cx);
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| {
            a.debug_unstage(false, cx);
            a.debug_clear_notice(cx);
        }));
        let last = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| {
            a.debug_cancel_edit(cx);
            a.debug_last_own()
        }));
        if let Ok(Some(r)) = last {
            let you = you.clone();
            let _ = rt.spawn(async move { you.edit_message(&r.group, r.sent_at, "deploying in 10 minutes, coffee first ☕").await }).await;
        }
        }

        // Attachments from someone else (image + file), and one of ours waiting to go.
        if at("attachments", "general", handle, &app, cx).await {
        if let Some(ada_c) = BOTS.get().and_then(|b| b.first()).cloned() {
            let (sky, log) = (sky.to_string_lossy().into_owned(), log.to_string_lossy().into_owned());
            let _ = rt
                .spawn(async move {
                    ada_c.send_attachment(&general, &sky, "view from the roof at 2am").await?;
                    ada_c.send_attachment(&general, &log, "").await
                })
                .await;
        }
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_stage_file(dawn.clone(), cx)));
        frames(handle, cx).await;
        frames(handle, cx).await;
        let _ = capture(handle, shot("09-attachments-and-upload"), cx);

        // Send it: our own copy shows the picture too.
        let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_send(window, cx)));
        settle(cx, 300).await;
        frames(handle, cx).await;
        frames(handle, cx).await;
        let _ = capture(handle, shot("10-own-attachment"), cx);

        // The image viewer (app/viewer.rs) on the newest picture, ours, with
        // Ada's before it; then zoomed and panned; then the bridged Dee's
        // picture, as their card's opens it (Sam's photo is at 58a).
        let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_view_last_image(window, cx)));
        frames(handle, cx).await;
        let _ = capture(handle, shot("10v-image-viewer"), cx);
        let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_viewer_zoom(2.5, (-120., 60.), window, cx)));
        frames(handle, cx).await;
        let _ = capture(handle, shot("10w-image-viewer-zoomed"), cx);
        let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_view_webhook_face(guild_core::demo::DEMO_BRIDGED, window, cx)));
        frames(handle, cx).await;
        let _ = capture(handle, shot("10x-webhook-avatar-viewer"), cx);
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_close_viewer(cx)));
        frames(handle, cx).await;
        }

        // Ours on its way out (see DESIGN.md, Sending files): faded, with
        // a bar, the bytes and Cancel. Cancelled afterwards, and the failed
        // one deleted, so the later pictures of #general are as they were.
        if at("sending", "general", handle, &app, cx).await {
        if let Some(net) = NET.get() {
            net.set_upload_delay(Duration::from_secs(10));
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_stage_file(sky.clone(), cx)));
            let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_send(window, cx)));
            settle(cx, 4300).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("10a-uploading-attachment"), cx);
            for (at, _) in you.sending(&general) {
                let _ = you.cancel_send(&general, at);
            }
            // One that couldn't send: Retry and Delete.
            net.set_upload_delay(Duration::from_millis(400));
            net.fail_uploads(1);
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_stage_file(log.clone(), cx)));
            let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_send(window, cx)));
            settle(cx, 900).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("10b-upload-failed"), cx);
            for (at, _) in you.sending(&general) {
                let _ = you.discard_send(&general, at);
            }
            net.set_upload_delay(Duration::ZERO);
            frames(handle, cx).await;

            // Texts on their way: faded, with no strip; the second waits
            // for the first. Both fail, so they stay with Retry and Delete
            // (and are deleted after, leaving #general as it was).
            net.trouble_sends(&you.me(), &[(Duration::from_millis(1500), true), (Duration::ZERO, true)]);
            for text in ["on my way, five minutes", "can someone grab the door?"] {
                let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_send_text(text, window, cx)));
                settle(cx, 50).await;
            }
            settle(cx, 400).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("10c-text-sending"), cx);
            settle(cx, 1500).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("10d-text-failed"), cx);
            for (at, _) in you.sending(&general) {
                let _ = you.discard_send(&general, at);
            }
            frames(handle, cx).await;

            // A file still being copied into the data folder: "Preparing…"
            // with ✕ (a pipe stands in for a slow disk, as Android's can't
            // clone a file). Cancelled after; the copy takes its half away.
            let spare = std::env::temp_dir().join(format!("sg-shots-files-{}", std::process::id()));
            let _ = std::fs::create_dir_all(&spare);
            if let Some((pipe, done)) = slow_file(&spare, "field-notes.pdf") {
                let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_stage_file(pipe.clone(), cx)));
                let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_send(window, cx)));
                settle(cx, 400).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("10da-file-preparing"), cx);
                for (at, _) in you.sending(&general) {
                    let _ = you.cancel_send(&general, at);
                }
                drop(done);
                settle(cx, 200).await;
            }
            // A picked file gone before its copy was made: Delete only.
            let gone = spare.join("trip-photos.zip");
            let _ = std::fs::write(&gone, b"zip");
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_stage_file(gone.clone(), cx)));
            let _ = std::fs::remove_file(&gone);
            let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_send(window, cx)));
            settle(cx, 400).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("10db-file-gone"), cx);
            for (at, _) in you.sending(&general) {
                let _ = you.discard_send(&general, at);
            }
            frames(handle, cx).await;

            // Held up by Signal's spam check: Verify, and its dialog with
            // the demo's own check (never Signal's page). Answered and
            // deleted after, leaving #general as it was.
            let token = net.demand_challenge(&you.me());
            let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_send_text("is the roof open tonight?", window, cx)));
            settle(cx, 400).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("10e-text-verify"), cx);
            let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_open_verify(window, cx)));
            frames(handle, cx).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("10f-verify-dialog"), cx);
            let close = |cx: &mut AsyncApp| {
                let _ = cx.update_window(handle, |_, window, cx| {
                    use gpui_kit::component::WindowExt as _;
                    window.close_all_dialogs(cx);
                });
            };
            close(cx);
            let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_open_verify_as_signal(window, cx)));
            frames(handle, cx).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("10g-verify-dialog-signal"), cx);
            close(cx);
            for (at, _) in you.sending(&general) {
                let _ = you.discard_send(&general, at);
            }
            {
                let you = you.clone();
                let _ = rt.spawn(async move { you.answer_challenge(&token, guild_core::challenge::DEMO_ANSWER).await }).await;
            }
            frames(handle, cx).await;
        }
        }

        // Delete for everyone asks first.
        if at("delete", "general", handle, &app, cx).await {
        {
            let (you, g) = (you.clone(), general);
            let _ = rt.spawn(async move { you.send_text(&g, "oops, wrong channel", None).await }).await;
        }
        frames(handle, cx).await;
        let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_confirm_delete_last_own(window, cx)));
        frames(handle, cx).await;
        let _ = capture(handle, shot("11-delete-message-confirm"), cx);
        let _ = cx.update_window(handle, |_, window, cx| {
            use gpui_kit::component::WindowExt as _;
            window.close_all_dialogs(cx);
        });
        if let Ok(Some(r)) = cx.update_window(handle, |_, _, cx| app.read(cx).debug_last_own()) {
            let you = you.clone();
            let _ = rt.spawn(async move { you.delete_message(&r.group, r.sent_at).await }).await;
        }
        }

        // A Signal sticker pack added to the server, and the sticker picker.
        if at("emoji-picker", "general", handle, &app, cx).await {
        {
            let (you, sid) = (you.clone(), sid.clone());
            let _ = rt
                .spawn(async move {
                    use guild_core::png::{draw_emoji, Face};
                    let pack = you
                        .backend()
                        .upload_sticker_pack(guild_core::StickerUpload {
                            title: "Owl Pack".into(),
                            author: "Grace".into(),
                            stickers: vec![
                                (draw_emoji(256, 0x8E6E53, Face::Eyes), "🦉".into()),
                                (draw_emoji(256, 0x3D5AFE, Face::Star), "⭐".into()),
                                (draw_emoji(256, 0xB57EDC, Face::Heart), "💜".into()),
                            ],
                            cover: None,
                        })
                        .await
                        .map_err(guild_core::ClientError::from)?;
                    you.add_sticker_pack(&sid, pack, "Owl Pack").await?;
                    // And one installed in your own Signal (from your phone).
                    let mine = you
                        .backend()
                        .upload_sticker_pack(guild_core::StickerUpload {
                            title: "Moods".into(),
                            author: "You".into(),
                            stickers: vec![
                                (draw_emoji(256, 0xF6A04D, Face::Smile), "😊".into()),
                                (draw_emoji(256, 0x5AC8FA, Face::Eyes), "👀".into()),
                            ],
                            cover: None,
                        })
                        .await
                        .map_err(guild_core::ClientError::from)?;
                    you.install_sticker_pack(&mine, true).await
                })
                .await;
        }
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_composer_picker(true, cx)));
        frames(handle, cx).await;
        frames(handle, cx).await;
        let _ = capture(handle, shot("12-sticker-picker"), cx);
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_composer_picker(false, cx)));
        frames(handle, cx).await;
        let _ = capture(handle, shot("12b-composer-emoji-picker"), cx);
        // Its search, typed as a person would (the box has the keyboard as
        // soon as the picker opens): a query and ↓ a row; the light theme;
        // no match. Then Esc clears it, Esc closes the picker, and Enter
        // picks the top result into the composer (`grep SGKEYS shots.log`).
        let keys_state = |cx: &mut AsyncApp| cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_emoji_search_state(window, cx))).unwrap_or_default();
        press(handle, "h e a r t", cx);
        frames(handle, cx).await;
        press(handle, "down", cx);
        frames(handle, cx).await;
        tracing::info!("SGKEYS typed heart, down: {}", keys_state(cx));
        let _ = capture(handle, shot("12ba-composer-emoji-search"), cx);
        let _ = cx.update(|cx| crate::appearance::choose(crate::appearance::Choice::Theme(crate::theme::ThemeId::Light), cx));
        frames(handle, cx).await;
        let _ = capture(handle, shot("12bb-composer-emoji-search-light"), cx);
        let _ = cx.update(|cx| crate::appearance::choose(crate::appearance::Choice::Theme(crate::theme::DEFAULT), cx));
        press(handle, "escape z z q x", cx);
        frames(handle, cx).await;
        tracing::info!("SGKEYS escape, typed zzqx: {}", keys_state(cx));
        let _ = capture(handle, shot("12bc-emoji-search-no-match"), cx);
        press(handle, "escape", cx);
        frames(handle, cx).await;
        tracing::info!("SGKEYS escape: {}", keys_state(cx));
        press(handle, "escape", cx);
        frames(handle, cx).await;
        tracing::info!("SGKEYS escape again: {}", keys_state(cx));
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_composer_picker(false, cx)));
        frames(handle, cx).await;
        press(handle, "o w l enter", cx);
        frames(handle, cx).await;
        tracing::info!("SGKEYS reopened, typed owl, enter: {}", keys_state(cx));
        let _ = capture(handle, shot("12bd-emoji-search-enter-picks"), cx);
        let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_composer_text("", window, cx)));
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_composer_picker(false, cx)));
        frames(handle, cx).await;
        }

        // Stickers at scale: an animated pack and a big still one installed,
        // a chat of them, the picker over it, and the card; timed into the
        // log as SGPERF lines (DESIGN.md, Stickers).
        if at("sticker-scale", "general", handle, &app, cx).await {
        if let Some(grace) = BOTS.get().and_then(|b| b.get(1)).cloned() {
            let (you2, sid2) = (you.clone(), sid.clone());
            let t = Instant::now();
            let made = rt.spawn(async move { guild_core::demo::sticker_chat(&you2, &grace, &sid2, "memes", 24).await }).await;
            perf(&format!("sticker packs and chat made in {} ms ({})", t.elapsed().as_millis(), if matches!(made, Ok(Ok(_))) { "ok" } else { "failed" }));
            // This window is in the background; animate as if it weren't.
            crate::app::ANIMATE_UNFOCUSED.store(true, std::sync::atomic::Ordering::Relaxed);
            if let Some(p) = you.installed_sticker_packs().await.into_iter().find(|p| p.title == "Bouncy" && !clock::held()) {
                let you2 = you.clone();
                if let Ok(Ok(bytes)) = rt.spawn(async move { you2.sticker_image(&p.pack, 0).await }).await {
                    perf(&format!("one animated sticker: {}", GuildApp::debug_decode_compare(&bytes)));
                }
            }
            let _ = cx.update_window(handle, |_, _, cx| {
                app.update(cx, |a, cx| {
                    a.debug_close_picker(cx);
                    a.debug_select_channel("general", cx);
                })
            });
            frames(handle, cx).await;
            let before = proc_stats();
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_select_channel("memes", cx)));
            let (ms, n) = until_images_settle(handle, &app, cx).await;
            let after = proc_stats();
            let stats = |cx: &mut AsyncApp| cx.update_window(handle, |_, _, cx| app.read(cx).debug_sticker_stats()).unwrap_or_default();
            perf(&format!("chat of 24 stickers: images settled in {ms} ms ({n} images, {:.1} MB decoded), RSS {:.0} -> {:.0} MB", stats(cx).1, before.1, after.1));
            let s0 = stats(cx).2;
            let frame = frame_ms(handle, cx).await;
            perf(&format!("chat: one full frame (render, layout, paint) {frame:.1} ms (the quickest of ten); animated stickers placed on screen per frame: {}", (stats(cx).2 - s0) / 10));
            perf(&format!("chat: redrawing every display frame, as GPUI's img did while any animated sticker was laid out: {:.0}% CPU", redraw_cpu(handle, cx, 2000).await));
            let (cpu, fps) = woken_cpu(handle, &app, cx, 3000).await;
            perf(&format!("chat, stickers on screen, idle: {cpu:.0}% CPU, {fps:.1} redraws/s"));
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_scroll_messages_top(cx)));
            frames(handle, cx).await;
            let (cpu, fps) = woken_cpu(handle, &app, cx, 3000).await;
            perf(&format!("chat scrolled to its top (a sticker still in view), idle: {cpu:.0}% CPU, {fps:.1} redraws/s"));
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_select_channel("memes", cx)));
            clock::whole_minute();
            frames(handle, cx).await;
            let _ = capture(handle, shot("12c-sticker-chat"), cx);
            let before = proc_stats();
            let t = Instant::now();
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_composer_picker(true, cx)));
            let (ms, n) = until_images_settle(handle, &app, cx).await;
            let after = proc_stats();
            perf(&format!(
                "picker opened: images settled in {ms} ms ({n} images in all, {:.1} MB decoded), RSS {:.0} -> {:.0} MB, {} ms wall",
                stats(cx).1,
                before.1,
                after.1,
                t.elapsed().as_millis()
            ));
            perf(&format!("picker: one full frame {:.1} ms", frame_ms(handle, cx).await));
            let (cpu, fps) = woken_cpu(handle, &app, cx, 3000).await;
            perf(&format!("picker open, idle: {cpu:.0}% CPU, {fps:.1} redraws/s"));
            let _ = capture(handle, shot("12d-sticker-picker-packs"), cx);
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_sticker_hover("Bouncy", 2, cx)));
            let (ms, _) = until_images_settle(handle, &app, cx).await;
            perf(&format!("picker: the Bouncy tab's stickers settled in {ms} ms"));
            let (cpu, fps) = woken_cpu(handle, &app, cx, 3000).await;
            perf(&format!("picker on an animated pack, idle: {cpu:.0}% CPU, {fps:.1} redraws/s"));
            let _ = capture(handle, shot("12e-sticker-preview"), cx);
            let _ = cx.update_window(handle, |_, w, cx| app.update(cx, |a, cx| a.debug_sticker_view("heart", w, cx)));
            settle(cx, 300).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("12f-sticker-search"), cx);
            let _ = cx.update_window(handle, |_, w, cx| {
                app.update(cx, |a, cx| {
                    a.debug_sticker_view("", w, cx);
                    a.debug_sticker_view("manage", w, cx);
                })
            });
            frames(handle, cx).await;
            let _ = capture(handle, shot("12g-sticker-manage"), cx);
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_close_picker(cx)));
            // Two sent from the picker: at the front of Recents next time.
            if let (Some(p), Some(g)) = (you.installed_sticker_packs().await.into_iter().find(|p| p.title == "Bouncy"), cx.update_window(handle, |_, _, cx| app.read(cx).debug_group_of("memes")).ok().flatten()) {
                let you2 = you.clone();
                let _ = rt
                    .spawn(async move {
                        for id in [3, 1] {
                            let _ = you2.start_sticker(&g, guild_core::Sticker { pack: p.pack.clone(), sticker_id: id, emoji: String::new() }).await;
                        }
                    })
                    .await;
            }
            settle(cx, 300).await;
            let _ = cx.update_window(handle, |_, w, cx| {
                app.update(cx, |a, cx| {
                    a.debug_sticker_view("", w, cx);
                    a.debug_composer_picker(true, cx);
                })
            });
            frames(handle, cx).await;
            settle(cx, 300).await;
            let _ = cx.update_window(handle, |_, w, cx| app.update(cx, |a, cx| a.debug_sticker_view("recents", w, cx)));
            frames(handle, cx).await;
            let _ = capture(handle, shot("12h-sticker-recents"), cx);
            // A click on a sticker in the chat: its pack, that sticker
            // marked, and its buttons; then pointing at another.
            let _ = cx.update_window(handle, |_, _, cx| {
                app.update(cx, |a, cx| {
                    a.debug_close_picker(cx);
                    a.debug_sticker_pack(cx);
                })
            });
            for _ in 0..40 {
                if cx.update_window(handle, |_, _, cx| app.read(cx).debug_sticker_pack_view().is_some()).unwrap_or(true) {
                    break;
                }
                settle(cx, 50).await;
            }
            let _ = until_images_settle(handle, &app, cx).await;
            if let Ok(Some(v)) = cx.update_window(handle, |_, _, cx| app.read(cx).debug_sticker_pack_view()) {
                tracing::info!("SGSHOT sticker pack: {:?} {} marked {:?} actions {:?}", v.title, v.summary, v.marked, v.actions.iter().map(|a| a.label.as_str()).collect::<Vec<_>>());
            }
            let _ = capture(handle, shot("12i-sticker-pack"), cx);
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_sticker_pack_hover(2, cx)));
            let _ = until_images_settle(handle, &app, cx).await;
            let _ = capture(handle, shot("12j-sticker-pack-hover"), cx);
            let _ = cx.update_window(handle, |_, _, cx| {
                app.update(cx, |a, cx| {
                    a.debug_close_sticker_pack(cx);
                    a.debug_close_picker(cx);
                })
            });
            crate::app::ANIMATE_UNFOCUSED.store(false, std::sync::atomic::Ordering::Relaxed);
        }
        }

        // Server menu and settings.
        if at("server-menu", "general", handle, &app, cx).await {
        let _ = cx.update_window(handle, |_, _, cx| {
            app.update(cx, |a, cx| {
                a.debug_close_picker(cx);
                a.debug_server_menu(cx);
            })
        });
        frames(handle, cx).await;
        let _ = capture(handle, shot("13-server-menu"), cx);
        // Leave Server's question, core's (the phone's too).
        let _ = cx.update_window(handle, |_, window, cx| {
            app.update(cx, |a, cx| {
                a.debug_close_menus(cx);
                a.confirm_leave(window, cx)
            })
        });
        frames(handle, cx).await;
        let _ = capture(handle, shot("13a-leave-server-confirm"), cx);
        let _ = cx.update_window(handle, |_, window, cx| {
            use gpui_kit::component::WindowExt as _;
            window.close_all_dialogs(cx);
        });
        }
        // A server's right-click on the rail: the phone's long-press sheet
        // (app/rail_menu.rs), then its Mute Server and Notification
        // Settings pages (core's rows: app/notify_menu.rs).
        if at("rail", "general", handle, &app, cx).await {
        use guild_core::notify_menu::EntryKind;
        for (name, page) in [("13b-server-icon-menu", None), ("13c-server-icon-mute", Some(EntryKind::Mute)), ("13e-server-icon-notification-settings", Some(EntryKind::Levels))] {
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_rail_menu(point(px(52.), px(100.)), page, cx)));
            frames(handle, cx).await;
            let _ = capture(handle, shot(name), cx);
        }
        // Two servers in a folder, closed and open; its menu, and its name
        // and colour (app/server_folders.rs). Put back after. The demo has
        // one server by now, so there's a second meanwhile.
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_close_menus(cx)));
        let second = {
            let you = you.clone();
            match rt.spawn(async move { you.create_server("Daylight", Some("☀️")).await }).await {
                Ok(Ok(sid)) => Some(sid),
                r => {
                    tracing::error!("no second server for the folder: {r:?}");
                    None
                }
            }
        };
        settle(cx, 400).await;
        for (name, open) in [("13f-folder-closed", false), ("13g-folder-open", true)] {
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_folder(Some(open), cx)));
            frames(handle, cx).await;
            let _ = capture(handle, shot(name), cx);
        }
        for (name, settings) in [("13h-folder-menu", false), ("13i-folder-settings", true)] {
            let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_folder_menu(settings, point(px(52.), px(100.)), window, cx)));
            settle(cx, 400).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot(name), cx);
        }
        let _ = cx.update_window(handle, |_, window, cx| {
            use gpui_kit::component::WindowExt as _;
            window.close_all_dialogs(cx);
            app.update(cx, |a, cx| a.debug_folder(None, cx));
        });
        if let Some(sid) = second {
            let you = you.clone();
            let r = rt.spawn(async move { you.delete_server(&sid).await }).await;
            if !matches!(r, Ok(Ok(_))) {
                tracing::error!("the folder's second server stayed: {r:?}");
            }
            settle(cx, 400).await;
        }
        }
        // Notification profiles (app/notify_profiles.rs): a new one's box, one's
        // page, picking who's allowed, and our menu's list with one on.
        if at("profiles", "general", handle, &app, cx).await {
        let mut page = None;
        for (name, new) in [("13j-profile-new", true), ("13k-profile", false)] {
            page = cx
                .update_window(handle, |_, window, cx| {
                    use gpui_kit::component::WindowExt as _;
                    window.close_all_dialogs(cx);
                    app.update(cx, |a, cx| a.debug_profile(new, window, cx))
                })
                .ok()
                .flatten();
            settle(cx, 400).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot(name), cx);
        }
        if let Some(page) = page {
            let _ = cx.update_window(handle, |_, _, cx| page.update(cx, |p, cx| p.debug_bottom(cx)));
            frames(handle, cx).await;
            let _ = capture(handle, shot("13l-profile-times"), cx);
            let _ = cx.update_window(handle, |_, window, cx| page.update(cx, |p, cx| p.pick(true, window, cx)));
            frames(handle, cx).await;
            let _ = capture(handle, shot("13m-profile-allow"), cx);
        }
        let _ = cx.update_window(handle, |_, window, cx| {
            use gpui_kit::component::WindowExt as _;
            window.close_all_dialogs(cx);
            app.update(cx, |a, cx| {
                a.debug_profile_on(true, cx);
                a.debug_profiles_menu(Some("Sleep"), cx);
            });
        });
        frames(handle, cx).await;
        let _ = capture(handle, shot("13n-profiles-menu"), cx);
        let _ = cx.update_window(handle, |_, _, cx| {
            app.update(cx, |a, cx| {
                a.debug_profiles_menu(None, cx);
                a.debug_profile_on(false, cx);
            })
        });
        }
        // Scheduled messages (app/scheduled.rs): the send button's menu, the
        // date and time to pick, the line over the box, and the list, one of
        // them too late to go by itself. Gone after.
        if at("scheduled", "general", handle, &app, cx).await {
        let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_schedule_menu("Doors open at eight!", point(px(900.), px(560.)), window, cx)));
        frames(handle, cx).await;
        let _ = capture(handle, shot("13j-schedule-menu"), cx);
        let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_pick_time(window, cx)));
        settle(cx, 400).await;
        frames(handle, cx).await;
        let _ = capture(handle, shot("13k-schedule-pick"), cx);
        let _ = cx.update_window(handle, |_, window, cx| {
            use gpui_kit::component::WindowExt as _;
            window.close_all_dialogs(cx);
        });
        let hour = 3_600_000;
        let now = guild_core::ids::now_ms();
        for (text, due) in [("Doors open at eight!", now + 5 * hour), ("Who's bringing the **telescope**?", now + 30 * hour)] {
            let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_schedule(text, due, window, cx)));
            settle(cx, 200).await;
        }
        frames(handle, cx).await;
        let _ = capture(handle, shot("13l-schedule-line"), cx);
        let waiting: Vec<u64> = you.scheduled(None, None).items.iter().map(|v| v.id).collect();
        if let Some(id) = waiting.first() {
            let _ = you.debug_scheduled_due(*id, now - 2 * hour);
            you.go_due();
        }
        let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_scheduled_list(window, cx)));
        settle(cx, 400).await;
        frames(handle, cx).await;
        let _ = capture(handle, shot("13m-schedule-list"), cx);
        for id in waiting {
            let _ = you.delete_scheduled(id);
        }
        let _ = cx.update_window(handle, |_, window, cx| {
            use gpui_kit::component::WindowExt as _;
            window.close_all_dialogs(cx);
        });
        }
        if at("chat-style", "general", handle, &app, cx).await {
        let papers = [
            ["13t-wallpaper-sunset", "13t-wallpaper-sunset-cards", "13t-wallpaper-sunset-light", "13t-wallpaper-sunset-light-cards"].map(shot),
            ["13t-wallpaper-aqua", "13t-wallpaper-aqua-cards", "13t-wallpaper-aqua-light", "13t-wallpaper-aqua-light-cards"].map(shot),
            ["13t-wallpaper-photo", "13t-wallpaper-photo-cards", "13t-wallpaper-photo-light", "13t-wallpaper-photo-light-cards"].map(shot),
        ];
        chat_style::shots(handle, &app, &you, &rt, general, papers, ["13q-chat-style", "13q-chat-style-cards", "13r-chat-color"].map(shot), shot("13s-wallpaper-nested"), cx).await;
        }
        // A channel's right-click, for who manages channels: Edit Channel,
        // Permissions and Delete Channel (app/chan_manage.rs).
        if at("server-settings", "general", handle, &app, cx).await {
        let _ = cx.update_window(handle, |_, _, cx| {
            app.update(cx, |a, cx| {
                a.debug_close_menus(cx);
                a.debug_chan_menu("general", point(px(200.), px(120.)), cx);
            })
        });
        frames(handle, cx).await;
        let _ = capture(handle, shot("13d-channel-menu-manage"), cx);
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_close_menus(cx)));
        {
            let (you, sid, linus) = (you.clone(), sid.clone(), linus.clone());
            let _ = rt.spawn(async move { you.ban_with_reason(&sid, &linus, "spamming invite links").await }).await;
        }
        for (name, tab) in [
            ("14-settings-overview", crate::settings::Tab::Overview),
            ("15-settings-roles", crate::settings::Tab::Roles),
            ("16-settings-emoji", crate::settings::Tab::Emoji),
            ("17-settings-bans", crate::settings::Tab::Bans),
        ] {
            let _ = cx.update_window(handle, |_, window, cx| {
                use gpui_kit::component::WindowExt as _;
                window.close_all_dialogs(cx);
                app.update(cx, |a, cx| {
                    a.debug_close_picker(cx);
                    crate::settings::open(cx.entity(), a, Some(tab), window, cx)
                })
            });
            frames(handle, cx).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot(name), cx);
        }
        }
        // Delete Server's question (the owner's, from the settings' last
        // item): empty, then pressed with the wrong name. Nothing goes.
        if at("delete-server", "general", handle, &app, cx).await {
        let typed = cx
            .update_window(handle, |_, window, cx| {
                use gpui_kit::component::WindowExt as _;
                window.close_all_dialogs(cx);
                app.update(cx, |a, cx| a.confirm_delete_server(window, cx))
            })
            .ok()
            .flatten();
        frames(handle, cx).await;
        let _ = capture(handle, shot("17a-delete-server-confirm"), cx);
        if let Some(ask) = typed {
            let _ = cx.update_window(handle, |_, window, cx| {
                ask.input.update(cx, |i, cx| i.set_value("night owls", window, cx));
                (ask.press)(window, cx);
            });
            frames(handle, cx).await;
            let _ = capture(handle, shot("17b-delete-server-wrong-name"), cx);
        }
        }

        // Confirmations for roles and channels, and channel settings.
        let night_role = cx
            .update_window(handle, |_, _, cx| app.read(cx).members_list().roles.iter().find(|r| r.name == "Night Shift").map(|r| r.id.clone()))
            .ok()
            .flatten();
        if at("channel-role-confirms", "general", handle, &app, cx).await {
        if let Some(role) = night_role.clone() {
            let _ = cx.update_window(handle, |_, window, cx| {
                use gpui_kit::component::WindowExt as _;
                window.close_all_dialogs(cx);
                app.update(cx, |a, cx| crate::forms::confirm_delete_role(cx.entity(), a, role.clone(), window, cx))
            });
            frames(handle, cx).await;
            let _ = capture(handle, shot("18-delete-role-confirm"), cx);
        }
        let _ = cx.update_window(handle, |_, window, cx| {
            use gpui_kit::component::WindowExt as _;
            window.close_all_dialogs(cx);
            app.update(cx, |a, cx| crate::forms::open_channel_settings(cx.entity(), a, night_cid.clone(), window, cx))
        });
        frames(handle, cx).await;
        let _ = capture(handle, shot("19-channel-settings"), cx);
        let _ = cx.update_window(handle, |_, window, cx| {
            app.update(cx, |_, cx| {
                crate::forms::confirm_delete_channel(cx.entity(), sid.clone(), guild_core::ChannelId(night_cid.clone()), "night-shift".into(), window, cx)
            })
        });
        frames(handle, cx).await;
        let _ = capture(handle, shot("20-delete-channel-confirm"), cx);
        // Removing one of the server's emoji asks core's question.
        let _ = cx.update_window(handle, |_, window, cx| {
            use gpui_kit::component::WindowExt as _;
            window.close_all_dialogs(cx);
            let first = app.read(cx).client.manifest(&sid).and_then(|m| m.emoji.first().map(|e| e.name.clone()));
            if let Some(name) = first {
                crate::forms::confirm_remove_emoji(app.clone(), sid.clone(), name, window, cx);
            }
        });
        frames(handle, cx).await;
        let _ = capture(handle, shot("20a-remove-emoji-confirm"), cx);
        }

        // Member panel as owner: nickname, kick, ban, transfer; then the
        // nickname dialog.
        if at("member-panel", "general", handle, &app, cx).await {
        let _ = cx.update_window(handle, |_, window, cx| {
            use gpui_kit::component::WindowExt as _;
            window.close_all_dialogs(cx);
            app.update(cx, |a, cx| a.debug_select_member("Ada", cx))
        });
        frames(handle, cx).await;
        let _ = capture(handle, shot("21-member-panel-actions"), cx);
        // Its Kick asks first, in core's words, with an optional reason.
        let _ = cx.update_window(handle, |_, window, cx| {
            if let Some(ask) = app.read(cx).client.member_actions(&sid, &ada).kick_confirm {
                crate::forms::confirm_with_reason(window, cx, ask, |_, _, _| {});
            }
        });
        frames(handle, cx).await;
        let _ = capture(handle, shot("21a-kick-confirm"), cx);
        // Ban's, with a reason typed in.
        let _ = cx.update_window(handle, |_, window, cx| {
            use gpui_kit::component::WindowExt as _;
            window.close_all_dialogs(cx);
            if let Some(ask) = app.read(cx).client.member_actions(&sid, &ada).ban_confirm {
                if let Some(r) = crate::forms::confirm_with_reason(window, cx, ask, |_, _, _| {}) {
                    r.update(cx, |s, cx| s.set_value("spamming invite links in #general", window, cx));
                }
            }
        });
        frames(handle, cx).await;
        let _ = capture(handle, shot("21b-ban-confirm-reason"), cx);
        // Transfer Ownership's, to Ada.
        let _ = cx.update_window(handle, |_, window, cx| {
            use gpui_kit::component::WindowExt as _;
            window.close_all_dialogs(cx);
            let (name, server) = {
                let a = app.read(cx);
                (a.client.display_name(&ada), a.server_name())
            };
            crate::forms::confirm_transfer(app.clone(), sid.clone(), ada.clone(), &name, &server, window, cx);
        });
        frames(handle, cx).await;
        let _ = capture(handle, shot("21c-transfer-ownership-confirm"), cx);
        }
        // Kicked while Signal can't be reached: on top of the member list
        // until they're out, in the light theme too.
        if at("kicked-offline", "general", handle, &app, cx).await {
        if let Some(net) = NET.get() {
            let _ = cx.update_window(handle, |_, window, cx| {
                use gpui_kit::component::WindowExt as _;
                window.close_all_dialogs(cx);
                app.update(cx, |a, cx| a.clear_member_selection_notify(cx));
            });
            let theo = guild_core::backend::Backend::me(&net.account("Theo"));
            let (you2, sid2, theo2) = (you.clone(), sid.clone(), theo.clone());
            let asked = rt.spawn(async move { you2.invite(&sid2, &theo2, true).await }).await;
            tracing::info!("shots: invite Theo: {:?}", asked.map(|r| r.is_ok()));
            settle(cx, 600).await;
            // Everyone's, or Ada's client, a manager's, does it for us.
            let all: Vec<_> = std::iter::once(&you).chain(BOTS.get().into_iter().flatten()).map(|c| c.me()).collect();
            all.iter().for_each(|a| net.trouble_groups(a, Some(guild_core::mock::GroupTrouble::Down)));
            let (you2, sid2) = (you.clone(), sid.clone());
            let kicked = rt.spawn(async move { you2.kick(&sid2, &theo).await }).await;
            tracing::info!("shots: kick Theo: {:?}", kicked.map(|r| r.is_ok()));
            settle(cx, 600).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("21d-still-being-removed"), cx);
            let _ = cx.update(|cx| crate::appearance::choose(crate::appearance::Choice::Theme(crate::theme::ThemeId::Light), cx));
            frames(handle, cx).await;
            let _ = capture(handle, shot("21e-still-being-removed-light"), cx);
            let _ = cx.update(|cx| crate::appearance::choose(crate::appearance::Choice::Theme(crate::theme::DEFAULT), cx));
            all.iter().for_each(|a| net.trouble_groups(a, None));
            you.retry_removals(&sid);
            settle(cx, 600).await;
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_clear_toasts(cx)));
        }
        }
        if at("nickname", "general", handle, &app, cx).await {
        let _ = cx.update_window(handle, |_, window, cx| {
            use gpui_kit::component::WindowExt as _;
            window.close_all_dialogs(cx);
        });
        let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| crate::forms::open_nickname(cx.entity(), a, ada.clone(), window, cx)));
        frames(handle, cx).await;
        let _ = capture(handle, shot("22-nickname-dialog"), cx);
        }

        // --------------------- formatting, mentions, polls, pins, timers
        let bots = BOTS.get().cloned().unwrap_or_default();
        let groups = cx
            .update_window(handle, |_, _, cx| {
                let a = app.read(cx);
                (a.debug_group_of("memes"), a.debug_group_of("night-shift"), a.debug_group_of("mod-chat"), a.debug_member_aci("Grace"))
            })
            .ok();
        // Exported in the server's shots, used for a new server at the end.
        let mut template_json: Option<String> = None;
        // Ada's Stargazers (we join it).
        let mut star_sid: Option<guild_core::ServerId> = None;
        if let (Some((Some(memes), Some(night), Some(modchat), Some(grace))), [ada_c, grace_c, ..]) = (groups, bots.as_slice()) {
            let me = you.me();
            let step = |name: &'static str, r: Result<Result<(), guild_core::ClientError>, tokio::task::JoinError>| {
                if !matches!(r, Ok(Ok(()))) {
                    tracing::error!("shot step {name} failed: {r:?}");
                }
            };
            let _ = cx.update_window(handle, |_, window, cx| {
                use gpui_kit::component::WindowExt as _;
                window.close_all_dialogs(cx);
                app.update(cx, |a, cx| {
                    a.clear_member_selection_notify(cx);
                    a.debug_select_channel("memes", cx);
                })
            });
            // Discord markdown from others, a mention of us, a spoiler.
            if at("formatting", "memes", handle, &app, cx).await {
            {
                let (ada_c, grace_c, me, ada) = (ada_c.clone(), grace_c.clone(), me.clone(), ada.clone());
                let r = rt
                    .spawn(async move {
                        ada_c
                            .send_text(
                                &memes,
                                &format!("**Heads up** <@{me}>: tonight's build is _mostly_ green. ~~Flaky test~~ fixed, so run `cargo test --workspace` before you push.\nThe staging password is ||hunter2|| 🤫"),
                                None,
                            )
                            .await?;
                        grace_c.send_text(&memes, &format!("<@{ada}> nice, I'll **ship** it after the retro"), None).await?;
                        Ok::<_, guild_core::ClientError>(())
                    })
                    .await;
                step("formatting", r);
            }
            settle(cx, 300).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("26-formatting-and-mentions"), cx);
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_reveal_spoilers(cx)));
            frames(handle, cx).await;
            let _ = capture(handle, shot("26b-spoiler-revealed"), cx);
            }

            // Mention autocomplete, the token it leaves, and the sent message.
            if at("mentions", "memes", handle, &app, cx).await {
            let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_composer_text("thanks @gr", window, cx)));
            frames(handle, cx).await;
            let _ = capture(handle, shot("27-mention-autocomplete"), cx);
            let _ = cx.update_window(handle, |_, window, cx| {
                app.update(cx, |a, cx| {
                    a.debug_accept_mention(window, cx);
                    a.debug_composer_insert("you're the **best**, see `retro.md`", window, cx);
                })
            });
            frames(handle, cx).await;
            let _ = capture(handle, shot("27b-mention-token"), cx);
            let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_send(window, cx)));
            settle(cx, 300).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("27c-mention-sent"), cx);
            // Editing starts from the text as typed: markers and the mention survive.
            let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_edit_last_own(window, cx)));
            frames(handle, cx).await;
            let _ = capture(handle, shot("28-edit-keeps-formatting"), cx);
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_cancel_edit(cx)));
            }

            // Polls: Ada's single-choice one, our multiple-choice one.
            if at("polls", "memes", handle, &app, cx).await {
            let polls = {
                let (ada_c, grace_c, you, ada, me) = (ada_c.clone(), grace_c.clone(), you.clone(), ada.clone(), me.clone());
                rt.spawn(async move {
                    let opts = |o: &[&str]| o.iter().map(|s| s.to_string()).collect::<Vec<_>>();
                    let at = ada_c.send_poll(&memes, "Where should we order dinner from tonight?", &opts(&["Pizza 🍕", "Sushi 🍣", "Tacos 🌮", "Nothing, I'm fasting"]), false).await?;
                    let dinner = guild_core::MessageRef { group: memes, author: ada.clone(), sent_at: at };
                    let at = you.send_poll(&memes, "Which nights work for the retro?", &opts(&["Monday", "Wednesday", "Friday"]), true).await?;
                    let retro = guild_core::MessageRef { group: memes, author: me, sent_at: at };
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    grace_c.vote(&dinner, &[1]).await?;
                    ada_c.vote(&dinner, &[1]).await?;
                    you.vote(&dinner, &[0]).await?;
                    ada_c.vote(&retro, &[0, 2]).await?;
                    grace_c.vote(&retro, &[2]).await?;
                    you.vote(&retro, &[1, 2]).await?;
                    Ok::<_, guild_core::ClientError>((dinner, retro))
                })
                .await
            };
            settle(cx, 300).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("29-polls"), cx);
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_plus_menu(cx)));
            frames(handle, cx).await;
            let _ = capture(handle, shot("29b-plus-menu"), cx);
            let _ = cx.update_window(handle, |_, window, cx| {
                app.update(cx, |a, cx| a.debug_open_poll_dialog("Best snack for the 2am build?", &["Cold pizza", "Instant ramen 🍜", "Just coffee ☕"], false, window, cx))
            });
            frames(handle, cx).await;
            let _ = capture(handle, shot("29c-create-poll-dialog"), cx);
            let _ = cx.update_window(handle, |_, window, cx| {
                use gpui_kit::component::WindowExt as _;
                window.close_all_dialogs(cx);
            });
            if let Ok(Ok((_, retro))) = &polls {
                // End Poll asks core's question first (not red).
                let r2 = retro.clone();
                let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.confirm_end_poll(r2, window, cx)));
                frames(handle, cx).await;
                let _ = capture(handle, shot("30a-end-poll-confirm"), cx);
                let _ = cx.update_window(handle, |_, window, cx| {
                    use gpui_kit::component::WindowExt as _;
                    window.close_all_dialogs(cx);
                });
                let (you, retro) = (you.clone(), retro.clone());
                let r = rt.spawn(async move { you.end_poll(&retro.group, retro.sent_at).await }).await;
                step("end poll", r);
            } else {
                tracing::error!("polls failed: {polls:?}");
            }
            settle(cx, 200).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("30-poll-ended"), cx);
            }

            // Pins: Ada pins her heads-up, we pin Grace's message and Dee's
            // (bridged from Discord: hers under her name and picture).
            if at("pins", "memes", handle, &app, cx).await {
            let refs = cx.update_window(handle, |_, _, cx| {
                let a = app.read(cx);
                (a.debug_ref_of("Ada", "Heads up"), a.debug_ref_of("Grace", "ship"), a.debug_group_b64("general"))
            });
            if let Ok((Some(heads_up), Some(grace_msg), general)) = refs {
                // Dee's is far up #general by now: found in core, not on screen.
                let dee = general.and_then(|g| guild_core::GroupId::from_base64(&g).ok()).and_then(|g| {
                    let m = you.messages(&g, 200, None).into_iter().find(|m| m.webhook.as_deref() == Some(guild_core::demo::DEMO_BRIDGED))?;
                    Some(guild_core::MessageRef { group: g, author: guild_core::Aci(m.author), sent_at: m.sent_at })
                });
                let (ada_c, you) = (ada_c.clone(), you.clone());
                let r = rt
                    .spawn(async move {
                        ada_c.pin(&heads_up, true).await?;
                        // Here before ours: they're listed as they came.
                        tokio::time::sleep(Duration::from_millis(50)).await;
                        you.pin(&grace_msg, true).await?;
                        // Last: the oldest pin (32b's jump) stays Ada's.
                        match dee {
                            Some(dee) => you.pin(&dee, true).await,
                            None => Ok(()),
                        }
                    })
                    .await;
                step("pins", r);
            }
            settle(cx, 200).await;
            frames(handle, cx).await;
            // Hover someone else's message: as the group's admin we may delete it.
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_scroll_near("Grace", "ship", cx)));
            frames(handle, cx).await;
            let _ = cx.update_window(handle, |_, window, cx| {
                if let Some(p) = app.read(cx).debug_point_over("Grace", "ship") {
                    window.simulate_mouse_move(p, cx);
                }
            });
            frames(handle, cx).await;
            let _ = capture(handle, shot("31-hover-actions-pinned"), cx);
            let _ = cx.update_window(handle, |_, window, cx| window.simulate_mouse_move(point(px(4.), px(4.)), cx));
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_open_pins(true, cx)));
            frames(handle, cx).await;
            let _ = capture(handle, shot("32-pinned-messages"), cx);
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_jump_to_oldest_pin(cx)));
            frames(handle, cx).await;
            let _ = capture(handle, shot("32b-jump-to-pinned"), cx);
            // #general's pins: Dee's, bridged from Discord, as hers. Then
            // back to #memes, where the next states are.
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_select_channel("general", cx)));
            settle(cx, 200).await;
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_open_pins(true, cx)));
            frames(handle, cx).await;
            let _ = capture(handle, shot("32c-pinned-bridged"), cx);
            let _ = cx.update_window(handle, |_, _, cx| {
                app.update(cx, |a, cx| {
                    a.debug_open_pins(false, cx);
                    a.debug_select_channel("memes", cx)
                })
            });
            settle(cx, 200).await;
            frames(handle, cx).await;
            }

            // Delete someone else's message for everyone, as a group admin.
            if at("admin-delete", "memes", handle, &app, cx).await {
            let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_confirm_delete_of("Grace", "ship", window, cx)));
            frames(handle, cx).await;
            let _ = capture(handle, shot("33-delete-others-confirm"), cx);
            let _ = cx.update_window(handle, |_, window, cx| {
                use gpui_kit::component::WindowExt as _;
                window.close_all_dialogs(cx);
            });
            if let Ok(Some(r)) = cx.update_window(handle, |_, _, cx| app.read(cx).debug_ref_of("Grace", "ship")) {
                let you = you.clone();
                let r = rt.spawn(async move { you.delete_for_everyone(&r).await }).await;
                step("admin delete", r);
            }
            settle(cx, 200).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("33b-deleted-for-everyone"), cx);
            }

            // Disappearing messages (set from a phone) and view-once media.
            if at("disappearing", "memes", handle, &app, cx).await {
            if let Some(net) = NET.get() {
                net.set_disappearing_timer(&night, Some(7 * 86_400));
            }
            settle(cx, 300).await;
            {
                let (grace_c, you, once) = (grace_c.clone(), you.clone(), sky.clone());
                let r = rt
                    .spawn(async move {
                        grace_c.send_view_once(&night, &once.to_string_lossy()).await?;
                        tokio::time::sleep(Duration::from_millis(5)).await;
                        grace_c.send_text(&night, "that one's view-once: it opens once. messages here vanish a week after you read them 🌙", None).await?;
                        you.send_text(&night, "perfect for the on-call notes", None).await?;
                        Ok::<_, guild_core::ClientError>(())
                    })
                    .await;
                step("timers", r);
            }
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_select_channel("night-shift", cx)));
            settle(cx, 200).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("34-disappearing-and-view-once"), cx);
            // Opened once, in the viewer with nothing to copy or save; then Viewed.
            let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_open_view_once(false, window, cx)));
            settle(cx, 600).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("34a-view-once-open"), cx);
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_close_viewer(cx)));
            settle(cx, 300).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("34b-view-once-viewed"), cx);
            }

            // Videos and GIFs, played by our own player (playback.rs): Grace's
            // video and GIF (silent clips), then a view-once video.
            if at("videos", "night-shift", handle, &app, cx).await {
            {
                let (grace_c, dir) = (grace_c.clone(), files.clone());
                let r = rt
                    .spawn(async move {
                        guild_core::demo::clips::post(&grace_c, &grace_c, &night, &dir).await.map_err(|e| guild_core::ClientError::Io(e.to_string()))?;
                        let once = dir.join("owl-once.mp4");
                        std::fs::write(&once, guild_core::demo::clips::FLIGHT).map_err(|e| guild_core::ClientError::Io(e.to_string()))?;
                        grace_c.send_view_once(&night, &once.to_string_lossy()).await?;
                        Ok::<_, guild_core::ClientError>(())
                    })
                    .await;
                step("videos", r);
            }
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_reduce_motion(Some(false), cx)));
            settle(cx, 1500).await;
            frames(handle, cx).await;
            settle(cx, 500).await;
            frames(handle, cx).await;
            let playing = cx.update_window(handle, |_, _, cx| app.read(cx).debug_gifs_playing()).unwrap_or(0);
            tracing::info!("inline GIFs playing: {playing}");
            let _ = capture(handle, shot("34c-video-and-gif-inline"), cx);
            // Reduce Motion: the GIF holds still, with ▶ to play it.
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_reduce_motion(Some(true), cx)));
            settle(cx, 600).await;
            frames(handle, cx).await;
            let playing = cx.update_window(handle, |_, _, cx| app.read(cx).debug_gifs_playing()).unwrap_or(0);
            tracing::info!("inline GIFs playing under Reduce Motion: {playing}");
            let _ = capture(handle, shot("34d-gif-reduce-motion"), cx);
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_reduce_motion(None, cx)));
            let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_view_last_video(window, cx)));
            settle(cx, 1200).await;
            until_there(handle, "the video's first frame (34e)", cx, |cx| app.read(cx).debug_viewer_video().is_some_and(|v| v.0)).await;
            frames(handle, cx).await;
            let shown = cx.update_window(handle, |_, _, cx| app.read(cx).debug_viewer_video()).ok().flatten();
            tracing::info!("viewer video (has a frame, seconds in): {shown:?}");
            let _ = capture(handle, shot("34e-video-viewer"), cx);
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_close_viewer(cx)));
            let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_open_view_once(true, window, cx)));
            // Held at its first frame: it plays by the computer's clock, and
            // at its end, after 4 s, the view closes.
            until_there(handle, "the view-once video's first frame (34f)", cx, |cx| app.read(cx).debug_viewer_video().is_some_and(|v| v.0)).await;
            cx.update(|cx| app.update(cx, |a, cx| a.debug_pause_video(cx)));
            settle(cx, 1200).await;
            frames(handle, cx).await;
            let shown = cx.update_window(handle, |_, _, cx| app.read(cx).debug_viewer_video()).ok().flatten();
            tracing::info!("view-once video (has a frame, seconds in): {shown:?}");
            let _ = capture(handle, shot("34f-view-once-video"), cx);
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_close_viewer(cx)));
            settle(cx, 300).await;
            frames(handle, cx).await;
            }

            // Mention badges: on the channel row, and on the server icon.
            if at("badges", "night-shift", handle, &app, cx).await {
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_select_channel("general", cx)));
            {
                let (ada_c, me) = (ada_c.clone(), me.clone());
                let r = rt
                    .spawn(async move {
                        ada_c.send_text(&modchat, &format!("<@{me}> can you look at the ban list when you're back?"), None).await?;
                        ada_c.send_text(&modchat, "no rush", None).await.map(|_| ())
                    })
                    .await;
                step("mention badge", r);
            }
            settle(cx, 300).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("35-mention-badge-channel"), cx);
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.select_server(guild_core::HOME.into(), cx)));
            frames(handle, cx).await;
            let _ = capture(handle, shot("35b-mention-badge-server"), cx);
            let _ = cx.update_window(handle, |_, _, cx| {
                app.update(cx, |a, cx| {
                    a.select_server(sid.0.clone(), cx);
                    a.debug_select_channel("general", cx);
                })
            });
            frames(handle, cx).await;
            }

            // ------------------------------------------------------- search
            if at("search", "general", handle, &app, cx).await {
            let _ = cx.update_window(handle, |_, window, cx| {
                app.update(cx, |a, cx| {
                    a.debug_clear_toasts(cx);
                    a.debug_focus_search(window, cx)
                })
            });
            frames(handle, cx).await;
            let _ = capture(handle, shot("36-search-options"), cx);
            // 36bb: a bridged author's post found, under her own name and picture.
            for (name, q) in [("36b-search-results", "build"), ("36bb-search-bridged", "Discord"), ("36c-search-filters", "from:ada has:poll")] {
                let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_search(q, window, cx)));
                for _ in 0..20 {
                    settle(cx, 50).await;
                    if matches!(cx.update_window(handle, |_, _, cx| app.read(cx).debug_search_count()), Ok(Some(_))) {
                        break;
                    }
                }
                let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_blur(window, cx)));
                frames(handle, cx).await;
                let _ = capture(handle, shot(name), cx);
            }
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_open_hit(0, cx)));
            frames(handle, cx).await;
            let _ = capture(handle, shot("36d-search-jump"), cx);
            let _ = cx.update_window(handle, |_, window, cx| {
                app.update(cx, |a, cx| {
                    a.debug_close_search(window, cx);
                    a.debug_select_channel("general", cx);
                })
            });
            }

            // The inbox: Dee's reply to us from Discord, as hers.
            if at("inbox", "general", handle, &app, cx).await {
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_inbox(true, cx)));
            for _ in 0..40 {
                settle(cx, 50).await;
                if matches!(cx.update_window(handle, |_, _, cx| app.read(cx).debug_inbox_loaded()), Ok(true)) {
                    break;
                }
            }
            frames(handle, cx).await;
            let _ = capture(handle, shot("36e-inbox-bridged"), cx);
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_inbox(false, cx)));
            frames(handle, cx).await;
            }

            // The quick switcher: nothing typed lists where we've been (core
            // keeps it), then what's unread; then core's words for no match.
            if at("switcher", "general", handle, &app, cx).await {
            for (name, q) in [("36f-quick-switcher", ""), ("36g-quick-switcher-none", "#zzzz")] {
                let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_switcher(q, window, cx)));
                frames(handle, cx).await;
                let _ = capture(handle, shot(name), cx);
            }
            let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_close_switcher(window, cx)));
            frames(handle, cx).await;
            }

            // ------------------------------------------------- mute, levels
            if at("channel-menus", "general", handle, &app, cx).await {
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_chan_menu("memes", point(px(200.), px(230.)), cx)));
            frames(handle, cx).await;
            let _ = capture(handle, shot("37-channel-menu"), cx);
            // Its rows' pages, core's (app/notify_menu.rs): Mute Channel's
            // lengths, and Notification Settings' levels, the first
            // following the channel's category.
            for (name, page) in [("37f-channel-mute-lengths", guild_core::notify_menu::EntryKind::Mute), ("37g-channel-notification-settings", guild_core::notify_menu::EntryKind::Levels)] {
                let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_menu_page(Some(page), cx)));
                frames(handle, cx).await;
                let _ = capture(handle, shot(name), cx);
            }
            let _ = cx.update_window(handle, |_, _, cx| {
                app.update(cx, |a, cx| {
                    a.debug_close_menus(cx);
                    a.debug_chan_menu("memes", point(px(200.), px(230.)), cx);
                })
            });
            frames(handle, cx).await;
            // Developer Mode: the same menu with its ids, and a message's
            // right-click with its text and ids (app/copy_ids.rs).
            let _ = cx.update_window(handle, |_, _, cx| {
                app.update(cx, |a, cx| {
                    a.debug_close_menus(cx);
                    a.debug_developer_mode(true, cx);
                    a.debug_chan_menu("memes", point(px(200.), px(230.)), cx);
                })
            });
            frames(handle, cx).await;
            let _ = capture(handle, shot("37d-channel-menu-ids"), cx);
            let _ = cx.update_window(handle, |_, _, cx| {
                app.update(cx, |a, cx| {
                    a.debug_close_menus(cx);
                    a.debug_message_menu(point(px(640.), px(420.)), cx);
                })
            });
            frames(handle, cx).await;
            let _ = capture(handle, shot("37e-message-menu-ids"), cx);
            let _ = cx.update_window(handle, |_, _, cx| {
                app.update(cx, |a, cx| {
                    a.debug_close_menus(cx);
                    a.debug_developer_mode(false, cx);
                    a.debug_chan_menu("memes", point(px(200.), px(230.)), cx);
                })
            });
            frames(handle, cx).await;
            let memes_b64 = cx.update_window(handle, |_, _, cx| app.read(cx).debug_group_b64("memes")).ok().flatten();
            if let Some(g) = memes_b64.clone() {
                let until = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0) + 3_600_000;
                you.set_notify(&g, guild_core::views::NotifySetting { level: guild_core::views::NotifyLevel::Mentions, muted_until: Some(until) });
            }
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_close_menus(cx)));
            {
                let grace_c = grace_c.clone();
                let r = rt.spawn(async move { grace_c.send_text(&memes, "muted channels stay quiet", None).await.map(|_| ()) }).await;
                step("muted send", r);
            }
            settle(cx, 300).await;
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_chan_menu("memes", point(px(200.), px(230.)), cx)));
            frames(handle, cx).await;
            let _ = capture(handle, shot("37b-muted-channel"), cx);
            let _ = cx.update_window(handle, |_, _, cx| {
                app.update(cx, |a, cx| {
                    a.debug_close_menus(cx);
                    a.debug_cat_menu("Staff", point(px(200.), px(260.)), cx);
                })
            });
            frames(handle, cx).await;
            let _ = capture(handle, shot("37a-category-menu"), cx);
            // Mute Category's lengths (a category's mute covers its channels).
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_menu_page(Some(guild_core::notify_menu::EntryKind::Mute), cx)));
            frames(handle, cx).await;
            let _ = capture(handle, shot("37h-category-mute-lengths"), cx);
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_menu_page(None, cx)));
            frames(handle, cx).await;
            let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_delete_category(window, cx)));
            frames(handle, cx).await;
            let _ = capture(handle, shot("37c-delete-category-confirm"), cx);
            let _ = cx.update_window(handle, |_, window, cx| {
                use gpui_kit::component::WindowExt as _;
                window.close_all_dialogs(cx);
            });
            let _ = cx.update_window(handle, |_, _, cx| {
                app.update(cx, |a, cx| {
                    a.debug_close_menus(cx);
                    a.debug_server_notify_menu(cx);
                })
            });
            frames(handle, cx).await;
            let _ = capture(handle, shot("37c-server-notification-settings"), cx);
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_close_menus(cx)));
            }

            // -------------------------------------------------- notifications
            if at("toasts", "general", handle, &app, cx).await {
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_clear_toasts(cx)));
            {
                let grace_c = grace_c.clone();
                let r = rt.spawn(async move { grace_c.send_text(&night, "anyone up? the deploy is stuck at 80%", None).await.map(|_| ()) }).await;
                step("notify", r);
            }
            settle(cx, 700).await;
            // A chat alerts at most every five seconds, and this one may
            // just have.
            for _ in 0..12 {
                if cx.update(|cx| app.read(cx).debug_has_toast()) {
                    break;
                }
                settle(cx, 500).await;
            }
            frames(handle, cx).await;
            let _ = capture(handle, shot("38-notification-toast"), cx);
            // A backlog all at once (as after being offline): one per chat,
            // saying how many more (more than four chats would be one).
            settle(cx, 5_500).await;
            {
                let (ada_c, grace_c) = (ada_c.clone(), grace_c.clone());
                let r = rt
                    .spawn(async move {
                        for i in 0..3 {
                            grace_c.send_text(&night, &format!("backlog {i}"), None).await?;
                            ada_c.send_text(&modchat, &format!("mod note {i}"), None).await?;
                        }
                        Ok::<_, guild_core::ClientError>(())
                    })
                    .await;
                step("burst", r);
            }
            settle(cx, 700).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("38b-notification-burst"), cx);
            }

            // ------------------------------------------------------------ DMs
            if at("dms", "general", handle, &app, cx).await {
            {
                let (ada_c, me) = (ada_c.clone(), me.clone());
                let r = rt
                    .spawn(async move {
                        let g = ada_c.open_dm(&me)?;
                        ada_c.send_text(&g, "hey, got a minute? **not** urgent", None).await?;
                        Ok::<_, guild_core::ClientError>(())
                    })
                    .await;
                step("dm", r);
            }
            settle(cx, 300).await;
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.select_server(guild_core::HOME.into(), cx)));
            frames(handle, cx).await;
            let _ = capture(handle, shot("39-home-direct-messages"), cx);
            // Grace rang while we were away: a missed call line.
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_select_channel("Grace", cx)));
            frames(handle, cx).await;
            let _ = capture(handle, shot("39a-dm-missed-call"), cx);
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_select_channel("Ada", cx)));
            {
                let (you, ada) = (you.clone(), ada.clone());
                let r = rt
                    .spawn(async move {
                        let g = you.open_dm(&ada)?;
                        you.send_text(&g, "sure, what's up?", None).await?;
                        you.set_dm_timer(&g, Some(8 * 3_600)).await
                    })
                    .await;
                step("dm reply", r);
            }
            settle(cx, 300).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("39b-dm-chat"), cx);
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_timer_menu(cx)));
            frames(handle, cx).await;
            let _ = capture(handle, shot("39c-dm-timer-menu"), cx);
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_close_menus(cx)));
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_show_user("Ada", cx)));
            frames(handle, cx).await;
            let _ = capture(handle, shot("39d-user-card"), cx);
            let _ = cx.update_window(handle, |_, window, cx| {
                app.update(cx, |a, cx| {
                    a.debug_close_menus(cx);
                    a.debug_new_message(window, cx);
                })
            });
            settle(cx, 200).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("39e-new-message-dialog"), cx);
            }

            // --------------------------------- message requests and blocking
            // Sam isn't a contact and has never been written to: a request.
            if at("requests", "", handle, &app, cx).await {
            let _ = cx.update_window(handle, |_, window, cx| {
                use gpui_kit::component::WindowExt as _;
                window.close_all_dialogs(cx);
                app.update(cx, |a, cx| a.debug_select_channel("Ada", cx))
            });
            let sam_b = NET.get().map(|net| net.account("Sam"));
            if let (Some(net), Some(b)) = (NET.get(), sam_b.as_ref()) {
                net.set_profile(b, Some("Rooftop meetups, film cameras and bad puns."), Some("📷"), Some(picture(160, 160, 0xff9a8b, 0xff6a88, 0xfff1c1, false)));
                sam_aci = Some(guild_core::backend::Backend::me(b).0.clone());
            }
            let sam_c = match sam_b.clone() {
                Some(b) => rt
                    .spawn(async move { guild_core::Client::start(std::sync::Arc::new(b) as std::sync::Arc<dyn guild_core::Backend>, Default::default()).await })
                    .await
                    .ok(),
                None => None,
            };
            settle(cx, 300).await;
            if let Some(sam_c) = sam_c.clone() {
                let sam = sam_c.me();
                {
                    let (sam_c, me) = (sam_c.clone(), me.clone());
                    let r = rt
                        .spawn(async move {
                            let g = sam_c.open_dm(&me)?;
                            sam_c.send_text(&g, "hi! are you the one organising the rooftop meetup on Saturday?", None).await?;
                            sam_c.send_text(&g, "the sign-up sheet is here: https://example.org/rooftop-meetup", None).await?;
                            Ok::<_, guild_core::ClientError>(())
                        })
                        .await;
                    step("request", r);
                }
                settle(cx, 700).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("40-message-request-toast"), cx);
                let _ = cx.update_window(handle, |_, _, cx| {
                    app.update(cx, |a, cx| {
                        a.debug_clear_toasts(cx);
                        a.debug_select_channel("Sam", cx)
                    })
                });
                settle(cx, 200).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("40b-message-request"), cx);
                let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_answer_request(guild_core::RequestAnswer::Block, window, cx)));
                frames(handle, cx).await;
                let _ = capture(handle, shot("40c-block-confirm"), cx);
                let _ = cx.update_window(handle, |_, window, cx| {
                    use gpui_kit::component::WindowExt as _;
                    window.close_all_dialogs(cx);
                });
                {
                    let (you, sam) = (you.clone(), sam.clone());
                    let r = rt.spawn(async move { you.set_blocked(&sam, true).await }).await;
                    step("block", r);
                }
                settle(cx, 300).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("40d-blocked-chat"), cx);
                let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_user_settings(window, cx)));
                frames(handle, cx).await;
                let _ = capture(handle, shot("40e-blocked-list"), cx);
                let _ = cx.update_window(handle, |_, window, cx| {
                    use gpui_kit::component::WindowExt as _;
                    window.close_all_dialogs(cx);
                });
                {
                    let (you, sam) = (you.clone(), sam.clone());
                    let r = rt.spawn(async move { you.set_blocked(&sam, false).await }).await;
                    step("unblock", r);
                }
                settle(cx, 300).await;
                let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_chan_menu("Sam", point(px(210.), px(300.)), cx)));
                frames(handle, cx).await;
                let _ = capture(handle, shot("40f-dm-context-menu"), cx);
                // A request's Delete and the menu's Delete Chat ask core's
                // questions, as the phone does (guild_core::asks).
                let _ = cx.update_window(handle, |_, window, cx| {
                    app.update(cx, |a, cx| {
                        a.debug_close_menus(cx);
                        a.debug_answer_request(guild_core::RequestAnswer::Delete, window, cx)
                    })
                });
                frames(handle, cx).await;
                let _ = capture(handle, shot("40g-request-delete-confirm"), cx);
                let _ = cx.update_window(handle, |_, window, cx| {
                    use gpui_kit::component::WindowExt as _;
                    window.close_all_dialogs(cx);
                    app.update(cx, |a, cx| a.debug_delete_chat(window, cx))
                });
                frames(handle, cx).await;
                let _ = capture(handle, shot("40h-delete-chat-confirm"), cx);
                let _ = cx.update_window(handle, |_, window, cx| {
                    use gpui_kit::component::WindowExt as _;
                    window.close_all_dialogs(cx);
                });
                // Accept, then Sam reinstalls Signal: a new safety number.
                let _ = cx.update_window(handle, |_, window, cx| {
                    app.update(cx, |a, cx| {
                        a.debug_close_menus(cx);
                        a.debug_answer_request(guild_core::RequestAnswer::Accept, window, cx)
                    })
                });
                settle(cx, 300).await;
                // The first key we hear of is just recorded; the next one is a change.
                if let (Some(net), Some(b)) = (NET.get(), sam_b.as_ref()) {
                    net.new_identity(b);
                    settle(cx, 200).await;
                    net.new_identity(b);
                }
                settle(cx, 400).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("40g-safety-number-changed"), cx);
                let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_safety_number(window, cx)));
                settle(cx, 200).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("40h-safety-number"), cx);
            }
            let _ = cx.update_window(handle, |_, window, cx| {
                use gpui_kit::component::WindowExt as _;
                window.close_all_dialogs(cx);
                app.update(cx, |a, cx| {
                    a.select_server(sid.0.clone(), cx);
                    a.debug_select_channel("general", cx);
                })
            });
            frames(handle, cx).await;
            }

            // ------------------------------------------------- link previews
            if at("previews", "general", handle, &app, cx).await {
            let sky_att = cx.update_window(handle, |_, _, cx| app.read(cx).debug_attachment_of("view from the roof")).ok().flatten();
            {
                let (ada_c, you, ada) = (ada_c.clone(), you.clone(), ada.clone());
                let r = rt
                    .spawn(async move {
                        // The sender's app makes the preview (the mock titles it by host).
                        let notes = ada_c.send_text(&general, "notes from last time are up: https://example.org/night-owls/notes", None).await?;
                        // After them, however fast this goes.
                        let sent_at = notes + 1;
                        let url = "https://rooftop.example.org/events/night-owls";
                        you.apply(guild_core::BackendEvent::Message {
                            group: general,
                            author: ada,
                            sent_at,
                            body: format!("rooftop is booked! {url}"),
                            quote: None,
                            sticker: None,
                            attachments: vec![],
                            edit_of: None,
                            meta: guild_core::MessageMeta {
                                previews: vec![guild_core::LinkPreview {
                                    url: url.into(),
                                    title: "Night Owls on the Roof: Saturday, 9 PM".into(),
                                    description: "Telescopes, blankets and hot chocolate on the 14th floor terrace. Bring a layer; it gets windy after midnight.".into(),
                                    image: sky_att,
                                }],
                                ..Default::default()
                            },
                        })
                        .await;
                        Ok::<_, guild_core::ClientError>(())
                    })
                    .await;
                step("previews", r);
            }
            settle(cx, 400).await;
            frames(handle, cx).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("41-link-previews"), cx);
            // Posts with a video and with a GIF, in their cards
            // (app/card_video.rs).
            if let Some(linus) = VANILLA.get().cloned() {
                let dir = files.clone();
                let r = rt
                    .spawn(async move {
                        for gif in [false, true] {
                            guild_core::demo::clips::share_post(&linus, &general, gif, &dir).await.map_err(|e| guild_core::ClientError::Io(e.to_string()))?;
                        }
                        Ok::<_, guild_core::ClientError>(())
                    })
                    .await;
                step("card videos", r);
                let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_reduce_motion(Some(false), cx)));
                settle(cx, 1500).await;
                frames(handle, cx).await;
                settle(cx, 500).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("41b-card-videos"), cx);
                let _ = cx.update(|cx| crate::appearance::choose(crate::appearance::Choice::Theme(crate::theme::ThemeId::Light), cx));
                frames(handle, cx).await;
                let _ = capture(handle, shot("41b-card-videos-light"), cx);
                let _ = cx.update(|cx| crate::appearance::choose(crate::appearance::Choice::Theme(crate::theme::DEFAULT), cx));
                // Ours: the words have gone, and the video is on its way;
                // then one that couldn't go.
                if let Some(net) = NET.get() {
                    let (c, link) = (you.clone(), guild_core::demo::clips::post_link(false));
                    let was = net.set_upload_delay(std::time::Duration::from_secs(8));
                    let _ = rt.spawn(async move { c.start_text(&general, &format!("here it is {link}"), None).await }).await;
                    settle(cx, 3500).await;
                    frames(handle, cx).await;
                    let _ = capture(handle, shot("41c-card-video-sending"), cx);
                    net.set_upload_delay(was);
                    settle(cx, 6000).await;
                    net.fail_uploads(1);
                    let (c, link) = (you.clone(), guild_core::demo::clips::post_link(true));
                    let _ = rt.spawn(async move { c.start_text(&general, &link, None).await }).await;
                    settle(cx, 2000).await;
                    frames(handle, cx).await;
                    let _ = capture(handle, shot("41d-card-video-failed"), cx);
                    net.fail_uploads(0);
                }
                let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_reduce_motion(None, cx)));
            }
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_clear_toasts(cx)));
            }

            // ------------------------------------------- voice and GIF
            if at("voice-messages", "general", handle, &app, cx).await {
            let voice = files.join(guild_core::voice_note::FILE_NAME);
            voice_note(&voice, 4.2);
            {
                let (ada_c, you, grace, voice) = (ada_c.clone(), you.clone(), grace.clone(), voice.to_string_lossy().into_owned());
                let r = rt
                    .spawn(async move {
                        ada_c.send_voice(&general, &voice).await?;
                        let sent_at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
                        you.apply(guild_core::BackendEvent::Message {
                            group: general,
                            author: grace,
                            sent_at,
                            body: String::new(),
                            quote: None,
                            sticker: None,
                            attachments: vec![guild_core::Attachment {
                                id: "gif-demo".into(),
                                content_type: "video/mp4".into(),
                                file_name: Some("owl-dance.mp4".into()),
                                size: 900_000,
                                width: 480,
                                height: 270,
                                gif: true,
                                ..Default::default()
                            }],
                            edit_of: None,
                            meta: Default::default(),
                        })
                        .await;
                        Ok::<_, guild_core::ClientError>(())
                    })
                    .await;
                step("voice", r);
            }
            settle(cx, 800).await;
            frames(handle, cx).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("42-voice-and-gif"), cx);
            // Ada's playing, held paused 1.6 s in: its clock and line (on
            // Linux and Windows from core's WAV of it, made off the UI thread).
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_play_voice(1_600, cx)));
            settle(cx, 600).await;
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_voice_hold(1_600, cx)));
            frames(handle, cx).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("42e-voice-playing"), cx);
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_stop_voice_message(cx)));

            // Ours, played and viewed: "Played by …", "Viewed by …" (DESIGN.md,
            // Viewed receipts).
            {
                let (ada_c, grace_c, you, voice, once) = (ada_c.clone(), grace_c.clone(), you.clone(), voice.to_string_lossy().into_owned(), sky.to_string_lossy().into_owned());
                let r = rt
                    .spawn(async move {
                        let played = you.send_voice(&general, &voice).await?;
                        let seen = you.send_view_once(&general, &once).await?;
                        for (at, who) in [(played, vec![&ada_c, &grace_c]), (seen, vec![&ada_c])] {
                            let r = guild_core::MessageRef { group: general, author: you.me(), sent_at: at };
                            for c in who {
                                for _ in 0..100 {
                                    if c.messages(&general, 50, None).iter().any(|m| m.sent_at == at) {
                                        break;
                                    }
                                    tokio::time::sleep(Duration::from_millis(20)).await;
                                }
                                c.viewed(&r);
                            }
                        }
                        Ok::<_, guild_core::ClientError>(())
                    })
                    .await;
                step("viewed", r);
            }
            settle(cx, 600).await;
            frames(handle, cx).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("42a-played-and-viewed"), cx);
            }

            // Recording one here (app/voice_rec.rs), with the demo's made-up
            // recorder, never the microphone: the bar with its timer and
            // meter, the review, then the message as it went.
            if at("recording", "general", handle, &app, cx).await {
            let _ = cx.update_window(handle, |_, _, cx| {
                app.update(cx, |a, cx| {
                    a.debug_clear_toasts(cx);
                    a.debug_voice_record(false, cx);
                    a.debug_voice_skip(7_300, cx);
                })
            });
            frames(handle, cx).await;
            let _ = capture(handle, shot("42b-voice-recording"), cx);
            let _ = cx.update_window(handle, |_, _, cx| {
                app.update(cx, |a, cx| {
                    a.debug_clear_toasts(cx);
                    a.debug_voice_stop(false, cx);
                })
            });
            frames(handle, cx).await;
            let _ = capture(handle, shot("42c-voice-review"), cx);
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_voice_send(false, cx)));
            settle(cx, 800).await;
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_clear_toasts(cx)));
            frames(handle, cx).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("42d-voice-sent"), cx);
            }

            // ----------------------------------------------------- timeouts
            if at("timeout", "general", handle, &app, cx).await {
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_member_menu("Grace", cx)));
            frames(handle, cx).await;
            // Core's optional reason beside the lengths, typed in.
            let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_timeout_reason("posting spoilers", window, cx)));
            frames(handle, cx).await;
            let _ = capture(handle, shot("43-member-menu-timeout"), cx);
            {
                let (you, sid, grace) = (you.clone(), sid.clone(), grace.clone());
                let until = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0) + 3_600_000;
                let r = rt.spawn(async move { you.timeout_with_reason(&sid, &grace, Some(until), "posting spoilers").await }).await;
                step("timeout", r);
            }
            settle(cx, 300).await;
            let _ = cx.update_window(handle, |_, _, cx| {
                app.update(cx, |a, cx| {
                    a.debug_close_menus(cx);
                    a.debug_select_member("Grace", cx)
                })
            });
            frames(handle, cx).await;
            let _ = capture(handle, shot("43b-member-timed-out"), cx);
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.clear_member_selection_notify(cx)));
            {
                let (you, sid, grace) = (you.clone(), sid.clone(), grace.clone());
                let r = rt.spawn(async move { you.timeout_member(&sid, &grace, None).await }).await;
                step("remove timeout", r);
            }
            settle(cx, 300).await;
            }

            // ----------------------------------------------------- slowmode
            let general_cid = cx.update_window(handle, |_, _, cx| app.read(cx).debug_channel_id("general")).ok().flatten().unwrap_or_default();
            if at("slowmode", "general", handle, &app, cx).await {
            {
                let (you, sid, cid) = (you.clone(), sid.clone(), guild_core::ChannelId(general_cid.clone()));
                let r = rt.spawn(async move { you.edit_channel(&sid, &cid, guild_core::client::ChannelEdit { slowmode: Some(30), ..Default::default() }).await }).await;
                step("slowmode", r);
            }
            settle(cx, 300).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("44-slowmode-exempt"), cx);
            let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| crate::forms::open_channel_settings(cx.entity(), a, general_cid.clone(), window, cx)));
            frames(handle, cx).await;
            let _ = capture(handle, shot("44a-channel-settings-slowmode"), cx);
            let _ = cx.update_window(handle, |_, window, cx| {
                use gpui_kit::component::WindowExt as _;
                window.close_all_dialogs(cx);
            });
            }

            // ------------------------------------------------------- events
            if at("events", "general", handle, &app, cx).await {
            {
                let (you, ada_c, sid, cid) = (you.clone(), ada_c.clone(), sid.clone(), guild_core::ChannelId(general_cid.clone()));
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
                let hour = 3_600_000;
                let r = rt
                    .spawn(async move {
                        use guild_core::client::EventSpec;
                        let live = you
                            .create_event(&sid, EventSpec {
                                name: "Late-night co-working".into(),
                                description: "Cameras off, lo-fi on. Drop in for an hour or stay till sunrise.".into(),
                                start: now - 10 * 60_000,
                                end: Some(now + 2 * hour),
                                channel: Some(cid.clone()),
                                location: None,
                            })
                            .await?;
                        you.set_interested(&sid, &live, true).await?;
                        let movie = you
                            .create_event(&sid, EventSpec {
                                name: "Movie night: Blade Runner".into(),
                                description: "We sync-start at 10. Popcorn optional, replicants welcome.".into(),
                                start: (now / hour + 26) * hour,
                                end: Some((now / hour + 28) * hour),
                                channel: Some(cid.clone()),
                                location: None,
                            })
                            .await?;
                        // Ada's app needs the new event before she can be interested.
                        tokio::time::sleep(Duration::from_millis(400)).await;
                        ada_c.set_interested(&sid, &movie, true).await?;
                        // Two apps editing at once race (core rejects one).
                        tokio::time::sleep(Duration::from_millis(400)).await;
                        you.set_interested(&sid, &movie, true).await?;
                        you.create_event(&sid, EventSpec {
                            name: "Rooftop meetup".into(),
                            description: "Telescopes and hot chocolate. Bring a layer.".into(),
                            start: (now / hour + 74) * hour,
                            end: None,
                            channel: None,
                            location: Some("14th floor terrace, 200 Night St".into()),
                        })
                        .await?;
                        let swap = you
                            .create_event(&sid, EventSpec { name: "Board game swap".into(), description: String::new(), start: (now / hour + 50) * hour, end: None, channel: None, location: Some("The library".into()) })
                            .await?;
                        you.cancel_event(&sid, &swap, false).await
                    })
                    .await;
                step("events", r);
            }
            settle(cx, 600).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("45-events-row-and-live-banner"), cx);
            let _ = cx.update_window(handle, |_, window, cx| {
                app.update(cx, |a, cx| {
                    a.debug_clear_toasts(cx);
                    a.debug_open_events(window, cx)
                })
            });
            frames(handle, cx).await;
            let _ = capture(handle, shot("45b-events-list"), cx);
            let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_event_form(window, cx)));
            frames(handle, cx).await;
            let _ = capture(handle, shot("45c-create-event-form"), cx);
            let _ = cx.update_window(handle, |_, window, cx| {
                use gpui_kit::component::WindowExt as _;
                window.close_all_dialogs(cx);
            });
            }

            // ------------------------------------------------------ threads
            if at("threads", "general", handle, &app, cx).await {
            {
                let you = you.clone();
                let r = rt.spawn(async move { you.send_text(&general, "picnic on the hill saturday, if the clouds hold off?", None).await.map(|_| ()) }).await;
                step("thread root", r);
            }
            settle(cx, 300).await;
            // It's in core; the chat shows it a moment later, or several on
            // a busy computer.
            let mut root = None;
            for _ in 0..50 {
                root = cx.update_window(handle, |_, _, cx| app.read(cx).debug_ref_containing("picnic on the hill")).ok().flatten();
                if root.is_some() {
                    break;
                }
                settle(cx, 100).await;
            }
            let mut thread_id = None;
            if let Some(root) = root {
                let (you, ada_c, grace_c, sid) = (you.clone(), ada_c.clone(), grace_c.clone(), sid.clone());
                let r = rt
                    .spawn(async move {
                        let id = you.create_thread(&root, "Saturday picnic").await?;
                        tokio::time::sleep(Duration::from_millis(200)).await;
                        ada_c.send_in_thread(&sid, &id, "I'm in. I'll bring the big thermos ☕", None).await?;
                        grace_c.send_in_thread(&sid, &id, "count me in, I can do sandwiches", None).await?;
                        ada_c.send_in_thread(&sid, &id, "bring a blanket, the grass will be damp", None).await?;
                        Ok::<_, guild_core::ClientError>(id)
                    })
                    .await;
                match r {
                    Ok(Ok(id)) => thread_id = Some(id),
                    other => tracing::error!("shot step threads failed: {other:?}"),
                }
            }
            settle(cx, 500).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("46-thread-chip"), cx);
            if let Some(id) = thread_id.clone() {
                let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_open_thread(&id, window, cx)));
                settle(cx, 200).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("46b-thread-panel"), cx);
                // And beside a wallpaper: tints of it.
                chat_style::beside(handle, &you, &sid, [shot("46w-thread-wallpaper"), shot("46w-thread-wallpaper-cards")], cx).await;
                // A picture pasted into the thread's composer waits there.
                let _ = cx.update_window(handle, |_, _, cx| {
                    app.update(cx, |a, cx| {
                        a.debug_clear_toasts(cx);
                        a.debug_paste(&pasted_picture(), true, cx)
                    })
                });
                frames(handle, cx).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("46ba-thread-pasted-picture"), cx);
                let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_unstage(true, cx)));
                // A reply in the thread that couldn't send: it stays there,
                // with Retry and Delete (deleted after, as it was).
                if let Some(net) = NET.get() {
                    net.fail_sends(&you.me(), 1);
                    let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_send_in_thread("I'll bring the blanket", window, cx)));
                    settle(cx, 400).await;
                    frames(handle, cx).await;
                    let _ = capture(handle, shot("46bb-thread-reply-failed"), cx);
                    for (at, _) in you.sending(&general) {
                        let _ = you.discard_send(&general, at);
                    }
                    frames(handle, cx).await;
                }
                let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_threads_list(cx)));
                frames(handle, cx).await;
                let _ = capture(handle, shot("46c-threads-list"), cx);
                let _ = cx.update_window(handle, |_, window, cx| {
                    app.update(cx, |a, cx| {
                        a.debug_close_menus(cx);
                        a.debug_prompt_thread("notes from last time", window, cx)
                    })
                });
                frames(handle, cx).await;
                let _ = capture(handle, shot("46d-create-thread-prompt"), cx);
                let _ = cx.update_window(handle, |_, window, cx| {
                    use gpui_kit::component::WindowExt as _;
                    window.close_all_dialogs(cx);
                });
                {
                    let (you, sid, id) = (you.clone(), sid.clone(), id.clone());
                    let r = rt.spawn(async move { you.edit_thread(&sid, &id, None, Some(true)).await }).await;
                    step("archive thread", r);
                }
                settle(cx, 300).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("46e-thread-archived"), cx);
                let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_close_thread(cx)));
            }
            }

            // ------------------------------------------------------- forums
            if at("forum", "general", handle, &app, cx).await {
            let forum = {
                let (you, ada_c, grace_c, sid) = (you.clone(), ada_c.clone(), grace_c.clone(), sid.clone());
                rt.spawn(async move {
                    let cid = you
                        .create_channel_opt_in(&sid, "help-desk", None, guild_core::ChannelKind::Text, guild_core::Visibility::Everyone, false)
                        .await?;
                    let tags: Vec<String> = ["Question", "Bug", "Idea", "Solved"].iter().map(|s| s.to_string()).collect();
                    you.edit_channel(&sid, &cid, guild_core::client::ChannelEdit { topic: Some("Ask anything. One post per question.".into()), forum: Some(true), tags: Some(tags), ..Default::default() }).await?;
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    let g = you.channels(&sid.0).categories.iter().flat_map(|c| c.channels.iter()).find(|c| c.name == "help-desk").and_then(|c| guild_core::client::group_id(&c.group).ok());
                    let Some(g) = g else { return Ok::<_, guild_core::ClientError>(None) };
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    let t = |s: &str| vec![s.to_string()];
                    ada_c.create_post(&g, "Stickers don't show on my phone", "I added the owl pack on desktop but Signal on my phone shows a blank square. Am I missing a step?", &t("Bug")).await?;
                    // One manifest edit at a time: posts from several apps at
                    // once can race (core rejects the later one).
                    tokio::time::sleep(Duration::from_millis(400)).await;
                    let id = grace_c.create_post(&g, "How do opt-in channels work?", "If I follow #night-shift, does everyone see that I joined the Signal group?", &t("Question")).await?;
                    you.create_post(&g, "Idea: a weekly stargazing thread", "Same time every Friday, whoever's up posts what they can see.", &t("Idea")).await?;
                    // Ada's app needs Grace's post before she can reply in it.
                    tokio::time::sleep(Duration::from_millis(400)).await;
                    ada_c.send_in_thread(&sid, &id, "Yes: following adds you to the channel's Signal group, so its members see you join.", None).await?;
                    grace_c.send_in_thread(&sid, &id, "makes sense, thanks!", None).await?;
                    Ok(Some((cid, id)))
                })
                .await
            };
            settle(cx, 600).await;
            match forum {
                Ok(Ok(Some((forum_cid, post)))) => {
                    let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_select_channel("help-desk", cx)));
                    settle(cx, 200).await;
                    frames(handle, cx).await;
                    let _ = capture(handle, shot("48-forum-posts"), cx);
                    chat_style::beside(handle, &you, &sid, [shot("48w-forum-wallpaper"), shot("48w-forum-wallpaper-cards")], cx).await;
                    let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_forum_filter(Some("Question"), cx)));
                    frames(handle, cx).await;
                    let _ = capture(handle, shot("48b-forum-tag-filter"), cx);
                    let _ = cx.update_window(handle, |_, window, cx| {
                        app.update(cx, |a, cx| {
                            a.debug_forum_filter(None, cx);
                            a.debug_new_post(window, cx)
                        })
                    });
                    frames(handle, cx).await;
                    let _ = capture(handle, shot("48c-new-post-form"), cx);
                    let _ = cx.update_window(handle, |_, window, cx| {
                        use gpui_kit::component::WindowExt as _;
                        window.close_all_dialogs(cx);
                        app.update(cx, |a, cx| a.debug_open_thread(&post, window, cx))
                    });
                    settle(cx, 200).await;
                    frames(handle, cx).await;
                    let _ = capture(handle, shot("48d-forum-post-open"), cx);
                    let _ = cx.update_window(handle, |_, window, cx| {
                        app.update(cx, |a, cx| {
                            a.debug_close_thread(cx);
                            crate::forms::open_channel_settings(cx.entity(), a, forum_cid.0.clone(), window, cx)
                        })
                    });
                    frames(handle, cx).await;
                    let _ = capture(handle, shot("48e-forum-settings-tags"), cx);
                    let _ = cx.update_window(handle, |_, window, cx| {
                        use gpui_kit::component::WindowExt as _;
                        window.close_all_dialogs(cx);
                    });
                    // A new post that couldn't send: in the list at once,
                    // with Retry and Delete; opened, its message with the
                    // same, and replies waiting. Deleted after, thread and all.
                    let help = you.channels(&sid.0).categories.iter().flat_map(|c| c.channels.iter()).find(|c| c.name == "help-desk").and_then(|c| guild_core::client::group_id(&c.group).ok());
                    if let (Some(net), Some(g)) = (NET.get(), help) {
                        net.trouble_sends(&you.me(), &[(Duration::from_millis(300), true)]);
                        let c = you.clone();
                        let made = rt.spawn(async move { c.start_post(&g, "Owl cam for the roof?", "Something to watch on cloudy nights.", &["Idea".to_string()]).await }).await;
                        settle(cx, 700).await;
                        frames(handle, cx).await;
                        let _ = capture(handle, shot("48f-forum-post-failed"), cx);
                        if let Ok(Ok(id)) = made {
                            let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_open_thread(&id, window, cx)));
                            settle(cx, 200).await;
                            frames(handle, cx).await;
                            let _ = capture(handle, shot("48g-forum-post-failed-open"), cx);
                            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_close_thread(cx)));
                        }
                        for (at, _) in you.sending(&g) {
                            let _ = you.discard_send(&g, at);
                        }
                    }
                    let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_select_channel("general", cx)));
                }
                other => tracing::error!("shot step forum failed: {other:?}"),
            }
            }

            // ------------------------------------------ AutoMod and rules
            if at("automod", "general", handle, &app, cx).await {
            {
                let (you, grace, sid) = (you.clone(), grace.clone(), sid.clone());
                let r = rt
                    .spawn(async move {
                        you.set_automod(&sid, vec!["crypto*".into(), "free nitro".into(), "spoilers".into()], Default::default()).await?;
                        you.set_rules(
                            &sid,
                            vec![
                                "Be kind. No harassment, hate speech or slurs.".into(),
                                "Keep it safe for work outside #night-shift.".into(),
                                "No spam, scams or self-promotion.".into(),
                                "Spoilers go in ||spoiler tags||.".into(),
                            ],
                        )
                        .await?;
                        // From Signal's own app, which doesn't filter: it arrives flagged.
                        let sent_at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
                        you.apply(guild_core::BackendEvent::Message {
                            group: general,
                            author: grace,
                            sent_at,
                            body: "FREE NITRO for the first 100 owls, just log in at owl-gifts.example".into(),
                            quote: None,
                            sticker: None,
                            attachments: vec![],
                            edit_of: None,
                            meta: Default::default(),
                        })
                        .await;
                        Ok::<_, guild_core::ClientError>(())
                    })
                    .await;
                step("automod", r);
            }
            settle(cx, 400).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("49-automod-flagged-message"), cx);
            let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| crate::settings::open(cx.entity(), a, Some(crate::settings::Tab::AutoMod), window, cx)));
            frames(handle, cx).await;
            let _ = capture(handle, shot("49a-automod-settings"), cx);
            let _ = cx.update_window(handle, |_, window, cx| {
                use gpui_kit::component::WindowExt as _;
                window.close_all_dialogs(cx);
                app.update(cx, |a, cx| crate::settings::open(cx.entity(), a, Some(crate::settings::Tab::Rules), window, cx))
            });
            frames(handle, cx).await;
            let _ = capture(handle, shot("50-rules-settings"), cx);
            let _ = cx.update_window(handle, |_, window, cx| {
                use gpui_kit::component::WindowExt as _;
                window.close_all_dialogs(cx);
            });
            }

            // ------------------------------------------------- invite links
            if at("invites", "general", handle, &app, cx).await {
            {
                let (you, sid) = (you.clone(), sid.clone());
                let r = rt.spawn(async move { you.set_invites(&sid, guild_core::InviteMode::Approval).await }).await;
                step("invites", r);
            }
            // The planner turns the Signal link on a moment later.
            let mut url = None;
            for _ in 0..30 {
                settle(cx, 150).await;
                url = cx.update_window(handle, |_, _, cx| app.read(cx).invite_state().1).ok().flatten();
                if url.is_some() {
                    break;
                }
            }
            let _ = cx.update_window(handle, |_, window, cx| {
                app.update(cx, |a, cx| {
                    a.debug_clear_toasts(cx);
                    crate::forms::open_invite(cx.entity(), a, window, cx)
                })
            });
            settle(cx, 200).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("51-invite-people-link"), cx);
            let _ = cx.update_window(handle, |_, window, cx| {
                use gpui_kit::component::WindowExt as _;
                window.close_all_dialogs(cx);
            });
            // Zoe asks to join through it.
            if let (Some(url), Some(net)) = (url.clone(), NET.get()) {
                let zoe_b = net.account("Zoe");
                let r = rt
                    .spawn(async move {
                        let zoe = guild_core::Client::start(std::sync::Arc::new(zoe_b) as std::sync::Arc<dyn guild_core::Backend>, Default::default()).await;
                        zoe.join_by_link(&url).await
                    })
                    .await;
                step("zoe asks", r.map(|r| r.map(|_| ())));
                settle(cx, 500).await;
                let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_server_menu(cx)));
                frames(handle, cx).await;
                let _ = capture(handle, shot("51b-join-request-menu"), cx);
                let _ = cx.update_window(handle, |_, window, cx| {
                    app.update(cx, |a, cx| {
                        a.debug_close_menus(cx);
                        crate::settings::open(cx.entity(), a, Some(crate::settings::Tab::Requests), window, cx)
                    })
                });
                frames(handle, cx).await;
                let _ = capture(handle, shot("51c-join-requests"), cx);
                let _ = cx.update_window(handle, |_, window, cx| {
                    use gpui_kit::component::WindowExt as _;
                    window.close_all_dialogs(cx);
                });
                // Turned down, so later shots don't carry the badge.
                let who = cx.update_window(handle, |_, _, cx| app.read(cx).client.join_requests(&sid.0)).unwrap_or_default();
                for w in who {
                    let (you, sid) = (you.clone(), sid.clone());
                    let r = rt.spawn(async move { you.deny_join(&sid, &guild_core::Aci(w.aci)).await }).await;
                    step("turn down", r);
                }
                settle(cx, 300).await;
            }
            }
            // Ada's other server, joined by link from our side.
            if at("joining", "general", handle, &app, cx).await {
            let star_url = {
                let ada_c = ada_c.clone();
                let grace = grace.clone();
                rt.spawn(async move {
                    let s2 = ada_c.create_server("Stargazers", Some("🔭")).await?;
                    ada_c.edit_server(&s2, None, Some("Telescopes, long exposures and too much coffee.".into()), None).await?;
                    ada_c.invite(&s2, &grace, true).await?;
                    ada_c.set_invites(&s2, guild_core::InviteMode::Approval).await?;
                    // Some history from before we join.
                    let first = ada_c.channels(&s2.0).categories.iter().flat_map(|c| c.channels.iter()).find(|c| c.kind == "text").map(|c| c.group.clone());
                    if let Some(g) = first.as_deref().and_then(|g| guild_core::client::group_id(g).ok()) {
                        ada_c.send_text(&g, "first light! caught the Orion nebula at 3am 🌌", None).await?;
                        ada_c.send_text(&g, "exposure settings for anyone with a DSLR: 25s, f/2.8, ISO 3200", None).await?;
                    }
                    for _ in 0..40 {
                        if let Some(u) = ada_c.channels(&s2.0).invite_link {
                            return Ok(Some((s2, u)));
                        }
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                    Ok::<_, guild_core::ClientError>(None)
                })
                .await
            };
            match star_url {
                Ok(Ok(Some((s2, u)))) => {
                    star_sid = Some(s2.clone());
                    let form = cx.update_window(handle, |_, window, cx| crate::invites::open_join(app.clone(), Some(u), window, cx)).ok();
                    settle(cx, 400).await;
                    frames(handle, cx).await;
                    let _ = capture(handle, shot("52-join-server-preview"), cx);
                    if let Some(form) = form {
                        let _ = cx.update_window(handle, |_, _, cx| form.update(cx, |f, cx| f.join(cx)));
                    }
                    settle(cx, 400).await;
                    frames(handle, cx).await;
                    let _ = capture(handle, shot("52b-join-server-asked"), cx);
                    let _ = cx.update_window(handle, |_, window, cx| {
                        use gpui_kit::component::WindowExt as _;
                        window.close_all_dialogs(cx);
                    });
                    // Ada lets us in; her client shares the channel's history.
                    let ada_keep = ada_c.clone();
                    let (ada_c, me, s2b) = (ada_c.clone(), me.clone(), s2.clone());
                    let r = rt
                        .spawn(async move {
                            ada_c.approve_join(&s2b, &me, true).await?;
                            tokio::time::sleep(Duration::from_millis(1500)).await;
                            let first = ada_c.channels(&s2b.0).categories.iter().flat_map(|c| c.channels.iter()).find(|c| c.kind == "text").map(|c| c.group.clone());
                            if let Some(g) = first.as_deref().and_then(|g| guild_core::client::group_id(g).ok()) {
                                ada_c.send_text(&g, "welcome aboard! skies are clear tonight", None).await?;
                            }
                            Ok::<_, guild_core::ClientError>(first)
                        })
                        .await;
                    settle(cx, 600).await;
                    match r {
                        Ok(Ok(Some(g))) => {
                            let _ = cx.update_window(handle, |_, _, cx| {
                                app.update(cx, |a, cx| {
                                    a.select_server(s2.0.clone(), cx);
                                    a.debug_select_channel_group(&g, cx)
                                })
                            });
                            settle(cx, 300).await;
                            frames(handle, cx).await;
                            let _ = capture(handle, shot("52c-shared-history"), cx);
                            // Ada asks new members a required question: the
                            // flow is offered, and posting waits for it.
                            let (ada2, s2c) = (ada_keep.clone(), s2.clone());
                            let r = rt
                                .spawn(async move {
                                    use guild_core::{OnboardingOption as O, OnboardingQuestion as Q};
                                    let photo = ada2.create_role(&s2c, "Astrophotographer", 0x5865F2, guild_core::Permissions::NONE, false).await?;
                                    let visual = ada2.create_role(&s2c, "Visual Observer", 0x57F287, guild_core::Permissions::NONE, false).await?;
                                    let o = |label: &str, emoji: &str, desc: &str, roles: Vec<guild_core::RoleId>| O { label: label.into(), emoji: Some(emoji.into()), description: desc.into(), roles, ..Default::default() };
                                    let qs = vec![
                                        Q {
                                            title: "How do you look at the sky?".into(),
                                            multiple: true,
                                            required: true,
                                            options: vec![
                                                o("Through a camera", "📷", "Long exposures, stacking, editing", vec![photo]),
                                                o("Through an eyepiece", "🔭", "Telescopes and binoculars", vec![visual]),
                                                o("Just looking up", "🌌", "No gear needed", vec![]),
                                            ],
                                            ..Default::default()
                                        },
                                        Q {
                                            title: "Where are you observing from?".into(),
                                            options: vec![o("A city", "🏙️", "", vec![]), o("Somewhere dark", "🌑", "", vec![])],
                                            ..Default::default()
                                        },
                                    ];
                                    ada2.set_onboarding(&s2c, qs).await
                                })
                                .await;
                            step("stargazers onboarding", r);
                            settle(cx, 800).await;
                            // Coming back to the server offers the questions.
                            let _ = cx.update_window(handle, |_, _, cx| {
                                app.update(cx, |a, cx| {
                                    a.select_server(sid.0.clone(), cx);
                                    a.select_server(s2.0.clone(), cx);
                                    a.debug_select_channel_group(&g, cx)
                                })
                            });
                            frames(handle, cx).await;
                            frames(handle, cx).await;
                            let _ = capture(handle, shot("62c-onboarding-offer"), cx);
                            let _ = cx.update_window(handle, |_, window, cx| {
                                use gpui_kit::component::WindowExt as _;
                                window.close_all_dialogs(cx);
                            });
                            frames(handle, cx).await;
                            let _ = capture(handle, shot("62d-onboarding-gate"), cx);
                        }
                        other => tracing::error!("shot step shared history failed: {other:?}"),
                    }
                    let _ = cx.update_window(handle, |_, _, cx| {
                        app.update(cx, |a, cx| {
                            a.select_server(sid.0.clone(), cx);
                            a.debug_select_channel("general", cx)
                        })
                    });
                    settle(cx, 200).await;
                }
                other => tracing::error!("shot step join link failed: {other:?}"),
            }
            }

            // ------------------------------------- channel permission overrides
            if at("channel-permissions", "general", handle, &app, cx).await {
            let ann_cid = cx.update_window(handle, |_, _, cx| app.read(cx).debug_channel_id("announcements")).ok().flatten();
            if let Some(ann) = ann_cid.clone() {
                let (you, sid, grace, role) = (you.clone(), sid.clone(), grace.clone(), night_role.clone());
                let cid = guild_core::ChannelId(ann.clone());
                let r = rt
                    .spawn(async move {
                        use guild_core::{OverrideTarget, Permissions};
                        you.set_channel_override(&sid, &cid, OverrideTarget::Everyone, Permissions::NONE, Permissions::ADD_REACTIONS).await?;
                        if let Some(role) = role {
                            you.set_channel_override(&sid, &cid, OverrideTarget::Role(guild_core::RoleId(role)), Permissions::ADD_REACTIONS, Permissions::NONE).await?;
                        }
                        you.set_channel_override(&sid, &cid, OverrideTarget::Member(grace), Permissions::SEND_MESSAGES, Permissions::NONE).await
                    })
                    .await;
                step("overrides", r);
                settle(cx, 300).await;
                let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| crate::forms::open_channel_settings_page(cx.entity(), a, ann.clone(), true, window, cx)));
                frames(handle, cx).await;
                let _ = capture(handle, shot("53-channel-permissions"), cx);
                let _ = cx.update_window(handle, |_, window, cx| {
                    use gpui_kit::component::WindowExt as _;
                    window.close_all_dialogs(cx);
                });
            }
            }

            // ------------------------------------------- @role and @everyone
            if at("role-mention", "general", handle, &app, cx).await {
            if let Some(role) = night_role.clone() {
                let (you, ada_c, sid) = (you.clone(), ada_c.clone(), sid.clone());
                let r = rt
                    .spawn(async move {
                        let edit = guild_core::client::RoleEdit { mentionable: Some(true), ..Default::default() };
                        you.edit_role(&sid, &guild_core::RoleId(role), edit).await?;
                        let _ = ada_c.agree_to_rules(&sid).await;
                        tokio::time::sleep(Duration::from_millis(300)).await;
                        ada_c.send_text(&general, "@Night Shift anyone up for a 2am snack run? 🥟", None).await?;
                        you.send_text(&general, "@everyone the roof is open tonight, bring a layer", None).await?;
                        Ok::<_, guild_core::ClientError>(())
                    })
                    .await;
                step("group mentions", r);
                settle(cx, 400).await;
                let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_clear_toasts(cx)));
                frames(handle, cx).await;
                let _ = capture(handle, shot("54a-role-mentions"), cx);
                let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_composer_text("@", window, cx)));
                frames(handle, cx).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("54-role-mentions-autocomplete"), cx);
                let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.composer_clear(window, cx)));
                let rid = night_role.clone().unwrap_or_default();
                let _ = cx.update_window(handle, |_, window, cx| {
                    app.update(cx, |a, cx| {
                        a.debug_close_menus(cx);
                        crate::forms::open_edit_role(cx.entity(), a, rid.clone(), window, cx)
                    })
                });
                frames(handle, cx).await;
                let _ = capture(handle, shot("54b-role-mentionable"), cx);
                let _ = cx.update_window(handle, |_, window, cx| {
                    use gpui_kit::component::WindowExt as _;
                    window.close_all_dialogs(cx);
                });
            }
            }

            // ---------------------------------------------- server template
            if at("template", "general", handle, &app, cx).await {
            let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| crate::settings::open(cx.entity(), a, Some(crate::settings::Tab::Template), window, cx)));
            frames(handle, cx).await;
            let _ = capture(handle, shot("55-server-template"), cx);
            let _ = cx.update_window(handle, |_, window, cx| {
                use gpui_kit::component::WindowExt as _;
                window.close_all_dialogs(cx);
            });
            template_json = you.export_template(&sid).ok();
            }

            // ------------------------------------------------ animated emoji
            if at("animated-emoji", "general", handle, &app, cx).await {
            {
                let star = apng_star(96, 8);
                let (star_p, gif_p) = (files.join("sparkle.apng"), files.join("party.gif"));
                let _ = std::fs::write(&star_p, &star);
                let _ = std::fs::write(&gif_p, b"GIF89a");
                let (app2, sid2) = (app.clone(), sid.clone());
                let _ = cx.update_window(handle, |_, window, cx| crate::forms::open_emoji_dialog(app2, sid2, vec![star_p.clone(), gif_p.clone()], window, cx));
                frames(handle, cx).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("56-emoji-upload-animated"), cx);
                let _ = cx.update_window(handle, |_, window, cx| {
                    use gpui_kit::component::WindowExt as _;
                    window.close_all_dialogs(cx);
                });
                let (you, sid) = (you.clone(), sid.clone());
                let r = rt
                    .spawn(async move {
                        you.upload_emoji(&sid, vec![guild_core::client::NewEmoji { name: "sparkle".into(), image: star, fallback: "✨".into() }]).await?;
                        tokio::time::sleep(Duration::from_millis(300)).await;
                        you.send_text(&general, "meteor shower peaks at 2am :sparkle: :sparkle:", None).await.map(|_| ())
                    })
                    .await;
                step("animated emoji", r);
                settle(cx, 500).await;
                let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| crate::settings::open(cx.entity(), a, Some(crate::settings::Tab::Emoji), window, cx)));
                frames(handle, cx).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("56b-emoji-animated-settings"), cx);
                let _ = cx.update_window(handle, |_, window, cx| {
                    use gpui_kit::component::WindowExt as _;
                    window.close_all_dialogs(cx);
                });
            }
            }

            // ------------------------------------------- presence and profiles
            if at("presence", "general", handle, &app, cx).await {
            {
                use guild_core::presence::PresenceState;
                let (you, ada_c, grace_c) = (you.clone(), ada_c.clone(), grace_c.clone());
                let r = rt
                    .spawn(async move {
                        ada_c.set_share_presence(true).await;
                        ada_c.set_presence(PresenceState::Idle).await;
                        ada_c.set_custom_status(Some("reading group at 10".into()), Some("📚".into()), None).await;
                        grace_c.set_share_presence(true).await;
                        grace_c.set_presence(PresenceState::Offline).await;
                        you.set_share_presence(true).await;
                        you.set_presence(PresenceState::Online).await;
                        you.set_custom_status(Some("watching the meteor shower".into()), Some("🔭".into()), None).await;
                        Ok::<_, guild_core::ClientError>(())
                    })
                    .await;
                step("presence", r);
                settle(cx, 600).await;
                let _ = cx.update_window(handle, |_, _, cx| {
                    app.update(cx, |a, cx| {
                        a.debug_clear_toasts(cx);
                        a.debug_close_menus(cx);
                        a.debug_select_channel("general", cx)
                    })
                });
                frames(handle, cx).await;
                let _ = capture(handle, shot("57-presence-members"), cx);
                let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_status_menu(true, cx)));
                frames(handle, cx).await;
                let _ = capture(handle, shot("57b-status-picker"), cx);
                let _ = cx.update_window(handle, |_, window, cx| {
                    app.update(cx, |a, cx| {
                        a.debug_status_menu(false, cx);
                        a.debug_custom_status(window, cx)
                    })
                });
                frames(handle, cx).await;
                let _ = capture(handle, shot("57c-custom-status"), cx);
                let _ = cx.update_window(handle, |_, window, cx| {
                    use gpui_kit::component::WindowExt as _;
                    window.close_all_dialogs(cx);
                    app.update(cx, |a, cx| a.debug_card_at("Ada", point(px(420.), px(180.)), cx))
                });
                settle(cx, 300).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("57d-profile-card-server"), cx);
                let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_close_card(cx)));
            }
            }
            // -------------------------------------------------- media channel
            if at("media", "general", handle, &app, cx).await {
            {
                let (you2, ada2, sid2, sky2, dawn2) = (you.clone(), ada_c.clone(), sid.clone(), sky.clone(), dawn.clone());
                let r = rt
                    .spawn(async move {
                        use guild_core::client::ChannelEdit;
                        let cid = you2.create_channel(&sid2, "astro-shots", None, guild_core::ChannelKind::Text, guild_core::Visibility::Everyone).await?;
                        you2.edit_channel(&sid2, &cid, ChannelEdit { media: Some(true), tags: Some(vec!["Moon".into(), "Deep sky".into(), "Gear".into()]), topic: Some("Your best frames from the night.".into()), ..Default::default() }).await?;
                        let g = you2.manifest(&sid2).and_then(|m| m.channel(&cid).map(|c| c.group.id)).ok_or(guild_core::ClientError::Invalid("no channel".into()))?;
                        for _ in 0..40 {
                            if ada2.channels(sid2.as_str()).categories.iter().flat_map(|c| c.channels.iter()).any(|c| c.id == cid.0 && c.kind == "media" && c.joined) {
                                break;
                            }
                            tokio::time::sleep(Duration::from_millis(100)).await;
                        }
                        ada2.create_media_post(&g, "Orion over the ridge", "25s at f/2.8, ISO 3200", &["Deep sky".into()], &sky2.to_string_lossy()).await?;
                        you2.create_media_post(&g, "Moonrise from the roof", "", &["Moon".into()], &dawn2.to_string_lossy()).await?;
                        Ok::<_, guild_core::ClientError>(())
                    })
                    .await;
                step("media channel", r);
                settle(cx, 600).await;
                let _ = cx.update_window(handle, |_, _, cx| {
                    app.update(cx, |a, cx| {
                        a.debug_clear_toasts(cx);
                        a.debug_select_channel("astro-shots", cx)
                    })
                });
                frames(handle, cx).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("59-media-channel"), cx);
                let sky3 = sky.clone();
                let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_new_media_post(sky3, window, cx)));
                frames(handle, cx).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("59b-media-new-post"), cx);
                let _ = cx.update_window(handle, |_, window, cx| {
                    use gpui_kit::component::WindowExt as _;
                    window.close_all_dialogs(cx);
                });
                // A new media post whose upload stops: in the grid at once,
                // then Couldn't send with Retry and Delete over its cover;
                // opened, its picture the same, and replies waiting.
                let astro = you.channels(&sid.0).categories.iter().flat_map(|c| c.channels.iter()).find(|c| c.name == "astro-shots").and_then(|c| guild_core::client::group_id(&c.group).ok());
                if let (Some(net), Some(g)) = (NET.get(), astro) {
                    net.fail_uploads(1);
                    let (c, pic) = (you.clone(), sky.clone());
                    let made = rt.spawn(async move { c.start_media_post(&g, "Saturn, first light", "Through the club's 8-inch.", &["Gear".into()], &pic.to_string_lossy()).await }).await;
                    settle(cx, 700).await;
                    frames(handle, cx).await;
                    frames(handle, cx).await;
                    let _ = capture(handle, shot("59d-media-post-failed"), cx);
                    if let Ok(Ok(id)) = made {
                        let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_open_thread(&id, window, cx)));
                        settle(cx, 200).await;
                        frames(handle, cx).await;
                        frames(handle, cx).await;
                        let _ = capture(handle, shot("59e-media-post-failed-open"), cx);
                        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_close_thread(cx)));
                    }
                    for (at, _) in you.sending(&g) {
                        let _ = you.discard_send(&g, at);
                    }
                }
            }
            }

            // ------------------------------------------ age-restricted channel
            if at("age", "general", handle, &app, cx).await {
            {
                let (you2, sid2) = (you.clone(), sid.clone());
                let r = rt
                    .spawn(async move {
                        let cid = you2.create_channel(&sid2, "after-dark", None, guild_core::ChannelKind::Text, guild_core::Visibility::Everyone).await?;
                        you2.edit_channel(&sid2, &cid, guild_core::client::ChannelEdit { age_restricted: Some(true), topic: Some("Horror films at 3am.".into()), ..Default::default() }).await?;
                        Ok::<_, guild_core::ClientError>(cid)
                    })
                    .await;
                let cid = match r {
                    Ok(Ok(c)) => Some(c),
                    other => {
                        tracing::error!("shot step age-restricted failed: {other:?}");
                        None
                    }
                };
                settle(cx, 500).await;
                let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_select_channel("after-dark", cx)));
                frames(handle, cx).await;
                let _ = capture(handle, shot("60-age-gate"), cx);
                if let Some(cid) = cid {
                    let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| crate::forms::open_channel_settings(cx.entity(), a, cid.0.clone(), window, cx)));
                    frames(handle, cx).await;
                    let _ = capture(handle, shot("60b-age-restricted-setting"), cx);
                    let _ = cx.update_window(handle, |_, window, cx| {
                        use gpui_kit::component::WindowExt as _;
                        window.close_all_dialogs(cx);
                    });
                }
                let _ = cx.update_window(handle, |_, _, cx| {
                    app.update(cx, |a, cx| {
                        a.debug_confirm_age(cx);
                        a.debug_select_channel("general", cx)
                    })
                });
            }
            }
            // Media channel settings: Media is the type, next to Forum.
            if at("media-settings", "general", handle, &app, cx).await {
            if let Some(cid) = cx.update_window(handle, |_, _, cx| app.read(cx).debug_channel_id("astro-shots")).ok().flatten() {
                let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| crate::forms::open_channel_settings(cx.entity(), a, cid.clone(), window, cx)));
                frames(handle, cx).await;
                let _ = capture(handle, shot("59c-media-channel-settings"), cx);
                let _ = cx.update_window(handle, |_, window, cx| {
                    use gpui_kit::component::WindowExt as _;
                    window.close_all_dialogs(cx);
                });
            }
            }

            // ------------------------------------------------ invite limits
            if at("invite-limits", "general", handle, &app, cx).await {
            {
                let (you2, sid2) = (you.clone(), sid.clone());
                let r = rt
                    .spawn(async move {
                        you2.set_invites(&sid2, guild_core::InviteMode::Open).await?;
                        you2.set_invite_limits(&sid2, Some(guild_core::ids::now_ms() + 86_400_000), Some(10)).await?;
                        for _ in 0..40 {
                            if you2.channels(sid2.as_str()).invite_link.is_some() {
                                break;
                            }
                            tokio::time::sleep(Duration::from_millis(100)).await;
                        }
                        Ok::<_, guild_core::ClientError>(())
                    })
                    .await;
                step("invite limits", r);
                settle(cx, 300).await;
                let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| crate::forms::open_invite(cx.entity(), a, window, cx)));
                frames(handle, cx).await;
                let _ = capture(handle, shot("61-invite-limits"), cx);
                let _ = cx.update_window(handle, |_, window, cx| {
                    use gpui_kit::component::WindowExt as _;
                    window.close_all_dialogs(cx);
                });
                // A link that ran out.
                let (you2, sid2) = (you.clone(), sid.clone());
                let r = rt
                    .spawn(async move {
                        let ends = guild_core::ids::now_ms() + 600;
                        you2.set_invite_limits(&sid2, Some(ends), None).await?;
                        // (By that clock: it can be ahead of what a wait
                        // counts by as long as the work just now took.)
                        while guild_core::ids::now_ms() < ends + 1900 {
                            tokio::time::sleep(Duration::from_millis(100)).await;
                        }
                        Ok::<_, guild_core::ClientError>(())
                    })
                    .await;
                step("invite expiry", r);
                settle(cx, 300).await;
                let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| crate::forms::open_invite(cx.entity(), a, window, cx)));
                frames(handle, cx).await;
                let _ = capture(handle, shot("61b-invite-expired"), cx);
                let _ = cx.update_window(handle, |_, window, cx| {
                    use gpui_kit::component::WindowExt as _;
                    window.close_all_dialogs(cx);
                });
                let (you2, sid2) = (you.clone(), sid.clone());
                let _ = rt.spawn(async move { you2.set_invite_limits(&sid2, None, None).await }).await;
            }
            }

            // ------------------------------------------------- onboarding
            if at("onboarding", "general", handle, &app, cx).await {
            {
                let (you2, sid2) = (you.clone(), sid.clone());
                let r = rt
                    .spawn(async move {
                        use guild_core::{OnboardingOption as O, OnboardingQuestion as Q};
                        let star = you2.create_role(&sid2, "Stargazer", 0xFEE75C, guild_core::Permissions::NONE, false).await?;
                        let cowork = you2.create_role(&sid2, "Co-worker", 0xEB459E, guild_core::Permissions::NONE, false).await?;
                        let scopes = you2.create_channel_opt_in(&sid2, "telescopes", None, guild_core::ChannelKind::Text, guild_core::Visibility::Everyone, true).await?;
                        let o = |label: &str, emoji: &str, desc: &str, roles: Vec<guild_core::RoleId>, channels: Vec<guild_core::ChannelId>| O { label: label.into(), emoji: Some(emoji.into()), description: desc.into(), roles, channels, ..Default::default() };
                        let qs = vec![
                            Q {
                                title: "What brings you to Night Owls?".into(),
                                multiple: true,
                                options: vec![
                                    o("Astronomy", "🔭", "Meteor showers, scopes, dark skies", vec![star], vec![scopes]),
                                    o("Late-night co-working", "💻", "Focus sessions after midnight", vec![cowork], vec![]),
                                    o("Just hanging out", "🦉", "", vec![], vec![]),
                                ],
                                ..Default::default()
                            },
                            Q {
                                title: "When are you usually up?".into(),
                                options: vec![o("Before midnight", "🌆", "", vec![], vec![]), o("Past 2am", "🌌", "", vec![], vec![])],
                                ..Default::default()
                            },
                        ];
                        you2.set_onboarding(&sid2, qs).await
                    })
                    .await;
                step("onboarding", r);
                settle(cx, 400).await;
                let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| crate::settings::open(cx.entity(), a, Some(crate::settings::Tab::Onboarding), window, cx)));
                frames(handle, cx).await;
                let _ = capture(handle, shot("62-onboarding-settings"), cx);
                let _ = cx.update_window(handle, |_, window, cx| {
                    use gpui_kit::component::WindowExt as _;
                    window.close_all_dialogs(cx);
                });
                // The question editor, on the first question.
                let q = you.manifest(&sid).and_then(|m| m.onboarding.first().cloned());
                let roles: Vec<(guild_core::RoleId, String, u32)> = you
                    .manifest(&sid)
                    .map(|m| m.sorted_roles().into_iter().filter(|r| m.self_assignable(&r.id)).map(|r| (r.id.clone(), r.name.clone(), r.color)).collect())
                    .unwrap_or_default();
                let chans: Vec<(guild_core::ChannelId, String)> = you.manifest(&sid).map(|m| m.channels.iter().filter(|c| c.opt_in).map(|c| (c.id.clone(), c.name.clone())).collect()).unwrap_or_default();
                let _ = cx.update_window(handle, |_, window, cx| crate::onboarding::open_question_editor(q, roles, chans, std::rc::Rc::new(|_, _| {}), window, cx));
                frames(handle, cx).await;
                let _ = capture(handle, shot("62b-onboarding-question"), cx);
                let _ = cx.update_window(handle, |_, window, cx| {
                    use gpui_kit::component::WindowExt as _;
                    window.close_all_dialogs(cx);
                });
                // Channels & Roles, from the member's side, with picks.
                let flow = cx
                    .update_window(handle, |_, window, cx| {
                        let (view, server) = {
                            let a = app.read(cx);
                            (a.client.onboarding(&sid), a.server_name())
                        };
                        crate::onboarding::open_flow(app.clone(), sid.clone(), view, server, window, cx)
                    })
                    .ok();
                if let Some(flow) = flow {
                    let _ = cx.update_window(handle, |_, _, cx| {
                        flow.update(cx, |f, cx| {
                            f.debug_pick(0, cx);
                            f.debug_pick(1, cx)
                        })
                    });
                }
                frames(handle, cx).await;
                let _ = capture(handle, shot("62e-onboarding-flow"), cx);
                let _ = cx.update_window(handle, |_, window, cx| {
                    use gpui_kit::component::WindowExt as _;
                    window.close_all_dialogs(cx);
                });
            }
            }

        // ------------------------------------- following announcements
        // A second server of ours to follow into (we leave this one later).
        if at("following", "general", handle, &app, cx).await {
        let outpost = {
            let you2 = you.clone();
            rt.spawn(async move {
                let s = you2.create_server("Owl Outpost", Some("🏕️")).await?;
                for _ in 0..40 {
                    if you2.manifest(&s).is_some_and(|m| !m.channels.is_empty()) {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                Ok::<_, guild_core::ClientError>(s)
            })
            .await
            .ok()
            .and_then(|r| r.ok())
        };
        if let (Some(berlin), Some(star)) = (outpost, star_sid.clone()) {
            let _ = cx.update_window(handle, |_, _, cx| {
                app.update(cx, |a, cx| {
                    a.select_server(sid.0.clone(), cx);
                    a.debug_select_channel("announcements", cx)
                })
            });
            settle(cx, 300).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("63-follow-button"), cx);
            let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_open_follow(window, cx)));
            frames(handle, cx).await;
            let _ = capture(handle, shot("63a-follow-picker"), cx);
            let _ = cx.update_window(handle, |_, window, cx| {
                use gpui_kit::component::WindowExt as _;
                window.close_all_dialogs(cx);
            });
            let ada_c = BOTS.get().and_then(|b| b.first()).cloned();
            let (you2, sid2, berlin2, star2) = (you.clone(), sid.clone(), berlin.clone(), star.clone());
            let r = rt
                .spawn(async move {
                    let (berlin, star) = (berlin2, star2);
                    let m = you2.manifest(&sid2).ok_or(guild_core::ClientError::Invalid("no server".into()))?;
                    let ann = m.channels.iter().find(|c| c.name == "announcements").map(|c| c.group.id).ok_or(guild_core::ClientError::Invalid("no announcements".into()))?;
                    let first = |c: &Client, s: &guild_core::ServerId| c.manifest(s).and_then(|m| m.channels.iter().find(|c| c.name == "general").or(m.channels.front()).map(|c| c.id.clone()));
                    // Ours, into the server made from the template; Ada's,
                    // into her Stargazers (her app passes posts on there).
                    if let Some(cid) = first(&you2, &berlin) {
                        you2.follow_into(&ann, &berlin, &cid).await?;
                    }
                    if let Some(ada) = ada_c {
                        if let Some(cid) = first(&ada, &star) {
                            ada.follow_into(&ann, &star, &cid).await?;
                        }
                    }
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    you2.send_text(&ann, "Meteor shower tonight: the roof opens at 1am 🌠", None).await.map(|_| ())
                })
                .await;
            if let Err(e) = r.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string())) {
                tracing::error!("shot step follow failed: {e}");
            }
            settle(cx, 1500).await;
            let _ = cx.update_window(handle, |_, _, cx| {
                app.update(cx, |a, cx| {
                    a.debug_clear_toasts(cx);
                    a.select_server(star.0.clone(), cx);
                    a.debug_select_channel("general", cx)
                })
            });
            settle(cx, 300).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("63b-crosspost"), cx);
            let _ = cx.update_window(handle, |_, window, cx| {
                app.update(cx, |a, cx| {
                    a.select_server(berlin.0.clone(), cx);
                    crate::settings::open(cx.entity(), a, Some(crate::settings::Tab::Integrations), window, cx)
                })
            });
            frames(handle, cx).await;
            let _ = capture(handle, shot("63c-integrations-follows"), cx);
            let _ = cx.update_window(handle, |_, window, cx| {
                use gpui_kit::component::WindowExt as _;
                window.close_all_dialogs(cx);
            });
            if let Some(cid) = cx.update_window(handle, |_, _, cx| app.read(cx).debug_channel_id("general")).ok().flatten() {
                let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| crate::forms::open_channel_settings(cx.entity(), a, cid.clone(), window, cx)));
                frames(handle, cx).await;
                let _ = capture(handle, shot("63d-following-note"), cx);
                let _ = cx.update_window(handle, |_, window, cx| {
                    use gpui_kit::component::WindowExt as _;
                    window.close_all_dialogs(cx);
                });
            }
            // Our own post, passed on into the channel we followed it into.
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_select_channel("general", cx)));
            settle(cx, 300).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("63e-own-crosspost"), cx);
        }
        }

        // ------------------------------------------------- webhooks
        if at("webhooks", "general", handle, &app, cx).await {
        {
            let close = |cx: &mut gpui::AsyncApp| {
                let _ = cx.update_window(handle, |_, window, cx| {
                    use gpui_kit::component::WindowExt as _;
                    window.close_all_dialogs(cx);
                });
            };
            let _ = cx.update_window(handle, |_, _, cx| {
                app.update(cx, |a, cx| {
                    a.select_server(sid.0.clone(), cx);
                    a.debug_select_channel("general", cx)
                })
            });
            let channels = |you: &Client| -> Vec<(guild_core::ChannelId, String)> {
                you.manifest(&sid).map(|m| m.channels.iter().filter(|c| !c.forum && !c.media).map(|c| (c.id.clone(), c.name.clone())).collect()).unwrap_or_default()
            };
            // Nobody hosts webhooks yet.
            let chans = channels(&you);
            let _ = cx.update_window(handle, |_, window, cx| crate::webhooks::open_new(app.clone(), sid.clone(), chans, vec![], window, cx));
            frames(handle, cx).await;
            let _ = capture(handle, shot("64-webhook-no-hosts"), cx);
            close(cx);
            // Ada runs guild-admind --webhooks.
            let ada = BOTS.get().and_then(|b| b.first()).cloned();
            if let Some(ada) = ada.clone() {
                let (you2, sid2) = (you.clone(), sid.clone());
                let r = rt
                    .spawn(async move {
                        ada.host_webhooks("https://hooks.nightowls.example").await?;
                        for _ in 0..50 {
                            if !you2.webhook_hosts(&sid2).is_empty() {
                                break;
                            }
                            tokio::time::sleep(Duration::from_millis(100)).await;
                        }
                        Ok::<_, guild_core::ClientError>(())
                    })
                    .await;
                if let Err(e) = r.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string())) {
                    tracing::error!("shot step webhook host failed: {e}");
                }
            }
            let (chans, hosts) = (channels(&you), you.webhook_hosts(&sid));
            let form = cx.update_window(handle, |_, window, cx| crate::webhooks::open_new(app.clone(), sid.clone(), chans, hosts, window, cx)).ok();
            let mut made: Option<String> = None;
            if let Some(form) = form {
                let _ = cx.update_window(handle, |_, window, cx| form.update(cx, |f, cx| f.debug_name("Build Bot", window, cx)));
                frames(handle, cx).await;
                let _ = capture(handle, shot("64a-new-webhook"), cx);
                let _ = cx.update_window(handle, |_, window, cx| form.update(cx, |f, cx| f.create(window, cx)));
                settle(cx, 800).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("64b-webhook-url"), cx);
                made = cx.update_window(handle, |_, _, cx| form.read(cx).debug_url()).ok().flatten();
            }
            close(cx);
            // Ada's guild-admind takes two posts and passes them on.
            if let (Some(url), Some(ada)) = (made, ada) {
                let mut parts = url.rsplit('/');
                let (token, id) = (parts.next().unwrap_or_default().to_string(), parts.next().unwrap_or_default().to_string());
                let r = rt
                    .spawn(async move {
                        use guild_core::webhook::WebhookPayload as P;
                        ada.webhook_post(&id, &token, &P { content: Some("Build #142 passed on main ✅ (3m 12s)".into()), username: Some("CI".into()), ..Default::default() }).await?;
                        ada.webhook_post(&id, &token, &P { content: Some("Deployed nightowls.example to production 🚀".into()), ..Default::default() }).await?;
                        Ok::<_, guild_core::ClientError>(())
                    })
                    .await;
                if let Err(e) = r.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string())) {
                    tracing::error!("shot step webhook post failed: {e}");
                }
                settle(cx, 1200).await;
                let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_clear_toasts(cx)));
                frames(handle, cx).await;
                let _ = capture(handle, shot("64c-webhook-messages"), cx);
            }
            let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| crate::settings::open(cx.entity(), a, Some(crate::settings::Tab::Integrations), window, cx)));
            frames(handle, cx).await;
            let _ = capture(handle, shot("64d-integrations-webhooks"), cx);
            close(cx);
        }
        }

        // ---------------------------------------------- super reactions
        if at("super", "general", handle, &app, cx).await {
        let _ = cx.update_window(handle, |_, _, cx| {
            app.update(cx, |a, cx| {
                a.select_server(sid.0.clone(), cx);
                a.debug_select_channel("general", cx)
            })
        });
        settle(cx, 300).await;
        frames(handle, cx).await;
        let _ = cx.update_window(handle, |_, _, cx| {
            app.update(cx, |a, cx| {
                a.debug_open_picker_on("picnic on the hill", cx);
                a.debug_super_mode(true, cx)
            })
        });
        frames(handle, cx).await;
        let _ = capture(handle, shot("68-picker-super"), cx);
        let _ = cx.update_window(handle, |_, _, cx| {
            app.update(cx, |a, cx| {
                a.debug_super_mode(false, cx);
                a.debug_close_picker(cx)
            })
        });
        frames(handle, cx).await;
        if let Some(g) = you.manifest(&sid).and_then(|m| m.channels.iter().find(|c| c.name == "general").map(|c| c.group.id)) {
            let last = you.messages(&g, 1, None).into_iter().last();
            if let Some(last) = last {
                let r = guild_core::MessageRef { group: g, author: guild_core::Aci(last.author.clone()), sent_at: last.sent_at };
                let bots: Vec<Client> = BOTS.get().cloned().unwrap_or_default();
                let (you2, r2) = (you.clone(), r.clone());
                let res = rt
                    .spawn(async move {
                        let fire = guild_core::ReactionEmoji::Unicode("🔥".into());
                        for b in bots.iter().take(2) {
                            b.super_react(&r2, fire.clone(), true).await?;
                        }
                        if let Some(b) = bots.get(2) {
                            b.react(&r2, fire.clone(), true).await?;
                        }
                        you2.react(&r2, guild_core::ReactionEmoji::Unicode("🦉".into()), true).await
                    })
                    .await;
                if let Err(e) = res.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string())) {
                    tracing::error!("shot step super reactions failed: {e}");
                }
                settle(cx, 1200).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("68a-super-reaction"), cx);
                // Who reacted: their photos, a tab for each emoji.
                let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |this, cx| this.debug_open_reactors(window, cx)));
                settle(cx, 600).await;
                let _ = capture(handle, shot("68aa-who-reacted"), cx);
                let _ = cx.update_window(handle, |_, window, cx| gpui_kit::component::WindowExt::close_all_dialogs(window, cx));
                // Ours lands: the burst, caught mid-flight.
                let _ = cx.update_window(handle, |_, _, cx| app.read(cx).debug_slow_bursts(true));
                let (you2, r2) = (you.clone(), r.clone());
                let _ = rt.spawn(async move { you2.super_react(&r2, guild_core::ReactionEmoji::Unicode("🦉".into()), true).await }).await;
                for i in 0..30 {
                    let seen = cx.update_window(handle, |_, _, cx| app.read(cx).debug_bursting()).unwrap_or(false);
                    if seen {
                        tracing::info!("shot: super reaction burst playing after {i} checks");
                        break;
                    }
                    frames(handle, cx).await;
                    settle(cx, 20).await;
                }
                frames(handle, cx).await;
                let _ = capture(handle, shot("68b-super-burst"), cx);
                let _ = cx.update_window(handle, |_, _, cx| app.read(cx).debug_slow_bursts(false));
                settle(cx, 1000).await;
                frames(handle, cx).await;
            }
        }
        }

        // ------------------------------------------- AutoMod actions
        if at("automod-actions", "general", handle, &app, cx).await {
        {
            let (you2, sid2) = (you.clone(), sid.clone());
            let r = rt
                .spawn(async move {
                    let mods = you2.manifest(&sid2).and_then(|m| m.channels.iter().find(|c| c.name == "mod-chat").map(|c| c.id.clone()));
                    you2.set_automod_actions(&sid2, Some(5), mods, Some(600), None).await?;
                    tokio::time::sleep(Duration::from_millis(400)).await;
                    you2.set_automod_filters(&sid2, ["profanity".to_string()].into(), vec!["hell".into(), "damn".into()], true).await
                })
                .await;
            if let Err(e) = r.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string())) {
                tracing::error!("shot step automod actions failed: {e}");
            }
            settle(cx, 300).await;
            let form = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| crate::settings::open_settings(cx.entity(), a, Some(crate::settings::Tab::AutoMod), window, cx))).ok().flatten();
            frames(handle, cx).await;
            if let Some(form) = form.clone() {
                let _ = cx.update_window(handle, |_, _, cx| form.update(cx, |f, cx| f.debug_scroll_down(150., cx)));
            }
            frames(handle, cx).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("49d-automod-presets"), cx);
            if let Some(form) = form {
                let _ = cx.update_window(handle, |_, _, cx| form.update(cx, |f, cx| f.debug_scroll_to_bottom(cx)));
            }
            frames(handle, cx).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("49c-automod-actions"), cx);
            let _ = cx.update_window(handle, |_, window, cx| {
                use gpui_kit::component::WindowExt as _;
                window.close_all_dialogs(cx);
            });
        }
        }

        // ------------------------------------------------ slash commands
        if at("slash", "general", handle, &app, cx).await {
        if let Some(bots) = BOTS.get().cloned() {
            let (you2, sid2) = (you.clone(), sid.clone());
            let r = rt
                .spawn(async move {
                    let c = |n: &str, d: &str, u: &str| (n.to_string(), d.to_string(), u.to_string());
                    if let Some(ada) = bots.first() {
                        let mut list = crate::demo_bot::demo_commands(&ada.me());
                        for (name, description, usage) in [c("weather", "Get the weather", "<city>")] {
                            use guild_core::options::{CommandOption, OptionKind};
                            let options = vec![
                                CommandOption { name: "city".into(), description: "Where to look".into(), required: true, ..Default::default() },
                                CommandOption { name: "units".into(), description: "Degrees in".into(), choices: vec!["celsius".into(), "fahrenheit".into()], ..Default::default() },
                                CommandOption { name: "days".into(), kind: OptionKind::Integer, ..Default::default() },
                            ];
                            let _ = usage;
                            list.push(guild_core::manifest::SlashCommand { name, description, bot: ada.me(), options, ..Default::default() });
                        }
                        you2.register_command_list(&sid2, &ada.me(), list).await?;
                    }
                    if let Some(grace) = bots.get(1) {
                        you2.register_commands(&sid2, &grace.me(), vec![c("remind", "Remind the channel later", "<when> <what>"), c("roll", "Roll some dice", "<NdM>")]).await?;
                    }
                    // /weather only for moderators.
                    if let Some(mods) = you2.manifest(&sid2).and_then(|m| m.roles.iter().find(|r| r.name == "Moderator").map(|r| r.id.clone())) {
                        you2.set_command_access(&sid2, "weather", [mods].into(), Default::default()).await?;
                    }
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    Ok::<_, guild_core::ClientError>(())
                })
                .await;
            if let Err(e) = r.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.to_string())) {
                tracing::error!("shot step slash commands failed: {e}");
            }
            settle(cx, 300).await;
            let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_type("/", window, cx)));
            frames(handle, cx).await;
            let _ = capture(handle, shot("67-slash-commands"), cx);
            let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_type("/r", window, cx)));
            frames(handle, cx).await;
            let _ = capture(handle, shot("67a-slash-filter"), cx);
            let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_accept_slash(window, cx)));
            frames(handle, cx).await;
            let _ = capture(handle, shot("67b-slash-filled"), cx);
            // Typed options: what /weather takes, and the units' choices.
            let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_type("/weather Paris units: ", window, cx)));
            frames(handle, cx).await;
            let _ = capture(handle, shot("67f-command-options"), cx);
            let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_type("", window, cx)));
            let form = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| crate::settings::open_settings(cx.entity(), a, Some(crate::settings::Tab::Integrations), window, cx))).ok().flatten();
            frames(handle, cx).await;
            let _ = capture(handle, shot("67c-integrations-commands"), cx);
            if let Some(form) = &form {
                let _ = cx.update_window(handle, |_, _, cx| form.update(cx, |f, cx| {
                    f.debug_command_access("weather", cx);
                    f.debug_scroll_down(320., cx)
                }));
            }
            frames(handle, cx).await;
            let _ = capture(handle, shot("67e-command-access"), cx);
            if let Some(form) = form {
                let _ = cx.update_window(handle, |_, _, cx| form.update(cx, |f, cx| f.debug_scroll_to_bottom(cx)));
            }
            frames(handle, cx).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("67d-integrations-bottom"), cx);
            let _ = cx.update_window(handle, |_, window, cx| {
                use gpui_kit::component::WindowExt as _;
                window.close_all_dialogs(cx);
            });
        }
        }

        // ------------------------------------------ bot buttons and forms
        // Ada's app answers /vote with buttons and /report with a form.
        if at("bots", "general", handle, &app, cx).await {
        {
            let _ = cx.update_window(handle, |_, _, cx| {
                app.update(cx, |a, cx| {
                    a.select_server(sid.0.clone(), cx);
                    a.debug_select_channel("general", cx)
                })
            });
            let say = |text: &'static str| {
                let (you2, sid2) = (you.clone(), sid.clone());
                rt.spawn(async move {
                    let g = you2.manifest(&sid2).and_then(|m| m.channels.iter().find(|c| c.name == "general").map(|c| c.group.id));
                    match g {
                        Some(g) => you2.send_text(&g, text, None).await.map(|_| ()),
                        None => Err(guild_core::ClientError::Invalid("no general".into())),
                    }
                })
            };
            step("vote", say("/vote pizza after the meteor shower?").await);
            settle(cx, 1200).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("72-bot-buttons"), cx);
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_press_button("Yes", cx)));
            settle(cx, 700).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("72a-button-pressed"), cx);

            // A select menu: its choices open; two picked and sent.
            step("lunch", say("/lunch").await);
            settle(cx, 1200).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("72b-bot-select-menu"), cx);
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_open_select("Where to?", &["ramen"], point(px(400.), px(560.)), cx)));
            frames(handle, cx).await;
            let _ = capture(handle, shot("72c-select-open"), cx);
            let _ = cx.update_window(handle, |_, _, cx| {
                app.update(cx, |a, cx| {
                    a.debug_open_select("Where to?", &["ramen", "tacos"], point(px(400.), px(560.)), cx);
                    a.debug_send_select(cx)
                })
            });
            settle(cx, 1200).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("72d-select-picked"), cx);

            // Apps on a message (Grace's), and on a member.
            if let Some(grace) = BOTS.get().and_then(|b| b.get(1)).cloned() {
                let sid2 = sid.clone();
                let r = rt
                    .spawn(async move {
                        let g = grace.manifest(&sid2).and_then(|m| m.channels.iter().find(|c| c.name == "general").map(|c| c.group.id));
                        let _ = grace.agree_to_rules(&sid2).await;
                        match g {
                            Some(g) => grace.send_text(&g, "Forty-one meteors so far and the sky's still going ☄️", None).await.map(|_| ()),
                            None => Err(guild_core::ClientError::Invalid("no general".into())),
                        }
                    })
                    .await;
                step("grace says", r);
                settle(cx, 800).await;
            }
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_apps_menu("Forty-one meteors so far and the sky's still going ☄️", point(px(700.), px(500.)), cx)));
            frames(handle, cx).await;
            let _ = capture(handle, shot("72e-apps-menu"), cx);
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_use_app("quote", cx)));
            settle(cx, 1200).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("72f-app-used"), cx);
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_member_menu("Grace", cx)));
            frames(handle, cx).await;
            let _ = capture(handle, shot("72g-member-apps"), cx);
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_close_menus(cx)));
            // An answer only we can see.
            step("moon", say("/moon").await);
            settle(cx, 1200).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("72h-only-you"), cx);
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_close_menus(cx)));

            step("report", say("/report").await);
            settle(cx, 1200).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("73-bot-form"), cx);
            let form = cx.update_window(handle, |_, _, cx| app.read(cx).debug_last_form()).ok().flatten();
            if let Some(form) = form {
                let _ = cx.update_window(handle, |_, window, cx| {
                    form.update(cx, |f, cx| {
                        f.debug_fill(1, "#general", window, cx);
                        f.debug_submit(window, cx)
                    })
                });
                settle(cx, 500).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("73a-bot-form-required"), cx);
                let _ = cx.update_window(handle, |_, window, cx| {
                    form.update(cx, |f, cx| {
                        f.debug_fill(0, "Someone keeps posting the same link in every channel.", window, cx);
                        f.debug_submit(window, cx)
                    })
                });
                settle(cx, 1500).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("73b-bot-form-answered"), cx);
            }
            let _ = cx.update_window(handle, |_, window, cx| {
                use gpui_kit::component::WindowExt as _;
                window.close_all_dialogs(cx);
            });
        }
        }


            // --------------------------------------------------- view once
            if at("view-once", "general", handle, &app, cx).await {
            {
                let sky2 = sky.clone();
                let _ = cx.update_window(handle, |_, window, cx| {
                    app.update(cx, |a, cx| {
                        a.select_server(sid.0.clone(), cx);
                        a.debug_select_channel("general", cx);
                        a.debug_stage_file(sky2, cx);
                        a.debug_view_once(true, cx);
                        a.debug_type("this one's just for tonight", window, cx)
                    })
                });
                settle(cx, 300).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("69-view-once-tray"), cx);
                let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_send(window, cx)));
                settle(cx, 800).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("69a-view-once-sent"), cx);
                let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_type("", window, cx)));
            }
            }

            // ------------------------------------- dragging a channel
            if at("drag", "general", handle, &app, cx).await {
            {
                use gpui_kit::{Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput};
                let at = |x: f32, y: f32| point(px(x), px(y));
                let send = |cx: &mut AsyncApp, e: PlatformInput| {
                    let _ = cx.update_window(handle, |_, w, cx| {
                        w.dispatch_event(e, cx);
                    });
                };
                frames(handle, cx).await;
                // #telescopes (top, no category) onto #general (Text Channels).
                send(cx, PlatformInput::MouseDown(MouseDownEvent { button: MouseButton::Left, position: at(132., 294.), modifiers: Modifiers::default(), click_count: 1, first_mouse: false }));
                for y in [300., 330., 360., 378.] {
                    send(cx, PlatformInput::MouseMove(MouseMoveEvent { position: at(140., y), pressed_button: Some(MouseButton::Left), modifiers: Modifiers::default() }));
                    frames(handle, cx).await;
                }
                let _ = capture(handle, shot("70-drag-channel"), cx);
                send(cx, PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position: at(140., 378.), modifiers: Modifiers::default(), click_count: 1 }));
                settle(cx, 600).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("70a-channel-moved"), cx);
            }
            }

            // ------------------------------------- discovery and vanity names
            if at("discovery", "general", handle, &app, cx).await {
            {
                let close = |cx: &mut gpui::AsyncApp| {
                    let _ = cx.update_window(handle, |_, window, cx| {
                        use gpui_kit::component::WindowExt as _;
                        window.close_all_dialogs(cx);
                    });
                };
                // Discover: the Night Owls listing and a hand-posted link.
                // The listing's link changed in the invite shots: post it
                // again so it carries the live one.
                {
                    let (you2, sid2) = (you.clone(), sid.clone());
                    let r = rt
                        .spawn(async move {
                            let dir = you2.manifest(&sid2).and_then(|m| m.channels.iter().find(|c| c.name == "announcements").map(|c| c.group.id));
                            match dir {
                                Some(g) => you2.post_listing(&sid2, &g).await.map(|_| ()),
                                None => Err(guild_core::ClientError::Invalid("no announcements".into())),
                            }
                        })
                        .await;
                    step("repost listing", r);
                    settle(cx, 500).await;
                }
                let view = cx.update_window(handle, |_, window, cx| crate::discovery::open_discover(app.clone(), window, cx)).ok();
                settle(cx, 800).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("76-discover"), cx);
                if let Some(view) = view.clone() {
                    let _ = cx.update_window(handle, |_, window, cx| view.update(cx, |v, cx| v.debug_search("moth", window, cx)));
                    frames(handle, cx).await;
                    let _ = capture(handle, shot("76a-discover-search"), cx);
                }
                // The App Directory: Ada lists herself in #announcements.
                if let (Some(view), Some(ada)) = (view.clone(), BOTS.get().and_then(|b| b.first().cloned())) {
                    // Her listing has a link (her activity), and AutoMod
                    // stops links from new members: we exempt an Apps role.
                    let (you2, sid2, ada_aci) = (you.clone(), sid.clone(), ada.me());
                    let r = rt
                        .spawn(async move {
                            let role = you2.create_role(&sid2, "Apps", 0, guild_core::Permissions::NONE, false).await?;
                            tokio::time::sleep(Duration::from_millis(300)).await;
                            you2.set_role(&sid2, &ada_aci, &role, true).await?;
                            tokio::time::sleep(Duration::from_millis(300)).await;
                            let (words, mut exempt) = you2.manifest(&sid2).map(|m| (m.automod.words.clone(), m.automod.exempt_roles.clone())).unwrap_or_default();
                            exempt.insert(role);
                            you2.set_automod(&sid2, words, exempt).await
                        })
                        .await;
                    step("exempt apps", r);
                    settle(cx, 500).await;
                    let sid2 = sid.clone();
                    let r = rt
                        .spawn(async move {
                            for _ in 0..50 {
                                if ada.manifest(&sid2).is_some_and(|m| m.automod_exempt(&ada.me())) {
                                    break;
                                }
                                tokio::time::sleep(Duration::from_millis(100)).await;
                            }
                            let dir = ada.manifest(&sid2).and_then(|m| m.channels.iter().find(|c| c.name == "announcements").map(|c| c.group.id));
                            let Some(g) = dir else { return Err(guild_core::ClientError::Invalid("no announcements".into())) };
                            ada.post_app_listing(&g, "Tonight's sky, lunch votes and the moon. Answers in a second while her laptop's awake.", &["weather".into(), "lunch".into(), "moon".into(), "quote".into()]).await.map(|_| ())
                        })
                        .await;
                    step("app listing", r);
                    settle(cx, 800).await;
                    let _ = cx.update_window(handle, |_, window, cx| view.update(cx, |v, cx| v.debug_apps(window, cx)));
                    frames(handle, cx).await;
                    let _ = capture(handle, shot("76b-discover-apps"), cx);
                    // Add Ada to Owl Outpost: she's asked 1:1, joins through
                    // its link (approval), is let in and gets the Apps role.
                    let (you2, ada2) = (you.clone(), BOTS.get().and_then(|b| b.first().cloned()));
                    let r = rt
                        .spawn(async move {
                            let outpost = you2.servers().into_iter().find(|s| s.name == "Owl Outpost").map(|s| guild_core::ServerId(s.id));
                            let Some(outpost) = outpost else { return Err(guild_core::ClientError::Invalid("no Owl Outpost".into())) };
                            you2.set_invites(&outpost, guild_core::InviteMode::Approval).await?;
                            for _ in 0..40 {
                                if you2.channels(outpost.as_str()).invite_link.is_some() {
                                    break;
                                }
                                tokio::time::sleep(Duration::from_millis(100)).await;
                            }
                            Ok(())
                        })
                        .await;
                    step("outpost link", r);
                    let _ = cx.update_window(handle, |_, _, cx| view.update(cx, |v, cx| v.debug_add_first(cx)));
                    frames(handle, cx).await;
                    let _ = capture(handle, shot("76c-discover-app-asked"), cx);
                    let you3 = you.clone();
                    let ada_id = ada2.map(|a| a.me());
                    let r = rt
                        .spawn(async move {
                            let Some(ada) = ada_id else { return Err(guild_core::ClientError::Invalid("no Ada".into())) };
                            for _ in 0..100 {
                                if you3.app_directory("").iter().any(|l| l.bot == ada.0 && l.added.iter().any(|s| s == "Owl Outpost")) {
                                    return Ok(());
                                }
                                tokio::time::sleep(Duration::from_millis(100)).await;
                            }
                            Err(guild_core::ClientError::Invalid("Ada didn't join Owl Outpost".into()))
                        })
                        .await;
                    step("ada joins outpost", r);
                    settle(cx, 500).await;
                    let _ = cx.update_window(handle, |_, window, cx| view.update(cx, |v, cx| v.debug_apps(window, cx)));
                    frames(handle, cx).await;
                    let _ = capture(handle, shot("76d-discover-app-added"), cx);
                    // Install Ada for ourselves, then use /lunch in the 1:1
                    // with Grace, where Ada isn't.
                    if let Some(ada_id) = BOTS.get().and_then(|b| b.first()).map(|a| a.me()) {
                        if let Err(e) = you.install_app(&ada_id) {
                            tracing::error!("shot step install app failed: {e}");
                        }
                        let _ = cx.update_window(handle, |_, _, cx| view.update(cx, |_, cx| cx.notify()));
                        frames(handle, cx).await;
                        let _ = capture(handle, shot("76e-discover-my-apps"), cx);
                        close(cx);
                        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.select_server(guild_core::HOME.into(), cx)));
                        frames(handle, cx).await;
                        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_select_channel("Grace", cx)));
                        frames(handle, cx).await;
                        let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_type("/lu", window, cx)));
                        frames(handle, cx).await;
                        let _ = capture(handle, shot("67g-app-command-anywhere"), cx);
                        let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_type("", window, cx)));
                        let you2 = you.clone();
                        let r = rt
                            .spawn(async move {
                                let Some(dm) = BOTS.get().and_then(|b| b.get(1)).and_then(|g| guild_core::ids::dm_group(&g.me())) else {
                                    return Err(guild_core::ClientError::Invalid("no Grace".into()));
                                };
                                // The commands shots used this minute's budget (5 a minute).
                                for _ in 0..40 {
                                    match you2.send_text(&dm, "/lunch", None).await {
                                        Ok(_) => break,
                                        Err(e) if e.to_string().contains("a minute") => {
                                            tracing::info!("shot app use waits: {e}");
                                            tokio::time::sleep(Duration::from_secs(2)).await;
                                        }
                                        Err(e) => return Err(e),
                                    }
                                }
                                for _ in 0..100 {
                                    if you2.messages(&dm, 10, None).iter().any(|m| m.body.starts_with("🤖 Ada · /lunch")) {
                                        return Ok(());
                                    }
                                    tokio::time::sleep(Duration::from_millis(100)).await;
                                }
                                Err(guild_core::ClientError::Invalid("no answer from Ada in Grace's chat".into()))
                            })
                            .await;
                        step("app answer", r);
                        settle(cx, 400).await;
                        frames(handle, cx).await;
                        let _ = capture(handle, shot("67h-app-answer-anywhere"), cx);
                        // An activity (Discord's apps in a call), started here
                        // through the client: its card, with Join (nothing opens).
                        let (you3, ada3) = (you.clone(), ada_id.clone());
                        let r = rt
                            .spawn(async move {
                                let Some(dm) = BOTS.get().and_then(|b| b.get(1)).and_then(|g| guild_core::ids::dm_group(&g.me())) else {
                                    return Err(guild_core::ClientError::Invalid("no Grace".into()));
                                };
                                you3.start_activity(&dm, &ada3, "Sketch Together").await.map(|_| ())
                            })
                            .await;
                        step("activity card", r);
                        settle(cx, 400).await;
                        frames(handle, cx).await;
                        let _ = capture(handle, shot("67i-activity-card"), cx);
                        // A link code the phone shared to Note to Self (made
                        // up: no Signal server knows it), drawn to scan.
                        let you4 = you.clone();
                        let r = rt
                            .spawn(async move {
                                let dm = you4.open_dm(&you4.me())?;
                                you4.send_text(&dm, "sgnl://linkdevice?uuid=shots-demo-only&pub_key=BnotARealKey&capabilities=backup5", None).await?;
                                Ok::<_, guild_core::ClientError>(dm.to_base64())
                            })
                            .await;
                        if let Some(Ok(dm)) = r.as_ref().ok() {
                            let dm = dm.clone();
                            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.select_server(guild_core::HOME.into(), cx)));
                            frames(handle, cx).await;
                            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_select_channel_group(&dm, cx)));
                            settle(cx, 400).await;
                            frames(handle, cx).await;
                            let _ = capture(handle, shot("67j-link-code"), cx);
                            // Its menu: no Block and no safety number for
                            // our own chat (core's can_block, has_safety_number).
                            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_chan_menu("Note to Self", point(px(210.), px(300.)), cx)));
                            frames(handle, cx).await;
                            let _ = capture(handle, shot("67k-note-to-self-menu"), cx);
                            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_close_menus(cx)));
                        }
                        step("link code", r.map(|x| x.map(|_| ())));
                        // In a call: the activity tray, then the one we started.
                        if CALLS.get().is_some() {
                            let night_owls = sid.0.clone();
                            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.select_server(night_owls, cx)));
                            frames(handle, cx).await;
                            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_join_voice("Lounge", cx)));
                            settle(cx, 500).await;
                            let _ = cx.update_window(handle, |_, _, cx| {
                                app.update(cx, |a, cx| {
                                    a.debug_open_call_view(cx);
                                    a.debug_activities(cx)
                                })
                            });
                            settle(cx, 300).await;
                            frames(handle, cx).await;
                            let _ = capture(handle, shot("80j-call-activities"), cx);
                            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_start_activity(cx)));
                            let lounge = cx.update_window(handle, |_, _, cx| app.read(cx).debug_group_of("Lounge")).ok().flatten();
                            let mut started = false;
                            for _ in 0..50 {
                                settle(cx, 100).await;
                                if lounge.as_ref().is_some_and(|g| !you.running_activities(g).is_empty()) {
                                    started = true;
                                    break;
                                }
                            }
                            if !started {
                                tracing::error!("shot step start activity failed");
                            }
                            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_activities(cx)));
                            settle(cx, 300).await;
                            frames(handle, cx).await;
                            let _ = capture(handle, shot("80k-call-activity-running"), cx);
                            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_leave_voice(cx)));
                            settle(cx, 300).await;
                        }
                        let night_owls = sid.0.clone();
                        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.select_server(night_owls, cx)));
                        frames(handle, cx).await;
                        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_select_channel("general", cx)));
                        frames(handle, cx).await;
                    }
                }
                close(cx);
            }
            }

            // ------------------------- discovery's settings, a name that joins
            if at("discovery-settings", "general", handle, &app, cx).await {
            {
                let close = |cx: &mut gpui::AsyncApp| {
                    let _ = cx.update_window(handle, |_, window, cx| {
                        use gpui_kit::component::WindowExt as _;
                        window.close_all_dialogs(cx);
                    });
                };
                // Server Settings → Discovery, with the post menu open.
                let form = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| crate::settings::open_settings(cx.entity(), a, Some(crate::settings::Tab::Discovery), window, cx))).ok().flatten();
                frames(handle, cx).await;
                if let Some(form) = form {
                    let _ = cx.update_window(handle, |_, _, cx| form.update(cx, |f, cx| f.debug_post_menu(cx)));
                }
                frames(handle, cx).await;
                let _ = capture(handle, shot("77-settings-discovery"), cx);
                close(cx);
                // Two invites (codes on the link) to list.
                {
                    let (you, sid) = (you.clone(), sid.clone());
                    let r = rt
                        .spawn(async move {
                            you.create_invite_code(&sid, Some(guild_core::ids::now_ms() + 7 * 86_400_000), None).await?;
                            you.create_invite_code(&sid, None, Some(10)).await.map(|_| ())
                        })
                        .await;
                    step("invite codes", r);
                }
                settle(cx, 300).await;
                // Server Settings → Invites: the vanity name.
                let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| crate::settings::open_settings(cx.entity(), a, Some(crate::settings::Tab::Invites), window, cx)));
                frames(handle, cx).await;
                let _ = capture(handle, shot("78-settings-invites-vanity"), cx);
                close(cx);
                // Joining by the name: asking its account, then the server.
                let _ = cx.update_window(handle, |_, window, cx| crate::invites::open_join(app.clone(), Some("@nightowls.01".into()), window, cx));
                // The demo's Ada answers fast: catch the asking state at once.
                let _ = cx.update_window(handle, |_, w, cx| w.draw(cx).clear(cx));
                let _ = capture(handle, shot("78a-join-by-name-asking"), cx);
                settle(cx, 2500).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("78b-join-by-name-found"), cx);
                close(cx);
            }
            }

            // ---------------------------------------------------- audit log
            if at("audit", "general", handle, &app, cx).await {
            let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| crate::settings::open(cx.entity(), a, Some(crate::settings::Tab::Audit), window, cx)));
            frames(handle, cx).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("47-audit-log"), cx);
            let _ = cx.update_window(handle, |_, window, cx| {
                use gpui_kit::component::WindowExt as _;
                window.close_all_dialogs(cx);
            });
            // Members only: the ban and the timeout, each with its reason.
            let form = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| crate::settings::open_settings(cx.entity(), a, Some(crate::settings::Tab::Audit), window, cx))).ok().flatten();
            if let Some(form) = form {
                let _ = cx.update_window(handle, |_, _, cx| form.update(cx, |f, cx| f.debug_audit_filter("members", cx)));
            }
            frames(handle, cx).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("47a-audit-log-reasons"), cx);
            let _ = cx.update_window(handle, |_, window, cx| {
                use gpui_kit::component::WindowExt as _;
                window.close_all_dialogs(cx);
            });
            frames(handle, cx).await;
            }
        } else {
            tracing::error!("demo world missing channels or bots; skipping the formatting shots");
        }

        // Carry some of it out for real: nickname someone, unban, delete a
        // role and a channel, rename the server.
        if at("after-edits", "general", handle, &app, cx).await {
        {
            let (you, sid, ada, linus) = (you.clone(), sid.clone(), ada.clone(), linus.clone());
            let role = night_role.clone().map(guild_core::RoleId);
            let cid = guild_core::ChannelId(night_cid.clone());
            let r = rt
                .spawn(async move {
                    you.set_member_nickname(&sid, &ada, Some("Ada (on call)".into())).await?;
                    you.set_nickname(&sid, Some("Night Owl in Chief".into())).await?;
                    you.unban(&sid, &linus).await?;
                    if let Some(role) = role {
                        you.delete_role(&sid, &role).await?;
                    }
                    you.delete_channel(&sid, &cid).await?;
                    you.edit_server(&sid, Some("Night Owls HQ".into()), Some("Up past midnight".into()), Some(Some("🌙".into()))).await
                })
                .await;
            if !matches!(r, Ok(Ok(()))) {
                tracing::error!("shot edits failed: {r:?}");
            }
        }
        let _ = cx.update_window(handle, |_, window, cx| {
            use gpui_kit::component::WindowExt as _;
            window.close_all_dialogs(cx);
            app.update(cx, |a, cx| a.clear_member_selection_notify(cx))
        });
        settle(cx, 300).await;
        frames(handle, cx).await;
        let _ = capture(handle, shot("23-after-edits"), cx);
        }

        // Hand the server to Ada, then leave it.
        if at("transfer", "general", handle, &app, cx).await {
        {
            let (you, sid, ada) = (you.clone(), sid.clone(), ada.clone());
            let r = rt.spawn(async move { you.transfer_ownership(&sid, &ada).await }).await;
            if !matches!(r, Ok(Ok(()))) {
                tracing::error!("transfer failed: {r:?}");
            }
        }
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_server_menu(cx)));
        frames(handle, cx).await;
        let _ = capture(handle, shot("24-server-menu-after-transfer"), cx);
        }

        // Now a plain member: the rules come first, then slowmode holds
        // us, AutoMod checks us, and Ada can time us out.
        if at("plain-member", "general", handle, &app, cx).await {
        let _ = cx.update_window(handle, |_, _, cx| {
            app.update(cx, |a, cx| {
                a.debug_close_menus(cx);
                a.debug_select_channel("general", cx)
            })
        });
        settle(cx, 300).await;
        frames(handle, cx).await;
        let _ = capture(handle, shot("50b-rules-gate"), cx);
        let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_open_rules(window, cx)));
        frames(handle, cx).await;
        let _ = capture(handle, shot("50c-rules-agree"), cx);
        let _ = cx.update_window(handle, |_, window, cx| {
            use gpui_kit::component::WindowExt as _;
            window.close_all_dialogs(cx);
        });
        {
            let (you, sid) = (you.clone(), sid.clone());
            let r = rt.spawn(async move { you.agree_to_rules(&sid).await }).await;
            if !matches!(r, Ok(Ok(()))) {
                tracing::error!("agree failed: {r:?}");
            }
        }
        settle(cx, 300).await;
        {
            let you = you.clone();
            let r = rt.spawn(async move { you.send_text(&general, "handing over the keys 🗝️", None).await }).await;
            // Our last message here may still hold us; either way the countdown shows.
            if !matches!(r, Ok(Ok(_)) | Ok(Err(guild_core::ClientError::Slowmode { .. }))) {
                tracing::error!("slowmode send failed: {r:?}");
            }
        }
        settle(cx, 400).await;
        frames(handle, cx).await;
        let _ = capture(handle, shot("44b-slowmode-countdown"), cx);

        // AutoMod holds a member back (in a channel without slowmode).
        let _ = cx.update_window(handle, |_, window, cx| {
            app.update(cx, |a, cx| {
                a.debug_select_channel("memes", cx);
                a.debug_send_text("anyone else into crypto memes? these are wild", window, cx)
            })
        });
        settle(cx, 400).await;
        frames(handle, cx).await;
        let _ = capture(handle, shot("49b-automod-blocked"), cx);
        let _ = cx.update_window(handle, |_, window, cx| {
            app.update(cx, |a, cx| {
                a.debug_clear_automod(cx);
                a.composer_clear(window, cx);
                a.debug_select_channel("general", cx)
            })
        });
        if let Some(ada_c) = BOTS.get().and_then(|b| b.first()).cloned() {
            let (sid, me) = (sid.clone(), you.me());
            let until = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0) + 10 * 60_000;
            let r = rt.spawn(async move { ada_c.timeout_member(&sid, &me, Some(until)).await }).await;
            if !matches!(r, Ok(Ok(()))) {
                tracing::error!("timeout of us failed: {r:?}");
            }
        }
        settle(cx, 500).await;
        frames(handle, cx).await;
        let _ = capture(handle, shot("43c-you-are-timed-out"), cx);
        }
        if at("leaving", "general", handle, &app, cx).await {
        {
            let (you, sid) = (you.clone(), sid.clone());
            let r = rt.spawn(async move { you.leave_server(&sid).await }).await;
            if !matches!(r, Ok(Ok(()))) {
                tracing::error!("leave failed: {r:?}");
            }
        }
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_close_picker(cx)));
        settle(cx, 300).await;
        frames(handle, cx).await;
        let _ = capture(handle, shot("25-after-leaving"), cx);
        }
        let _ = std::fs::remove_dir_all(&files);

        // Home: plain Signal groups.
        if at("home", "", handle, &app, cx).await {
        let _ = cx.update_window(handle, |_, window, cx| {
            use gpui_kit::component::WindowExt as _;
            window.close_all_dialogs(cx);
            app.update(cx, |a, cx| a.select_server(guild_core::HOME.into(), cx))
        });
        frames(handle, cx).await;
        let _ = capture(handle, shot("07-home-signal-groups"), cx);
        }

        // A new server from the template saved earlier.
        if at("from-template", "", handle, &app, cx).await {
        if let Some(json) = template_json {
            let form = cx.update_window(handle, |_, window, cx| crate::templates::open_from_template(app.clone(), Some(json), window, cx)).ok();
            if let Some(form) = form {
                let _ = cx.update_window(handle, |_, window, cx| form.update(cx, |f, cx| f.set_name("Night Owls (Berlin)", window, cx)));
                frames(handle, cx).await;
                let _ = capture(handle, shot("55b-create-from-template"), cx);
                let _ = cx.update_window(handle, |_, _, cx| form.update(cx, |f, cx| f.debug_creating(cx)));
                frames(handle, cx).await;
                let _ = capture(handle, shot("55c-template-progress"), cx);
                let _ = cx.update_window(handle, |_, window, cx| form.update(cx, |f, cx| f.create(window, cx)));
                settle(cx, 1500).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("55d-server-from-template"), cx);
            }
        }
        }

        // Sam's profile card: his photo and About.
        if at("avatar-viewer", "", handle, &app, cx).await {
        if let Some(aci) = sam_aci {
            let _ = cx.update_window(handle, |_, _, cx| {
                app.update(cx, |a, cx| {
                    a.select_server(guild_core::HOME.to_string(), cx);
                    a.debug_select_channel("Sam", cx);
                    a.debug_card_at(&aci, point(px(420.), px(160.)), cx)
                })
            });
            settle(cx, 500).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("58-profile-card-photo"), cx);
            // A click on the card's photo: full size in the viewer.
            let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_view_face(&aci, "Sam", window, cx)));
            settle(cx, 400).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("58a-avatar-viewer"), cx);
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| {
                a.debug_close_viewer(cx);
                a.debug_close_card(cx)
            }));
        }
        }

        // ------------------------------------- finding someone by username
        if at("usernames", "", handle, &app, cx).await {
        if let (Some(net), Some(v)) = (NET.get(), VANILLA.get()) {
            net.set_username(v, "linus.42");
            let link = "https://signal.me/#eu/tbP0sJq2c3TzXhW9vGmYkR7uNdLfA1eQpZo4iC8yBxVwHnMjKgUs6Ia5Er-_D0lF";
            net.set_username_link(v, link);
            let c = you.clone();
            let people = rt.spawn(async move { c.new_message_people().await }).await.unwrap_or_default();
            let form = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_new_message_with(people, window, cx))).ok();
            if let Some(form) = form {
                let _ = cx.update_window(handle, |_, window, cx| {
                    form.update(cx, |f, cx| {
                        f.debug_username("nobody.11", window, cx);
                        f.find(window, cx)
                    })
                });
                settle(cx, 500).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("65-find-username-none"), cx);
                let _ = cx.update_window(handle, |_, window, cx| {
                    form.update(cx, |f, cx| {
                        f.debug_username("https://signal.me/#eu/tbP0sJq2c3TzX", window, cx);
                        f.find(window, cx)
                    })
                });
                settle(cx, 500).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("65c-username-link-cut"), cx);
                let _ = cx.update_window(handle, |_, window, cx| form.update(cx, |f, cx| f.debug_username(link, window, cx)));
                frames(handle, cx).await;
                let _ = capture(handle, shot("65a-find-username"), cx);
                let _ = cx.update_window(handle, |_, window, cx| form.update(cx, |f, cx| f.find(window, cx)));
                settle(cx, 600).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("65b-found-dm"), cx);
            }
            let _ = cx.update_window(handle, |_, window, cx| {
                use gpui_kit::component::WindowExt as _;
                window.close_all_dialogs(cx);
            });
        }
        }
        // ------------------------------------- our own username (demo's), then none
        if at("own-username", "", handle, &app, cx).await {
        for (name, none) in [("65d-own-username", false), ("65e-own-username-none", true)] {
            if let (true, Some(net)) = (none, NET.get()) {
                net.set_own_username(&you.me(), Default::default());
                settle(cx, 1500).await;
            }
            let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_own_username(window, cx)));
            settle(cx, 400).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot(name), cx);
            let _ = cx.update_window(handle, |_, window, cx| {
                use gpui_kit::component::WindowExt as _;
                window.close_all_dialogs(cx);
            });
        }
        }
        // ------------------------------------------------------ backups
        if at("backups", "", handle, &app, cx).await {
        {
            let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_user_settings(window, cx)));
            frames(handle, cx).await;
            let _ = capture(handle, shot("66-backup-settings"), cx);
            let _ = cx.update_window(handle, |_, window, cx| {
                use gpui_kit::component::WindowExt as _;
                window.close_all_dialogs(cx);
            });
            // How the account's files are kept, above backups: encrypted,
            // and moving them that didn't work (at_rest.rs).
            use guild_core::at_rest::State;
            for (state, name) in [(State::Encrypted, "66j-encrypted-line"), (State::Failed("made up".into()), "66k-not-encrypted-line")] {
                crate::at_rest::debug_state(Some(state));
                let form = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_debug_log(window, cx))).ok();
                frames(handle, cx).await;
                if let Some(f) = &form {
                    let _ = cx.update_window(handle, |_, _, cx| f.update(cx, |f, cx| f.debug_scroll_to_last(8, cx)));
                }
                frames(handle, cx).await;
                let _ = capture(handle, shot(name), cx);
                let _ = cx.update_window(handle, |_, window, cx| {
                    use gpui_kit::component::WindowExt as _;
                    window.close_all_dialogs(cx);
                });
            }
            crate::at_rest::debug_state(None);
            // Temp files only: a backup of the demo account, then the
            // first-run restore screen against a fresh temp dir.
            let tmp = std::env::temp_dir().join(format!("signal-guilds-shots-backup-{}", std::process::id()));
            let _ = std::fs::create_dir_all(&tmp);
            let file = tmp.join(crate::backup::default_name(&crate::app::local_date()));
            let f2 = file.clone();
            let _ = cx.update_window(handle, |_, window, cx| crate::backup::start(app.clone(), f2, window, cx));
            settle(cx, 1500).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("66a-backup-key"), cx);
            let _ = cx.update_window(handle, |_, window, cx| {
                use gpui_kit::component::WindowExt as _;
                window.close_all_dialogs(cx);
            });
            let fresh = tmp.join("fresh-install");
            let me = you.me();
            let opened = cx.update(|cx| {
                gpui_kit::open_window(crate::window_options("sigcord", size(px(crate::link::SIZE.0), px(crate::link::SIZE.1)), cx), cx, move |window, cx| {
                    let form = cx.new(|cx| crate::backup::RestoreForm::new(me, fresh, Default::default(), std::rc::Rc::new(|_| {}), window, cx));
                    cx.new(|cx| {
                        let mut v = crate::link::LinkView::new(None);
                        v.restore(form, cx);
                        v
                    })
                })
            });
            {
                if let Ok((h2, view)) = beside(opened.await, cx) {
                    frames(h2, cx).await;
                    let _ = capture(h2, shot("66b-restore-offer"), cx);
                    let wrong = guild_core::backup::new_key().map(|k| k.0).unwrap_or_default();
                    let f3 = file.clone();
                    let _ = cx.update_window(h2, |_, window, cx| {
                        let form = view.read(cx).restoring();
                        if let Some(form) = form {
                            form.update(cx, |f, cx| {
                                f.debug_fill(f3, &wrong, window, cx);
                                f.restore(window, cx)
                            });
                        }
                    });
                    settle(cx, 800).await;
                    frames(h2, cx).await;
                    let _ = capture(h2, shot("66c-restore-wrong-key"), cx);
                    let _ = cx.update_window(h2, |_, w, _| w.remove_window());
                }
            }
            // Before the app, while the account's files are being encrypted,
            // or can't be opened (at_rest.rs).
            {
                use crate::at_rest::{OpeningView, Show};
                use guild_core::at_rest::{words, Stopped, Trouble};
                let os = words::Os::here();
                let (act, _keep) = tokio::sync::mpsc::unbounded_channel();
                let busy = Show::Busy(words::moving(62, 100, os));
                let opened = cx.update(|cx| gpui_kit::open_window(crate::window_options("sigcord", size(px(560.), px(420.)), cx), cx, move |_, cx| cx.new(|_| OpeningView::new(busy, act))));
                if let Ok((h2, view)) = beside(opened.await, cx) {
                    frames(h2, cx).await;
                    let _ = capture(h2, shot("66d-encrypting"), cx);
                    for (name, trouble, fresh, stuck) in [("66e-key-missing", Trouble::Missing, false, false), ("66f-no-keyring", Trouble::NoKeyStore, true, false), ("66i-key-stuck", Trouble::Refused, false, true)] {
                        let _ = cx.update_window(h2, |_, _, cx| view.update(cx, |v, cx| v.show(Show::Stopped(words::stopped(&Stopped { trouble, fresh, stuck }, if name == "66f-no-keyring" { words::Os::Linux } else { os })), cx)));
                        frames(h2, cx).await;
                        let _ = capture(h2, shot(name), cx);
                    }
                    let _ = cx.update_window(h2, |_, w, _| w.remove_window());
                }
            }
            let _ = std::fs::remove_dir_all(&tmp);
        }
        }

        // ------------------------------------- earlier shared history
        // Stargazers' history came from Ada when we joined; scrolling to the
        // top asks her for the page before it. She has nothing older.
        if at("older-history", "", handle, &app, cx).await {
        if let Some(star) = star_sid.clone() {
            let _ = cx.update_window(handle, |_, _, cx| {
                app.update(cx, |a, cx| {
                    a.select_server(star.0.clone(), cx);
                    a.debug_select_channel("general", cx);
                    a.debug_at_top(cx)
                })
            });
            settle(cx, 500).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("71-older-history-asking"), cx);
            settle(cx, 6500).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("71a-older-history-done"), cx);
        }
        }

        // ------------------------------------------------- a ringing call
        // Linus video-calls us: the line rings (answer on the phone). A
        // message request can't ring, so accept his first.
        if at("ringing", "", handle, &app, cx).await {
        if let (Some(net), Some(v), Some(dm)) = (NET.get(), VANILLA.get(), guild_core::dm_group(&you.me())) {
            if let Some(theirs) = guild_core::dm_group(&guild_core::backend::Backend::me(v)) {
                let you2 = you.clone();
                let r = rt.spawn(async move { you2.answer_request(&theirs, guild_core::backend::RequestAnswer::Accept).await }).await;
                if !matches!(r, Ok(Ok(_))) {
                    tracing::error!("shot step accept linus failed: {r:?}");
                }
            }
            settle(cx, 300).await;
            net.call(v, &dm, guild_core::now_ms(), 77, guild_core::backend::CallUpdate::Ringing { video: true });
            settle(cx, 500).await;
            let _ = cx.update_window(handle, |_, _, cx| {
                app.update(cx, |a, cx| {
                    a.select_server(guild_core::HOME.into(), cx);
                    a.debug_select_channel("Linus", cx)
                })
            });
            frames(handle, cx).await;
            let _ = capture(handle, shot("74-call-ringing"), cx);
        }
        }

        // ------------------------------------------- a group chat's call
        // Someone's in Family's call: its header offers to join.
        if at("group-call", "", handle, &app, cx).await {
        if let Some(calls) = CALLS.get().cloned() {
            let family = cx
                .update_window(handle, |_, _, cx| {
                    app.update(cx, |a, cx| {
                        a.debug_clear_toasts(cx);
                        a.select_server(guild_core::HOME.into(), cx);
                        a.debug_group_of("Family")
                    })
                })
                .ok()
                .flatten();
            if let (Some(family), Some(ada)) = (family, BOTS.get().and_then(|b| b.first()).map(|c| c.me())) {
                // Nobody's in it: Start call, and Ring members (Family is
                // small enough to ring).
                let _ = cx.update_window(handle, |_, _, cx| {
                    app.update(cx, |a, cx| {
                        a.debug_select_channel("Family", cx);
                        a.debug_peek_now(cx)
                    })
                });
                settle(cx, 500).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("82-group-ring-members"), cx);
                calls.seat(&family, &ada);
                let _ = cx.update_window(handle, |_, _, cx| {
                    app.update(cx, |a, cx| {
                        a.debug_select_channel("Family", cx);
                        a.debug_peek_now(cx)
                    })
                });
                settle(cx, 500).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("80b-group-chat-join-call"), cx);
                // Ada rings Family while we're in another chat.
                let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_select_channel("Linus", cx)));
                settle(cx, 200).await;
                calls.ring_from(&family, &ada);
                settle(cx, 300).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("82a-group-ring"), cx);
                let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_decline_ring(cx)));
                settle(cx, 300).await;
                let left = cx.update_window(handle, |_, _, cx| app.read(cx).debug_rings()).unwrap_or(0);
                if left != 0 {
                    tracing::error!("shot step decline ring failed: {left} still ringing");
                }
            }
        }
        }

        // ------------------------------------------------ call links
        // Make one (Book club), paste it to see its name, join: its call
        // view is titled with the link's name. Then ours in their states, a
        // rename, Delete's question, and a call people ask to join.
        if at("call-links", "", handle, &app, cx).await {
        if let Some(calls) = CALLS.get().cloned() {
            let links = cx
                .update_window(handle, |_, window, cx| {
                    app.update(cx, |a, cx| {
                        a.debug_clear_toasts(cx);
                        a.select_server(guild_core::HOME.into(), cx);
                        a.debug_call_links(window, cx)
                    })
                })
                .ok()
                .flatten();
            if let Some(links) = links {
                let _ = cx.update_window(handle, |_, window, cx| links.update(cx, |l, cx| l.debug_create("Book club", window, cx)));
                settle(cx, 400).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("81-call-link-created"), cx);
                let made = cx.update_window(handle, |_, _, cx| links.read(cx).debug_made()).ok().flatten();
                if let Some(link) = made {
                    let _ = cx.update_window(handle, |_, window, cx| links.update(cx, |l, cx| l.debug_paste(&link, window, cx)));
                    settle(cx, 700).await;
                    frames(handle, cx).await;
                    let _ = capture(handle, shot("81a-call-link-join"), cx);
                    let _ = cx.update_window(handle, |_, window, cx| links.update(cx, |l, cx| l.debug_join(window, cx)));
                    settle(cx, 500).await;
                    if let Some(ada) = BOTS.get().and_then(|b| b.first()).map(|c| c.me()) {
                        calls.group_join_by(&ada, false);
                    }
                    settle(cx, 300).await;
                    frames(handle, cx).await;
                    let _ = capture(handle, shot("81b-call-link-call"), cx);
                    let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_leave_voice(cx)));
                    settle(cx, 300).await;
                }
            }
            let mut board = None;
            for (name, title, renaming) in [("81c-call-link-list", "Board meeting", false), ("81d-call-link-rename", "Open house", true), ("81e-call-link-lost", "Reading group", false)] {
                let links = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_call_links(window, cx))).ok().flatten();
                let Some(links) = links else { break };
                settle(cx, 400).await;
                let link = cx.update_window(handle, |_, window, cx| links.update(cx, |l, cx| l.debug_show(title, renaming, window, cx))).ok().flatten();
                board = board.or(link);
                settle(cx, 200).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot(name), cx);
                if renaming {
                    let _ = cx.update_window(handle, |_, window, cx| links.update(cx, |l, cx| l.debug_delete(title, window, cx)));
                    settle(cx, 400).await;
                    frames(handle, cx).await;
                    let _ = capture(handle, shot("81f-call-link-delete"), cx);
                }
                let _ = cx.update_window(handle, |_, window, cx| {
                    use gpui_kit::component::WindowExt as _;
                    window.close_all_dialogs(cx);
                });
                settle(cx, 300).await;
            }
            // Ours: two ask to join. Someone else's: we wait.
            for (name, link, wait) in [("81g-call-link-asking", board, 2600), ("81h-call-link-waiting", Some(guild_core::calls::their_demo_link()), 400)] {
                let Some(link) = link else { continue };
                let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_join_link(link, cx)));
                settle(cx, wait).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot(name), cx);
                let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_leave_voice(cx)));
                settle(cx, 400).await;
            }
            let _ = cx.update_window(handle, |_, window, cx| {
                use gpui_kit::component::WindowExt as _;
                window.close_all_dialogs(cx);
            });
        }
        }

        // ------------------------------------------------ 1:1 voice calls
        // The demo acts calls out: Ada rings at 0.6 s and picks up at 3.6 s.
        if at("one-to-one-calls", "", handle, &app, cx).await {
        if let Some(calls) = CALLS.get().cloned() {
            let _ = cx.update_window(handle, |_, _, cx| {
                app.update(cx, |a, cx| {
                    a.debug_clear_toasts(cx);
                    a.select_server(guild_core::HOME.into(), cx);
                    a.debug_select_channel("Ada", cx);
                    a.debug_call_here(cx)
                })
            });
            settle(cx, 1500).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("79-call-outgoing-ringing"), cx);
            // Connected: the timer runs; we mute, and so does Ada.
            settle(cx, 4200).await;
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_call_mute(cx)));
            calls.remote_muted(true);
            settle(cx, 300).await;
            frames(handle, cx).await;
            let phase = cx.update_window(handle, |_, _, cx| app.read(cx).debug_call_phase()).ok().flatten();
            if phase.as_deref() != Some("Connected") {
                tracing::error!("shot step call connect failed: {phase:?}");
            }
            let _ = capture(handle, shot("79a-call-connected"), cx);
            // Video: Ada's camera big (made up), ours small.
            calls.remote_video(true, false);
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_camera(cx)));
            settle(cx, 400).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("79d-call-video"), cx);
            calls.remote_video(false, false);
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_stop_video(cx)));
            settle(cx, 200).await;
            // Hung up: why, for a moment, and the call's line in the chat.
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_hang_up(cx)));
            settle(cx, 800).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("79b-call-ended"), cx);
            // Grace calls us.
            if let Some(grace) = BOTS.get().and_then(|b| b.get(1)).map(|g| g.me()) {
                settle(cx, 300).await;
                calls.ring(&grace);
                settle(cx, 400).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot("79c-call-incoming"), cx);
                // Declined: the card just goes.
                let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_hang_up(cx)));
                settle(cx, 300).await;
            }
        }
        }

        // What only Signal sends, stories, the friend map, groups in
        // common, reporting, Mac updates, Create sticker pack and plain
        // groups: each from the demo as it opens.
        run_apart(handle, &dir, cx).await;
        finish(&dir, cx);
    })
    .detach();
}

/// Every screen of the first window, light and dark.
const LINKING: [(&str, bool, entry::Seen); 16] = [
    ("82link-code-light", false, entry::Seen::Code),
    ("82link-code-dark", true, entry::Seen::Code),
    ("82link-store-light", false, entry::Seen::Store),
    ("82link-store-dark", true, entry::Seen::Store),
    ("82link-narrow-light", false, entry::Seen::Narrow),
    ("82link-coming-light", false, entry::Seen::Coming),
    ("82link-help-light", false, entry::Seen::At(guild_core::entry::At::Help)),
    ("82link-help-dark", true, entry::Seen::At(guild_core::entry::At::Help)),
    ("82link-lost-light", false, entry::Seen::At(guild_core::entry::At::Lost)),
    ("82link-ran-out-light", false, entry::Seen::At(guild_core::entry::At::RanOut)),
    ("82link-no-room-dark", true, entry::Seen::At(guild_core::entry::At::NoRoom)),
    ("82link-no-number-light", false, entry::Seen::At(guild_core::entry::At::NoNumber)),
    ("82link-offline-light", false, entry::Seen::At(guild_core::entry::At::Offline)),
    ("82link-failed-light", false, entry::Seen::At(guild_core::entry::At::Failed)),
    ("82link-hello-light", false, entry::Seen::Hello),
    ("82link-hello-dark", true, entry::Seen::Hello),
];

/// The parts kept apart (`APART`) this run wants, one after another, each
/// by a copy of this program on a demo of its own, asked for only that
/// part's states (so it takes that part's own start, above). This window
/// is minimised meanwhile: on Linux the pictures are read back from the
/// screen, where it could cover theirs. Not on Windows, where they're drawn
/// off screen: there the window is minimised while this holds the app (Wine
/// does it at once for the window's own thread), so GPUI can't take its
/// move and logs "RefCell already borrowed".
async fn run_apart(handle: AnyWindowHandle, dir: &std::path::Path, cx: &mut AsyncApp) {
    // A copy never starts copies.
    if std::env::var_os("SIGNAL_GUILDS_SHOTS_APART").is_some() {
        return;
    }
    let _real = clock::real();
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(e) => return tracing::error!("shots kept apart: no program to run: {e}"),
    };
    let wanted = only().map_or_else(all_names, |o| o.hits.clone());
    // A part with no states here (93 and 95 on a Mac) isn't started.
    let mut parts: Vec<(&str, String)> = APART
        .iter()
        .map(|part| (*part, wanted.iter().copied().filter(|n| n.starts_with(part) && apart(n)).collect::<Vec<_>>().join(",")))
        .filter(|(_, names)| !names.is_empty())
        .collect();
    if parts.is_empty() {
        return;
    }
    if cfg!(not(windows)) {
        let _ = cx.update_window(handle, |_, window, _| window.minimize_window());
    }
    // Several at once where their windows are drawn off screen and the
    // waits don't take real time.
    let at_once = if cfg!(target_os = "macos") { 4 } else { 1 };
    parts.reverse();
    let parts = std::sync::Arc::new(Mutex::new(parts));
    let next = move || parts.lock().unwrap_or_else(|e| e.into_inner()).pop();
    let running: Vec<_> = (0..at_once)
        .map(|_| {
            let (exe, dir, next) = (exe.clone(), dir.to_path_buf(), next.clone());
            cx.background_executor().spawn(async move {
                while let Some((part, names)) = next() {
                    tracing::info!("shots {part}*: on a demo of their own");
                    let ran = std::process::Command::new(&exe)
                        .args(["--demo", "--screenshot"])
                        .arg(&dir)
                        .env("SIGNAL_GUILDS_SHOTS_ONLY", names)
                        .env("SIGNAL_GUILDS_SHOTS_APART", "1")
                        .status();
                    if !ran.as_ref().is_ok_and(|s| s.success()) {
                        tracing::error!("shots {part}*: {ran:?}");
                    }
                }
            })
        })
        .collect();
    for r in running {
        r.await;
    }
}

/// Quit, naming any state asked for (all of them, unfiltered) that no
/// picture was saved for since this run started, here or by a copy.
fn finish(dir: &std::path::Path, cx: &mut AsyncApp) {
    if std::env::var_os("SIGNAL_GUILDS_SHOTS_APART").is_none() {
        let since = *STARTED.get_or_init(files_now);
        let wanted = only().map_or_else(all_names, |o| o.hits.clone());
        let fresh = |n: &str| std::fs::metadata(dir.join(format!("{n}.png"))).and_then(|m| m.modified()).is_ok_and(|t| t >= since);
        let missing: Vec<&str> = wanted.iter().copied().filter(|n| !fresh(n)).collect();
        if missing.is_empty() {
            tracing::info!("SGSHOT rendered all {} state(s)", wanted.len());
        } else {
            tracing::error!("SGSHOT not rendered ({} of {}): {}", missing.len(), wanted.len(), missing.join(" "));
        }
    }
    if let Some(dir) = TEMP.get() {
        let _ = std::fs::remove_dir_all(dir);
    }
    let _ = cx.update(|cx| cx.quit());
}

/// A file named `name` that gives 4096 bytes at once and the rest (its
/// end) only once the returned value is dropped: a pipe, standing in for a
/// slow disk (10da). Unix: a FIFO in `dir`.
#[cfg(unix)]
fn slow_file(dir: &std::path::Path, name: &str) -> Option<(PathBuf, Box<dyn std::any::Any>)> {
    let pipe = dir.join(name);
    // One left by an earlier run with this process id would refuse mkfifo.
    let _ = std::fs::remove_file(&pipe);
    if !std::process::Command::new("mkfifo").arg(&pipe).status().is_ok_and(|s| s.success()) {
        return None;
    }
    let p = pipe.clone();
    let (done, wait) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {
        if let Ok(mut f) = std::fs::OpenOptions::new().write(true).open(&p) {
            let _ = std::io::Write::write_all(&mut f, &[b'%'; 4096]);
            let _ = wait.recv();
        }
    });
    Some((pipe, Box::new(done)))
}

/// Windows has no FIFO (`mkfifo` isn't there, so 10da went undrawn): a
/// named pipe, `\\.\pipe\{name}`. Each opening is a connection of its
/// own, and the composer's size opens it too (std's metadata does, on
/// Windows) before the copy opens it to read, so a few wait at once; each
/// gets the 4096 bytes as it comes.
#[cfg(windows)]
fn slow_file(_dir: &std::path::Path, name: &str) -> Option<(PathBuf, Box<dyn std::any::Any>)> {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt as _;
    use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _};
    use std::sync::Arc;
    #[link(name = "kernel32")]
    extern "system" {
        fn CreateNamedPipeW(name: *const u16, open_mode: u32, pipe_mode: u32, instances: u32, out_size: u32, in_size: u32, timeout: u32, security: *mut c_void) -> *mut c_void;
        fn ConnectNamedPipe(pipe: *mut c_void, overlapped: *mut c_void) -> i32;
    }
    const PIPE_ACCESS_OUTBOUND: u32 = 2;
    const PIPE_UNLIMITED_INSTANCES: u32 = 255;
    const ERROR_PIPE_CONNECTED: i32 = 535;
    /// The connections made; dropped, each ends (the copy reads its end).
    struct Held(Arc<Mutex<Vec<std::fs::File>>>);
    impl Drop for Held {
        fn drop(&mut self) {
            self.0.lock().unwrap_or_else(|e| e.into_inner()).clear();
        }
    }
    let pipe = PathBuf::from(format!(r"\\.\pipe\{name}"));
    let wide: Vec<u16> = pipe.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let held = Arc::new(Mutex::new(vec![]));
    for i in 0..4 {
        // SAFETY: a NUL-terminated name and no security attributes; the
        // handle is checked, then owned by the File.
        let h = unsafe { CreateNamedPipeW(wide.as_ptr(), PIPE_ACCESS_OUTBOUND, 0, PIPE_UNLIMITED_INSTANCES, 1 << 16, 0, 0, std::ptr::null_mut()) };
        if h as isize == -1 {
            tracing::warn!("shots: no named pipe for {name}: {}", std::io::Error::last_os_error());
            if i == 0 {
                return None;
            }
            break;
        }
        // SAFETY: a valid handle of ours, given to the File to own.
        let mut end = unsafe { std::fs::File::from_raw_handle(h) };
        let held = held.clone();
        // One that's never opened waits on for as long as the run lasts.
        std::thread::spawn(move || {
            // SAFETY: the pipe's own handle, still open (the File has it).
            let joined = unsafe { ConnectNamedPipe(end.as_raw_handle(), std::ptr::null_mut()) } != 0
                || std::io::Error::last_os_error().raw_os_error() == Some(ERROR_PIPE_CONNECTED);
            if joined {
                let _ = std::io::Write::write_all(&mut end, &[b'%'; 4096]);
                held.lock().unwrap_or_else(|e| e.into_inner()).push(end);
            }
        });
    }
    Some((pipe, Box::new(Held(held))))
}

/// Create sticker pack (app/sticker_maker.rs): a pack of three (the test
/// owl on its busy background, a drawn face, an animation), a square
/// chosen, the owl cut out by the shipped model and outlined, the emoji
/// picker over it, published on the demo's network, and the list.
async fn sticker_maker(handle: AnyWindowHandle, app: &Entity<GuildApp>, shot: &impl Fn(&str) -> PathBuf, cx: &mut AsyncApp) {
    let pictures = vec![
        include_bytes!("../../../crates/guild-core/tests/fixtures/sticker_subject.png").to_vec(),
        guild_core::png::draw_emoji(240, 0x3D5AFE, guild_core::png::Face::Star),
        guild_core::png::bouncing_emoji(128, 0xB57EDC, guild_core::png::Face::Heart, 4),
    ];
    let step = |what: &'static str, cx: &mut AsyncApp| {
        let _ = cx.update_window(handle, |_, w, cx| app.update(cx, |a, cx| a.debug_sticker_maker(what, &pictures, w, cx)));
    };
    // Until the maker has made its pictures (and its cut-out).
    async fn idle(handle: AnyWindowHandle, app: &Entity<GuildApp>, cx: &mut AsyncApp) {
        let t = Instant::now();
        loop {
            for _ in 0..3 {
                let _ = cx.update_window(handle, |_, w, cx| w.draw(cx).clear(cx));
                settle(cx, 60).await;
            }
            if !cx.update_window(handle, |_, _, cx| app.read(cx).debug_sticker_maker_busy()).unwrap_or(false) || t.elapsed() > Duration::from_secs(60) {
                break;
            }
        }
        frames(handle, cx).await;
    }
    for what in ["open", "new:Night Birds", "add", "emoji-all:🦉,⭐,💜", "select:1"] {
        step(what, cx);
    }
    idle(handle, app, cx).await;
    let _ = capture(handle, shot("89-sticker-maker-pack"), cx);
    step("select:2", cx);
    step("square", cx);
    idle(handle, app, cx).await;
    let _ = capture(handle, shot("89a-sticker-maker-square"), cx);
    step("select:1", cx);
    step("cutout", cx);
    idle(handle, app, cx).await;
    step("outline", cx);
    idle(handle, app, cx).await;
    let _ = capture(handle, shot("89b-sticker-maker-cutout"), cx);
    step("emoji", cx);
    idle(handle, app, cx).await;
    let _ = capture(handle, shot("89c-sticker-maker-emoji"), cx);
    let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_sticker_maker_close_picker(cx)));
    step("publish", cx);
    idle(handle, app, cx).await;
    // It opens in the pack view; closed, the maker's link and servers.
    let t = Instant::now();
    while cx.update_window(handle, |_, _, cx| app.read(cx).debug_sticker_pack_view().is_none()).unwrap_or(false) && t.elapsed() < Duration::from_secs(10) {
        settle(cx, 60).await;
    }
    frames(handle, cx).await;
    let _ = capture(handle, shot("89d-sticker-maker-published-pack"), cx);
    let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_close_sticker_pack(cx)));
    frames(handle, cx).await;
    let _ = capture(handle, shot("89d-sticker-maker-published"), cx);
    step("list", cx);
    idle(handle, app, cx).await;
    let _ = capture(handle, shot("89e-sticker-maker-list"), cx);
    step("close", cx);
}

/// What only official Signal sends (app/special.rs), from the demo: in
/// Grace's chat her story reply and reaction, a gift badge and a payment;
/// in Family, Linus's shared contact (Ada's: Message opens her chat) and
/// a newer Signal's message. A filtered run for only these starts here.
async fn signal_only(handle: AnyWindowHandle, app: &Entity<GuildApp>, shot: &impl Fn(&str) -> PathBuf, cx: &mut AsyncApp) {
    for (chat, name) in [("Grace", "84-signal-only-dm"), ("Family", "84a-signal-only-contact")] {
        let _ = cx.update_window(handle, |_, _, cx| {
            app.update(cx, |a, cx| {
                a.select_server(guild_core::HOME.into(), cx);
                a.debug_select_channel(chat, cx)
            })
        });
        // The contact's photo loads like any attachment: draw a few times.
        for _ in 0..6 {
            let _ = cx.update_window(handle, |_, w, cx| w.draw(cx).clear(cx));
            settle(cx, 150).await;
        }
        frames(handle, cx).await;
        let _ = capture(handle, shot(name), cx);
    }
}

/// Stories (app/stories/), from the demo's: the list, Ada's text story and
/// her photo, Grace's with a link, Linus's to Family, ours with who's
/// viewed it, and the composer. Each holds still for its picture.
async fn stories(handle: AnyWindowHandle, app: &Entity<GuildApp>, shot: &impl Fn(&str) -> PathBuf, cx: &mut AsyncApp) {
    let steps = [
        ("85-stories-list", "list"),
        ("85a-story-text", "row:Ada"),
        ("85b-story-photo", "next"),
        ("85c-story-link", "row:Grace"),
        ("85d-story-group", "row:Family"),
        ("85e-story-views", "views"),
        ("85f-story-composer", "compose:Out for a walk by the water"),
        // Their questions, core's (the phone's too).
        ("85g-stories-off-confirm", "ask:off"),
        ("85h-story-hide-confirm", "ask:hide:Ada"),
        ("85i-story-delete-confirm", "ask:delete"),
    ];
    for (name, what) in steps {
        let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_stories(what, window, cx)));
        // Photos and faces load like any attachment: draw a few times.
        for _ in 0..6 {
            let _ = cx.update_window(handle, |_, w, cx| w.draw(cx).clear(cx));
            settle(cx, 150).await;
        }
        frames(handle, cx).await;
        let _ = capture(handle, shot(name), cx);
    }
    let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_close_stories(cx)));
}

/// The friend map: the demo's made-up friends around the Marina, on
/// recorded OpenFreeMap tiles (no network). It opens over whatever the app
/// shows, so a filtered run for only these starts here at once.
async fn friend_map(handle: AnyWindowHandle, app: &Entity<GuildApp>, shot: &impl Fn(&str) -> PathBuf, cx: &mut AsyncApp) {
    let map = cx.update_window(handle, |_, window, cx| crate::friend_map::open(app.clone(), window, cx)).ok();
    if let Some(map) = map {
        for _ in 0..20 {
            settle(cx, 150).await;
            let _ = cx.update_window(handle, |_, w, cx| w.draw(cx).clear(cx));
            if !clock::held() && cx.update(|cx| map.read(cx).debug_loaded() >= 4) {
                break;
            }
        }
        frames(handle, cx).await;
        let _ = capture(handle, shot("83-friend-map"), cx);
        let steps: [(&str, Box<dyn Fn(&mut crate::friend_map::MapScreen, &mut Context<crate::friend_map::MapScreen>)>); 28] = [
            ("83a-friend-map-pin", Box::new(|m, cx| m.debug_select("Ada", cx))),
            ("83b-friend-map-on-my-way", Box::new(|m, cx| m.debug_select("Grace", cx))),
            // Stickers: ours, a friend's, and one being put up.
            ("83i-friend-map-sticker", Box::new(|m, cx| m.debug_open_sticker(true, cx))),
            ("83j-friend-map-sticker-friend", Box::new(|m, cx| m.debug_open_sticker(false, cx))),
            ("83k-friend-map-sticker-put", Box::new(|m, cx| m.debug_put_sticker(37.80150, -122.44420, cx))),
            ("83l-friend-map-sticker-chosen", Box::new(|m, cx| m.debug_choose_art(cx))),
            ("83c-friend-map-sharing", Box::new(|m, cx| m.debug_edit_share("Grace", cx))),
            ("83m-friend-map-share-picker", Box::new(|m, cx| m.debug_share_picker(cx))),
            ("83d-friend-map-place", Box::new(|m, cx| m.debug_pick(37.80150, -122.44420, cx))),
            ("83e-friend-map-footprint", Box::new(|m, cx| m.debug_tab(crate::friend_map::Tab::Footprint, true, cx))),
            ("83f-friend-map-places", Box::new(|m, cx| m.debug_tab(crate::friend_map::Tab::Places, false, cx))),
            ("83n-friend-map-settings", Box::new(|m, cx| m.debug_tab(crate::friend_map::Tab::Settings, false, cx))),
            ("83o-friend-map-colours", Box::new(|m, cx| m.debug_colours("night", cx))),
            ("83p-friend-map-turned", Box::new(|m, cx| m.debug_turn(35.0, cx))),
            ("83q-friend-map-usual-colours", Box::new(|m, cx| (m.debug_colours(guild_map::palette::AUTO, cx), m.debug_turn(0.0, cx)).1)),
            ("83u-friend-map-story", Box::new(|m, cx| m.debug_extra("story", cx))),
            ("83v-friend-map-seen-as", Box::new(|m, cx| m.debug_extra("seen", cx))),
            ("83w-friend-map-explored", Box::new(|m, cx| m.debug_extra("explored", cx))),
            ("83x-friend-map-recap", Box::new(|m, cx| m.debug_extra("recap", cx))),
            ("83xa-friend-map-recap-squares", Box::new(|m, cx| m.debug_extra("squares", cx))),
            ("83y-friend-map-closest", Box::new(|m, cx| m.debug_tab(crate::friend_map::Tab::Closest, false, cx))),
            ("83ya-friend-map-listening", Box::new(|m, cx| m.debug_tab(crate::friend_map::Tab::Listening, false, cx))),
            ("83z-friend-map-favourites", Box::new(|m, cx| m.debug_tab(crate::friend_map::Tab::Favourites, false, cx))),
            ("83za-friend-map-protected", Box::new(|m, cx| m.debug_extra("gates", cx))),
            ("83r-friend-map-edge", Box::new(|m, cx| m.debug_go(37.8300, -122.4700, 13.0, cx))),
            ("83s-friend-map-light", Box::new(|m, cx| m.debug_go(37.8020, -122.4460, 15.0, cx))),
            ("83t-friend-map-light-card", Box::new(|m, cx| m.debug_select("Grace", cx))),
            ("83g-friend-map-onboarding", Box::new(|m, cx| m.debug_onboarding(true, cx))),
        ];
        for (name, step) in steps {
            let light = name.contains("-light");
            let _ = cx.update(|cx| crate::appearance::choose(crate::appearance::Choice::Theme(if light { crate::theme::ThemeId::Light } else { crate::theme::DEFAULT }), cx));
            let _ = cx.update_window(handle, |_, _, cx| map.update(cx, |m, cx| step(m, cx)));
            // Another place's tiles come, and then its names.
            if name.contains("edge") || light || name.starts_with("83v") || name.starts_with("83w") {
                for _ in 0..if name.starts_with("83w") { 6 } else { 2 } {
                    draw_awhile(handle, cx).await;
                }
            }
            settle(cx, 400).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot(name), cx);
        }
        if only().is_none_or(|o| o.hits.iter().any(|h| h.starts_with("83zv") || h.starts_with("83zw") || h.starts_with("83zx") || h.starts_with("83zz"))) {
            map_frames(handle, &map, shot, cx).await;
        }
        // Linux and Windows: this computer sends our location, but its
        // system gives none.
        if cfg!(not(target_os = "macos")) {
            let why = guild_core::friend_map::no_location::NoLocation::SwitchedOff;
            let _ = cx.update_window(handle, |_, _, cx| map.update(cx, |m, cx| m.debug_no_location(Some(why), cx)));
            settle(cx, 400).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot("83h-friend-map-no-location"), cx);
            let _ = cx.update_window(handle, |_, _, cx| map.update(cx, |m, cx| m.debug_no_location(None, cx)));
        }
    }
    let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.leave_map(cx)));
}

/// This thread's own CPU time so far (ms): unlike the clock, it says little
/// of what else this machine is building.
fn thread_ms() -> f64 {
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" {
            fn clock_gettime_nsec_np(clock: std::ffi::c_int) -> u64;
        }
        const CLOCK_THREAD_CPUTIME_ID: std::ffi::c_int = 16;
        // SAFETY: it takes a number and gives one.
        unsafe { clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID) as f64 / 1e6 }
    }
    #[cfg(not(target_os = "macos"))]
    0.0
}

/// The map in a full window, and what a frame of it costs while it moves:
/// the usual one and the slowest twentieth, as those are what's felt.
async fn map_frames(handle: AnyWindowHandle, map: &Entity<crate::friend_map::MapScreen>, shot: &impl Fn(&str) -> PathBuf, cx: &mut AsyncApp) {
    let was = cx.update_window(handle, |_, w, _| {
        let was = w.viewport_size();
        w.resize(size(px(1728.), px(1080.)));
        was
    });
    let _ = cx.update_window(handle, |_, _, cx| map.update(cx, |m, cx| {
        // The states before may have left the welcome page over the map.
        m.debug_onboarding(false, cx);
        m.debug_go(37.8020, -122.4460, 15.0, cx)
    }));
    for _ in 0..3 {
        draw_awhile(handle, cx).await;
    }
    // Nothing of ours is in front, and macOS slows such an app down several
    // times over: the figures would be App Nap's.
    #[cfg(target_os = "macos")]
    let awake = {
        use objc2_foundation::{ns_string, NSActivityOptions, NSProcessInfo};
        NSProcessInfo::processInfo().beginActivityWithOptions_reason(NSActivityOptions::UserInitiated | NSActivityOptions::LatencyCritical, ns_string!("Timing the map"))
    };
    type Do = fn(&mut crate::friend_map::MapScreen, f64, &mut Context<crate::friend_map::MapScreen>);
    let nothing: Do = |_, _, _| {};
    let pan: Do = |m, way, cx| m.debug_pan(6.0 * way, 3.0 * way, cx);
    let flick: Do = |m, way, cx| m.debug_pan(45.0 * way, 20.0 * way, cx);
    let zoom: Do = |m, way, cx| m.debug_zoom(0.03 * way, cx);
    let turn: Do = |m, way, cx| m.debug_turn(m.debug_bearing() + way, cx);
    let states: [(&str, Do, Do); 15] = [
        ("panned", nothing, pan),
        ("panned fast", nothing, flick),
        ("zoomed", nothing, zoom),
        ("turned", nothing, turn),
        ("at a slant, panned", |m, _, cx| m.debug_turn(35.0, cx), pan),
        ("a card open, panned", |m, _, cx| (m.debug_turn(0.0, cx), m.debug_select("Ada", cx)).1, pan),
        ("explored, panned", |m, _, cx| m.debug_extra("explored", cx), pan),
        ("explored, zoomed", nothing, zoom),
        ("explored, all drawn anew, panned", |m, _, cx| m.debug_anew(true, cx), pan),
        ("all drawn anew, panned", |m, _, cx| m.debug_go(37.8020, -122.4460, 15.0, cx), pan),
        ("all drawn anew, turned", nothing, turn),
        // Over the city, four times the streets.
        ("downtown, all drawn anew, panned", |m, _, cx| m.debug_go(37.7850, -122.4200, 14.0, cx), pan),
        ("downtown, all drawn anew, turned", nothing, turn),
        ("downtown, panned", |m, _, cx| m.debug_anew(false, cx), pan),
        ("downtown, turned", nothing, turn),
    ];
    for (what, step, act) in states {
        if clock::held() {
            break;
        }
        let _ = cx.update_window(handle, |_, _, cx| map.update(cx, |m, cx| step(m, 0.0, cx)));
        // Every picture there, and nothing on its way.
        for _ in 0..40 {
            draw_awhile(handle, cx).await;
            if cx.update(|cx| map.read(cx).debug_cells().1) == 0 {
                break;
            }
        }
        let (mut took, mut busy, mut live) = (vec![], vec![], 0);
        for i in 0..120 {
            // Out and back.
            let way = if i < 60 { 1.0 } else { -1.0 };
            let _ = cx.update_window(handle, |_, _, cx| map.update(cx, |m, cx| act(m, way, cx)));
            let (t, c) = (Instant::now(), thread_ms());
            let _ = cx.update_window(handle, |_, w, cx| w.draw(cx).clear(cx));
            busy.push(thread_ms() - c);
            took.push(t.elapsed().as_secs_f64() * 1000.0);
            live += cx.update(|cx| map.read(cx).debug_live()) as u32;
            settle(cx, 8).await;
        }
        for t in [&mut took, &mut busy] {
            t.sort_by(f64::total_cmp);
        }
        let (n, _, bytes) = cx.update(|cx| map.read(cx).debug_cells());
        perf(&format!(
            "map 1728x1080, {what}: CPU {:.1} ms a frame, 1 in 20 over {:.1}, worst {:.1}; on the clock {:.1}, {:.1}; {live} of 120 partly drawn anew; {n} pictures, {} MB",
            busy[60], busy[114], busy[119], took[60], took[114], bytes >> 20
        ));
    }
    #[cfg(target_os = "macos")]
    // SAFETY: the activity begun above, ended once.
    unsafe {
        objc2_foundation::NSProcessInfo::processInfo().endActivity(&awake)
    };
    // As it looks on the way, without waiting for the sharp ones.
    let moving: [(&str, Do, usize); 3] = [
        ("83zv-friend-map-zooming", |m, _, cx| m.debug_zoom(-0.12, cx), 10),
        ("83zw-friend-map-flicked", |m, _, cx| m.debug_pan(120.0, 60.0, cx), 8),
        ("83zx-friend-map-turning", |m, _, cx| m.debug_turn(m.debug_bearing() + 3.0, cx), 10),
    ];
    for (name, act, times) in moving {
        let _ = cx.update_window(handle, |_, _, cx| {
            map.update(cx, |m, cx| {
                m.debug_anew(false, cx);
                m.debug_turn(0.0, cx);
                m.debug_go(37.8020, -122.4460, 15.0, cx)
            })
        });
        for _ in 0..4 {
            draw_awhile(handle, cx).await;
        }
        for _ in 0..times {
            let _ = cx.update_window(handle, |_, _, cx| map.update(cx, |m, cx| act(m, 0.0, cx)));
            let _ = cx.update_window(handle, |_, w, cx| w.draw(cx).clear(cx));
            settle(cx, 16).await;
        }
        let _ = capture(handle, shot(name), cx);
    }
    let _ = cx.update_window(handle, |_, _, cx| map.update(cx, |m, cx| m.debug_turn(0.0, cx)));
    // Last: a filtered run ends with its last picture.
    let _ = cx.update_window(handle, |_, _, cx| map.update(cx, |m, cx| m.debug_go(37.8020, -122.4460, 15.0, cx)));
    draw_awhile(handle, cx).await;
    draw_awhile(handle, cx).await;
    let _ = capture(handle, shot("83zz-friend-map-full"), cx);
    if let Ok(was) = was {
        let _ = cx.update_window(handle, |_, w, _| w.resize(was));
    }
}

/// Profiles and photos load like any attachment: draw a few times.
async fn draw_awhile(handle: AnyWindowHandle, cx: &mut AsyncApp) {
    for _ in 0..6 {
        let _ = cx.update_window(handle, |_, w, cx| w.draw(cx).clear(cx));
        settle(cx, 150).await;
    }
    frames(handle, cx).await;
}

/// Groups in common (app/in_common.rs): Ada's profile card (Night Owls and
/// its channels she's in, Book Club), Linus's member panel, the top of
/// Ada's 1:1 chat, a stranger's request with nothing in common, the
/// friend map's card counting Ada's and then listing them, and Book Club
/// opened from it. A
/// filtered run for only these starts here.
async fn in_common(handle: AnyWindowHandle, app: &Entity<GuildApp>, shot: &impl Fn(&str) -> PathBuf, cx: &mut AsyncApp) {
    let night_owls = cx.update(|cx| app.read(cx).client.servers().into_iter().find(|s| s.name == "Night Owls").map(|s| s.id));
    let _ = cx.update_window(handle, |_, _, cx| {
        app.update(cx, |a, cx| {
            if let Some(sid) = night_owls.clone() {
                a.select_server(sid, cx);
            }
            a.debug_select_channel("general", cx);
        })
    });
    draw_awhile(handle, cx).await;
    let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_show_user("Ada", cx)));
    draw_awhile(handle, cx).await;
    let _ = capture(handle, shot("86-in-common-profile-card"), cx);
    let _ = cx.update_window(handle, |_, _, cx| {
        app.update(cx, |a, cx| {
            a.debug_close_user_card(cx);
            a.debug_select_member("Linus", cx);
        })
    });
    draw_awhile(handle, cx).await;
    let _ = capture(handle, shot("86a-in-common-member-panel"), cx);
    let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_open_dm_with("Ada", cx)));
    draw_awhile(handle, cx).await;
    let _ = capture(handle, shot("86b-in-common-dm-intro"), cx);
    // Rin, a stranger, writes first: a request, and nothing in common.
    let (you, rt) = cx.update(|cx| (app.read(cx).client.me(), app.read(cx).rt.clone()));
    if let Some(net) = NET.get() {
        let rin = net.account("Rin");
        if let Some(dm) = guild_core::ids::dm_group(&you) {
            let msg = guild_core::OutgoingMessage { body: "hi! is this the owl-watching group?".into(), ..Default::default() };
            let _ = rt.spawn(async move { guild_core::Backend::send(&rin, &dm, msg).await }).await;
        }
    }
    settle(cx, 400).await;
    let _ = cx.update_window(handle, |_, _, cx| {
        app.update(cx, |a, cx| {
            a.select_server(guild_core::HOME.into(), cx);
            a.debug_select_channel("Rin", cx);
        })
    });
    draw_awhile(handle, cx).await;
    let _ = capture(handle, shot("86c-in-common-request"), cx);
    let map = cx.update_window(handle, |_, window, cx| crate::friend_map::open(app.clone(), window, cx)).ok();
    if let Some(map) = map {
        for _ in 0..20 {
            settle(cx, 150).await;
            let _ = cx.update_window(handle, |_, w, cx| w.draw(cx).clear(cx));
            if !clock::held() && cx.update(|cx| map.read(cx).debug_loaded() >= 4) {
                break;
            }
        }
        let _ = cx.update_window(handle, |_, _, cx| map.update(cx, |m, cx| m.debug_select("Ada", cx)));
        settle(cx, 400).await;
        draw_awhile(handle, cx).await;
        let _ = capture(handle, shot("86d-in-common-map-card"), cx);
        let _ = cx.update_window(handle, |_, _, cx| map.update(cx, |m, cx| m.debug_in_common(true, cx)));
        draw_awhile(handle, cx).await;
        let _ = capture(handle, shot("86e-in-common-map-list"), cx);
    }
    // A click on Book Club there: the map closes and the chat opens.
    let ada = BOTS.get().and_then(|b| b.first()).map(|c| c.me().0).unwrap_or_default();
    let _ = cx.update_window(handle, |_, _, cx| {
        app.update(cx, |a, cx| a.debug_open_in_common(&ada, "group", cx))
    });
    draw_awhile(handle, cx).await;
    let _ = capture(handle, shot("86f-in-common-opened"), cx);
    // Many groups with Ada: a few on her card, then all of them, searched.
    let client = cx.update(|cx| app.read(cx).client.clone());
    let _ = rt
        .spawn(async move {
            for i in 1..=69 {
                let ask = guild_core::new_group::NewGroupAsk { key: format!("many-{i}"), title: format!("Owl walk {i}"), photo: None, members: vec![ada.clone()], message: None, existing: None };
                if let Err(e) = client.create_plain_group(&ask).await {
                    tracing::error!("shot step many groups failed: {e}");
                }
            }
        })
        .await;
    settle(cx, 400).await;
    let _ = cx.update_window(handle, |_, _, cx| {
        app.update(cx, |a, cx| {
            if let Some(s) = a.client.servers().into_iter().find(|s| s.name.starts_with("Night Owls")) {
                a.select_server(s.id, cx);
            }
            a.debug_show_user("Ada", cx);
        })
    });
    draw_awhile(handle, cx).await;
    let _ = capture(handle, shot("86g-in-common-many"), cx);
    let who = BOTS.get().and_then(|b| b.first()).map(|c| c.me()).unwrap_or_default();
    let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_in_common_all(&who, window, cx)));
    draw_awhile(handle, cx).await;
    let _ = capture(handle, shot("86h-in-common-all"), cx);
}

/// Reporting (app/reports.rs), on the demo's two reports from Grace: the
/// report form for Linus's message (and what it says for a report about
/// a child), Report in a member's menu, the server menu's Reports and the
/// moderators' list, and Signal's Report Spam on Linus's Family group.
/// Nothing is sent: the forms are shown, not submitted. Runs apart
/// (`APART`), from the demo as it opens.
async fn reports(handle: AnyWindowHandle, app: &Entity<GuildApp>, shot: &impl Fn(&str) -> PathBuf, cx: &mut AsyncApp) {
    let (client, rt) = cx.update(|cx| (app.read(cx).client.clone(), app.read(cx).rt.clone()));
    // Not "Night Owls (Berlin)", the copy made from its template, which
    // has no reports.
    let Some(sid) = client.servers().into_iter().find(|s| s.name.starts_with("Night Owls") && !s.name.ends_with("(Berlin)")).map(|s| guild_core::ServerId(s.id)) else { return };
    if !client.is_moderator(&sid) {
        if let Some(ada) = BOTS.get().and_then(|b| b.first()).cloned() {
            let (s2, me) = (sid.clone(), client.me());
            if let Ok(Err(e)) = rt.spawn(async move { ada.transfer_ownership(&s2, &me).await }).await {
                tracing::error!("shot step hand back failed: {e}");
            }
            settle(cx, 400).await;
        }
    }
    let _ = cx.update_window(handle, |_, _, cx| {
        app.update(cx, |a, cx| {
            a.debug_close_menus(cx);
            a.select_server(sid.0.clone(), cx);
            a.debug_select_channel("general", cx);
        })
    });
    draw_awhile(handle, cx).await;
    let form = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_report_message("Linus", window, cx))).ok().flatten();
    draw_awhile(handle, cx).await;
    let _ = capture(handle, shot("87-report-message"), cx);
    if let Some(f) = &form {
        let _ = cx.update_window(handle, |_, _, cx| f.update(cx, |f, cx| f.debug_reason("minor_safety", cx)));
        draw_awhile(handle, cx).await;
        let _ = capture(handle, shot("87a-report-minor-safety"), cx);
    }
    let close = |cx: &mut AsyncApp| {
        let _ = cx.update_window(handle, |_, window, cx| {
            use gpui_kit::component::WindowExt as _;
            window.close_all_dialogs(cx);
        });
    };
    close(cx);
    let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_member_menu("Linus", cx)));
    draw_awhile(handle, cx).await;
    let _ = capture(handle, shot("87b-member-menu-report"), cx);
    let form = cx
        .update_window(handle, |_, window, cx| {
            app.update(cx, |a, cx| {
                a.debug_close_menus(cx);
                a.debug_report_member("Linus", window, cx)
            })
        })
        .ok()
        .flatten();
    if let Some(f) = &form {
        let _ = cx.update_window(handle, |_, _, cx| f.update(cx, |f, cx| f.debug_reason("harassment", cx)));
    }
    draw_awhile(handle, cx).await;
    let _ = capture(handle, shot("87c-report-member"), cx);
    close(cx);
    let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_server_menu(cx)));
    draw_awhile(handle, cx).await;
    let _ = capture(handle, shot("87d-server-menu-reports"), cx);
    let inbox = cx
        .update_window(handle, |_, window, cx| {
            app.update(cx, |a, cx| {
                a.debug_close_menus(cx);
                a.debug_reports(window, cx)
            })
        })
        .ok()
        .flatten();
    draw_awhile(handle, cx).await;
    let _ = capture(handle, shot("87e-reports"), cx);
    if let Some(i) = &inbox {
        let _ = cx.update_window(handle, |_, _, cx| i.update(cx, |i, cx| i.debug_act("dismissed", cx)));
        settle(cx, 400).await;
        draw_awhile(handle, cx).await;
        let _ = capture(handle, shot("87f-report-dismissed"), cx);
        // Ban on the other: core's question, with the Reason field the
        // member menu's has (not sent: closed below).
        let _ = cx.update_window(handle, |_, window, cx| i.update(cx, |i, cx| i.debug_press("banned", window, cx)));
        draw_awhile(handle, cx).await;
        let _ = capture(handle, shot("87h-report-ban-reason"), cx);
        // Time Out's question instead: its button isn't red (core's
        // Confirm::danger), as Discord's isn't.
        let _ = cx.update_window(handle, |_, window, cx| {
            use gpui_kit::component::WindowExt as _;
            window.close_dialog(cx);
            i.update(cx, |i, cx| i.debug_press("timed_out", window, cx))
        });
        draw_awhile(handle, cx).await;
        let _ = capture(handle, shot("87i-report-timeout-reason"), cx);
    }
    close(cx);
    let _ = cx.update_window(handle, |_, window, cx| {
        app.update(cx, |a, cx| {
            a.select_server(guild_core::HOME.into(), cx);
            a.debug_select_channel("Family", cx);
            a.debug_report_spam("Family", window, cx);
        })
    });
    settle(cx, 400).await;
    draw_awhile(handle, cx).await;
    let _ = capture(handle, shot("87g-report-spam"), cx);
    close(cx);
}

/// Mac updates (updates/banner.rs), with made-up builds: the card for
/// 0.1.1 ready, installing by itself; the notice once it's in; the card
/// when it didn't start and the old build came back; and "Install updates
/// automatically" at the foot of Privacy & Safety. Nothing is downloaded,
/// swapped or opened, and no timer or quit hook is set.
#[cfg(not(feature = "app-store"))]
async fn update_cards(handle: AnyWindowHandle, app: &Entity<GuildApp>, shot: &impl Fn(&str) -> PathBuf, cx: &mut AsyncApp) {
    use crate::updates::banner::shots::{show, Show};
    let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_close_menus(cx)));
    for (which, name) in [(Show::Ready, "88-update-ready"), (Show::Updated, "88a-update-updated"), (Show::WentBack, "88b-update-didnt-start")] {
        let _ = cx.update(|cx| show(app, which, cx));
        draw_awhile(handle, cx).await;
        let _ = capture(handle, shot(name), cx);
    }
    // The setting shows only for a copy that updates itself.
    let _ = cx.update(|cx| show(app, Show::Ready, cx));
    let form = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_debug_log(window, cx))).ok();
    frames(handle, cx).await;
    if let Some(f) = &form {
        let _ = cx.update_window(handle, |_, _, cx| f.update(cx, |f, cx| f.debug_scroll_to_bottom(cx)));
    }
    draw_awhile(handle, cx).await;
    let _ = capture(handle, shot("88c-update-setting"), cx);
    let _ = cx.update_window(handle, |_, window, cx| {
        use gpui_kit::component::WindowExt as _;
        window.close_all_dialogs(cx);
    });
    let _ = cx.update(|cx| show(app, Show::Off, cx));
}

/// A plain Signal group (app/plain_group.rs, app/builtin_cmds.rs): Home's
/// Family, which we're an admin of: its right-click menu, Group settings,
/// Add people, and the slash popup with the built-in commands, then
/// /kick's hint offering its people.
async fn plain_groups(handle: AnyWindowHandle, app: &Entity<GuildApp>, shot: &impl Fn(&str) -> PathBuf, cx: &mut AsyncApp) {
    let close = |cx: &mut AsyncApp| {
        let _ = cx.update_window(handle, |_, window, cx| {
            use gpui_kit::component::WindowExt as _;
            window.close_all_dialogs(cx);
        });
    };
    let _ = cx.update_window(handle, |_, _, cx| {
        app.update(cx, |a, cx| {
            a.debug_close_menus(cx);
            a.select_server(guild_core::HOME.into(), cx);
            a.debug_select_channel("Family", cx);
        })
    });
    settle(cx, 400).await;
    draw_awhile(handle, cx).await;
    let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_chan_menu("Family", point(px(210.), px(140.)), cx)));
    draw_awhile(handle, cx).await;
    let _ = capture(handle, shot("90-plain-group-menu"), cx);
    let _ = cx.update_window(handle, |_, window, cx| {
        app.update(cx, |a, cx| {
            a.debug_close_menus(cx);
            a.debug_group_settings("Family", window, cx);
        })
    });
    settle(cx, 300).await;
    draw_awhile(handle, cx).await;
    let _ = capture(handle, shot("90a-plain-group-settings"), cx);
    close(cx);
    let _ = cx.update_window(handle, |_, window, cx| {
        app.update(cx, |a, cx| {
            a.debug_add_people("Family", window, cx);
        })
    });
    settle(cx, 300).await;
    draw_awhile(handle, cx).await;
    let _ = capture(handle, shot("90b-plain-group-add-people"), cx);
    close(cx);
    let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_type("/", window, cx)));
    draw_awhile(handle, cx).await;
    let _ = capture(handle, shot("90c-plain-group-slash"), cx);
    let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_type("/kick ", window, cx)));
    draw_awhile(handle, cx).await;
    let _ = capture(handle, shot("90d-plain-group-kick-hint"), cx);
    let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_type("", window, cx)));
    // New Group, then Introduce: picking, and what's confirmed; each in
    // light too.
    let both = async |name: &str, light: &str, cx: &mut AsyncApp| {
        settle(cx, 300).await;
        draw_awhile(handle, cx).await;
        let _ = capture(handle, shot(name), cx);
        let _ = cx.update(|cx| crate::appearance::choose(crate::appearance::Choice::Theme(crate::theme::ThemeId::Light), cx));
        draw_awhile(handle, cx).await;
        let _ = capture(handle, shot(light), cx);
        let _ = cx.update(|cx| crate::appearance::choose(crate::appearance::Choice::Theme(crate::theme::DEFAULT), cx));
    };
    let Ok(form) = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_new_group(window, cx))) else { return };
    settle(cx, 300).await;
    let _ = cx.update_window(handle, |_, window, cx| {
        form.update(cx, |f, cx| {
            for p in f.debug_people().iter().take(2).cloned().collect::<Vec<_>>() {
                f.toggle(p, window, cx);
            }
            f.debug_fill(Some("Moth night"), None, window, cx);
        })
    });
    both("90e-new-group", "90e-new-group-light", cx).await;
    let someone = cx.read_entity(&form, |f, _| f.debug_people().first().map(|p| guild_core::ids::Aci(p.aci.clone())));
    close(cx);
    let Some(someone) = someone else { return };
    let Ok(form) = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_introduce(someone, window, cx))) else { return };
    both("90f-introduce-pick", "90f-introduce-pick-light", cx).await;
    let _ = cx.update_window(handle, |_, window, cx| {
        form.update(cx, |f, cx| {
            if let Some(p) = f.debug_people().first().cloned() {
                f.toggle(p, window, cx);
            }
        })
    });
    both("90g-introduce", "90g-introduce-light", cx).await;
    close(cx);
    // Forward: the picker over a message, two chats picked.
    let form = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_forward("", window, cx)));
    if let Ok(Some(form)) = form {
        cx.update_entity(&form, |f, cx| f.debug_shown(cx).iter().take(2).for_each(|t| f.toggle(t, cx)));
        both("90k-forward", "90k-forward-light", cx).await;
    }
    close(cx);
    // Reply Privately, to somebody never written to: the chat with them,
    // answering; then the reply, which says where its original is.
    let _ = cx.update_window(handle, |_, _, cx| {
        app.update(cx, |a, cx| {
            if let Some(server) = a.debug_server_ids().first().cloned() {
                a.select_server(server, cx);
            }
            a.debug_select_channel("general", cx);
        })
    });
    settle(cx, 300).await;
    let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_reply_privately("unfortunately", window, cx)));
    // The box goes over to that chat as it's drawn.
    draw_awhile(handle, cx).await;
    let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_type("Only between us: I have a spare ticket", window, cx)));
    both("90n-reply-privately", "90n-reply-privately-light", cx).await;
    let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_send(window, cx)));
    both("90o-private-reply", "90o-private-reply-light", cx).await;
    // The bar over the box: words with no end, a cover, and from the right.
    for (who, text, dark, light) in [
        ("Maximiliane Featherstonehaugh-Cholmondeley 🦉", "the killer is ■■■■, sorry 🦉 and there's more to say about it than fits on a line, however wide the window is, so it ends somewhere", "90p-replying", "90p-replying-light"),
        ("נועה (ינשוף)", "נפגשים בשעה 19:30 ליד הספרייה (שלושה עמודים)", "90q-replying-hebrew", "90q-replying-hebrew-light"),
    ] {
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_replying(Some((who, text)), cx)));
        both(dark, light, cx).await;
    }
    let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_replying(None, cx)));
    // A chat's photos, files and links: #memes' GIFs, #announcements' links.
    for (chat, tab, dark, light) in [
        ("memes", guild_core::chat_media::Tab::Media, "90l-chat-photos", "90l-chat-photos-light"),
        ("announcements", guild_core::chat_media::Tab::Links, "90m-chat-links", "90m-chat-links-light"),
    ] {
        let _ = cx.update_window(handle, |_, _, cx| {
            app.update(cx, |a, cx| {
                if let Some(server) = a.debug_server_ids().first().cloned() {
                    a.select_server(server, cx);
                }
                a.debug_select_channel(chat, cx);
                a.debug_chat_media(tab, cx);
            })
        });
        both(dark, light, cx).await;
    }
    let _ = cx.update_window(handle, |_, _, cx| {
        app.update(cx, |a, cx| {
            a.select_server(guild_core::HOME.into(), cx);
            a.debug_select_channel("Family", cx);
        })
    });
    // Someone in a message, right-clicked: their menu, and the servers they
    // could be invited to.
    let (you, rt) = cx.read_entity(app, |a, _| (a.client.clone(), a.rt.clone()));
    let made = rt.spawn(async move {
        you.create_server("Rustaceans", Some("🦀")).await?;
        you.create_server("Moth Society", None).await
    });
    if !matches!(made.await, Ok(Ok(_))) {
        eprintln!("90i: no servers to invite to");
    }
    for (inviting, dark, light) in [(false, "90h-person-menu", "90h-person-menu-light"), (true, "90i-invite-to-server", "90i-invite-to-server-light")] {
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_person_menu(inviting, point(px(400.), px(330.)), cx)));
        both(dark, light, cx).await;
    }
    let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_close_menus(cx)));
    // What it answers.
    let said = guild_core::person_menu::invited_notice("Linus", "Rustaceans", guild_core::person_menu::Invited::Asked);
    let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.notify_done(said, cx)));
    both("90j-invited", "90j-invited-light", cx).await;
}

// ------------------------------------------ real keys, clicks and pastes
// The tries (91 to 94): keys and mouse buttons sent as the OS sends a
// person's (real_input.rs), each checked by what the window shows after it
// (app/nav_probe.rs). `grep SGTRY shots.log`: each try, then a count per
// part. Setting up (who posts what, which chat is open first) goes through
// the app's own calls, as elsewhere here; what's tried is pressed.

use crate::app::nav_probe::Probe;
use crate::player;
use crate::real_input::{self, Button};

struct Tries {
    part: &'static str,
    handle: AnyWindowHandle,
    app: Entity<GuildApp>,
    target: Option<real_input::Target>,
    scale: f32,
    ok: u32,
    failed: Vec<String>,
}

impl Tries {
    fn start(part: &'static str, handle: AnyWindowHandle, app: &Entity<GuildApp>, cx: &mut AsyncApp) -> Tries {
        let (target, scale) = cx.update_window(handle, |_, w, _| (real_input::Target::of(w), w.scale_factor())).unwrap_or((None, 1.));
        tracing::info!("SGTRY {part}: input by {}{}", real_input::path(), if target.is_none() { " (no window handle!)" } else { "" });
        Tries { part, handle, app: app.clone(), target, scale, ok: 0, failed: vec![] }
    }

    fn judge(&mut self, what: &str, ok: bool, why: &str) -> bool {
        if ok {
            self.ok += 1;
            tracing::info!("SGTRY ok   {}: {what}", self.part);
        } else {
            self.failed.push(what.to_string());
            tracing::error!("SGTRY FAIL {}: {what}: {why}", self.part);
        }
        ok
    }

    /// The count, then the window as the tries left it: the part's last
    /// picture, so a run asked for it plays every try first.
    async fn end(&self, name: &str, shot: &impl Fn(&str) -> PathBuf, cx: &mut AsyncApp) {
        self.done();
        frames(self.handle, cx).await;
        let _ = capture(self.handle, shot(name), cx);
    }

    fn done(&self) {
        let n = self.ok as usize + self.failed.len();
        if self.failed.is_empty() {
            tracing::info!("SGTRY {}: all {n} passed ({})", self.part, real_input::path());
        } else {
            tracing::error!("SGTRY {}: {} of {n} passed ({}); failed: {}", self.part, self.ok, real_input::path(), self.failed.join("; "));
        }
    }

    async fn probe(&self, cx: &mut AsyncApp) -> Probe {
        let app = self.app.clone();
        cx.update_window(self.handle, |_, w, cx| {
            use gpui_kit::component::WindowExt as _;
            let dialog = w.has_active_dialog(cx) || w.has_active_sheet(cx);
            Probe { dialog, ..app.read(cx).debug_probe(w, cx) }
        })
        .unwrap_or_default()
    }

    async fn draw(&self, cx: &mut AsyncApp) {
        let _ = cx.update_window(self.handle, |_, w, cx| w.draw(cx).clear(cx));
        settle(cx, 50).await;
    }

    /// The app, for setting up and for where to click.
    fn with<R>(&self, cx: &mut AsyncApp, f: impl FnOnce(&mut GuildApp, &mut Window, &mut Context<GuildApp>) -> R) -> Option<R> {
        let app = self.app.clone();
        cx.update_window(self.handle, |_, w, cx| app.update(cx, |a, cx| f(a, w, cx))).ok()
    }

    /// Until `want` holds, drawing as the platform would, for at most 3 s.
    async fn until(&mut self, cx: &mut AsyncApp, what: &str, want: impl Fn(&Probe) -> bool) -> bool {
        let start = Instant::now();
        loop {
            self.draw(cx).await;
            let p = self.probe(cx).await;
            if want(&p) {
                return self.judge(what, true, "");
            }
            if start.elapsed() > Duration::from_secs(3) {
                return self.judge(what, false, &brief(&p));
            }
        }
    }

    /// A moment's drawing, then `want` still holds: keys that must do
    /// nothing.
    async fn stays(&mut self, cx: &mut AsyncApp, what: &str, want: impl Fn(&Probe) -> bool) -> bool {
        for _ in 0..6 {
            self.draw(cx).await;
            settle(cx, 60).await;
        }
        let p = self.probe(cx).await;
        self.judge(what, want(&p), &brief(&p))
    }

    /// Press `chord`: true if it went.
    fn send(&mut self, chord: &str) -> bool {
        let Some(target) = self.target else { return self.judge(chord, false, "no window handle") };
        match real_input::key(target, chord) {
            Ok(()) => true,
            Err(e) => self.judge(chord, false, &format!("couldn't press it: {e:#}")),
        }
    }

    /// Press `chord`, then `want` should come to hold.
    async fn press(&mut self, cx: &mut AsyncApp, chord: &str, what: &str, want: impl Fn(&Probe) -> bool) -> bool {
        self.send(chord) && self.until(cx, &format!("{chord} ({what})"), want).await
    }

    /// Press `chord`, which should change nothing `want` checks.
    async fn press_nothing(&mut self, cx: &mut AsyncApp, chord: &str, what: &str, want: impl Fn(&Probe) -> bool) -> bool {
        self.send(chord) && self.stays(cx, &format!("{chord} ({what})"), want).await
    }

    /// Type each of the space-separated keys.
    async fn type_keys(&mut self, cx: &mut AsyncApp, keys: &str) {
        for k in keys.split(' ').filter(|k| !k.is_empty()) {
            if !self.send(k) {
                return;
            }
            self.draw(cx).await;
        }
    }

    /// Click `button` at `at`, then `want` should come to hold.
    async fn click(&mut self, cx: &mut AsyncApp, at: Option<Point<Pixels>>, button: Button, what: &str, want: impl Fn(&Probe) -> bool) -> bool {
        let what = format!("{button:?} click ({what})");
        let (Some(target), Some(at)) = (self.target, at) else { return self.judge(&what, false, "nowhere to click") };
        if let Err(e) = real_input::click(target, at, self.scale, button) {
            return self.judge(&what, false, &format!("couldn't click: {e:#}"));
        }
        self.until(cx, &what, want).await
    }

    /// Click without waiting for anything.
    fn send_click(&mut self, at: Option<Point<Pixels>>, button: Button) -> bool {
        let (Some(target), Some(at)) = (self.target, at) else { return self.judge(&format!("{button:?} click"), false, "nowhere to click") };
        match real_input::click(target, at, self.scale, button) {
            Ok(()) => true,
            Err(e) => self.judge(&format!("{button:?} click"), false, &format!("couldn't click: {e:#}")),
        }
    }

    /// Nothing has the keyboard (as just after a chat opens, or a click on
    /// nothing).
    fn blur(&self, cx: &mut AsyncApp) {
        let _ = cx.update_window(self.handle, |_, w, cx| w.blur(cx));
    }
}

/// A probe in a line, for a failure.
fn brief(p: &Probe) -> String {
    format!(
        "now {} #{} thread={} focus={} composer={:?} switcher={} inbox={} pins={} members_hidden={} picker={:?} editing={} reply={} dialog={} bar={} new_line={} from_bottom={:.0} staged={} flash={:?} note={:?} playing={} out_loud={}",
        p.server,
        p.chat.as_deref().unwrap_or("-"),
        p.thread,
        p.focus,
        p.composer,
        p.switcher,
        p.inbox,
        p.pins,
        p.members_hidden,
        p.picker,
        p.editing,
        p.reply,
        p.dialog,
        p.bar,
        p.new_line,
        p.from_bottom,
        p.staged,
        p.flash,
        p.note,
        p.playing,
        p.playing_out_loud
    )
}

fn chat_is(p: &Probe, server: &str, chat: &str) -> bool {
    p.server == server && p.chat.as_deref() == Some(chat)
}

/// Where Alt+Shift+↓ (or ↑) should go: the next chat down (up) the
/// sidebar from the open one with something unread, round the ends; the
/// open one if there's none. As a person reads the bold names.
fn next_unread(p: &Probe, down: bool) -> Option<String> {
    let mut names: Vec<&(String, u32)> = p.unread.iter().collect();
    if !down {
        names.reverse();
    }
    let at = names.iter().position(|(n, _)| Some(n) == p.chat.as_ref())?;
    names.iter().cycle().skip(at + 1).take(names.len() - 1).find(|(_, u)| *u > 0).map(|(n, _)| n.clone()).or_else(|| p.chat.clone())
}

fn unread_of(p: &Probe, chat: &str) -> u32 {
    p.unread.iter().find(|(n, _)| n == chat).map_or(0, |(_, u)| *u)
}

/// The demo's client and runtime, and the Night Owls server's id.
fn demo_parts(t: &Tries, cx: &mut AsyncApp) -> Option<(Client, crate::bridge::Rt, String)> {
    let (you, rt) = t.with(cx, |a, _, _| (a.client.clone(), a.rt.clone()))?;
    let owls = you.servers().into_iter().find(|s| s.name == "Night Owls")?.id;
    Some((you, rt, owls))
}

/// Discord's keyboard navigation and back and forward (keys.rs,
/// history.rs), pressed: channels, unread ones, ones that mention us,
/// servers, back and forward with the keys and the mouse's side buttons,
/// the quick switcher, the inbox, pins, the member list, the pickers,
/// search, typing from nowhere, ↑ to edit, Esc's several jobs, Shift+Esc,
/// the shortcut list and the debug log. Not the call keys: no call here.
async fn keys_tried(handle: AnyWindowHandle, app: &Entity<GuildApp>, shot: &impl Fn(&str) -> PathBuf, cx: &mut AsyncApp) {
    let mut t = Tries::start("91", handle, app, cx);
    let (Some((you, rt, owls)), Some(ada), Some(grace)) = (demo_parts(&t, cx), BOTS.get().and_then(|b| b.first()).cloned(), BOTS.get().and_then(|b| b.get(1)).cloned()) else {
        t.judge("setup", false, "the demo's pieces are missing");
        return t.done();
    };
    let group = |t: &Tries, cx: &mut AsyncApp, name: &'static str| t.with(cx, |a, _, _| a.debug_group_of(name)).flatten();
    t.with(cx, |a, _, cx| {
        a.debug_close_menus(cx);
        a.select_server(owls.clone(), cx);
        a.debug_select_channel("general", cx);
    });
    let (Some(modchat), Some(memes), Some(night)) = (group(&t, cx, "mod-chat"), group(&t, cx, "memes"), group(&t, cx, "night-shift")) else {
        t.judge("setup", false, "Night Owls' channels are missing");
        return t.done();
    };
    // A second server to go to, and Ada's mention of us in #mod-chat.
    {
        let (you, ada, me) = (you.clone(), ada.clone(), you.me().0);
        let _ = rt
            .spawn(async move {
                you.create_server("Daylight", Some("☀️")).await?;
                ada.send_text(&modchat, &format!("<@{me}> the ban list, when you're back?"), None).await?;
                Ok::<_, guild_core::ClientError>(())
            })
            .await;
    }
    t.until(cx, "setup: the mention in #mod-chat arrived", |p| unread_of(p, "mod-chat") >= 2).await;
    t.blur(cx);

    // Channels: Alt+↓ and ↑; with Shift, unread ones; with Ctrl/⌘ too,
    // ones that mention us. Each visit counts for back and forward.
    t.press(cx, "alt-down", "next channel", |p| chat_is(p, "Night Owls", "memes")).await;
    t.press(cx, "alt-up", "previous channel", |p| chat_is(p, "Night Owls", "general")).await;
    t.press(cx, "mod-alt-shift-down", "next channel that mentions us", |p| chat_is(p, "Night Owls", "mod-chat")).await;
    let after = next_unread(&t.probe(cx).await, true).unwrap_or_default();
    tracing::info!("SGTRY 91: the next unread down from #mod-chat, as the sidebar shows: #{after}");
    let to = after.clone();
    t.press(cx, "alt-shift-down", "next unread channel, round past the end", move |p| chat_is(p, "Night Owls", &to)).await;

    // Back and forward: the keys, then the mouse's side buttons.
    t.press(cx, "mod-[", "back", |p| chat_is(p, "Night Owls", "mod-chat")).await;
    t.press(cx, "mod-[", "back again", |p| chat_is(p, "Night Owls", "general")).await;
    t.press(cx, "mod-]", "forward", |p| chat_is(p, "Night Owls", "mod-chat")).await;
    let middle = t.with(cx, |a, _, _| a.debug_messages_middle());
    t.click(cx, middle, Button::Back, "the mouse's back button", |p| chat_is(p, "Night Owls", "general")).await;
    t.click(cx, middle, Button::Forward, "the mouse's forward button", |p| chat_is(p, "Night Owls", "mod-chat")).await;
    let to = after.clone();
    t.click(cx, middle, Button::Forward, "forward to the newest", move |p| chat_is(p, "Night Owls", &to)).await;
    let to = after.clone();
    t.send_click(middle, Button::Forward);
    t.stays(cx, "Forward click (nothing further forward: stays)", move |p| chat_is(p, "Night Owls", &to)).await;

    // Servers: Ctrl/⌘+Alt+↑ and ↓ (Daylight, then Night Owls, by name),
    // and back across them.
    t.press(cx, "mod-alt-up", "previous server", |p| p.server == "Daylight").await;
    t.press(cx, "mod-alt-down", "next server, round past the end", |p| p.server == "Night Owls").await;
    t.press(cx, "mod-[", "back into the other server", |p| p.server == "Daylight").await;
    t.press(cx, "mod-]", "forward out of it", |p| p.server == "Night Owls").await;

    // The quick switcher, typed into, to Home's Family; back and forward
    // between Home and a server.
    t.press(cx, "mod-k", "quick switcher", |p| p.switcher && p.focus == "switcher").await;
    t.type_keys(cx, "f a m i l y").await;
    frames(handle, cx).await;
    let _ = capture(handle, shot("91-keys-switcher"), cx);
    t.press(cx, "enter", "go to the switcher's pick", |p| !p.switcher && chat_is(p, "Home", "Family")).await;
    t.press(cx, "mod-[", "back from Home", |p| p.server == "Night Owls").await;
    let middle = t.with(cx, |a, _, _| a.debug_messages_middle());
    t.click(cx, middle, Button::Forward, "forward to Home with the mouse", |p| chat_is(p, "Home", "Family")).await;
    t.click(cx, middle, Button::Back, "back from Home with the mouse", |p| p.server == "Night Owls").await;
    t.press(cx, "mod-k", "quick switcher again", |p| p.switcher).await;
    t.press(cx, "escape", "Esc closes it", |p| !p.switcher).await;

    // The inbox: Ctrl/⌘+I, and Esc closes it before anything else.
    t.with(cx, |a, _, cx| {
        a.select_server(owls.clone(), cx);
        a.debug_select_channel("general", cx);
    });
    t.blur(cx);
    t.press(cx, "mod-i", "inbox", |p| p.inbox).await;
    frames(handle, cx).await;
    let _ = capture(handle, shot("91a-keys-inbox"), cx);
    t.press(cx, "escape", "Esc closes the inbox", |p| !p.inbox && chat_is(p, "Night Owls", "general")).await;

    // Pins, the member list, the composer's pickers: each opens, then shuts.
    t.press(cx, "mod-p", "pins", |p| p.pins).await;
    t.press(cx, "mod-p", "pins shut", |p| !p.pins).await;
    t.press(cx, "mod-u", "member list hidden", |p| p.members_hidden).await;
    t.press(cx, "mod-u", "member list back", |p| !p.members_hidden).await;
    // Each opens its picker, whose search box may take the keyboard; from
    // there its own key shuts it and another's switches, and Esc shuts it.
    t.press(cx, "mod-e", "emoji picker", |p| p.picker == Some("emoji")).await;
    t.press(cx, "mod-e", "emoji picker shut", |p| p.picker.is_none()).await;
    t.press(cx, "mod-g", "GIF picker", |p| p.picker == Some("gifs")).await;
    t.press(cx, "mod-s", "over to stickers", |p| p.picker == Some("stickers")).await;
    t.press(cx, "mod-e", "over to emoji", |p| p.picker == Some("emoji")).await;
    t.press(cx, "mod-s", "over to stickers again", |p| p.picker == Some("stickers")).await;
    t.press(cx, "mod-s", "sticker picker shut", |p| p.picker.is_none()).await;
    t.press(cx, "mod-e", "emoji picker again", |p| p.picker == Some("emoji")).await;
    t.press(cx, "escape", "Esc shuts it", |p| p.picker.is_none()).await;

    // Search takes the keyboard; Esc there is the box's, not mark-read's.
    t.press(cx, "mod-f", "into search", |p| p.focus == "search").await;
    t.press_nothing(cx, "escape", "Esc in search stays in the chat", |p| chat_is(p, "Night Owls", "general")).await;

    // Typing with nothing focused goes into the composer; so does Tab.
    t.blur(cx);
    t.press(cx, "h", "typing from nowhere", |p| p.focus == "composer" && p.composer == "h").await;
    t.press(cx, "backspace", "and it's the composer's", |p| p.composer.is_empty()).await;
    t.blur(cx);
    t.press(cx, "tab", "Tab into the composer", |p| p.focus == "composer").await;

    // ↑ in the empty composer edits our last message; Esc cancels the edit
    // (the field's Esc), then drops a reply, each before marking read.
    t.press(cx, "up", "edit our last message", |p| p.editing && p.focus == "edit").await;
    frames(handle, cx).await;
    let _ = capture(handle, shot("91b-keys-edit-last"), cx);
    t.press(cx, "escape", "Esc cancels the edit", |p| !p.editing && chat_is(p, "Night Owls", "general")).await;
    t.with(cx, |a, w, cx| {
        a.debug_reply_to_last_own(cx);
        a.debug_focus_composer(w, cx);
    });
    t.press(cx, "escape", "Esc drops the reply", |p| !p.reply && p.focus == "composer").await;

    // Esc marks the channel read: the unread bar goes, the NEW line stays.
    {
        let grace = grace.clone();
        let _ = rt
            .spawn(async move {
                for line in ["anyone seen my owl mug?", "it says 2AM on it", "never mind, found it"] {
                    grace.send_text(&memes, line, None).await?;
                }
                Ok::<_, guild_core::ClientError>(())
            })
            .await;
    }
    t.until(cx, "setup: three new in #memes", |p| unread_of(p, "memes") >= 3).await;
    t.blur(cx);
    t.press(cx, "alt-down", "into #memes, unread", |p| chat_is(p, "Night Owls", "memes") && p.bar && p.new_line).await;
    frames(handle, cx).await;
    let _ = capture(handle, shot("91c-keys-unread-bar"), cx);
    t.press(cx, "escape", "Esc marks it read: the bar goes, the line stays", |p| !p.bar && p.new_line).await;
    frames(handle, cx).await;
    let _ = capture(handle, shot("91d-keys-escape-keeps-line"), cx);

    // Shift+Esc marks the whole server read.
    {
        let (ada, grace) = (ada.clone(), grace.clone());
        let _ = rt
            .spawn(async move {
                grace.send_text(&night, "moon's up", None).await?;
                ada.send_text(&modchat, "and the logs too", None).await?;
                Ok::<_, guild_core::ClientError>(())
            })
            .await;
    }
    t.until(cx, "setup: new in #night-shift and #mod-chat", |p| unread_of(p, "night-shift") > 0 && unread_of(p, "mod-chat") > 0).await;
    t.press(cx, "shift-escape", "Shift+Esc marks the server read", |p| p.unread.iter().all(|(_, u)| *u == 0)).await;

    // The shortcut list: a dialog, which keeps every key; Esc closes it.
    t.press(cx, "mod-/", "the shortcut list", |p| p.dialog).await;
    frames(handle, cx).await;
    let _ = capture(handle, shot("91e-keys-shortcuts"), cx);
    t.press_nothing(cx, "alt-down", "a dialog keeps the keys", |p| p.dialog && chat_is(p, "Night Owls", "memes")).await;
    t.press(cx, "escape", "Esc closes the dialog", |p| !p.dialog).await;
    t.press(cx, "mod-shift-l", "the debug log", |p| p.dialog).await;
    t.press(cx, "escape", "and closed", |p| !p.dialog).await;
    t.end("91z-keys-tried", shot, cx).await;
}

/// The NEW line and the unread bar (unread.rs), Page Up and Down, Shift+Page
/// Up, Jump to Present, and a reply's quote taking you to its original,
/// pressed and clicked: a long unread stretch in #general, below a reply
/// whose original is further back than the chat first shows, and one
/// whose original was deleted.
async fn unread_tried(handle: AnyWindowHandle, app: &Entity<GuildApp>, shot: &impl Fn(&str) -> PathBuf, cx: &mut AsyncApp) {
    const PLAN: &str = "the plan: lanterns on the roof at 2am";
    const BACK: &str = "back to the original plan";
    const ABOUT: &str = "about that slip";
    let mut t = Tries::start("92", handle, app, cx);
    let (Some((you, rt, owls)), Some(ada), Some(grace)) = (demo_parts(&t, cx), BOTS.get().and_then(|b| b.first()).cloned(), BOTS.get().and_then(|b| b.get(1)).cloned()) else {
        t.judge("setup", false, "the demo's pieces are missing");
        return t.done();
    };
    t.with(cx, |a, _, cx| {
        a.debug_close_menus(cx);
        a.select_server(owls.clone(), cx);
        a.debug_select_channel("memes", cx);
    });
    let Some(Some(general)) = t.with(cx, |a, _, _| a.debug_group_of("general")) else {
        t.judge("setup", false, "no #general");
        return t.done();
    };
    let seen = |you: &Client, text: &str| you.messages(&general, 400, None).iter().any(|m| m.body == text);
    // Grace's plan and 30 more, read; then, from #memes, 230 more unread,
    // Grace's slip (deleted for everyone), Ada's reply to it, and Grace's
    // reply to the plan, 260 messages after it.
    {
        let (ada, grace) = (ada.clone(), grace.clone());
        let _ = rt
            .spawn(async move {
                grace.send_text(&general, PLAN, None).await?;
                for i in 1..=30 {
                    ada.send_text(&general, &format!("warm-up {i}"), None).await?;
                }
                Ok::<_, guild_core::ClientError>(())
            })
            .await;
    }
    for _ in 0..100 {
        if seen(&you, "warm-up 30") {
            break;
        }
        settle(cx, 50).await;
    }
    // Read (the shots' window is never in front, so opening it wouldn't).
    you.mark_read(&general);
    {
        let (ada, grace, plan_at) = (ada.clone(), grace.clone(), you.messages(&general, 400, None).iter().find(|m| m.body == PLAN).map(|m| m.sent_at));
        let _ = rt
            .spawn(async move {
                for i in 1..=230 {
                    ada.send_text(&general, &format!("night log {i}: all quiet"), None).await?;
                }
                let slip = grace.send_text(&general, "oops, wrong channel", None).await?;
                let slip = guild_core::MessageRef { group: general, author: grace.me(), sent_at: slip };
                ada.send_text(&general, ABOUT, Some(&slip)).await?;
                grace.delete_for_everyone(&slip).await?;
                if let Some(sent_at) = plan_at {
                    let plan = guild_core::MessageRef { group: general, author: grace.me(), sent_at };
                    grace.send_text(&general, BACK, Some(&plan)).await?;
                }
                Ok::<_, guild_core::ClientError>(())
            })
            .await;
    }
    for _ in 0..200 {
        if seen(&you, BACK) {
            break;
        }
        settle(cx, 50).await;
    }
    t.until(cx, "setup: 230 and more new in #general", |p| unread_of(p, "general") >= 232).await;
    t.blur(cx);

    // Opened (Alt+↑ from #memes): at the NEW line, read ones above it, the bar.
    t.press(cx, "alt-up", "into #general: at the NEW line, with the bar", |p| {
        chat_is(p, "Night Owls", "general") && p.bar && p.first_new.as_deref() == Some("night log 1: all quiet") && p.from_bottom > 2000.
    })
    .await;
    frames(handle, cx).await;
    let _ = capture(handle, shot("92-new-line-and-bar"), cx);
    let at_line = t.probe(cx).await.from_bottom;
    t.press(cx, "pagedown", "a screen down", move |p| p.from_bottom < at_line - 100.).await;
    let below = t.probe(cx).await.from_bottom;
    t.press(cx, "pageup", "a screen up", move |p| p.from_bottom > below + 100.).await;

    // (Not by how far up it is: the chat holds only some of its messages,
    // and not the same ones each time: held.rs.)
    fn at_the_line(p: &Probe) -> bool {
        p.from_bottom > 2000. && p.new_line_top.is_some_and(|y| y.abs() < 40.)
    }

    // Jump to Present, the bar still there; the bar takes you back to the line.
    let present = t.with(cx, |a, _, _| a.debug_present_bar_point());
    t.click(cx, present, Button::Left, "Jump to Present", |p| p.from_bottom < 4. && p.bar).await;
    frames(handle, cx).await;
    let _ = capture(handle, shot("92a-present-keeps-unread-bar"), cx);
    let bar = t.with(cx, |a, _, _| a.debug_unread_bar_points().0);
    t.click(cx, bar, Button::Left, "the bar goes back to the NEW line", at_the_line).await;
    frames(handle, cx).await;
    let _ = capture(handle, shot("92b-bar-back-to-line"), cx);
    let present = t.with(cx, |a, _, _| a.debug_present_bar_point());
    t.click(cx, present, Button::Left, "Jump to Present again", |p| p.from_bottom < 4.).await;
    t.press(cx, "shift-pageup", "Shift+Page Up to the oldest unread", at_the_line).await;
    let present = t.with(cx, |a, _, _| a.debug_present_bar_point());
    t.click(cx, present, Button::Left, "and back down", |p| p.from_bottom < 4.).await;

    // A reply's quote: the original, older than what the chat first showed.
    let quote = t.with(cx, |a, _, _| a.debug_quote_point(BACK)).flatten();
    t.click(cx, quote, Button::Left, "a quote goes to its original, further back", |p| p.flash.as_deref() == Some(PLAN) && p.note.is_none() && p.from_bottom > 2000.).await;
    frames(handle, cx).await;
    let _ = capture(handle, shot("92c-reply-original-far-back"), cx);
    let present = t.with(cx, |a, _, _| a.debug_present_bar_point());
    t.click(cx, present, Button::Left, "down again", |p| p.from_bottom < 4.).await;
    let quote = t.with(cx, |a, _, _| a.debug_quote_point(ABOUT)).flatten();
    t.click(cx, quote, Button::Left, "a deleted original says so", |p| p.note.as_deref() == Some("Original message was deleted")).await;
    frames(handle, cx).await;
    let _ = capture(handle, shot("92d-reply-original-deleted"), cx);

    // Esc: read; the bar goes, the line stays until we leave.
    t.press(cx, "shift-pageup", "to the line", at_the_line).await;
    t.press(cx, "escape", "Esc: the bar goes, the line stays", |p| !p.bar && p.new_line).await;
    frames(handle, cx).await;
    let _ = capture(handle, shot("92e-escape-bar-gone-line-stays"), cx);

    // The bar's Mark As Read, clicked.
    t.with(cx, |a, _, cx| a.debug_select_channel("memes", cx));
    {
        let ada = ada.clone();
        let _ = rt
            .spawn(async move {
                ada.send_text(&general, "one more thing", None).await?;
                ada.send_text(&general, "and another", None).await.map(|_| ())
            })
            .await;
    }
    t.until(cx, "setup: two more in #general", |p| unread_of(p, "general") >= 2).await;
    t.with(cx, |a, _, cx| a.debug_select_channel("general", cx));
    t.until(cx, "the bar is back", |p| p.bar).await;
    let mark = t.with(cx, |a, _, _| a.debug_unread_bar_points().1);
    t.click(cx, mark, Button::Left, "Mark As Read on the bar", |p| !p.bar && p.new_line).await;
    t.end("92z-unread-tried", shot, cx).await;
}

/// A paste from the system's clipboard (app/paste.rs), as other programs
/// fill it: a browser's Copy Image, a bitmap-only copy, a file manager's
/// Copy of two files, and text; Ctrl+V from nowhere and in the composer.
/// Linux and Windows only: a Mac's pasteboard is the person's own.
async fn paste_tried(handle: AnyWindowHandle, app: &Entity<GuildApp>, shot: &impl Fn(&str) -> PathBuf, cx: &mut AsyncApp) {
    #[cfg(target_os = "macos")]
    {
        let _ = (handle, app, shot, cx);
        tracing::info!("SGTRY 93: not on a Mac (its pasteboard is the person's own)");
    }
    #[cfg(not(target_os = "macos"))]
    {
        use crate::real_input::Copied;
        let mut t = Tries::start("93", handle, app, cx);
        let Some((_, _, owls)) = demo_parts(&t, cx) else {
            t.judge("setup", false, "the demo's pieces are missing");
            return t.done();
        };
        t.with(cx, |a, _, cx| {
            a.debug_close_menus(cx);
            a.select_server(owls.clone(), cx);
            a.debug_select_channel("general", cx);
        });
        let unstage = |t: &Tries, cx: &mut AsyncApp| {
            t.with(cx, |a, w, cx| {
                a.debug_unstage(false, cx);
                a.debug_clear_composer(w, cx);
            })
        };
        let dir = std::env::temp_dir().join(format!("signal-guilds-paste-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let (photo, notes) = (dir.join("roof at 2am.png"), dir.join("build notes.txt"));
        let _ = std::fs::write(&photo, picture(320, 200, 0x141a46, 0x5a3a86, 0xf5e6a8, true));
        let _ = std::fs::write(&notes, "02:00 build started\n02:07 all tests passed\n");
        let tries: Vec<(&str, Copied, bool, &str)> = vec![
            ("a browser's Copy Image, Ctrl+V from nowhere", Copied::Picture(picture(480, 320, 0x6a8caf, 0xc9d6df, 0xfff3c4, false)), true, "93-paste-picture-system-clipboard"),
            ("a bitmap only (Paint, a screenshot tool)", {
                let px: Vec<u8> = (0..64 * 48).flat_map(|i| [(i % 64 * 4) as u8, (i / 64 * 5) as u8, 160, 255]).collect();
                Copied::Bitmap { rgba: px, width: 64, height: 48 }
            }, false, ""),
            ("a file manager's Copy of two files", Copied::Files(vec![photo.clone(), notes.clone()]), false, "93a-paste-files-system-clipboard"),
        ];
        for (what, copied, from_nowhere, name) in tries {
            let n = if let Copied::Files(f) = &copied { f.len() } else { 1 };
            let clip = match real_input::copy(copied) {
                Ok(c) => c,
                Err(e) => {
                    t.judge(what, false, &format!("couldn't copy: {e:#}"));
                    continue;
                }
            };
            if from_nowhere {
                t.blur(cx);
            } else {
                t.with(cx, |a, w, cx| a.debug_focus_composer(w, cx));
            }
            t.press(cx, "mod-v", what, move |p| p.staged == n && p.composer.is_empty()).await;
            if !name.is_empty() {
                frames(handle, cx).await;
                let _ = capture(handle, shot(name), cx);
            }
            unstage(&t, cx);
            drop(clip);
        }
        // Text still pastes as text.
        if let Ok(_clip) = real_input::copy(Copied::Text("pasted from another app".into())) {
            t.with(cx, |a, w, cx| a.debug_focus_composer(w, cx));
            t.press(cx, "mod-v", "text pastes as text", |p| p.composer == "pasted from another app" && p.staged == 0).await;
        }
        unstage(&t, cx);
        let _ = std::fs::remove_dir_all(&dir);
        t.end("93z-paste-tried", shot, cx).await;
    }
}

/// Sounds out loud (sound.rs): a voice message's Play, clicked, to its end,
/// then a group call's ring. Linux and Windows only play them; the
/// harness records what reaches the sound server (`./dev linux|windows
/// shots`, scripts/desktop-port.sh). On a Mac the clock runs, silent.
async fn sound_tried(handle: AnyWindowHandle, app: &Entity<GuildApp>, shot: &impl Fn(&str) -> PathBuf, cx: &mut AsyncApp) {
    let _real = clock::real();
    let out_loud = !cfg!(target_os = "macos");
    let mut t = Tries::start("94", handle, app, cx);
    let (Some((you, rt, owls)), Some(ada)) = (demo_parts(&t, cx), BOTS.get().and_then(|b| b.first()).cloned()) else {
        t.judge("setup", false, "the demo's pieces are missing");
        return t.done();
    };
    t.with(cx, |a, _, cx| {
        a.debug_close_menus(cx);
        a.debug_sounds(out_loud);
        a.select_server(owls.clone(), cx);
        a.debug_select_channel("general", cx);
    });
    let Some(Some(general)) = t.with(cx, |a, _, _| a.debug_group_of("general")) else {
        t.judge("setup", false, "no #general");
        return t.done();
    };
    let voice = std::env::temp_dir().join(format!("signal-guilds-voice-{}.m4a", std::process::id()));
    voice_note(&voice, 6.0);
    {
        let (ada, path) = (ada.clone(), voice.to_string_lossy().into_owned());
        let _ = rt.spawn(async move { ada.send_voice(&general, &path).await }).await;
    }
    let _ = std::fs::remove_file(&voice);
    // Its file comes down, and its length shows.
    for _ in 0..30 {
        frames(handle, cx).await;
        if you.messages(&general, 5, None).iter().any(|m| !m.attachments.is_empty()) {
            break;
        }
    }
    draw_awhile(handle, cx).await;
    let play = t.with(cx, |a, _, _| a.debug_voice_play_point()).flatten();
    tracing::info!("SGSOUND voice message: Play at {} ms", guild_core::now_ms());
    t.click(cx, play, Button::Left, "Play a voice message", move |p| p.playing && p.playing_out_loud == out_loud).await;
    settle(cx, 1500).await;
    frames(handle, cx).await;
    let _ = capture(handle, shot("94-voice-playing"), cx);
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(12) && t.probe(cx).await.playing {
        frames(handle, cx).await;
    }
    let p = t.probe(cx).await;
    t.judge("the voice message played to its end", !p.playing, &brief(&p));
    tracing::info!("SGSOUND voice message: ended at {} ms, after {} ms", guild_core::now_ms(), start.elapsed().as_millis() + 1500);

    // A group call rings: its ring sounds (a sound effect, played as one),
    // a second after the voice message so a recording tells them apart.
    if let (Some(calls), true) = (CALLS.get().cloned(), out_loud) {
        settle(cx, 1000).await;
        let family = t.with(cx, |a, _, cx| {
            a.select_server(guild_core::HOME.into(), cx);
            a.debug_group_of("Family")
        });
        if let Some(Some(family)) = family {
            t.with(cx, |a, _, cx| a.debug_select_channel("Linus", cx));
            tracing::info!("SGSOUND ring: from {} ms", guild_core::now_ms());
            calls.ring_from(&family, &ada.me());
            settle(cx, 2500).await;
            frames(handle, cx).await;
            t.with(cx, |a, _, cx| a.debug_decline_ring(cx));
            tracing::info!("SGSOUND ring: declined at {} ms", guild_core::now_ms());
        }
    }
    t.with(cx, |a, _, _| a.debug_sounds(false));
    t.end("94z-sound-tried", shot, cx).await;
}

/// The test video (guild_core's assets/test/make-colours.sh): red, green,
/// blue and white, a second each, a tone in the green and the white.
const COLOURS: &[u8] = include_bytes!("../../../crates/guild-core/assets/test/colours.mp4");

/// Which second of [`COLOURS`] a pixel is from.
fn second_of(px: [u8; 3]) -> Option<usize> {
    let on = |v: u8| if v > 190 { Some(true) } else if v < 70 { Some(false) } else { None };
    match (on(px[0])?, on(px[1])?, on(px[2])?) {
        (true, false, false) => Some(0),
        (false, true, false) => Some(1),
        (false, false, true) => Some(2),
        (true, true, true) => Some(3),
        _ => None,
    }
}

/// Videos played by our player (playback.rs, player.rs), told by what's on
/// the screen: a video whose every second has its own colour, as a GIF
/// looping in the chat and in the viewer, with real clicks and keys. Its
/// sound goes out loud on Linux and Windows, for the harness to record
/// (`SGSOUND` lines); a Mac plays the same video without a sound track, so
/// nothing reaches its speakers.
async fn video_tried(handle: AnyWindowHandle, app: &Entity<GuildApp>, shot: &impl Fn(&str) -> PathBuf, cx: &mut AsyncApp) {
    let _real = clock::real();
    let mac = cfg!(target_os = "macos");
    let mut t = Tries::start("96", handle, app, cx);
    let (Some((you, rt, owls)), Some(ada)) = (demo_parts(&t, cx), BOTS.get().and_then(|b| b.first()).cloned()) else {
        t.judge("setup", false, "the demo's pieces are missing");
        return t.done();
    };
    t.with(cx, |a, _, cx| {
        a.debug_close_menus(cx);
        a.debug_reduce_motion(Some(false), cx);
        a.select_server(owls.clone(), cx);
        a.debug_select_channel("general", cx);
    });
    let Some(Some(general)) = t.with(cx, |a, _, _| a.debug_group_of("general")) else {
        t.judge("setup", false, "no #general");
        return t.done();
    };
    // The box after the video's track is the sound's: renamed, it's no
    // track. And one that says it's VP9, which no build here plays.
    let mut clip = COLOURS.to_vec();
    let nth = |f: &[u8], what: &[u8], n: usize| f.windows(what.len()).enumerate().filter(|(_, w)| *w == what).nth(n).map_or(0, |(i, _)| i);
    if mac {
        let sound = nth(&clip, b"trak", 1);
        clip[sound..sound + 4].copy_from_slice(b"free");
    }
    let mut vp9 = clip.clone();
    let entry = nth(&vp9, b"avc1", 1);
    vp9[entry..entry + 4].copy_from_slice(b"vp09");
    let dir = std::env::temp_dir().join(format!("signal-guilds-video-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let send = |name: &'static str, bytes: Vec<u8>, gif: bool| {
        let (ada, path, general) = (ada.clone(), dir.join(name), general.clone());
        let _ = std::fs::write(&path, bytes);
        rt.spawn(async move {
            let path = path.to_string_lossy();
            if gif {
                ada.send_gif_file(&general, &path).await
            } else {
                ada.send_attachment(&general, &path, "").await
            }
        })
    };

    // One pixel of the window, `at` a point, with where the player was
    // just before and just after it was drawn.
    let look = |at: &dyn Fn(&GuildApp, &Window) -> Option<Point<Pixels>>, position: &dyn Fn(&GuildApp) -> Option<f64>, cx: &mut AsyncApp| -> Option<([u8; 3], f64, f64)> {
        let app = app.clone();
        cx.update_window(handle, |_, window, cx| {
            let from = position(app.read(cx));
            window.refresh();
            let arena = window.draw(cx);
            let img = rendered(window);
            arena.clear(cx);
            let (img, p) = (img.ok()?, at(app.read(cx), window)?);
            let to = position(app.read(cx))?;
            let s = window.scale_factor();
            let px = img.get_pixel_checked((f32::from(p.x) * s) as u32, (f32::from(p.y) * s) as u32)?.0;
            Some(([px[0], px[1], px[2]], from.unwrap_or(to), to))
        })
        .ok()
        .flatten()
    };

    // ---- a GIF in the chat: every colour at its time, round and round
    let _ = send("colours.mp4", clip.clone(), true).await;
    let gif_at = |a: &GuildApp, _: &Window| a.debug_video_point(true);
    let start = Instant::now();
    let (mut right, mut wrong, mut order, mut taken) = (0, vec![], vec![], false);
    // Until it was seen going round again; for longer on a busy computer,
    // where a GIF not drawn for 400 ms starts anew (playback.rs, GONE_AFTER).
    while (right <= 30 || order.len() < 7 || !taken) && start.elapsed() < Duration::from_secs(60) {
        settle(cx, 40).await;
        let Some((px, from, to)) = look(&gif_at, &|a| a.debug_gif_position(), cx) else { continue };
        let ok = |at: f64| second_of(px) == Some((at.rem_euclid(4.)) as usize % 4);
        // The frame drawn is at most a few old where the machine is slow.
        if ok(from) || ok(to) || ok(from - 0.3) {
            right += 1;
        } else if !order.is_empty() || second_of(px).is_some() {
            // (Until its first frame is there, the chat's own ground is.)
            wrong.push(format!("{px:?} at {from:.2}-{to:.2}"));
        }
        if let Some(s) = second_of(px).filter(|s| order.last() != Some(s)) {
            order.push(s);
        }
        if to > 2.2 && !std::mem::replace(&mut taken, true) {
            let _ = capture(handle, shot("96a-video-gif-playing"), cx);
        }
    }
    t.judge("a GIF in the chat shows each second's colour at its time", right > 30 && wrong.len() * 20 <= right, &format!("{right} right, wrong: {wrong:?}"));
    // Near its left edge: a clip squeezed into a square has bars there.
    let edge_at = |a: &GuildApp, w: &Window| gif_at(a, w).map(|p| point(p.x - px(80.), p.y));
    let mut edge = None;
    while edge.is_none() && start.elapsed() < Duration::from_secs(60) {
        edge = look(&edge_at, &|a| a.debug_gif_position(), cx);
        settle(cx, 40).await;
    }
    t.judge("it fills its box", edge.is_some_and(|(px, from, to)| [from, to, from - 0.3].iter().any(|at| second_of(px) == Some(at.rem_euclid(4.) as usize % 4))), &format!("{edge:?}"));
    t.judge("it loops, in order", order.len() >= 7 && order.windows(2).all(|w| (w[0] + 1) % 4 == w[1]), &format!("{order:?}"));

    // ---- a video in the chat: its first frame, held
    let _ = send("colours-again.mp4", clip, false).await;
    let video_at = |a: &GuildApp, _: &Window| a.debug_video_point(false);
    let mut poster = None;
    for _ in 0..60 {
        settle(cx, 50).await;
        poster = look(&video_at, &|_| Some(0.), cx).map(|l| l.0);
        if poster.and_then(second_of) == Some(0) {
            break;
        }
    }
    t.judge("a video in the chat shows its first frame", poster.and_then(second_of) == Some(0), &format!("{poster:?}"));
    let at = t.with(cx, |a, w, _| video_at(a, w)).flatten();

    // ---- in the viewer, by a click: it plays at once
    t.send_click(at, Button::Left);
    let status = |t: &Tries, cx: &mut AsyncApp| t.with(cx, |a, _, _| a.debug_viewer_status()).flatten();
    // The video is centred, small as it is, clear of the ▶ on it.
    let stage = |_: &GuildApp, w: &Window| Some(point(w.viewport_size().width / 2. + px(110.), w.viewport_size().height / 2. - px(40.)));
    let position = |a: &GuildApp| a.debug_viewer_status().map(|s| s.position);
    let start = Instant::now();
    let (mut right, mut wrong, mut order, mut marks) = (0, vec![], vec![], vec![]);
    while start.elapsed() < Duration::from_secs(12) {
        settle(cx, 30).await;
        let Some((px, from, to)) = look(&stage, &position, cx) else { continue };
        let (now, st) = (guild_core::now_ms(), status(&t, cx).unwrap_or_default());
        for second in [1u64, 2, 3] {
            if to >= second as f64 && !marks.contains(&second) {
                marks.push(second);
                tracing::info!("SGSOUND video: {second} s in at {} ms (tone from 1 to 2 and from 3)", now - ((to - second as f64) * 1000.) as u64);
            }
        }
        if st.ended && !st.playing {
            break;
        }
        let ok = |at: f64| second_of(px) == Some((at.max(0.) as usize).min(3));
        if ok(from) || ok(to) || ok(from - 0.3) {
            right += 1;
        } else {
            wrong.push(format!("{px:?} at {from:.2}-{to:.2}"));
        }
        if let Some(s) = second_of(px).filter(|s| order.last() != Some(s)) {
            order.push(s);
            if s == 1 {
                let _ = capture(handle, shot("96b-video-viewer-playing"), cx);
            }
        }
    }
    t.judge("in the viewer each second is its colour", right > 10 && wrong.len() * 20 <= right, &format!("{right} right, wrong: {wrong:?}"));
    t.judge("red, green, blue, white", order == [0, 1, 2, 3], &format!("{order:?}"));
    let st = status(&t, cx).unwrap_or_default();
    t.judge("it stops at its end, on its last frame", st.ended && !st.playing && Some(st.position) == st.duration, &format!("{st:?} after {:?}", start.elapsed()));
    let silent = t.with(cx, |a, _, _| a.debug_viewer_silent()).flatten();
    t.judge("its sound had an output", silent.is_none(), &format!("{silent:?}"));

    // ---- keys and the seek bar
    let wait = async |t: &mut Tries, what: &str, want: &dyn Fn(player::Status, Option<usize>) -> bool, cx: &mut AsyncApp| {
        let start = Instant::now();
        loop {
            settle(cx, 40).await;
            let px = look(&stage, &position, cx).map(|l| l.0);
            let st = t.with(cx, |a, _, _| a.debug_viewer_status()).flatten().unwrap_or_default();
            if want(st, px.and_then(second_of)) {
                return t.judge(what, true, "");
            }
            if start.elapsed() > Duration::from_secs(6) {
                return t.judge(what, false, &format!("{st:?}, drawn {px:?}"));
            }
        }
    };
    if t.send("space") {
        wait(&mut t, "Space at the end plays from the start", &|s, c| s.playing && s.position < 1. && c == Some(0), cx).await;
    }
    if t.send("m") {
        wait(&mut t, "M mutes", &|s, _| s.muted, cx).await;
    }
    if t.send("space") {
        wait(&mut t, "Space pauses", &|s, _| !s.playing && !s.ended, cx).await;
        let held = status(&t, cx).unwrap_or_default().position;
        settle(cx, 700).await;
        let after = status(&t, cx).unwrap_or_default();
        t.judge("paused, it holds", after.position == held && !after.playing, &format!("{held} then {after:?}"));
    }
    for (along, colour, name) in [(0.62, 2, "blue"), (0.3, 1, "green"), (0.9, 3, "white")] {
        let at = t.with(cx, |a, _, _| a.debug_viewer_seek_point(along)).flatten();
        if t.send_click(at, Button::Left) {
            wait(&mut t, &format!("a click on the bar goes to the {name}, paused"), &|s, c| !s.playing && (s.position / s.duration.unwrap_or(4.) - along as f64).abs() < 0.03 && c == Some(colour), cx).await;
        }
        if colour == 2 {
            let _ = capture(handle, shot("96c-video-viewer-paused"), cx);
        }
    }
    if t.send("m") {
        wait(&mut t, "M unmutes", &|s, _| !s.muted, cx).await;
    }
    if t.send("escape") {
        settle(cx, 300).await;
        let left = status(&t, cx);
        t.judge("Esc closes it, and its player goes", left.is_none(), &format!("{left:?}"));
    }

    // ---- one it can't play: why, and the way to open it elsewhere
    let _ = send("colours-vp9.mp4", vp9, false).await;
    settle(cx, 1500).await;
    frames(handle, cx).await;
    let _ = capture(handle, shot("96d-video-cant-play"), cx);
    t.with(cx, |a, w, cx| a.debug_view_last_video(w, cx));
    settle(cx, 500).await;
    frames(handle, cx).await;
    let _ = capture(handle, shot("96e-video-cant-play-viewer"), cx);
    t.with(cx, |a, _, cx| a.debug_close_viewer(cx));
    let _ = (&you, std::fs::remove_dir_all(&dir));
    t.end("96z-video-tried", shot, cx).await;
}

/// Where the stand-in camera's or screen's picture is drawn, by its
/// colours (red, green, blue and white corners), and whether it's
/// mirrored: red's middle and white's, in the window's pixels.
fn corners_drawn(img: &image::RgbaImage) -> Option<((u32, u32), (u32, u32), bool)> {
    let mut sums = [(0u64, 0u64, 0u64); 3];
    for (x, y, p) in img.enumerate_pixels() {
        let near = |c: [u8; 3]| p.0.iter().zip(c).all(|(a, b)| a.abs_diff(b) <= 25);
        for (i, c) in [[255, 0, 0], [0, 255, 0], [0, 0, 255]].into_iter().enumerate() {
            if near(c) {
                sums[i] = (sums[i].0 + u64::from(x), sums[i].1 + u64::from(y), sums[i].2 + 1);
            }
        }
    }
    // Each a good part of a small picture at least, and much the same size.
    let (least, most) = (sums.iter().map(|s| s.2).min()?, sums.iter().map(|s| s.2).max()?);
    if least < 600 || least * 2 < most {
        return None;
    }
    let [red, green, blue] = sums.map(|(x, y, n)| ((x / n) as u32, (y / n) as u32));
    let white = ((green.0 + blue.0).checked_sub(red.0)?, (green.1 + blue.1).checked_sub(red.1)?);
    let is_white = img.get_pixel_checked(white.0, white.1).is_some_and(|p| p.0.iter().all(|v| *v >= 230));
    let level = red.1.abs_diff(green.1) < 12 && red.0.abs_diff(blue.0) < 12 && blue.1 > red.1 + 20;
    (is_white && level).then_some((red, white, red.0 > green.0))
}

/// Our camera and our screen, as the app takes them from the system
/// (own_video.rs), from cameras and a desktop that aren't
/// there: told by what's drawn. The demo itself opens neither.
async fn capture_tried(handle: AnyWindowHandle, app: &Entity<GuildApp>, shot: &impl Fn(&str) -> PathBuf, dir: &std::path::Path, cx: &mut AsyncApp) {
    let _real = clock::real();
    // Linux's stand-in cameras are loaded as a program starts: a copy of
    // this one has them.
    #[cfg(target_os = "linux")]
    let Some(cams) = crate::webcam::stand_in::Cameras::here() else {
        let tmp = std::env::temp_dir().join(format!("signal-guilds-cameras-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&tmp);
        let mut copy = std::process::Command::new(std::env::current_exe().unwrap_or_default());
        copy.args(["--demo", "--screenshot"]).arg(dir);
        match crate::webcam::stand_in::Cameras::load_into(&mut copy, &tmp) {
            Ok(_) => {
                let ran = cx.background_executor().spawn(async move { copy.status() }).await;
                if !ran.as_ref().is_ok_and(|s| s.success()) {
                    tracing::error!("SGTRY FAIL 97: its copy: {ran:?}");
                }
            }
            Err(e) => tracing::error!("SGTRY FAIL 97: no stand-in cameras: {e}"),
        }
        let _ = std::fs::remove_dir_all(&tmp);
        return;
    };
    let mut t = Tries::start("97", handle, app, cx);
    #[cfg(target_os = "linux")]
    let webcams = {
        cams.set(0, crate::webcam::stand_in::WEBCAM);
        cams.set(1, "card=USB_Camera MJPG:64x48@30");
        None
    };
    #[cfg(windows)]
    let (webcams, plan) = {
        let (w, plan) = crate::webcam::stand_in_windows();
        (Some(w), plan)
    };
    // A Mac's are stand-ins for the system itself: nothing asks macOS.
    #[cfg(target_os = "macos")]
    let (webcams, cams) = {
        use crate::webcam::made_up::{Does, MadeUp};
        let cams = MadeUp::new(&["FaceTime HD Camera", "USB Camera"]);
        cams.does(Does::Picture(crate::screen_share::mac::stand_in::corners(1280, 720)));
        (Some(crate::webcam::Webcams::on(std::sync::Arc::new(cams.clone()))), cams)
    };
    let _ = dir;
    // The picture, drawn within `wait`; or gone.
    let look = async |t: &Tries, there: bool, cx: &mut AsyncApp| {
        let start = Instant::now();
        loop {
            t.draw(cx).await;
            settle(cx, 60).await;
            let img = cx.update_window(handle, |_, w, cx| {
                w.refresh();
                let arena = w.draw(cx);
                let img = rendered(w);
                arena.clear(cx);
                img.ok()
            });
            let found = img.ok().flatten().and_then(|i| corners_drawn(&i));
            if found.is_some() == there || start.elapsed() > Duration::from_secs(12) {
                return found;
            }
        }
    };

    // ---- the check in Settings
    t.with(cx, |a, window, cx| {
        a.debug_real_capture(webcams);
        a.debug_own_check(true, window, cx)
    });
    let got = look(&t, true, cx).await;
    t.judge("the check in Settings shows the camera, mirrored", got.is_some_and(|g| g.2), &format!("{got:?} {:?}", t.with(cx, |a, _, _| a.debug_own_video())));
    let _ = capture(handle, shot("97-camera-check"), cx);
    #[cfg(target_os = "linux")]
    cams.unplug(0);
    #[cfg(target_os = "macos")]
    cams.does(crate::webcam::made_up::Does::Fails(guild_core::capture::CameraTrouble::Unplugged));
    #[cfg(windows)]
    {
        *plan.fails.lock().unwrap() = Some(windows::Win32::Media::MediaFoundation::MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED);
    }
    let got = look(&t, false, cx).await;
    let state = t.with(cx, |a, _, _| a.debug_own_video());
    let unplugged = guild_core::capture::CameraTrouble::Unplugged.words(guild_core::desktop_os::DesktopOs::current());
    t.judge("unplugged, it's off and says so", got.is_none() && state == Some((false, false, Some(unplugged))), &format!("{got:?} {state:?}"));
    frames(handle, cx).await;
    let _ = capture(handle, shot("97a-camera-check-unplugged"), cx);
    let _ = cx.update_window(handle, |_, window, cx| {
        use gpui_kit::component::WindowExt as _;
        window.close_all_dialogs(cx);
    });

    // ---- in a call
    if let (Some(calls), Some(ada)) = (CALLS.get().cloned(), BOTS.get().and_then(|b| b.first()).map(|c| c.me())) {
        #[cfg(target_os = "linux")]
        cams.set(0, crate::webcam::stand_in::WEBCAM);
        #[cfg(target_os = "macos")]
        cams.does(crate::webcam::made_up::Does::Picture(crate::screen_share::mac::stand_in::corners(1280, 720)));
        #[cfg(windows)]
        {
            *plan.fails.lock().unwrap() = None;
        }
        t.with(cx, |a, _, cx| a.debug_join_voice("Lounge", cx));
        settle(cx, 500).await;
        calls.group_join_by(&ada, false);
        t.with(cx, |a, _, cx| {
            a.debug_open_call_view(cx);
            a.debug_own_toggle(false, cx)
        });
        let got = look(&t, true, cx).await;
        t.judge("our tile in a call shows the camera, mirrored", got.is_some_and(|g| g.2), &format!("{got:?}"));
        let _ = capture(handle, shot("97b-call-camera"), cx);
        t.with(cx, |a, _, cx| a.debug_own_toggle(false, cx));
        let got = look(&t, false, cx).await;
        t.judge("and nothing once it's off", got.is_none(), &format!("{got:?}"));
        #[cfg(not(windows))]
        {
            let mut log = vec![];
            for _ in 0..40 {
                log.extend(cams.log());
                if log.last().is_some_and(|l| l.contains("closed")) {
                    break;
                }
                settle(cx, 50).await;
            }
            t.judge("the device is closed", log.last().is_some_and(|l| l.contains("closed")), &format!("{log:?}"));
            share_tried(&mut t, &look, shot, cx).await;
        }
        #[cfg(windows)]
        windows_share_tried(&mut t, shot, cx).await;
        t.with(cx, |a, _, cx| a.debug_leave_voice(cx));
        settle(cx, 300).await;
    }
    t.end("97z-camera-check-tried", shot, cx).await;
}

/// Our own picker, up within a few seconds, saved, and its names; None if
/// it isn't.
async fn our_picker(t: &Tries, shot: &impl Fn(&str) -> PathBuf, cx: &mut AsyncApp) -> Option<Vec<guild_core::capture::ShareChoice>> {
    t.with(cx, |a, _, cx| a.debug_own_toggle(true, cx));
    for _ in 0..100 {
        if let Some(list) = t.with(cx, |a, _, _| a.debug_own_picker()).flatten() {
            settle(cx, 200).await;
            frames(t.handle, cx).await;
            let _ = capture(t.handle, shot("97g-call-screen-picker"), cx);
            return Some(list);
        }
        settle(cx, 50).await;
    }
    None
}

/// Sharing the screen in the Lounge's call, which we're in: through a
/// desktop's portal and PipeWire that aren't this computer's
/// (screen_share/stand_in.rs), on the shots' own session bus; then, with
/// no portal, the X server's one screen, which is the shots'; then another
/// program's window on it, picked in our own picker.
#[cfg(target_os = "linux")]
async fn share_tried(t: &mut Tries, look: &impl AsyncFn(&Tries, bool, &mut AsyncApp) -> Option<((u32, u32), (u32, u32), bool)>, shot: &impl Fn(&str) -> PathBuf, cx: &mut AsyncApp) {
    use crate::screen_share::stand_in::{self, Answer, Desktop};
    let tmp = std::env::temp_dir().join(format!("signal-guilds-desktop-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&tmp);
    let Some(rt) = t.with(cx, |a, _, _| a.rt.clone()) else { return };
    let desktop = match Desktop::start(&tmp, 1280, 800) {
        Ok(d) => d,
        Err(e) => {
            t.judge("the stand-in desktop", false, &e.to_string());
            return;
        }
    };
    let world = desktop.world.clone();
    let w = world.clone();
    let conn = rt.spawn(async move { stand_in::portal(zbus::connection::Builder::session()?, w).await }).await;
    let conn = match conn {
        Ok(Ok(c)) => c,
        e => {
            t.judge("the stand-in portal", false, &format!("{e:?}"));
            return;
        }
    };
    let on = |t: &Tries, cx: &mut AsyncApp| t.with(cx, |a, _, _| a.debug_own_video().0).unwrap_or_default();
    let seen = async |what: &str, cx: &mut AsyncApp| {
        for _ in 0..100 {
            if world.seen(what) {
                return true;
            }
            settle(cx, 50).await;
        }
        false
    };

    // The camera's on, and goes on while the desktop asks.
    t.with(cx, |a, _, cx| a.debug_own_toggle(false, cx));
    look(t, true, cx).await;
    world.answers(Answer::Thinking);
    t.with(cx, |a, _, cx| a.debug_own_toggle(true, cx));
    let asked = seen("Start over \"x11:", cx).await;
    let got = look(t, true, cx).await;
    // Reading it empties it, so once.
    let log = world.log();
    t.judge("while the desktop asks, over our window, the camera goes on", asked && got.is_some_and(|g| g.2), &format!("{got:?} {log:?}"));
    world.answers(Answer::Yes);
    let start = Instant::now();
    let mut got = None;
    while start.elapsed() < Duration::from_secs(10) && got.is_none_or(|g: ((u32, u32), (u32, u32), bool)| g.2) {
        got = look(t, true, cx).await;
    }
    // Big, and as it is: not mirrored.
    let wide = got.map_or(0, |(red, white, _)| white.0.saturating_sub(red.0));
    t.judge("then the screen takes its place, big and not mirrored", got.is_some_and(|g| !g.2) && wide > 200, &format!("{got:?}"));
    let _ = capture(t.handle, shot("97c-call-screen-share"), cx);
    let session = log.iter().find_map(|l| l.strip_prefix("session ").map(String::from)).unwrap_or_default();
    let c = conn.clone();
    let _ = rt.spawn(async move { stand_in::stop_from_the_desktop(&c, &session).await }).await;
    let got = look(t, false, cx).await;
    let off = !on(t, cx);
    t.judge("the desktop's own Stop ends it", got.is_none() && off, &format!("{got:?} still on: {}", !off));
    frames(t.handle, cx).await;
    let _ = capture(t.handle, shot("97d-call-screen-stopped"), cx);

    // No portal: X11's own, one screen, so at once.
    let _ = rt.spawn(async move { conn.release_name("org.freedesktop.portal.Desktop").await }).await;
    t.with(cx, |a, _, cx| a.debug_own_toggle(true, cx));
    for _ in 0..100 {
        if on(t, cx) {
            break;
        }
        settle(cx, 50).await;
    }
    settle(cx, 600).await;
    frames(t.handle, cx).await;
    let shared = on(t, cx);
    t.judge("with no portal, X11's screen is shared", shared, "nothing's shared");
    let _ = capture(t.handle, shot("97e-call-x11-share"), cx);
    t.with(cx, |a, _, cx| a.debug_own_toggle(true, cx));
    let off = !on(t, cx);
    t.judge("and stopped by our button", off, "still on");

    // Another program's window there, behind ours.
    match stand_in::OthersWindow::show("Quarterly report", "Writer", 640, 400) {
        Ok(theirs) => {
            let list = our_picker(t, shot, cx).await.unwrap_or_default();
            // Ours isn't in it.
            let names: Vec<_> = list.iter().map(|c| (c.is_window(), c.name.as_str())).collect();
            t.judge("our picker has the screen and the window", names.len() == 2 && !names[0].0 && names[1] == (true, "Quarterly report"), &format!("{names:?}"));
            t.with(cx, |a, _, cx| a.debug_own_pick(1, cx));
            let got = look(t, true, cx).await;
            t.judge("the window behind ours is shared, by itself", got.is_some_and(|g| !g.2), &format!("{got:?}"));
            let _ = capture(t.handle, shot("97h-call-window-share"), cx);
            drop(theirs);
            let got = look(t, false, cx).await;
            let off = !on(t, cx);
            t.judge("its closing ends the share", got.is_none() && off, &format!("{got:?} still on: {}", !off));
        }
        Err(e) => {
            t.judge("another program's window", false, &e.to_string());
        }
    }
    drop(desktop);
    let _ = std::fs::remove_dir_all(&tmp);
}

/// Sharing in the Lounge's call on a Mac: macOS's own picker, a window
/// picked in it, and its closing, from a stand-in for ScreenCaptureKit
/// (screen_share/mac/stand_in.rs). Nothing of this Mac's screen is read.
#[cfg(target_os = "macos")]
async fn share_tried(t: &mut Tries, look: &impl AsyncFn(&Tries, bool, &mut AsyncApp) -> Option<((u32, u32), (u32, u32), bool)>, shot: &impl Fn(&str) -> PathBuf, cx: &mut AsyncApp) {
    use crate::screen_share::mac::stand_in::{Answer, Mac};
    let mac = Mac::new();
    let sharing = crate::screen_share::Sharing::on(std::sync::Arc::new(mac.clone()));
    // The camera's on, and goes on while macOS asks.
    t.with(cx, |a, _, cx| {
        a.debug_sharing(sharing);
        a.debug_own_toggle(false, cx)
    });
    look(t, true, cx).await;
    t.with(cx, |a, _, cx| a.debug_own_toggle(true, cx));
    for _ in 0..100 {
        if mac.asking() {
            break;
        }
        settle(cx, 50).await;
    }
    let (asked, got) = (mac.asking(), look(t, true, cx).await);
    t.judge("while macOS asks, the camera goes on", asked && got.is_some_and(|g| g.2), &format!("{asked} {got:?}"));
    mac.answers(Answer::Picks(1280, 800));
    let start = Instant::now();
    let mut got = None;
    while start.elapsed() < Duration::from_secs(10) && got.is_none_or(|g: ((u32, u32), (u32, u32), bool)| g.2) {
        got = look(t, true, cx).await;
    }
    let wide = got.map_or(0, |(red, white, _)| white.0.saturating_sub(red.0));
    t.judge("then what's picked takes its place, big and not mirrored", got.is_some_and(|g| !g.2) && wide > 200, &format!("{got:?}"));
    let _ = capture(t.handle, shot("97c-call-screen-share"), cx);
    mac.ends(guild_core::capture::ScreenTrouble::Ended);
    let got = look(t, false, cx).await;
    let off = !t.with(cx, |a, _, _| a.debug_own_video().0).unwrap_or_default();
    t.judge("macOS's own Stop ends it", got.is_none() && off, &format!("{got:?} still on: {}", !off));
    frames(t.handle, cx).await;
    let _ = capture(t.handle, shot("97d-call-screen-stopped"), cx);

    // Before macOS 14: our own picker, of whole screens.
    let old = Mac::old(&[("Built-in Retina Display", 1512, 982), ("Studio Display", 1280, 720)]);
    let sharing = crate::screen_share::Sharing::on(std::sync::Arc::new(old.clone()));
    t.with(cx, |a, _, _| a.debug_sharing(sharing));
    let list = our_picker(t, shot, cx).await.unwrap_or_default();
    t.judge("before macOS 14 our picker has the screens", list.len() == 2 && !list.iter().any(|c| c.is_window()), &format!("{list:?}"));
    t.with(cx, |a, _, cx| a.debug_own_pick(1, cx));
    let got = look(t, true, cx).await;
    let log = old.log();
    t.judge("and shares the one picked", got.is_some_and(|g| !g.2) && log.contains(&"opens Studio Display".into()), &format!("{got:?} {log:?}"));
    t.with(cx, |a, _, cx| a.debug_own_toggle(true, cx));
}

/// Sharing Wine's screen in the Lounge's call, which we're in: one screen,
/// so at once. Then another program's window (Notepad's), picked in our
/// own picker. What their pictures hold is windows_screens' own tests'.
#[cfg(windows)]
async fn windows_share_tried(t: &mut Tries, shot: &impl Fn(&str) -> PathBuf, cx: &mut AsyncApp) {
    if !crate::wine_exit::under_wine() {
        return; // a real desktop is the person's
    }
    let on = |t: &Tries, cx: &mut AsyncApp| t.with(cx, |a, _, _| a.debug_own_video().0).unwrap_or_default();
    t.with(cx, |a, _, cx| a.debug_own_toggle(true, cx));
    for _ in 0..200 {
        if on(t, cx) {
            break;
        }
        settle(cx, 50).await;
    }
    settle(cx, 600).await;
    frames(t.handle, cx).await;
    let state = t.with(cx, |a, _, _| a.debug_own_video());
    t.judge("the screen is shared", on(t, cx), &format!("{state:?}"));
    let _ = capture(t.handle, shot("97f-call-windows-share"), cx);
    t.with(cx, |a, _, cx| a.debug_own_toggle(true, cx));
    let off = !on(t, cx);
    t.judge("and stopped by our button", off, "still on");

    let mut theirs = match std::process::Command::new("notepad.exe").spawn() {
        Ok(n) => n,
        Err(e) => {
            t.judge("another program's window", false, &e.to_string());
            return;
        }
    };
    // Its window takes a while to come up.
    for _ in 0..100 {
        if crate::screen_share::debug_windows() > 0 {
            break;
        }
        settle(cx, 100).await;
    }
    let list = our_picker(t, shot, cx).await.unwrap_or_default();
    // Ours isn't in it.
    let names: Vec<_> = list.iter().map(|c| (c.is_window(), c.name.as_str())).collect();
    t.judge("our picker has the screen and the window", names.len() == 2 && !names[0].0 && names[1].0 && names[1].1.contains("Notepad"), &format!("{names:?}"));
    t.with(cx, |a, _, cx| a.debug_own_pick(1, cx));
    for _ in 0..200 {
        if on(t, cx) {
            break;
        }
        settle(cx, 50).await;
    }
    settle(cx, 600).await;
    frames(t.handle, cx).await;
    t.judge("the window is shared", on(t, cx), "nothing's shared");
    let _ = capture(t.handle, shot("97h-call-window-share"), cx);
    let _ = (theirs.kill(), theirs.wait());
    for _ in 0..100 {
        if !on(t, cx) {
            break;
        }
        settle(cx, 50).await;
    }
    let off = !on(t, cx);
    t.judge("its closing ends the share", off, "still on");
}

/// A secret copied (copied.rs) as other programs see the clipboard: the
/// recovery key goes on with the marks this system's clipboard history and
/// managers read (Windows' history and cloud-clipboard formats, X11's
/// password hint), a link without; the key comes off after its wait while
/// it's still ours, and what another program copied since stays. Linux and
/// Windows only: a Mac's pasteboard is the person's own (its marks are
/// tried on a private one, copied/mac.rs's tests).
async fn secret_copy_tried(handle: AnyWindowHandle, app: &Entity<GuildApp>, shot: &impl Fn(&str) -> PathBuf, cx: &mut AsyncApp) {
    #[cfg(target_os = "macos")]
    {
        let _ = (handle, app, shot, cx);
        tracing::info!("SGTRY 95: not on a Mac (its pasteboard is the person's own)");
    }
    #[cfg(not(target_os = "macos"))]
    {
        use crate::copied::{self, What};
        use crate::real_input::Copied;
        // Made up, and gone from the clipboard by the end.
        const KEY: &str = "TEST KEY0 NOT1 REAL 2345";
        const LINK: &str = "https://signal.group/#not-a-real-group";
        let (marks, want): (&[&str], &[(&str, &[u8])]) = if cfg!(windows) {
            (
                &["ExcludeClipboardContentFromMonitorProcessing", "CanIncludeInClipboardHistory", "CanUploadToCloudClipboard"],
                &[("ExcludeClipboardContentFromMonitorProcessing", b""), ("CanIncludeInClipboardHistory", &[0, 0, 0, 0]), ("CanUploadToCloudClipboard", &[0, 0, 0, 0])],
            )
        } else {
            (&["x-kde-passwordManagerHint"], &[("x-kde-passwordManagerHint", b"secret")])
        };
        let mut t = Tries::start("95", handle, app, cx);
        let read = |t: &mut Tries, what: &str| match real_input::clipboard_now(marks) {
            Ok(b) => Some(b),
            Err(e) => {
                t.judge(what, false, &format!("couldn't read the clipboard: {e:#}"));
                None
            }
        };
        // Each mark there, its data starting as Windows (a DWORD, maybe
        // padded) or X11 says.
        let marked = |b: &real_input::Board| want.iter().all(|(name, data)| b.marks.iter().any(|(n, d)| n == name && d.starts_with(data)));

        let _ = cx.update(|cx| copied::copy(KEY.into(), What::RecoveryKey, cx));
        if let Some(b) = read(&mut t, "the recovery key, marked") {
            t.judge("the recovery key, marked", b.text.as_deref() == Some(KEY) && marked(&b), &format!("{b:?}"));
        }
        let _ = cx.update(|cx| copied::copy(LINK.into(), What::Link, cx));
        if let Some(b) = read(&mut t, "a link, plainly") {
            t.judge("a link, plainly", b.text.as_deref() == Some(LINK) && b.marks.is_empty(), &format!("{b:?}"));
        }
        // Its wait: a second here, core's minute in use.
        let _ = cx.update(|cx| copied::copy_with(KEY.into(), true, Some(Duration::from_secs(1)), cx));
        settle(cx, 1800).await;
        if let Some(b) = read(&mut t, "the key off after its wait") {
            t.judge("the key off after its wait", b.text.as_deref().unwrap_or_default().is_empty() && b.marks.is_empty(), &format!("{b:?}"));
        }
        let _ = cx.update(|cx| copied::copy_with(KEY.into(), true, Some(Duration::from_secs(1)), cx));
        match real_input::copy(Copied::Text("another app's copy".into())) {
            Ok(clip) => {
                settle(cx, 1800).await;
                if let Some(b) = read(&mut t, "another program's copy since stays") {
                    t.judge("another program's copy since stays", b.text.as_deref() == Some("another app's copy"), &format!("{b:?}"));
                }
                drop(clip);
            }
            Err(e) => {
                t.judge("another program's copy since stays", false, &format!("couldn't copy: {e:#}"));
            }
        }
        t.end("95z-secret-copy-tried", shot, cx).await;
    }
}

/// App lock (app_lock.rs): its settings, off and on, and the lock, in the
/// dark theme and the light, with nothing of the app, then with a call. The
/// system's check is made up here.
async fn app_lock_shown(handle: AnyWindowHandle, app: &Entity<GuildApp>, shot: &impl Fn(&str) -> PathBuf, cx: &mut AsyncApp) {
    use guild_core::app_lock::{Change, Do};
    let tell = |what: Do, cx: &mut AsyncApp| cx.update(|cx| crate::app_lock::debug_tell(what, cx));
    let look = |t: crate::theme::ThemeId, cx: &mut AsyncApp| cx.update(|cx| crate::appearance::choose(crate::appearance::Choice::Theme(t), cx));
    let (dark, light) = (crate::theme::DEFAULT, crate::theme::ThemeId::Light);
    let form = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_settings(window, cx))).ok();
    settle(cx, 300).await;
    frames(handle, cx).await;
    for (name, on) in [("00-app-lock-settings", false), ("00a-app-lock-settings-on", true)] {
        if on {
            tell(Do::Set(Change { on: Some(true), ..Default::default() }), cx);
            settle(cx, 1500).await;
        }
        if let Some(f) = &form {
            let _ = cx.update_window(handle, |_, _, cx| f.update(cx, |f, cx| f.debug_show_app_lock(cx)));
        }
        frames(handle, cx).await;
        frames(handle, cx).await;
        let _ = capture(handle, shot(name), cx);
    }
    tell(Do::Lock, cx);
    for (t, name) in [(dark, "00b-app-lock"), (light, "00c-app-lock-light")] {
        look(t, cx);
        frames(handle, cx).await;
        let _ = capture(handle, shot(name), cx);
    }
    look(dark, cx);
    if let Some((calls, grace)) = CALLS.get().zip(BOTS.get().and_then(|b| b.get(1))) {
        calls.ring(&grace.me());
    }
    settle(cx, 600).await;
    frames(handle, cx).await;
    let _ = capture(handle, shot("00d-app-lock-call"), cx);
}

/// The emoji a composer offers as you type (app/emoji_suggest.rs): the
/// channel's and a thread's, standard ones, the server's own and one that
/// moves, in the dark theme and the light.
async fn emoji_lists(handle: AnyWindowHandle, app: &Entity<GuildApp>, shot: &impl Fn(&str) -> PathBuf, cx: &mut AsyncApp) {
    let _ = cx.update_window(handle, |_, _, cx| {
        app.update(cx, |a, cx| {
            a.debug_select_channel("general", cx);
            let Some((sid, root)) = a.server_id().zip(a.debug_ref_containing("evening owls")) else { return };
            a.run(cx, move |c| async move {
                let moving = guild_core::png::bouncing_emoji(128, 0xB57EDC, guild_core::png::Face::Heart, 6);
                c.upload_emoji(&sid, vec![guild_core::client::NewEmoji { name: "owl_dance".into(), image: moving, fallback: "🦉".into() }]).await?;
                c.create_thread(&root, "Owl watch").await
            })
        })
    });
    settle(cx, 1500).await;
    for thread in [false, true] {
        if thread {
            let _ = cx.update_window(handle, |_, window, cx| {
                app.update(cx, |a, cx| {
                    a.debug_type("", window, cx);
                    let id = a.debug_ref_containing("evening owls").and_then(|r| a.client.threads(&r.group).into_iter().find(|t| t.name == "Owl watch")).map(|t| t.id);
                    if let Some(id) = id {
                        a.debug_open_thread(&id, window, cx);
                    }
                })
            });
        }
        let names = if thread { ["99d-emoji-list-thread-fi", "99e-emoji-list-thread-fi-light", "99f-emoji-list-thread-owl", "99g-emoji-list-thread-owl-light"] } else { ["99-emoji-list-fi", "99a-emoji-list-fi-light", "99b-emoji-list-owl", "99c-emoji-list-owl-light"] };
        for (typed, names) in [(":fi", &names[..2]), ("+:owl", &names[2..])] {
            let _ = cx.update_window(handle, |_, window, cx| {
                app.update(cx, |a, cx| if thread { a.debug_type_in_thread(typed, window, cx) } else { a.debug_type(typed, window, cx) })
            });
            for (theme, name) in [(crate::theme::DEFAULT, names[0]), (crate::theme::ThemeId::Light, names[1])] {
                let _ = cx.update(|cx| crate::appearance::choose(crate::appearance::Choice::Theme(theme), cx));
                frames(handle, cx).await;
                frames(handle, cx).await;
                let _ = capture(handle, shot(name), cx);
            }
            let _ = cx.update(|cx| crate::appearance::choose(crate::appearance::Choice::Theme(crate::theme::DEFAULT), cx));
        }
    }
}

/// Home in the title bar (app/title_bar.rs): nobody waiting, then one more
/// each time, then strangers (initials, as their photos wait) with more than
/// the count can say; under the pointer; Home open; in a full screen; and in
/// frames.
async fn home_faces(handle: AnyWindowHandle, app: &Entity<GuildApp>, shot: &impl Fn(&str) -> PathBuf, cx: &mut AsyncApp) {
    use guild_core::{Backend, OutgoingMessage};
    let Ok((you, rt)) = cx.update_window(handle, |_, _, cx| (app.read(cx).client.clone(), app.read(cx).rt.clone())) else { return };
    let (Some(net), Some(bots), Some(linus), Some(dm)) = (NET.get(), BOTS.get(), VANILLA.get(), guild_core::ids::dm_group(&you.me())) else { return };
    let hi = || OutgoingMessage { body: "are you there?".into(), ..Default::default() };
    for c in you.channels(guild_core::HOME).categories.into_iter().flat_map(|k| k.channels) {
        if let Ok(g) = guild_core::client::group_id(&c.group) {
            you.mark_read(&g);
        }
    }
    let (rin, bo) = (net.account("Rin"), net.account("Bo"));
    net.set_profile(&rin, None, None, Some(picture(160, 160, 0xff9a8b, 0xff6a88, 0xfff1c1, false)));
    let states = [
        ["99h-home-nobody", "99i-home-nobody-light"],
        ["99j-home-one", "99k-home-one-light"],
        ["99l-home-two", "99m-home-two-light"],
        ["99n-home-three", "99o-home-three-light"],
        ["99p-home-many", "99q-home-many-light"],
        ["99r-home-pointed-at", "99s-home-pointed-at-light"],
        ["99t-home-open", "99u-home-open-light"],
        ["99v-home-full-screen", "99w-home-full-screen-light"],
        ["99x-home-nested", "99y-home-nested-light"],
    ];
    for (i, names) in states.into_iter().enumerate() {
        let (ada, grace, linus, rin, bo) = (bots.first().cloned(), bots.get(1).cloned(), linus.clone(), rin.clone(), bo.clone());
        let _ = rt
            .spawn(async move {
                match i {
                    1 => drop(ada?.send_text(&dm, "are you there?", None).await),
                    2 => drop(linus.send(&dm, hi()).await),
                    3 => drop(grace?.send_text(&dm, "are you there?", None).await),
                    4 => {
                        for _ in 0..120 {
                            let _ = rin.send(&dm, hi()).await;
                        }
                        let _ = bo.send(&dm, hi()).await;
                    }
                    _ => {}
                }
                Some(())
            })
            .await;
        settle(cx, 500).await;
        let _ = cx.update_window(handle, |_, window, cx| {
            // Home, right of the traffic lights.
            window.simulate_mouse_move(if i == 5 { point(px(94.), px(18.)) } else { point(px(600.), px(400.)) }, cx);
            match i {
                6 => app.update(cx, |a, cx| a.select_server(guild_core::HOME.into(), cx)),
                // As it's drawn then: the screen is in use.
                7 => {
                    let server = you.servers().into_iter().find(|s| s.name == "Night Owls").map(|s| s.id);
                    app.update(cx, |a, cx| server.into_iter().for_each(|s| a.select_server(s, cx)));
                    crate::app::title_bar::AS_FULL_SCREEN.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                8 => crate::app::title_bar::AS_FULL_SCREEN.store(false, std::sync::atomic::Ordering::Relaxed),
                _ => {}
            }
        });
        use crate::theme::ThemeId;
        let themes = if i == 8 { [ThemeId::Nested, ThemeId::NestedLight] } else { [crate::theme::DEFAULT, ThemeId::Light] };
        for (theme, name) in themes.into_iter().zip(names) {
            let _ = cx.update(|cx| crate::appearance::choose(crate::appearance::Choice::Theme(theme), cx));
            frames(handle, cx).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot(name), cx);
        }
        let _ = cx.update(|cx| crate::appearance::choose(crate::appearance::Choice::Theme(crate::theme::DEFAULT), cx));
    }
}

/// The card for older messages coming in (app/history_card.rs), its stages
/// made up, in the dark theme and the light.
async fn history_card_shown(handle: AnyWindowHandle, app: &Entity<GuildApp>, shot: &impl Fn(&str) -> PathBuf, cx: &mut AsyncApp) {
    use gpui_kit::component::WindowExt as _;
    use guild_core::backend::TransferStatus as T;
    use guild_core::history_progress::Progress;
    let Ok(you) = cx.update_window(handle, |_, _, cx| app.read(cx).client.clone()) else { return };
    let at = |s: T| Progress::made_up(Some((&s).into()), false, false);
    let states = [
        ("98-history-setting-up", None, Progress::made_up(None, true, false)),
        ("98a-history-waiting", None, at(T::Waiting { since: guild_core::now_ms() - 185_000 })),
        ("98b-history-downloading", Some("98c-history-downloading-light"), at(T::Downloading { done: 41_900_000, total: Some(100_000_000) })),
        ("98d-history-downloading-unsized", None, at(T::Downloading { done: 41_900_000, total: None })),
        ("98e-history-adding", None, at(T::Adding { done: 72, total: 100 })),
        ("98f-history-done", None, at(T::Done { messages: 12_345 })),
        ("98g-history-failed", Some("98h-history-failed-light"), at(T::Relink)),
        ("98i-history-unlinked", None, Progress::made_up(None, false, true)),
    ];
    for (dark, light, p) in states {
        you.debug_history_card(p);
        settle(cx, 300).await;
        frames(handle, cx).await;
        let _ = capture(handle, shot(dark), cx);
        if let Some(name) = light {
            let _ = cx.update(|cx| crate::appearance::choose(crate::appearance::Choice::Theme(crate::theme::ThemeId::Light), cx));
            frames(handle, cx).await;
            let _ = capture(handle, shot(name), cx);
            let _ = cx.update(|cx| crate::appearance::choose(crate::appearance::Choice::Theme(crate::theme::DEFAULT), cx));
        }
    }
    let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.link_again(window, cx)));
    frames(handle, cx).await;
    let _ = capture(handle, shot("98j-history-link-again"), cx);
    let _ = cx.update_window(handle, |_, window, cx| window.close_all_dialogs(cx));
    backup_import_shown(handle, app, shot, cx).await;
}

/// Importing Signal's own backup (backup_import.rs): the row, the screen,
/// its key and its refusals, then the card while it goes on and at its end.
async fn backup_import_shown(handle: AnyWindowHandle, app: &Entity<GuildApp>, shot: &impl Fn(&str) -> PathBuf, cx: &mut AsyncApp) {
    use gpui_kit::component::WindowExt as _;
    use guild_core::backup_import::Refusal;
    use guild_core::history_progress::{Progress, Stage};
    let Ok((you, rt)) = cx.update_window(handle, |_, _, cx| (app.read(cx).client.clone(), app.read(cx).rt.clone())) else { return };
    you.dismiss_history_card();
    let dir = std::env::temp_dir().join(format!("sg-shots-import-{}", std::process::id()));
    let snap = dir.join("SignalBackups/signal-backup-2026-12-20-08-00-00");
    let _ = std::fs::create_dir_all(&snap);
    for f in ["main", "metadata"] {
        let _ = std::fs::write(snap.join(f), "made up");
    }
    let Ok(view) = cx.update_window(handle, |_, window, cx| crate::backup_import::open(you.clone(), rt, window, cx)) else { return };
    settle(cx, 300).await;
    frames(handle, cx).await;
    let _ = capture(handle, shot("98k-import"), cx);
    for (name, folder) in [("98l-import-one-snapshot", &snap), ("98m-import-key", &dir)] {
        let _ = cx.update_window(handle, |_, window, cx| view.update(cx, |v, cx| v.chosen(folder.clone(), window, cx)));
        settle(cx, 600).await;
        frames(handle, cx).await;
        let _ = capture(handle, shot(name), cx);
    }
    let _ = cx.update(|cx| crate::appearance::choose(crate::appearance::Choice::Theme(crate::theme::ThemeId::Light), cx));
    frames(handle, cx).await;
    let _ = capture(handle, shot("98n-import-key-light"), cx);
    let _ = cx.update(|cx| crate::appearance::choose(crate::appearance::Choice::Theme(crate::theme::DEFAULT), cx));
    let _ = cx.update_window(handle, |_, window, cx| window.close_all_dialogs(cx));
    let states = [
        ("98o-import-adding", Stage::Importing { done: 42, total: 100 }),
        ("98p-import-files", Stage::CopyingFiles { done: 310_000_000, total: 1_400_000_000 }),
        ("98q-import-done", Stage::Imported { messages: 12_345, files: 678, missing: 2 }),
        ("98r-import-stopped", Stage::ImportStopped(Refusal::Interrupted.into())),
    ];
    for (name, stage) in states {
        you.debug_history_card(Progress::made_up(Some(stage), false, false));
        settle(cx, 300).await;
        frames(handle, cx).await;
        let _ = capture(handle, shot(name), cx);
    }
    you.dismiss_history_card();
    let _ = std::fs::remove_dir_all(&dir);
}
