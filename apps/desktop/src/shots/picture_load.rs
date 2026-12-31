//! What a chat full of photos costs in memory, and how it scrolls
//! (docs/design/picture-memory.md, Measured):
//! `SIGNAL_GUILDS_PICTURE_LOAD=PHOTOS,MOST_MB,MINUTES,WIDE` runs this instead of
//! the shots, on the demo and its made-up photos (demo/photos.rs), and
//! writes SGPERF lines. It stops at MOST_MB, so a build that keeps every
//! picture doesn't take the computer with it. With MINUTES the demo is
//! left open that long after, with its people posting. WIDE photos are so
//! many pixels across, not 4000: a build that keeps them all gets through
//! 300 small ones, so their frames compare. SIGNAL_GUILDS_PICTURE_LOOKS: a
//! folder for what the window showed. SIGNAL_GUILDS_PICTURE_KEPT: another
//! budget, in MB.

use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

const STEP: f32 = 90.;

struct Load {
    handle: AnyWindowHandle,
    app: Entity<GuildApp>,
    most: f64,
    peak: f64,
    frames: Vec<f64>,
}

fn footprint_mb() -> f64 {
    crate::memory::footprint().unwrap_or(0) as f64 / 1e6
}

/// Over `most` MB between two frames too: decoding runs beside us.
fn watch(most: f64) {
    static OFF: AtomicBool = AtomicBool::new(false);
    std::thread::spawn(move || {
        while !OFF.load(Ordering::Relaxed) {
            let now = footprint_mb();
            if now > most {
                perf(&format!("pictures: stopped at {now:.0} MB, over {most:.0}"));
                std::process::exit(3);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    });
}

pub(super) async fn run(spec: &str, handle: AnyWindowHandle, app: Entity<GuildApp>, cx: &mut AsyncApp) {
    let n: Vec<f64> = spec.split(',').filter_map(|w| w.trim().parse().ok()).collect();
    let (photos, most, minutes) = (n.first().copied().unwrap_or(300.) as usize, n.get(1).copied().unwrap_or(3000.), n.get(2).copied().unwrap_or(0.));
    let wide = n.get(3).copied().unwrap_or(4000.) as u32;
    // Behind the locked screen or another window the Mac slows us down after
    // half a minute (App Nap): decoding takes six times as long.
    #[cfg(target_os = "macos")]
    let _awake = {
        use objc2_foundation::{ns_string, NSActivityOptions, NSProcessInfo};
        NSProcessInfo::processInfo().beginActivityWithOptions_reason(NSActivityOptions::UserInitiated | NSActivityOptions::LatencyCritical, ns_string!("Timing pictures"))
    };
    let mut l = Load { handle, app, most, peak: 0., frames: vec![] };
    if let Err(e) = l.go(photos, wide, minutes, cx).await {
        eprintln!("SGPERF pictures failed: {e:#}");
        std::process::exit(1);
    }
    let _ = cx.update(|cx| cx.quit());
}

impl Load {
    async fn go(&mut self, photos: usize, wide: u32, minutes: f64, cx: &mut AsyncApp) -> anyhow::Result<()> {
        use anyhow::Context as _;
        crate::app::ANIMATE_UNFOCUSED.store(true, Ordering::Relaxed);
        if let Some(mb) = std::env::var("SIGNAL_GUILDS_PICTURE_KEPT").ok().and_then(|m| m.parse::<usize>().ok()) {
            cx.update(|cx| crate::pictures::keep(mb << 20, cx));
        }
        let (rt, scale) = cx.update_window(self.handle, |_, w, cx| (self.app.read(cx).rt.clone(), w.scale_factor()))?;
        let bots = BOTS.get().cloned().unwrap_or_default();
        let ada = bots.first().cloned().context("no bots")?;
        let group = |cx: &mut AsyncApp, name: &str| cx.update_window(self.handle, |_, _, cx| self.app.read(cx).debug_group_of(name)).ok().flatten();
        let (memes, general) = (group(cx, "memes").context("no #memes")?, group(cx, "general").context("no #general")?);
        frames(self.handle, cx).await;
        perf(&format!("pictures: the demo as it opens {:.0} MB, at {scale}x", footprint_mb()));

        // In another channel, so none is drawn as it comes.
        self.select("general", cx)?;
        let dir = std::env::temp_dir().join(format!("sigcord-picture-load-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let (from, posts, d) = (ada.clone(), photos, dir.clone());
        let bytes = rt
            .spawn(async move {
                let made = tokio::task::spawn_blocking(move || guild_core::demo::photos::jpegs_of(posts, (wide, wide * 3 / 4))).await?;
                let mut bytes = 0;
                for (i, jpeg) in made.iter().enumerate() {
                    let file = d.join(format!("photo-{i}.jpg"));
                    std::fs::write(&file, jpeg)?;
                    bytes += jpeg.len();
                    from.send_attachment(&memes, &file.to_string_lossy(), &format!("photo {i}")).await?;
                }
                anyhow::Ok(bytes)
            })
            .await??;
        let _ = std::fs::remove_dir_all(&dir);
        settle(cx, 1000).await;
        frames(self.handle, cx).await;
        let before = footprint_mb();
        perf(&format!("pictures: {photos} photos posted ({:.0} MB of files), none shown yet: {before:.0} MB", bytes as f64 / 1e6));

        watch(self.most);
        self.select("memes", cx)?;
        self.shows("the chat opened", cx).await?;
        self.scroll_by(6000., cx)?;
        self.shows("6000 points up at once", cx).await?;
        self.scroll_by(-9000., cx)?;
        self.shows("and back", cx).await?;
        self.frames.clear();
        for (way, dir) in [("up", 1.), ("down", -1.), ("up again", 1.), ("down again", -1.)] {
            let moved = self.scroll(dir, cx).await?;
            self.tell(&format!("scrolled {way} {moved:.0} points"));
        }
        self.scroll_by(6000., cx)?;
        self.shows("6000 points up, seen a while ago", cx).await?;
        self.breakdown();
        self.select("general", cx)?;
        frames(self.handle, cx).await;
        settle(cx, 3000).await;
        frames(self.handle, cx).await;
        perf(&format!("pictures: another channel open for 3 s: {:.0} MB", footprint_mb()));
        let (kept, _) = cx.update(crate::pictures::held);
        let now = footprint_mb();
        cx.update_window(self.handle, |_, _, cx| self.app.update(cx, |a, cx| a.let_go_of_memory(cx)))?;
        frames(self.handle, cx).await;
        perf(&format!("pictures: {:.0} MB of them kept, {now:.0} MB; once the system is short of memory {:.0} MB", kept as f64 / 1e6, footprint_mb()));
        if minutes > 0. {
            self.left_open(minutes, &rt, &bots, [general, memes], cx).await?;
            self.breakdown();
        }
        Ok(())
    }

    /// Left open: its people post a photo, a picture that moves or a line
    /// every few seconds in two channels, and now and then someone goes to
    /// the other channel and scrolls a while.
    async fn left_open(&mut self, minutes: f64, rt: &crate::bridge::Rt, bots: &[Client], into: [guild_core::GroupId; 2], cx: &mut AsyncApp) -> anyhow::Result<()> {
        let t = Instant::now();
        let dir = std::env::temp_dir().join(format!("sigcord-picture-hour-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let photos = std::sync::Arc::new(guild_core::demo::photos::jpegs(24));
        // The demo keeps what's posted: its network's in here too.
        let (mut i, mut said, mut files) = (0usize, 0usize, 0usize);
        while t.elapsed().as_secs_f64() < minutes * 60. {
            let (from, group, file, photos) = (bots[i % bots.len().min(2)].clone(), into[i % 2], dir.join(format!("{i}")), photos.clone());
            let posted = rt
                .spawn(async move {
                    let (file, bytes) = match i % 4 {
                        0 | 1 => (file.with_extension("jpg"), photos[(i * 7) % photos.len()].clone()),
                        2 => (file.with_extension("png"), guild_core::png::bouncing_emoji(256, 0x8E6E53 + (i as u32 * 977) % 0x3000, guild_core::png::Face::Eyes, 12)),
                        _ => return from.send_text(&group, &format!("line {i}, with an emoji 🎉🦉🌮"), None).await.map(|_| 0).map_err(anyhow::Error::from),
                    };
                    std::fs::write(&file, &bytes)?;
                    from.send_attachment(&group, &file.to_string_lossy(), "").await?;
                    let _ = std::fs::remove_file(&file);
                    anyhow::Ok(bytes.len())
                })
                .await?;
            match posted {
                Ok(bytes) => files += bytes,
                Err(e) => perf(&format!("pictures: a post didn't go: {e:#}")),
            }
            i += 1;
            for _ in 0..12 {
                self.frame(cx)?;
                settle(cx, 250).await;
            }
            if i % 10 == 0 {
                self.select(if i % 20 == 0 { "memes" } else { "general" }, cx)?;
                for dir in [1., -1.] {
                    for _ in 0..60 {
                        self.scroll_by(dir * STEP * 4., cx)?;
                        self.frame(cx)?;
                        settle(cx, 12).await;
                    }
                }
            }
            if t.elapsed().as_secs() / 300 > said as u64 {
                said += 1;
                self.tell(&format!("left open for {} minutes, {i} posts, {:.0} MB of files", said * 5, files as f64 / 1e6));
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
        self.tell(&format!("left open for {minutes} minutes, {i} posts, {:.0} MB of files", files as f64 / 1e6));
        Ok(())
    }

    fn select(&self, name: &str, cx: &mut AsyncApp) -> anyhow::Result<()> {
        cx.update_window(self.handle, |_, _, cx| self.app.update(cx, |a, cx| a.debug_select_channel(name, cx)))
    }

    fn scroll_by(&self, dy: f32, cx: &mut AsyncApp) -> anyhow::Result<()> {
        let at = point(px(700.), px(400.));
        cx.update_window(self.handle, |_, window, cx| {
            window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position: at, pressed_button: None, modifiers: Modifiers::default() }), cx);
            window.dispatch_event(PlatformInput::Scroll(ScrollEvent { position: at, delta: ScrollDelta::Pixels(point(px(0.), px(dy))), ..Default::default() }), cx);
        })
    }

    /// Up or down the whole chat, a frame at a time: how far.
    async fn scroll(&mut self, dir: f32, cx: &mut AsyncApp) -> anyhow::Result<f32> {
        let (handle, app) = (self.handle, self.app.clone());
        let place = |cx: &mut AsyncApp| cx.update_window(handle, |_, _, cx| app.read(cx).debug_chat_place());
        let (mut moved, mut still, mut last) = (0., 0, place(cx)?);
        while still < 12 {
            self.scroll_by(dir * STEP, cx)?;
            self.frame(cx)?;
            settle(cx, 8).await;
            let now = place(cx)?;
            still = if now == last { still + 1 } else { 0 };
            moved += if now == last { 0. } else { STEP };
            last = now;
        }
        Ok(moved)
    }

    /// How long until there's something in every picture's box, and until
    /// each is as sharp as it gets: by the pixels, whoever draws them. Good
    /// to the 20 ms or so a look takes.
    async fn shows(&mut self, what: &str, cx: &mut AsyncApp) -> anyhow::Result<()> {
        let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.;
        let (t, mut changed) = (Instant::now(), 0.);
        let mut seen: Vec<(f64, Vec<[u8; 3]>)> = vec![];
        loop {
            let look = cx.update_window(self.handle, |_, window, cx| {
                window.refresh();
                let arena = window.draw(cx);
                let look = rendered(window);
                arena.clear(cx);
                look
            })??;
            let (w, h) = look.dimensions();
            let dots = (0..h).step_by(8).flat_map(|y| (0..w).step_by(8).map(move |x| (x, y))).map(|(x, y)| <[u8; 3]>::try_from(&look.get_pixel(x, y).0[..3]).unwrap()).collect();
            let now = ms(t);
            if seen.last().is_none_or(|(_, last)| *last != dots) {
                changed = now;
                seen.push((now, dots));
            }
            if now > changed + 2000. || now > 30_000. {
                break;
            }
            settle(cx, 2).await;
        }
        if let Some(dir) = std::env::var_os("SIGNAL_GUILDS_PICTURE_LOOKS") {
            let look = cx.update_window(self.handle, |_, window, _| rendered(window))??;
            look.save(std::path::Path::new(&dir).join(format!("{what}.png")))?;
        }
        perf(&format!("pictures: it changed at {} ms", seen.iter().map(|(at, _)| format!("{at:.0}")).collect::<Vec<_>>().join(" ")));
        let end = &seen[seen.len() - 1].1;
        // The first look from which on it's `far` at most from the last, but
        // for a dot in 500.
        let when = |far: u8| {
            let off = |dots: &Vec<[u8; 3]>| dots.iter().zip(end).filter(|(a, b)| (0..3).any(|i| a[i].abs_diff(b[i]) > far)).count() * 500 > end.len();
            seen.iter().rposition(|(_, d)| off(d)).map_or(seen[0].0, |i| seen[i + 1].0)
        };
        perf(&format!("pictures: {what}: first look {:.0} ms, something everywhere {:.0} ms, sharp {:.0} ms; {:.0} MB", seen[0].0, when(40), when(6), footprint_mb()));
        self.frames.clear();
        Ok(())
    }

    /// One frame, timed: the app's drawing, and handing its pictures over.
    fn frame(&mut self, cx: &mut AsyncApp) -> anyhow::Result<()> {
        let t = Instant::now();
        cx.update_window(self.handle, |_, w, cx| w.draw(cx).clear(cx))?;
        self.frames.push(t.elapsed().as_secs_f64() * 1000.);
        self.peak = self.peak.max(footprint_mb());
        Ok(())
    }

    fn tell(&mut self, what: &str) {
        let mut f = std::mem::take(&mut self.frames);
        f.sort_by(f64::total_cmp);
        let at = |p: f64| f.get(((f.len() as f64 * p) as usize).min(f.len().saturating_sub(1))).copied().unwrap_or(0.);
        perf(&format!(
            "pictures: {what}: {:.0} MB now, {:.0} at most so far; {} frames, ms: {:.1} half, {:.1} 95%, {:.1} 99%, {:.1} worst",
            footprint_mb(),
            self.peak,
            f.len(),
            at(0.5),
            at(0.95),
            at(0.99),
            at(1.)
        ));
    }

    /// `footprint`'s own table of it.
    fn breakdown(&self) {
        let out = std::process::Command::new("/usr/bin/footprint").arg(std::process::id().to_string()).output();
        let text = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
        for line in text.lines().filter(|l| !l.trim().is_empty()).take(22) {
            perf(line);
        }
    }
}
