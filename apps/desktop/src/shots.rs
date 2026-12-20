//! `--screenshot DIR` (feature `screenshot`): drive the UI through a few
//! states and rasterise each frame off-screen with GPUI's test-support
//! renderer, so it works even when the window is hidden behind others.
//!
//! `SIGNAL_GUILDS_SHOTS_ONLY=GLOB[,GLOB...]` (`./dev shots --only`) saves
//! only the states whose names match (`*`, `?`) and quits after the last of
//! them. The states before still play out (each builds on the one before),
//! except the friend map's, which start straight away when they're all
//! that's asked for.

use crate::app::GuildApp;
use gpui_kit::*;
use guild_core::Client;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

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

/// A short voice note: 16 kHz mono WAV, a hummed tune.
fn wav(secs: f32) -> Vec<u8> {
    let rate = 16_000u32;
    let n = (secs * rate as f32) as u32;
    let mut out = Vec::with_capacity(44 + n as usize * 2);
    let mut put = |b: &[u8]| out.extend_from_slice(b);
    put(b"RIFF");
    put(&(36 + n * 2).to_le_bytes());
    put(b"WAVEfmt ");
    put(&16u32.to_le_bytes());
    put(&1u16.to_le_bytes());
    put(&1u16.to_le_bytes());
    put(&rate.to_le_bytes());
    put(&(rate * 2).to_le_bytes());
    put(&2u16.to_le_bytes());
    put(&16u16.to_le_bytes());
    put(b"data");
    put(&(n * 2).to_le_bytes());
    let notes = [220.0f32, 247.0, 262.0, 294.0, 262.0, 247.0];
    for i in 0..n {
        let t = i as f32 / rate as f32;
        let f = notes[((t * 1.5) as usize) % notes.len()];
        let env = (t * 8.).min(1.) * ((secs - t) * 8.).min(1.);
        let v = (t * f * std::f32::consts::TAU).sin() * 0.3 * env;
        out.extend_from_slice(&((v * i16::MAX as f32) as i16).to_le_bytes());
    }
    out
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
        let hits = all_names().into_iter().filter(|n| globs.iter().any(|g| glob(g, n))).collect();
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
        if shaped && !names.contains(&s) {
            names.push(s);
        }
    }
    names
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
    if only().is_some_and(|o| o.hits.last() == Some(&name.as_str())) {
        let _ = cx.update(|cx| cx.quit());
    }
    saved
}

