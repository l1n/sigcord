//! What a long chat costs a frame (docs/design/chat-list.md, Measuring it):
//! `SIGNAL_GUILDS_CHAT_LOAD=MESSAGES[,thread][,reader]` runs this instead of
//! the shots, on the demo, and writes SGPERF lines: so many lines said in
//! its #memes (or in a thread there), opened, read back as far as the list
//! goes, scrolled, typed under, with a new one coming in. `reader`: with
//! what a screen reader reads kept too, as when one is on (none is started).
//! SIGNAL_GUILDS_CHAT_LOOKS: a folder for what the window showed.

use super::*;
use guild_core::{MessageRef, ReactionEmoji};

struct Load {
    handle: AnyWindowHandle,
    app: Entity<GuildApp>,
    thread: bool,
    reader: bool,
}

pub(super) async fn run(spec: &str, handle: AnyWindowHandle, app: Entity<GuildApp>, cx: &mut AsyncApp) {
    #[cfg(target_os = "macos")]
    let _awake = {
        use objc2_foundation::{ns_string, NSActivityOptions, NSProcessInfo};
        NSProcessInfo::processInfo().beginActivityWithOptions_reason(NSActivityOptions::UserInitiated | NSActivityOptions::LatencyCritical, ns_string!("Timing a chat"))
    };
    let n = spec.split(',').next().and_then(|n| n.trim().parse().ok()).unwrap_or(400);
    let l = Load { handle, app, thread: spec.contains("thread"), reader: spec.contains("reader") };
    if let Err(e) = l.go(n, cx).await {
        eprintln!("SGPERF chat failed: {e:#}");
        std::process::exit(1);
    }
    let _ = cx.update(|cx| cx.quit());
}

pub(super) fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.
}

pub(super) fn tell(what: &str, mut took: Vec<f64>) {
    took.sort_by(f64::total_cmp);
    let at = |p: f64| took[((took.len() as f64 * p) as usize).min(took.len() - 1)];
    perf(&format!("{what}: {} times, ms: {:.1} half, {:.1} 95%, {:.1} worst", took.len(), at(0.5), at(0.95), at(1.)));
}

/// After a wait the processor is slow to come back: twice the time for the
/// same work, and an app that does less waits more.
fn wake() {
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(40) {
        std::hint::spin_loop();
    }
}

/// Lines as people write them: most short, some long, one with a link.
pub(super) fn line(i: usize) -> String {
    match i % 11 {
        0 => format!("{i}: so I've been reading about the old observatory on the hill, and it turns out they still open the dome on the first clear Friday of the month. Anyone can come, you just have to be there before the lights go down, and bring something warm: it gets cold up there"),
        3 | 7 => format!("{i}: ha 🎉🦉"),
        5 => format!("{i}: here's a list\n- blankets\n- the *big* thermos\n- `red` torches, not white ones"),
        8 => format!("{i}: that one's **very** good, where did you find it?"),
        _ => format!("{i}: sounds good to me, see you there"),
    }
}

/// Our own window's children, as a screen reader asks for them: from then on
/// GPUI keeps them.
#[cfg(target_os = "macos")]
fn ask_for_the_tree() {
    use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
    // SAFETY: AppKit's own app, windows and views, on the main thread.
    unsafe {
        let app: Retained<AnyObject> = msg_send![class!(NSApplication), sharedApplication];
        let windows: Retained<objc2_foundation::NSArray<AnyObject>> = msg_send![&*app, windows];
        for w in windows.iter() {
            let view: Option<Retained<AnyObject>> = msg_send![&*w, contentView];
            if let Some(view) = view {
                let _: Option<Retained<AnyObject>> = msg_send![&*view, accessibilityChildren];
            }
        }
    }
}

