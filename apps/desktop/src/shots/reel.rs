//! The README's GIFs (`./dev gifs`): a script (docs/media/reels/*.reel)
//! played on the demo by a made-up mouse and keyboard, every frame saved
//! with how long it shows. scripts/readme-gifs.py makes GIFs of them.
//!
//! `SIGNAL_GUILDS_REEL=FILE` plays that script instead of the shots, in the
//! folder `--screenshot` names. One command a line (`Reel::step` has them
//! all); a text with spaces goes in double quotes. Nothing's saved before
//! `record`. The mouse pointer is drawn on afterwards: the window is drawn
//! off screen, so the system never puts one there.
//!
//! Typing and pointing show at a set pace however slow this computer is;
//! `play` shows what moves by itself (stickers, a call) as fast as it did.

use super::*;
use anyhow::Context as _;
use std::io::Write as _;

/// The pace of typing and pointing: a frame at least this often.
const FRAME: u64 = 66;

struct Reel {
    handle: AnyWindowHandle,
    app: Entity<GuildApp>,
    dir: PathBuf,
    you: Client,
    rt: crate::bridge::Rt,
    server: guild_core::ServerId,
    recording: bool,
    n: usize,
    list: std::fs::File,
    /// Where the pointer's drawn, and where the window has it: that one
    /// jumps, so what's passed on the way doesn't light up.
    mouse: Point<Pixels>,
    felt: Point<Pixels>,
    /// Off until the script first moves it.
    pointer: bool,
    /// The window's points to its pixels: 2 on most Macs.
    scale: f32,
    last: Vec<u8>,
}

/// Play the script at `path`, then quit: with 1 if a line couldn't.
pub(super) async fn play(path: &str, handle: AnyWindowHandle, app: Entity<GuildApp>, dir: PathBuf, cx: &mut AsyncApp) {
    let ok = match run(path, handle, app, dir, cx).await {
        Ok(n) => {
            eprintln!("SGREEL {n} frames");
            true
        }
        Err(e) => {
            eprintln!("SGREEL failed: {e:#}");
            false
        }
    };
    if !ok {
        std::process::exit(1);
    }
    let _ = cx.update(|cx| cx.quit());
}

async fn run(path: &str, handle: AnyWindowHandle, app: Entity<GuildApp>, dir: PathBuf, cx: &mut AsyncApp) -> anyhow::Result<usize> {
    let script = std::fs::read_to_string(path).with_context(|| format!("no script at {path}"))?;
    let (you, rt, scale) = cx.update_window(handle, |_, w, cx| (app.read(cx).client.clone(), app.read(cx).rt.clone(), w.scale_factor()))?;
    let server = you.servers().into_iter().find(|s| s.name == "Night Owls").context("the demo has no Night Owls")?.id;
    let list = std::fs::File::create(dir.join("frames.tsv"))?;
    // Stickers and emoji move though the window is behind others.
    crate::app::ANIMATE_UNFOCUSED.store(true, std::sync::atomic::Ordering::Relaxed);
    let mut r = Reel { handle, app, dir, you, rt, server: guild_core::ServerId(server), recording: false, n: 0, list, mouse: point(px(4.), px(4.)), felt: point(px(4.), px(4.)), pointer: false, scale, last: vec![] };
    for (i, line) in script.lines().enumerate() {
        let words = words(line);
        if words.is_empty() {
            continue;
        }
        let w: Vec<&str> = words.iter().map(String::as_str).collect();
        r.step(&w, cx).await.with_context(|| format!("line {}: {line}", i + 1))?;
    }
    Ok(r.n)
}

/// A line's words: split at spaces, but not within double quotes. A `#`
/// that starts a line makes it a comment.
fn words(line: &str) -> Vec<String> {
    let (mut out, mut word, mut quoted, mut any) = (vec![], String::new(), false, false);
    if line.trim_start().starts_with('#') {
        return out;
    }
    for c in line.chars() {
        match c {
            '"' => (quoted, any) = (!quoted, true),
            c if c.is_whitespace() && !quoted => {
                if any || !word.is_empty() {
                    out.push(std::mem::take(&mut word));
                }
                any = false;
            }
            c => word.push(c),
        }
    }
    if any || !word.is_empty() {
        out.push(word);
    }
    out
}

/// A window position from two words.
fn at(x: &str, y: &str) -> anyhow::Result<Point<Pixels>> {
    Ok(point(px(x.parse()?), px(y.parse()?)))
}

fn tags(s: &str) -> Vec<String> {
    s.split(',').filter(|t| !t.is_empty()).map(String::from).collect()
}

