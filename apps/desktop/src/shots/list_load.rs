//! What the other lists with messages in them cost a frame
//! (docs/design/chat-list.md, The other lists): `SIGNAL_GUILDS_LIST_LOAD=N`
//! runs this instead of the shots, on the demo, and writes SGPERF lines: N
//! pins, N posts in a forum, and N messages that mention us or match a
//! search (the inbox lists 100, a search 50), each list open, drawn again
//! and scrolled, against the same window without it.
//! SIGNAL_GUILDS_CHAT_LOOKS: a folder for what the window showed.

use super::chat_load::{line, ms, tell};
use super::*;
use guild_core::MessageRef;

pub(super) async fn run(n: &str, handle: AnyWindowHandle, app: Entity<GuildApp>, cx: &mut AsyncApp) {
    #[cfg(target_os = "macos")]
    let _awake = {
        use objc2_foundation::{ns_string, NSActivityOptions, NSProcessInfo};
        NSProcessInfo::processInfo().beginActivityWithOptions_reason(NSActivityOptions::UserInitiated | NSActivityOptions::LatencyCritical, ns_string!("Timing lists"))
    };
    let l = Lists { handle, app };
    if let Err(e) = l.go(n.trim().parse().unwrap_or(300), cx).await {
        eprintln!("SGPERF lists failed: {e:#}");
        std::process::exit(1);
    }
    let _ = cx.update(|cx| cx.quit());
}

struct Lists {
    handle: AnyWindowHandle,
    app: Entity<GuildApp>,
}

impl Lists {
    async fn go(&self, n: usize, cx: &mut AsyncApp) -> anyhow::Result<()> {
        use anyhow::Context as _;
        let (rt, you, sid) = self.with(cx, |a, _, _| (a.rt.clone(), a.client.clone(), a.server_id()))?;
        let sid = sid.context("no server")?;
        let ada = BOTS.get().and_then(|b| b.first()).cloned().context("no bots")?;
        let memes = self.with(cx, |a, _, _| a.debug_group_of("memes"))?.context("no #memes")?;

        // Messages that reply to one of ours, and a pin on each.
        let (me, by) = (you.clone(), ada.clone());
        rt.spawn(async move {
            let at = me.send_text(&memes, "say something, all of you", None).await?;
            let ours = MessageRef { group: memes, author: me.me(), sent_at: at };
            tokio::time::sleep(Duration::from_millis(300)).await;
            for i in 0..n {
                let at = by.send_text(&memes, &line(i), Some(&ours)).await?;
                by.pin(&MessageRef { group: memes, author: by.me(), sent_at: at }, true).await?;
            }
            anyhow::Ok(())
        })
        .await??;
        settle(cx, 1500).await;
        self.with(cx, |a, _, cx| a.debug_select_channel("general", cx))?;
        frames(self.handle, cx).await;
        self.with(cx, |a, _, cx| a.debug_select_channel("memes", cx))?;
        settle(cx, 500).await;

        let over = point(px(900.), px(300.));
        self.times("no list", over, cx).await?;
        self.with(cx, |a, _, cx| a.debug_open_pins(true, cx))?;
        self.times(&format!("{} pins", you.pinned(&memes).len()), over, cx).await?;
        tell("lists: core reading the pins", (0..50).map(|_| (Instant::now(), you.pinned(&memes)).0).map(ms).collect());
        self.with(cx, |a, _, cx| {
            a.debug_open_pins(false, cx);
            a.debug_inbox(true, cx)
        })?;
        while !self.with(cx, |a, _, _| a.debug_inbox_loaded())? {
            settle(cx, 50).await;
        }
        self.times("the inbox", over, cx).await?;
        self.with(cx, |a, w, cx| {
            a.debug_inbox(false, cx);
            a.debug_search("sounds good", w, cx)
        })?;
        let hits = loop {
            if let Some(n) = self.with(cx, |a, _, _| a.debug_search_count())? {
                break n;
            }
            settle(cx, 50).await;
        };
        self.times(&format!("{hits} search results"), point(px(1150.), px(400.)), cx).await?;
        self.with(cx, |a, w, cx| a.debug_close_search(w, cx))?;

        // A forum of N posts.
        let forum = rt
            .spawn(async move {
                let cid = you.create_channel(&sid, "ask-the-owls", None, guild_core::ChannelKind::Text, guild_core::Visibility::Everyone).await?;
                let tags = vec!["Question".to_string(), "Answered".to_string()];
                you.edit_channel(&sid, &cid, guild_core::client::ChannelEdit { forum: Some(true), tags: Some(tags.clone()), ..Default::default() }).await?;
                let group = you.channels(&sid.0).categories.iter().flat_map(|c| c.channels.iter()).find(|c| c.name == "ask-the-owls").and_then(|c| guild_core::client::group_id(&c.group).ok()).context("no group")?;
                for i in 0..n {
                    you.create_post(&group, &format!("Which box do owls like, number {i}?"), &line(i), &tags[..i % 3]).await?;
                }
                anyhow::Ok(group)
            })
            .await??;
        self.with(cx, |a, _, cx| a.debug_select_channel("ask-the-owls", cx))?;
        settle(cx, 500).await;
        let posts = self.with(cx, |a, _, _| a.client.threads(&forum).len())?;
        self.times(&format!("a forum of {posts} posts"), point(px(700.), px(400.)), cx).await?;
        let core = self.with(cx, |a, _, _| a.client.clone())?;
        tell("lists: core reading the posts", (0..50).map(|_| (Instant::now(), core.threads(&forum)).0).map(ms).collect());
        // A server of 200 channels, in a chat of N, its sidebar dragged.
        let (you, sid) = self.with(cx, |a, _, _| (a.client.clone(), a.server_id()))?;
        let sid = sid.context("no server")?;
        rt.spawn(async move {
            for i in 0..200 {
                you.create_channel(&sid, &format!("about-owls-{i}"), None, guild_core::ChannelKind::Text, guild_core::Visibility::Everyone).await?;
            }
            anyhow::Ok(())
        })
        .await??;
        self.with(cx, |a, _, cx| a.debug_select_channel("memes", cx))?;
        settle(cx, 1500).await;
        self.times("200 channels", point(px(200.), px(400.)), cx).await?;
        self.drag("200 channels", cx).await?;
        perf("lists: done");
        Ok(())
    }