fn save(handle: AnyWindowHandle, path: &std::path::Path, cx: &mut AsyncApp) -> anyhow::Result<()> {
    let img = cx.update_window(handle, |_, window, cx| {
        window.refresh();
        let arena = window.draw(cx);
        let img = window.render_to_image();
        arena.clear(cx);
        img
    })??;
    img.save(path)?;
    tracing::info!("saved {}", path.display());
    Ok(())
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
fn perf(line: &str) {
    eprintln!("SGPERF {line}");
}

/// This process's CPU time so far (seconds) and resident memory (MB), as
/// `ps` sees them.
fn proc_stats() -> (f64, f64) {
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

pub fn run(handle: AnyWindowHandle, app: Entity<GuildApp>, dir: PathBuf, cx: &mut App) {
    let _ = std::fs::create_dir_all(&dir);
    // Show the super reaction burst even on a Mac with Reduce Motion on
    // (the app honours it otherwise; burst::reduced_motion).
    std::env::set_var("SIGNAL_GUILDS_REDUCE_MOTION", "0");
    if let Some(only) = only() {
        if only.hits.is_empty() {
            eprintln!("no screenshot matches {}; the states are:\n  {}", only.globs.join(","), all_names().join("\n  "));
            std::process::exit(1);
        }
        tracing::info!("rendering {} state(s): {}", only.hits.len(), only.hits.join(" "));
    }
    cx.spawn(async move |cx| {
        let shot = |name: &str| dir.join(format!("{name}.png"));
        // Let the client deliver the seeded history, then let images decode.
        settle(cx, 300).await;
        frames(handle, cx).await;
        frames(handle, cx).await;
        if only().is_some_and(|o| o.hits.iter().all(|n| n.starts_with("83"))) {
            friend_map(handle, &app, &shot, cx).await;
            let _ = cx.update(|cx| cx.quit());
            return;
        }
        if only().is_some_and(|o| o.hits.iter().all(|n| n.starts_with("84"))) {
            signal_only(handle, &app, &shot, cx).await;
            let _ = cx.update(|cx| cx.quit());
            return;
        }
        if only().is_some_and(|o| o.hits.iter().all(|n| n.starts_with("85"))) {
            stories(handle, &app, &shot, cx).await;
            let _ = cx.update(|cx| cx.quit());
            return;
        }
        if only().is_some_and(|o| o.hits.iter().all(|n| n.starts_with("86"))) {
            in_common(handle, &app, &shot, cx).await;
            let _ = cx.update(|cx| cx.quit());
            return;
        }
        if only().is_some_and(|o| o.hits.iter().all(|n| n.starts_with("87"))) {
            reports(handle, &app, &shot, cx).await;
            let _ = cx.update(|cx| cx.quit());
            return;
        }
        if only().is_some_and(|o| o.hits.iter().all(|n| n.starts_with("88"))) {
            update_cards(handle, &app, &shot, cx).await;
            let _ = cx.update(|cx| cx.quit());
            return;
        }
        if only().is_some_and(|o| o.hits.iter().all(|n| n.starts_with("89"))) {
            sticker_maker(handle, &app, &shot, cx).await;
            let _ = cx.update(|cx| cx.quit());
            return;
        }
        let _ = capture(handle, shot("01-general"), cx);
        // A bridged Discord author (the demo's Dee): the picture the bridge
        // sent beside their post, and their card.
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_open_webhook_card(guild_core::demo::DEMO_BRIDGED, cx)));
        frames(handle, cx).await;
        let _ = capture(handle, shot("01a-bridged-author"), cx);
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_close_webhook_card(cx)));

        // A browser's Copy Image (the picture and its address), pasted: the
        // picture waits above the composer, the address isn't typed.
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_paste(&pasted_picture(), false, cx)));
        frames(handle, cx).await;
        frames(handle, cx).await;
        let _ = capture(handle, shot("01b-pasted-picture"), cx);
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_unstage(false, cx)));

        // Reaction picker with the server's custom emoji.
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

        // A role-gated channel and a member panel with role toggles.
        let _ = cx.update_window(handle, |_, _, cx| {
            app.update(cx, |a, cx| {
                a.debug_close_picker(cx);
                a.debug_select_channel("mod-chat", cx);
                a.debug_select_member("Ada", cx);
            })
        });
        frames(handle, cx).await;
        let _ = capture(handle, shot("03-mod-chat-member-panel"), cx);

        // Emoji-only messages render jumbo.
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
        // Settings → Voice & Video: the camera check (made up in the demo,
        // which never opens the camera).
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
        // A reply's quote takes you to its original, flashed. (04-memes
        // has the NEW line and its bar: #memes is all unread at first.)
        let _ = cx.update_window(handle, |_, _, cx| {
            app.update(cx, |a, cx| {
                a.debug_select_channel("general", cx);
                a.debug_jump_to_quote("ship it", cx);
            })
        });
        frames(handle, cx).await;
        let _ = capture(handle, shot("04a-quote-jump"), cx);
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_select_channel("memes", cx)));

        // ------------------------------------------- voice channels
        // Ada and Linus sit in Lounge; a peek shows them under it.
        if let Some(calls) = CALLS.get().cloned() {
            let lounge = cx.update_window(handle, |_, _, cx| app.read(cx).debug_group_of("Lounge")).ok().flatten();
            let ada = BOTS.get().and_then(|b| b.first()).map(|c| c.me());
            let linus = VANILLA.get().map(guild_core::Backend::me);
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
                // Share Screen: which one (the demo's two are made up).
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
            // A new channel can be a voice channel.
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

            // ------------------------------------------- stage channels
            // Town Hall: we and Ada on stage; Grace's hand is up; Linus,
            // listening, talks, and our app (a moderator's) mutes him.
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_create_stage("Town Hall", cx)));
            settle(cx, 1200).await;
            let ada = BOTS.get().and_then(|b| b.first()).map(|c| c.me());
            let grace = BOTS.get().and_then(|b| b.get(1)).map(|g| g.me());
            let linus = VANILLA.get().map(guild_core::Backend::me);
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

        // Admin dialogs.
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

        // Edit in place.
        {
            let (you, g) = (you.clone(), general);
            let _ = rt.spawn(async move { you.send_text(&g, "deploying in 5 minutes", None).await }).await;
        }
        frames(handle, cx).await;
        let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_edit_last_own(window, cx)));
        frames(handle, cx).await;
        let _ = capture(handle, shot("08-edit-message"), cx);
        let last = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| {
            a.debug_cancel_edit(cx);
            a.debug_last_own()
        }));
        if let Ok(Some(r)) = last {
            let you = you.clone();
            let _ = rt.spawn(async move { you.edit_message(&r.group, r.sent_at, "deploying in 10 minutes, coffee first ☕").await }).await;
        }

        // Attachments from someone else (image + file), and one of ours waiting to go.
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

        // Ours on its way out (see DESIGN.md, Sending files): faded, with
        // a bar, the bytes and Cancel. Cancelled afterwards, and the failed
        // one deleted, so the later pictures of #general are as they were.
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
            let pipe = spare.join("field-notes.pdf");
            if std::process::Command::new("mkfifo").arg(&pipe).status().is_ok_and(|s| s.success()) {
                let p = pipe.clone();
                // Some of it at once, the rest held until ✕ (then the end).
                let (done, wait) = std::sync::mpsc::channel::<()>();
                std::thread::spawn(move || {
                    if let Ok(mut f) = std::fs::OpenOptions::new().write(true).open(&p) {
                        let _ = std::io::Write::write_all(&mut f, &[b'%'; 4096]);
                        let _ = wait.recv();
                    }
                });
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

        // Delete for everyone asks first.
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

        // A Signal sticker pack added to the server, and the sticker picker.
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

        // Stickers at scale: an animated pack and a big still one installed,
        // a chat of them, the picker over it, and the card; timed into the
        // log as SGPERF lines (DESIGN.md, Stickers).
        if let Some(grace) = BOTS.get().and_then(|b| b.get(1)).cloned() {
            let (you2, sid2) = (you.clone(), sid.clone());
            let t = Instant::now();
            let made = rt.spawn(async move { guild_core::demo::sticker_chat(&you2, &grace, &sid2, "memes", 24).await }).await;
            perf(&format!("sticker packs and chat made in {} ms ({})", t.elapsed().as_millis(), if matches!(made, Ok(Ok(_))) { "ok" } else { "failed" }));
            // This window is in the background; animate as if it weren't.
            crate::app::ANIMATE_UNFOCUSED.store(true, std::sync::atomic::Ordering::Relaxed);
            if let Some(p) = you.installed_sticker_packs().await.into_iter().find(|p| p.title == "Bouncy") {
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
                    a.debug_sticker_view("recents", w, cx);
                    a.debug_composer_picker(true, cx);
                })
            });
            frames(handle, cx).await;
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

        // Server menu and settings.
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

        // Confirmations for roles and channels, and channel settings.
        let night_role = cx
            .update_window(handle, |_, _, cx| app.read(cx).members_list().roles.iter().find(|r| r.name == "Night Shift").map(|r| r.id.clone()))
            .ok()
            .flatten();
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

        // Member panel as owner: nickname, kick, ban, transfer; then the
        // nickname dialog.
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
        let _ = cx.update_window(handle, |_, window, cx| {
            use gpui_kit::component::WindowExt as _;
            window.close_all_dialogs(cx);
        });
        let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| crate::forms::open_nickname(cx.entity(), a, ada.clone(), window, cx)));
        frames(handle, cx).await;
        let _ = capture(handle, shot("22-nickname-dialog"), cx);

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

            // Mention autocomplete, the token it leaves, and the sent message.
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

            // Polls: Ada's single-choice one, our multiple-choice one.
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

            // Pins: Ada pins her heads-up, we pin Grace's message and Dee's
            // (bridged from Discord: hers under her name and picture).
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

            // Delete someone else's message for everyone, as a group admin.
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

            // Disappearing messages (set from a phone) and view-once media.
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

            // Videos and GIFs, played by our own player (playback.rs): Grace's
            // video and GIF (silent clips), then a view-once video.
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
            frames(handle, cx).await;
            let shown = cx.update_window(handle, |_, _, cx| app.read(cx).debug_viewer_video()).ok().flatten();
            tracing::info!("viewer video (has a frame, seconds in): {shown:?}");
            let _ = capture(handle, shot("34e-video-viewer"), cx);
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_close_viewer(cx)));
            let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_open_view_once(true, window, cx)));
            settle(cx, 1200).await;
            frames(handle, cx).await;
            let shown = cx.update_window(handle, |_, _, cx| app.read(cx).debug_viewer_video()).ok().flatten();
            tracing::info!("view-once video (has a frame, seconds in): {shown:?}");
            let _ = capture(handle, shot("34f-view-once-video"), cx);
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_close_viewer(cx)));
            settle(cx, 300).await;
            frames(handle, cx).await;

            // Mention badges: on the channel row, and on the server icon.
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

            // ------------------------------------------------------- search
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

            // The inbox: Dee's reply to us from Discord, as hers.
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

            // The quick switcher: nothing typed lists where we've been (core
            // keeps it), then what's unread; then core's words for no match.
            for (name, q) in [("36f-quick-switcher", ""), ("36g-quick-switcher-none", "#zzzz")] {
                let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_switcher(q, window, cx)));
                frames(handle, cx).await;
                let _ = capture(handle, shot(name), cx);
            }
            let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_close_switcher(window, cx)));
            frames(handle, cx).await;

            // ------------------------------------------------- mute, levels
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_chan_menu("memes", point(px(200.), px(230.)), cx)));
            frames(handle, cx).await;
            let _ = capture(handle, shot("37-channel-menu"), cx);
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

            // -------------------------------------------------- notifications
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_clear_toasts(cx)));
            {
                let grace_c = grace_c.clone();
                let r = rt.spawn(async move { grace_c.send_text(&night, "anyone up? the deploy is stuck at 80%", None).await.map(|_| ()) }).await;
                step("notify", r);
            }
            settle(cx, 700).await;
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

            // ------------------------------------------------------------ DMs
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

            // --------------------------------- message requests and blocking
            // Sam isn't a contact and has never been written to: a request.
            let _ = cx.update_window(handle, |_, window, cx| {
                use gpui_kit::component::WindowExt as _;
                window.close_all_dialogs(cx);
                app.update(cx, |a, cx| a.debug_select_channel("Ada", cx))
            });
            let sam_b = NET.get().map(|net| net.account("Sam"));
            if let (Some(net), Some(b)) = (NET.get(), sam_b.as_ref()) {
                net.set_profile(b, Some("Rooftop meetups, film cameras and bad puns."), Some("📷"), Some(picture(160, 160, 0xff9a8b, 0xff6a88, 0xfff1c1, false)));
                sam_aci = Some(guild_core::Backend::me(b).0.clone());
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

            // ------------------------------------------------- link previews
            let sky_att = cx.update_window(handle, |_, _, cx| app.read(cx).debug_attachment_of("view from the roof")).ok().flatten();
            {
                let (ada_c, you, ada) = (ada_c.clone(), you.clone(), ada.clone());
                let r = rt
                    .spawn(async move {
                        // The sender's app makes the preview (the mock titles it by host).
                        ada_c.send_text(&general, "notes from last time are up: https://example.org/night-owls/notes", None).await?;
                        let sent_at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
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
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_clear_toasts(cx)));

            // ------------------------------------------- voice and GIF
            let voice = files.join("voice-note.wav");
            let _ = std::fs::write(&voice, wav(4.2));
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

            // ----------------------------------------------------- timeouts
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

            // ----------------------------------------------------- slowmode
            let general_cid = cx.update_window(handle, |_, _, cx| app.read(cx).debug_channel_id("general")).ok().flatten().unwrap_or_default();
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

            // ------------------------------------------------------- events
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

            // ------------------------------------------------------ threads
            {
                let you = you.clone();
                let r = rt.spawn(async move { you.send_text(&general, "picnic on the hill saturday, if the clouds hold off?", None).await.map(|_| ()) }).await;
                step("thread root", r);
            }
            settle(cx, 300).await;
            let root = cx.update_window(handle, |_, _, cx| app.read(cx).debug_ref_containing("picnic on the hill")).ok().flatten();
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

            // ------------------------------------------------------- forums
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

            // ------------------------------------------ AutoMod and rules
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

            // ------------------------------------------------- invite links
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
            // Ada's other server, joined by link from our side.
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

            // ------------------------------------- channel permission overrides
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

            // ------------------------------------------- @role and @everyone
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

            // ---------------------------------------------- server template
            let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| crate::settings::open(cx.entity(), a, Some(crate::settings::Tab::Template), window, cx)));
            frames(handle, cx).await;
            let _ = capture(handle, shot("55-server-template"), cx);
            let _ = cx.update_window(handle, |_, window, cx| {
                use gpui_kit::component::WindowExt as _;
                window.close_all_dialogs(cx);
            });
            template_json = you.export_template(&sid).ok();

            // ------------------------------------------------ animated emoji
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

            // ------------------------------------------- presence and profiles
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
            // -------------------------------------------------- media channel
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

            // ------------------------------------------ age-restricted channel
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
            // Media channel settings: Media is the type, next to Forum.
            if let Some(cid) = cx.update_window(handle, |_, _, cx| app.read(cx).debug_channel_id("astro-shots")).ok().flatten() {
                let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| crate::forms::open_channel_settings(cx.entity(), a, cid.clone(), window, cx)));
                frames(handle, cx).await;
                let _ = capture(handle, shot("59c-media-channel-settings"), cx);
                let _ = cx.update_window(handle, |_, window, cx| {
                    use gpui_kit::component::WindowExt as _;
                    window.close_all_dialogs(cx);
                });
            }

            // ------------------------------------------------ invite limits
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
                        you2.set_invite_limits(&sid2, Some(guild_core::ids::now_ms() + 600), None).await?;
                        tokio::time::sleep(Duration::from_millis(2500)).await;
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

            // ------------------------------------------------- onboarding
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

        // ------------------------------------- following announcements
        // A second server of ours to follow into (we leave this one later).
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

        // ------------------------------------------------- webhooks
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

        // ---------------------------------------------- super reactions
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

        // ------------------------------------------- AutoMod actions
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

        // ------------------------------------------------ slash commands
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

        // ------------------------------------------ bot buttons and forms
        // Ada's app answers /vote with buttons and /report with a form.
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


            // --------------------------------------------------- view once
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

            // ------------------------------------- dragging a channel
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

            // ------------------------------------- discovery and vanity names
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

            // ---------------------------------------------------- audit log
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
        } else {
            tracing::error!("demo world missing channels or bots; skipping the formatting shots");
        }

        // Carry some of it out for real: nickname someone, unban, delete a
        // role and a channel, rename the server.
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

        // Hand the server to Ada, then leave it.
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

        // Now a plain member: the rules come first, then slowmode holds
        // us, AutoMod checks us, and Ada can time us out.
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
        let _ = std::fs::remove_dir_all(&files);

        // Home: plain Signal groups.
        let _ = cx.update_window(handle, |_, window, cx| {
            use gpui_kit::component::WindowExt as _;
            window.close_all_dialogs(cx);
            app.update(cx, |a, cx| a.select_server(guild_core::HOME.into(), cx))
        });
        frames(handle, cx).await;
        let _ = capture(handle, shot("07-home-signal-groups"), cx);

        // A new server from the template saved earlier.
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

        // Sam's profile card: his photo and About.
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

        // ------------------------------------- finding someone by username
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
        // ------------------------------------------------------ backups
        {
            let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_user_settings(window, cx)));
            frames(handle, cx).await;
            let _ = capture(handle, shot("66-backup-settings"), cx);
            let _ = cx.update_window(handle, |_, window, cx| {
                use gpui_kit::component::WindowExt as _;
                window.close_all_dialogs(cx);
            });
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
                gpui_kit::open_window(crate::window_options("Link sigcord", size(px(560.), px(720.)), cx), cx, move |window, cx| {
                    let form = cx.new(|cx| crate::backup::RestoreForm::new(me, fresh, std::rc::Rc::new(|_| {}), window, cx));
                    cx.new(|_| {
                        let mut v = crate::link::LinkView::new("Link signal-guilds to Signal");
                        v.state = crate::link::LinkState::Restore(form);
                        v
                    })
                })
            });
            {
                if let Ok((h2, view)) = opened.await {
                    frames(h2, cx).await;
                    let _ = capture(h2, shot("66b-restore-offer"), cx);
                    let wrong = guild_core::backup::new_key().map(|k| k.0).unwrap_or_default();
                    let f3 = file.clone();
                    let _ = cx.update_window(h2, |_, window, cx| {
                        let form = match &view.read(cx).state {
                            crate::link::LinkState::Restore(f) => Some(f.clone()),
                            _ => None,
                        };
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
            let _ = std::fs::remove_dir_all(&tmp);
        }

        // ------------------------------------- earlier shared history
        // Stargazers' history came from Ada when we joined; scrolling to the
        // top asks her for the page before it. She has nothing older.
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

        // ------------------------------------------------- a ringing call
        // Linus video-calls us: the line rings (answer on the phone). A
        // message request can't ring, so accept his first.
        if let (Some(net), Some(v), Some(dm)) = (NET.get(), VANILLA.get(), guild_core::dm_group(&you.me())) {
            if let Some(theirs) = guild_core::dm_group(&guild_core::Backend::me(v)) {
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

        // ------------------------------------------- a group chat's call
        // Someone's in Family's call: its header offers to join.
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

        // ------------------------------------------------ call links
        // Make one (Book club), paste it to see its name, join: its call
        // view is titled with the link's name.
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
            let _ = cx.update_window(handle, |_, window, cx| {
                use gpui_kit::component::WindowExt as _;
                window.close_all_dialogs(cx);
            });
        }

        // ------------------------------------------------ 1:1 voice calls
        // The demo acts calls out: Ada rings at 0.6 s and picks up at 3.6 s.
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

        // ------------------------------------- what only Signal sends
        signal_only(handle, &app, &shot, cx).await;

        // --------------------------------------------------------- stories
        stories(handle, &app, &shot, cx).await;

        // ------------------------------------------------------ friend map
        friend_map(handle, &app, &shot, cx).await;

        // ------------------------------------------------ groups in common
        in_common(handle, &app, &shot, cx).await;

        // ------------------------------------------------------- reporting
        reports(handle, &app, &shot, cx).await;

        // ----------------------------------------------------- Mac updates
        update_cards(handle, &app, &shot, cx).await;

        // -------------------------------------------- Create sticker pack
        sticker_maker(handle, &app, &shot, cx).await;

        let _ = cx.update(|cx| cx.quit());
    })
    .detach();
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
            if cx.update(|cx| map.read(cx).debug_loaded() >= 4) {
                break;
            }
        }
        frames(handle, cx).await;
        let _ = capture(handle, shot("83-friend-map"), cx);
        let steps: [(&str, Box<dyn Fn(&mut crate::friend_map::MapScreen, &mut Context<crate::friend_map::MapScreen>)>); 7] = [
            ("83a-friend-map-pin", Box::new(|m, cx| m.debug_select("Ada", cx))),
            ("83b-friend-map-on-my-way", Box::new(|m, cx| m.debug_select("Grace", cx))),
            ("83c-friend-map-sharing", Box::new(|m, cx| m.debug_edit_share("Grace", cx))),
            ("83d-friend-map-place", Box::new(|m, cx| m.debug_pick(37.80150, -122.44420, cx))),
            ("83e-friend-map-footprint", Box::new(|m, cx| m.debug_tab(crate::friend_map::Tab::Footprint, true, cx))),
            ("83f-friend-map-places", Box::new(|m, cx| m.debug_tab(crate::friend_map::Tab::Places, false, cx))),
            ("83g-friend-map-onboarding", Box::new(|m, cx| m.debug_onboarding(true, cx))),
        ];
        for (name, step) in steps {
            let _ = cx.update_window(handle, |_, _, cx| map.update(cx, |m, cx| step(m, cx)));
            settle(cx, 400).await;
            frames(handle, cx).await;
            let _ = capture(handle, shot(name), cx);
        }
    }
    let _ = cx.update_window(handle, |_, window, cx| {
        use gpui_kit::component::WindowExt as _;
        window.close_all_dialogs(cx);
    });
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
            if cx.update(|cx| map.read(cx).debug_loaded() >= 4) {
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
    let _ = cx.update_window(handle, |_, window, cx| {
        use gpui_kit::component::WindowExt as _;
        window.close_all_dialogs(cx);
        app.update(cx, |a, cx| a.debug_open_in_common(&ada, "group", cx))
    });
    draw_awhile(handle, cx).await;
    let _ = capture(handle, shot("86f-in-common-opened"), cx);
}

/// Reporting (app/reports.rs), on the demo's two reports from Grace: the
/// report form for Linus's message (and what it says for a report about
/// a child), Report in a member's menu, the server menu's Reports and the
/// moderators' list, and Signal's Report Spam on Linus's Family group.
/// Nothing is sent: the forms are shown, not submitted. Runs last, as it
/// may hand Night Owls back to us after the ownership shots.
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