impl Reel {
    async fn step(&mut self, w: &[&str], cx: &mut AsyncApp) -> anyhow::Result<()> {
        match *w {
            // ------------------------------------------------ the camera
            ["size", x, y] => {
                let s = at(x, y)?;
                self.with(cx, |_, window, _| window.resize(size(s.x, s.y)))?;
                settle(cx, 300).await;
                self.warm(cx).await;
            }
            ["record"] => {
                self.warm(cx).await;
                self.recording = true;
            }
            ["cut"] => self.recording = false,
            // One picture on its own, to see where things are.
            ["look", name] => {
                self.warm(cx).await;
                self.draw(cx)?;
                save(self.handle, &self.dir.join(format!("look-{name}.png")), cx)?;
            }
            // The frame as it is now, for so long.
            ["hold", ms] => {
                self.warm_quietly(cx).await;
                self.frame(ms.parse()?, cx)?;
            }
            // So long as it happens.
            ["play", ms] => self.live(ms.parse()?, cx).await?,
            // Time that isn't shown.
            ["wait", ms] => {
                settle(cx, ms.parse()?).await;
                self.warm(cx).await;
            }

            // ------------------------------------------ mouse and keyboard
            ["move", x, y] => {
                // What the pointer leaves lets go at once.
                self.felt = at(x, y)?;
                self.glide(self.felt, cx).await?;
            }
            ["click"] => self.click(MouseButton::Left, cx).await?,
            ["click", x, y] => {
                self.glide(at(x, y)?, cx).await?;
                self.click(MouseButton::Left, cx).await?;
            }
            ["scroll", dy] => {
                let dy: f32 = dy.parse()?;
                for _ in 0..8 {
                    let ev = ScrollEvent { position: self.mouse, delta: ScrollDelta::Pixels(point(px(0.), px(dy / 8.))), ..Default::default() };
                    self.send(PlatformInput::Scroll(ev), cx)?;
                    self.tick(FRAME, cx).await?;
                }
            }
            ["type", text] => {
                for c in text.chars() {
                    let key = if c == ' ' { "space".to_string() } else { c.to_string() };
                    let ks = Keystroke { key, key_char: Some(c.to_string()), ..Default::default() };
                    cx.update_window(self.handle, |_, window, cx| window.dispatch_keystroke(ks, cx))?;
                    self.tick(FRAME, cx).await?;
                }
            }
            ["key", chord] => {
                let ks = Keystroke::parse(chord.to_string().leak()).ok().context("no such key")?;
                cx.update_window(self.handle, |_, window, cx| window.dispatch_keystroke(ks, cx))?;
                self.tick(FRAME, cx).await?;
            }

            // --------------------------------------------- where we are
            ["open", channel] => self.with(cx, |a, _, cx| a.debug_select_channel(channel, cx))?,
            ["pick-reaction", text] => self.with(cx, |a, _, cx| a.debug_open_picker_on(text, cx))?,

            // --------------------------------- what everyone else does
            ["say", who, channel, text] => {
                let g = self.group(channel)?;
                if who == "Linus" {
                    use guild_core::backend::Backend as _;
                    let (b, body) = (VANILLA.get().context("no Linus")?.clone(), text.to_string());
                    self.rt.spawn(async move { b.send(&g, guild_core::backend::OutgoingMessage { body, ..Default::default() }).await }).await??;
                } else {
                    let (c, text) = (self.person(who)?, text.to_string());
                    self.rt.spawn(async move { c.send_text(&g, &text, None).await }).await??;
                }
                settle(cx, 60).await;
            }
            ["react", who, channel, to, emoji] => self.react(who, channel, to, emoji, false).await?,
            ["super-react", who, channel, to, emoji] => self.react(who, channel, to, emoji, true).await?,
            ["thread", who, channel, on, name] => {
                let (c, root, name) = (self.person(who)?, self.message(channel, on)?, name.to_string());
                self.rt.spawn(async move { c.create_thread(&root, &name).await }).await??;
                settle(cx, 300).await;
            }
            ["reply", who, thread, text] => {
                let (c, sid, id, text) = (self.person(who)?, self.server.clone(), self.thread(thread)?, text.to_string());
                self.rt.spawn(async move { c.send_in_thread(&sid, &id, &text, None).await }).await??;
                settle(cx, 60).await;
            }
            ["vote", who, channel, question, option] => {
                let (c, poll, option) = (self.person(who)?, self.message(channel, question)?, option.parse()?);
                self.rt.spawn(async move { c.vote(&poll, &[option]).await }).await??;
            }
            ["channel", kind, name, topic, with] => {
                use guild_core::client::ChannelEdit;
                let (you, sid, name, forum, media) = (self.you.clone(), self.server.clone(), name.to_string(), kind == "forum", kind == "media");
                let edit = ChannelEdit { topic: Some(topic.into()), forum: forum.then_some(true), media: media.then_some(true), tags: (forum || media).then(|| tags(with)), ..Default::default() };
                self.rt
                    .spawn(async move {
                        let id = you.create_channel(&sid, &name, None, guild_core::ChannelKind::Text, guild_core::Visibility::Everyone).await?;
                        you.edit_channel(&sid, &id, edit).await
                    })
                    .await??;
                settle(cx, 900).await;
            }
            ["post", who, channel, title, body, with] => {
                let (c, g, title, body, with) = (self.person(who)?, self.group(channel)?, title.to_string(), body.to_string(), tags(with));
                self.rt.spawn(async move { c.create_post(&g, &title, &body, &with).await }).await??;
                // One manifest edit at a time.
                settle(cx, 500).await;
            }
            // A picture drawn here: sky, dawn, dusk or noon.
            ["media-post", who, channel, title, body, with, sky] => {
                let png = match sky {
                    "sky" => picture(720, 405, 0x141a46, 0x5a3a86, 0xf5e6a8, true),
                    "dawn" => picture(720, 480, 0xf7b267, 0xf4845f, 0xfff3c4, false),
                    "dusk" => picture(720, 540, 0x1f3b4d, 0xc06c84, 0xffd6a5, true),
                    "noon" => picture(720, 405, 0x3f8fd2, 0xcbe8f7, 0xffffff, false),
                    _ => anyhow::bail!("no such sky"),
                };
                let file = std::env::temp_dir().join(format!("sigcord-reel-{}-{sky}.png", std::process::id()));
                std::fs::write(&file, png)?;
                let (c, g, title, body, with, path) = (self.person(who)?, self.group(channel)?, title.to_string(), body.to_string(), tags(with), file.to_string_lossy().into_owned());
                let sent = self.rt.spawn(async move { c.create_media_post(&g, &title, &body, &with, &path).await }).await;
                let _ = std::fs::remove_file(&file);
                sent??;
                settle(cx, 500).await;
            }
            // An animated sticker pack and a still one, `n` of them sent.
            ["stickers", channel, n] => {
                let (you, grace, sid, channel, n) = (self.you.clone(), self.person("Grace")?, self.server.clone(), channel.to_string(), n.parse()?);
                self.rt.spawn(async move { guild_core::demo::sticker_chat(&you, &grace, &sid, &channel, n).await }).await??;
            }

            // ------------------------------------------------------ calls
            ["call", ..] => self.call(&w[1..], cx).await?,
            _ => anyhow::bail!("no such command"),
        }
        Ok(())
    }