    fn with<T>(&self, cx: &mut AsyncApp, f: impl FnOnce(&mut GuildApp, &mut Window, &mut Context<GuildApp>) -> T) -> anyhow::Result<T> {
        cx.update_window(self.handle, |_, w, cx| self.app.update(cx, |a, cx| f(a, w, cx)))
    }

    /// The window drawn again, and with the wheel at `over`, down and up.
    async fn times(&self, what: &str, over: Point<Pixels>, cx: &mut AsyncApp) -> anyhow::Result<()> {
        frames(self.handle, cx).await;
        settle(cx, 300).await;
        self.look(what, cx)?;
        let (mut still, mut scrolled) = (vec![], vec![]);
        for _ in 0..100 {
            let t = Instant::now();
            self.draw(cx)?;
            still.push(ms(t));
            settle(cx, 8).await;
        }
        for i in 0..200 {
            let dy = if i < 100 { -90. } else { 90. };
            let t = Instant::now();
            cx.update_window(self.handle, |_, window, cx| {
                window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position: over, pressed_button: None, modifiers: Modifiers::default() }), cx);
                window.dispatch_event(PlatformInput::Scroll(ScrollEvent { position: over, delta: ScrollDelta::Pixels(point(px(0.), px(dy))), ..Default::default() }), cx);
            })?;
            self.draw(cx)?;
            scrolled.push(ms(t));
            if i == 60 {
                self.look(&format!("{what}, scrolled"), cx)?;
            }
            settle(cx, 8).await;
        }
        tell(&format!("lists: {what}: drawn again"), still);
        tell(&format!("lists: {what}: scrolling"), scrolled);
        Ok(())
    }

    /// The sidebar's handle pulled right and left, a pixel or a few at a
    /// time (pane_handle.rs).
    async fn drag(&self, what: &str, cx: &mut AsyncApp) -> anyhow::Result<()> {
        let at = |i: i32| point(px(309. + 3. * (20 - (i % 40 - 20).abs()) as f32), px(500.));
        let mouse = |ev: PlatformInput, cx: &mut AsyncApp| cx.update_window(self.handle, |_, window, cx| window.dispatch_event(ev, cx));
        mouse(PlatformInput::MouseMove(MouseMoveEvent { position: at(0), pressed_button: None, modifiers: Modifiers::default() }), cx)?;
        self.draw(cx)?;
        mouse(PlatformInput::MouseDown(MouseDownEvent { position: at(0), button: MouseButton::Left, modifiers: Modifiers::default(), click_count: 1, first_mouse: false }), cx)?;
        let (mut took, mut widths) = (vec![], std::collections::HashSet::new());
        for i in 1..=200 {
            let t = Instant::now();
            mouse(PlatformInput::MouseMove(MouseMoveEvent { position: at(i), pressed_button: Some(MouseButton::Left), modifiers: Modifiers::default() }), cx)?;
            self.draw(cx)?;
            took.push(ms(t));
            widths.insert(self.with(cx, |a, _, _| a.debug_sidebar_width())?);
            settle(cx, 8).await;
        }
        mouse(PlatformInput::MouseUp(MouseUpEvent { position: at(0), button: MouseButton::Left, modifiers: Modifiers::default(), click_count: 1 }), cx)?;
        tell(&format!("lists: {what}: the sidebar dragged, {} widths", widths.len()), took);
        Ok(())
    }

    fn draw(&self, cx: &mut AsyncApp) -> anyhow::Result<()> {
        cx.update_window(self.handle, |_, w, cx| {
            w.refresh();
            w.draw(cx).clear(cx)
        })
    }

    fn look(&self, what: &str, cx: &mut AsyncApp) -> anyhow::Result<()> {
        if let Some(dir) = std::env::var_os("SIGNAL_GUILDS_CHAT_LOOKS") {
            let dir = PathBuf::from(dir);
            std::fs::create_dir_all(&dir)?;
            cx.update_window(self.handle, |_, window, _| rendered(window))??.save(dir.join(format!("{what}.png")))?;
        }
        Ok(())
    }
}