impl Load {
    async fn go(&self, n: usize, cx: &mut AsyncApp) -> anyhow::Result<()> {
        use anyhow::Context as _;
        let rt = cx.update_window(self.handle, |_, _, cx| self.app.read(cx).rt.clone())?;
        let bots = BOTS.get().cloned().unwrap_or_default();
        anyhow::ensure!(bots.len() > 1, "no bots");
        let memes = cx.update_window(self.handle, |_, _, cx| self.app.read(cx).debug_group_of("memes"))?.context("no #memes")?;
        let sid = cx.update_window(self.handle, |_, _, cx| self.app.read(cx).server_id())?.context("no server")?;
        self.select("general", cx)?;
        let from = bots.clone();
        let server = sid.clone();
        let threaded = self.thread;
        let thread = rt
            .spawn(async move {
                let mut thread = None;
                if threaded {
                    let at = from[0].send_text(&memes, "the long thread", None).await?;
                    let id = from[0].create_thread(&MessageRef { group: memes, author: from[0].me(), sent_at: at }, "The long one").await?;
                    // The other one knows of it before writing in it.
                    let asked = Instant::now();
                    while !from[1].threads(&memes).iter().any(|t| t.id == id) {
                        anyhow::ensure!(asked.elapsed() < Duration::from_secs(20), "the other one never heard of the thread");
                        tokio::time::sleep(Duration::from_millis(20)).await;
                    }
                    thread = Some(id);
                }
                let mut last = None;
                for i in 0..n {
                    // A few in a row by the same one.
                    let who = &from[(i / 3) % 2];
                    let to = last.clone().filter(|_| i % 9 == 4);
                    let at = match &thread {
                        Some(id) => who.send_in_thread(&sid, id, &line(i), to.as_ref()).await?,
                        None => who.send_text(&memes, &line(i), to.as_ref()).await?,
                    };
                    let this = MessageRef { group: memes, author: who.me(), sent_at: at };
                    if i % 12 == 6 {
                        from[0].react(&this, ReactionEmoji::Unicode("👍".into()), true).await?;
                    }
                    last = Some(this);
                }
                anyhow::Ok(thread)
            })
            .await??;
        settle(cx, 1500).await;
        if self.reader {
            #[cfg(target_os = "macos")]
            ask_for_the_tree();
            self.draw(cx)?;
            anyhow::ensure!(cx.update_window(self.handle, |_, w, _| w.is_a11y_active())?, "nothing's kept for a screen reader");
        }
        frames(self.handle, cx).await;

        // Opened, five times: until its first frame is drawn, and the next.
        let mut opened = vec![];
        for _ in 0..5 {
            match &thread {
                Some(_) => cx.update_window(self.handle, |_, _, cx| self.app.update(cx, |a, cx| a.debug_close_thread(cx)))?,
                None => self.select("general", cx)?,
            }
            frames(self.handle, cx).await;
            let t = Instant::now();
            match &thread {
                Some(id) => {
                    self.select("memes", cx)?;
                    cx.update_window(self.handle, |_, w, cx| self.app.update(cx, |a, cx| a.debug_open_thread(id, w, cx)))?;
                }
                None => self.select("memes", cx)?,
            }
            let read = ms(t);
            self.draw(cx)?;
            opened.push((read, ms(t) - read));
            settle(cx, 300).await;
        }
        opened.sort_by(|a, b| (a.0 + a.1).total_cmp(&(b.0 + b.1)));
        let (read, drawn) = opened[2];
        perf(&format!("chat: {n} posted; opened with {} held: {read:.1} ms to read them, {drawn:.1} to draw the first frame", self.held(cx)?));
        self.look("opened", cx)?;

        // As far back as the list goes, then down again.
        for _ in 0..8 {
            if self.thread {
                break;
            }
            cx.update_window(self.handle, |_, _, cx| self.app.update(cx, |a, cx| a.debug_at_top(cx)))?;
            self.draw(cx)?;
            settle(cx, 60).await;
        }
        self.scroll(-1e6, cx)?;
        frames(self.handle, cx).await;
        let held = self.held(cx)?;
        let mut all = vec![];
        let up = self.scrolled(1., 200, cx).await?;
        self.look("scrolled up", cx)?;
        let down = self.scrolled(-1., 200, cx).await?;
        all.extend(up);
        all.extend(down);
        self.tell(held, "scrolling", all);
        self.scroll(-1e6, cx)?;
        frames(self.handle, cx).await;

        let mut still = vec![];
        for _ in 0..100 {
            let t = Instant::now();
            self.draw(cx)?;
            still.push(ms(t));
            settle(cx, 8).await;
        }
        self.tell(held, "drawn again, nothing changed (what an animation costs)", still);

        cx.update_window(self.handle, |_, w, cx| self.app.update(cx, |a, cx| a.debug_focus_box(w, cx)))?;
        self.draw(cx)?;
        let mut typed = vec![];
        for _ in 0..60 {
            let t = Instant::now();
            press(self.handle, "a", cx);
            self.draw(cx)?;
            typed.push(ms(t));
            settle(cx, 8).await;
        }
        self.tell(held, "a key in the message box", typed);

        // What a message coming in costs: core's reading, then the frame.
        let (mut read, mut drawn) = (vec![], vec![]);
        for i in 0..30 {
            let (who, thread, sid) = (bots[0].clone(), thread.clone(), server.clone());
            rt.spawn(async move {
                match thread {
                    Some(id) => who.send_in_thread(&sid, &id, &format!("one more, {i}"), None).await,
                    None => who.send_text(&memes, &format!("one more, {i}"), None).await,
                }
            })
            .await??;
            settle(cx, 60).await;
            wake();
            let t = Instant::now();
            cx.update_window(self.handle, |_, _, cx| self.app.update(cx, |a, cx| a.debug_reload(cx)))?;
            read.push(ms(t));
            let t = Instant::now();
            self.draw(cx)?;
            drawn.push(ms(t));
        }
        self.tell(held, "a message came: reading them all from core again", read);
        self.tell(held, "a message came: its frame", drawn);
        self.look("after", cx)?;
        perf("chat: done");
        Ok(())
    }