    async fn call(&mut self, w: &[&str], cx: &mut AsyncApp) -> anyhow::Result<()> {
        let calls = CALLS.get().cloned().context("no demo calls")?;
        match *w {
            ["seat", channel, who] => {
                calls.seat(&self.group(channel)?, &self.aci(who)?);
                self.with(cx, |a, _, cx| a.debug_peek_now(cx))?;
            }
            ["view"] => self.with(cx, |a, _, cx| a.debug_open_call_view(cx))?,
            ["mine", emoji] => self.with(cx, |a, _, cx| a.debug_react(emoji, cx))?,
            [who, "joins", muted] => calls.group_join_by(&self.aci(who)?, muted == "muted"),
            [who, "camera", on] => calls.group_video_by(&self.aci(who)?, on == "on", false),
            [who, "speaks", on] => calls.group_speaking_by(&self.aci(who)?, on == "on"),
            [who, "reacts", emoji] => calls.group_react_by(&self.aci(who)?, emoji),
            _ => anyhow::bail!("no such call command"),
        }
        Ok(())
    }

    async fn react(&self, who: &str, channel: &str, to: &str, emoji: &str, burst: bool) -> anyhow::Result<()> {
        use guild_core::ReactionEmoji as E;
        let (target, name) = (self.message(channel, to)?, emoji.trim_matches(':'));
        let emoji = if name == emoji { E::Unicode(emoji.into()) } else { E::Custom(name.into()) };
        let c = self.person(who)?;
        self.rt.spawn(async move { if burst { c.super_react(&target, emoji, true).await } else { c.react(&target, emoji, true).await } }).await??;
        Ok(())
    }

    // -------------------------------------------------------- who and what
    fn person(&self, who: &str) -> anyhow::Result<Client> {
        let bots = BOTS.get().context("no bots")?;
        match who {
            "You" => Ok(self.you.clone()),
            "Ada" => bots.first().cloned().context("no Ada"),
            "Grace" => bots.get(1).cloned().context("no Grace"),
            _ => anyhow::bail!("who's {who}?"),
        }
    }

    fn aci(&self, who: &str) -> anyhow::Result<guild_core::Aci> {
        use guild_core::backend::Backend as _;
        if who == "Linus" {
            return Ok(VANILLA.get().context("no Linus")?.me());
        }
        Ok(self.person(who)?.me())
    }

    fn group(&self, channel: &str) -> anyhow::Result<guild_core::GroupId> {
        self.you.manifest(&self.server).and_then(|m| m.channels.iter().find(|c| c.name == channel).map(|c| c.group.id)).with_context(|| format!("no #{channel}"))
    }

    fn message(&self, channel: &str, text: &str) -> anyhow::Result<guild_core::MessageRef> {
        let group = self.group(channel)?;
        let all = self.you.messages(&group, 200, None);
        let m = all.iter().rev().find(|m| m.body.contains(text) || m.poll.as_ref().is_some_and(|p| p.question.contains(text))).context("no such message")?;
        Ok(guild_core::MessageRef { group, author: guild_core::Aci(m.author.clone()), sent_at: m.sent_at })
    }

    fn thread(&self, name: &str) -> anyhow::Result<String> {
        let m = self.you.manifest(&self.server).context("no server")?;
        m.channels.iter().flat_map(|c| self.you.threads(&c.group.id)).find(|t| t.name == name).map(|t| t.id).context("no such thread")
    }

    // ------------------------------------------------------------- frames
    fn with<R>(&self, cx: &mut AsyncApp, f: impl FnOnce(&mut GuildApp, &mut Window, &mut Context<GuildApp>) -> R) -> anyhow::Result<R> {
        let app = self.app.clone();
        cx.update_window(self.handle, |_, w, cx| app.update(cx, |a, cx| f(a, w, cx)))
    }

    fn send(&self, ev: PlatformInput, cx: &mut AsyncApp) -> anyhow::Result<()> {
        cx.update_window(self.handle, |_, window, cx| {
            window.dispatch_event(ev, cx);
        })
    }

    /// Pictures asked for by now are drawn before the next frame.
    async fn warm(&self, cx: &mut AsyncApp) {
        frames(self.handle, cx).await;
        frames(self.handle, cx).await;
    }

    async fn warm_quietly(&self, cx: &mut AsyncApp) {
        let _ = cx.update_window(self.handle, |_, w, cx| w.draw(cx).clear(cx));
        settle(cx, 40).await;
    }

    async fn click(&mut self, button: MouseButton, cx: &mut AsyncApp) -> anyhow::Result<()> {
        let (position, modifiers) = (self.mouse, Modifiers::default());
        self.tick(2 * FRAME, cx).await?;
        self.send(PlatformInput::MouseDown(MouseDownEvent { button, position, modifiers, click_count: 1, first_mouse: false }), cx)?;
        self.tick(FRAME, cx).await?;
        self.send(PlatformInput::MouseUp(MouseUpEvent { button, position, modifiers, click_count: 1 }), cx)?;
        // What it opened gets a moment to find its pictures.
        self.warm_quietly(cx).await;
        self.warm_quietly(cx).await;
        self.tick(FRAME, cx).await
    }

    /// The mouse goes to `to` as a hand moves it: quick, then slowing.
    async fn glide(&mut self, to: Point<Pixels>, cx: &mut AsyncApp) -> anyhow::Result<()> {
        let from = self.mouse;
        let (dx, dy) = (f32::from(to.x - from.x), f32::from(to.y - from.y));
        let n = ((dx.hypot(dy) / 90.).ceil() as usize).clamp(3, 7);
        self.pointer = true;
        for i in 1..=n {
            let t = i as f32 / n as f32;
            let e = t * t * (3. - 2. * t);
            self.mouse = point(from.x + px(dx * e), from.y + px(dy * e));
            if self.recording {
                self.tick(FRAME, cx).await?;
            }
        }
        self.felt = to;
        self.tick(FRAME, cx).await
    }

    /// Draw, and show that for `ms`.
    async fn tick(&mut self, ms: u64, cx: &mut AsyncApp) -> anyhow::Result<()> {
        settle(cx, 10).await;
        self.frame(ms, cx)
    }