    fn select(&self, name: &str, cx: &mut AsyncApp) -> anyhow::Result<()> {
        cx.update_window(self.handle, |_, _, cx| self.app.update(cx, |a, cx| a.debug_select_channel(name, cx)))
    }

    fn held(&self, cx: &mut AsyncApp) -> anyhow::Result<usize> {
        cx.update_window(self.handle, |_, _, cx| self.app.read(cx).debug_held(self.thread))
    }

    fn draw(&self, cx: &mut AsyncApp) -> anyhow::Result<()> {
        cx.update_window(self.handle, |_, w, cx| {
            w.refresh();
            w.draw(cx).clear(cx)
        })
    }

    /// The wheel, over the list.
    fn scroll(&self, dy: f32, cx: &mut AsyncApp) -> anyhow::Result<()> {
        cx.update_window(self.handle, |_, window, cx| {
            let wide = window.viewport_size().width;
            let position = point(if self.thread { wide - px(120.) } else { px(700.) }, px(400.));
            window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button: None, modifiers: Modifiers::default() }), cx);
            window.dispatch_event(PlatformInput::Scroll(ScrollEvent { position, delta: ScrollDelta::Pixels(point(px(0.), px(dy))), ..Default::default() }), cx);
        })
    }

    async fn scrolled(&self, dir: f32, frames: usize, cx: &mut AsyncApp) -> anyhow::Result<Vec<f64>> {
        let mut took = vec![];
        for _ in 0..frames {
            let t = Instant::now();
            self.scroll(dir * 90., cx)?;
            self.draw(cx)?;
            took.push(ms(t));
            settle(cx, 8).await;
        }
        Ok(took)
    }

    fn tell(&self, held: usize, what: &str, took: Vec<f64>) {
        tell(&format!("chat: {held} held: {what}"), took);
    }

    fn look(&self, what: &str, cx: &mut AsyncApp) -> anyhow::Result<()> {
        if let Some(dir) = std::env::var_os("SIGNAL_GUILDS_CHAT_LOOKS") {
            let dir = PathBuf::from(dir);
            std::fs::create_dir_all(&dir)?;
            let look = cx.update_window(self.handle, |_, window, _| rendered(window))??;
            look.save(dir.join(format!("{}{what}.png", if self.thread { "thread " } else { "" })))?;
        }
        Ok(())
    }
}