    async fn live(&mut self, ms: u64, cx: &mut AsyncApp) -> anyhow::Result<()> {
        let end = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < end {
            let t = Instant::now();
            let img = self.draw(cx)?;
            settle(cx, FRAME.saturating_sub(t.elapsed().as_millis() as u64).max(5)).await;
            self.keep(img, t.elapsed().as_millis() as u64)?;
        }
        Ok(())
    }

    fn frame(&mut self, ms: u64, cx: &mut AsyncApp) -> anyhow::Result<()> {
        let img = self.draw(cx)?;
        self.keep(img, ms)
    }

    fn draw(&self, cx: &mut AsyncApp) -> anyhow::Result<Option<image::RgbaImage>> {
        cx.update_window(self.handle, |_, window, cx| {
            // The person's own mouse may have crossed the window, behind
            // whatever they're doing: ours is the one that counts.
            window.simulate_mouse_move(self.felt, cx);
            // Toasts about what the script had people say would cover the
            // rest, some of them seconds later.
            self.app.update(cx, |a, cx| a.debug_clear_toasts(cx));
            // Whatever this Mac's Reduce Motion says, for these pictures.
            cx.set_reduce_motion(false);
            // Animations ask for their next frame from the platform, which
            // gives a window behind others none.
            window.refresh();
            let arena = window.draw(cx);
            let img = self.recording.then(|| rendered(window));
            arena.clear(cx);
            img.transpose()
        })?
    }

    /// Save it, or if nothing changed show the last one longer.
    fn keep(&mut self, img: Option<image::RgbaImage>, ms: u64) -> anyhow::Result<()> {
        let Some(mut img) = img else { return Ok(()) };
        if self.pointer {
            pointer(&mut img, self.mouse, self.scale);
        }
        if *img.as_raw() != self.last {
            self.n += 1;
            let file = std::fs::File::create(self.dir.join(format!("{:04}.png", self.n)))?;
            use image::codecs::png::{CompressionType, FilterType, PngEncoder};
            img.write_with_encoder(PngEncoder::new_with_quality(std::io::BufWriter::new(file), CompressionType::Fast, FilterType::Up))?;
            self.last = img.into_raw();
        }
        writeln!(self.list, "{:04}.png\t{ms}", self.n)?;
        Ok(())
    }
}

/// An arrow, its tip at `at`: white, edged in black.
fn pointer(img: &mut image::RgbaImage, at: Point<Pixels>, scale: f32) {
    const ARROW: [(f32, f32); 7] = [(0., 0.), (0., 17.), (4., 13.4), (6.8, 19.6), (9.6, 18.4), (6.9, 12.4), (12.2, 12.4)];
    let (ox, oy) = (f32::from(at.x) * scale, f32::from(at.y) * scale);
    let (w, h) = img.dimensions();
    let side = (22. * scale) as i32;
    for dy in -4..side {
        for dx in -4..side {
            let (x, y) = (ox as i32 + dx, oy as i32 + dy);
            if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
                continue;
            }
            // Its distance from the edge, inside negative, in points.
            let (px, py) = (dx as f32 / scale, dy as f32 / scale);
            let (mut near, mut inside) = (f32::MAX, false);
            for i in 0..ARROW.len() {
                let ((ax, ay), (bx, by)) = (ARROW[i], ARROW[(i + 1) % ARROW.len()]);
                let (ex, ey) = (bx - ax, by - ay);
                let t = (((px - ax) * ex + (py - ay) * ey) / (ex * ex + ey * ey)).clamp(0., 1.);
                near = near.min((px - ax - t * ex).hypot(py - ay - t * ey));
                if (ay > py) != (by > py) && px < ex * (py - ay) / ey + ax {
                    inside = !inside;
                }
            }
            let d = if inside { -near } else { near };
            let cover = |edge: f32| ((edge - d) * scale + 0.5).clamp(0., 1.);
            let (black, white) = (cover(1.2), cover(0.));
            let p = img.get_pixel_mut(x as u32, y as u32);
            for c in &mut p.0[..3] {
                *c = ((*c as f32 * (1. - black)) * (1. - white) + 255. * white) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::words;
    use core::prelude::v1::test;

    #[test]
    fn a_line_splits_at_spaces_outside_quotes() {
        assert_eq!(words(r#"say Ada general "evening, owls" "#), ["say", "Ada", "general", "evening, owls"]);
        assert_eq!(words(r#"post You x "" y"#), ["post", "You", "x", "", "y"]);
        assert!(words("  # a note").is_empty());
        assert!(words("").is_empty());
    }
}
