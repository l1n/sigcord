//! Coming to a chat: from its notification, back to the window with it
//! open, or from another server (docs/design/notifications.md, What a tap
//! opens); the setting that a chat is read only at its newest message
//! (DESIGN.md, Navigation: When a chat is read); and each chat's own draft
//! (docs/design/composing.md, Drafts). The rules are core's and tested
//! there; the phone's are in mobile/app/test/arrive_test.dart.

use super::*;

impl Sweep {
    pub(super) fn gid(&self, name: &str) -> GroupId {
        let sid = self.demo.server.0.clone();
        self.demo.you.channels(&sid).categories.iter().flat_map(|c| &c.channels).find(|c| c.name == name).and_then(|c| group_id(&c.group).ok()).expect("the channel")
    }

    pub(super) fn unread(&self, name: &str) -> u32 {
        let g = self.gid(name).to_base64();
        let sid = self.demo.server.0.clone();
        self.demo.you.channels(&sid).categories.iter().flat_map(|c| &c.channels).find(|c| c.group == g).map_or(0, |c| c.unread)
    }

    /// Ada says `n` things in `name`, "`what` 1" and on, and we have them.
    /// Core knows them; whether the window has drawn them is the caller's.
    pub(super) fn ada_posts(&self, name: &str, what: &str, n: usize) {
        let (g, ada) = (self.gid(name), self.demo.bots[0].clone());
        self.runtime.block_on(async {
            for i in 1..=n {
                ada.send_text(&g, &format!("{what} {i}"), None).await.unwrap();
            }
        });
        self.heard(&g, &format!("{what} {n}"));
    }

    pub(super) fn heard(&self, g: &GroupId, body: &str) {
        let start = Instant::now();
        while !self.demo.you.messages(g, 5, None).iter().any(|m| m.body == body) {
            assert!(start.elapsed() < crate::test_wait::WAIT, "timed out waiting to hear {body:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    pub(super) fn front(&self, on: bool) {
        if on {
            self.update(|_, w, _| w.activate_window());
        } else {
            self.vcx().deactivate_window();
        }
        self.until(if on { "in front" } else { "behind" }, |a| a.window_active == on);
    }

    pub(super) fn click_note(&self, tag: &str) {
        let resp = SystemNotificationResponse { tag: tag.to_string().into(), action_id: None };
        self.update(|a, w, cx| a.notification_response(resp, w, cx));
        // As a frame goes: what waited for it, then the draw.
        self.vcx().update(|w, cx| w.simulate_next_frame(cx));
        self.draw();
    }

    pub(super) fn see<R>(&self, f: impl FnOnce(&GuildApp) -> R) -> R {
        let app = self.app();
        self.cx.read(|cx| f(app.read(cx)))
    }

    /// The message at the top of the list.
    fn top(&self) -> Option<String> {
        self.see(|a| {
            let (item, _) = a.scroll.logical_scroll_top();
            (0..a.messages.len()).find(|&ix| a.item_of(ix) >= item).map(|ix| a.messages[ix].body.clone())
        })
    }

    pub(super) fn typed(&self) -> String {
        let app = self.app();
        self.cx.read(|cx| app.read(cx).composer.read(cx).value().to_string())
    }

    fn typing(&self, text: &str) {
        self.update(|a, w, cx| message_box::put(&a.composer, text.to_string(), w, cx));
        self.draw();
    }

    fn scroll_to(&self, bottom: bool) {
        self.update(|a, _, cx| {
            if bottom {
                a.scroll.scroll_to_bottom();
            } else {
                a.scroll.set_offset(point(px(0.), px(0.)));
            }
            cx.notify();
        });
        self.draw();
    }
}

#[gpui_kit::test]
fn a_chat_waits_for_its_newest_message_to_be_read(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.front(true);
    // Off: open is read, wherever it's scrolled.
    s.ada_posts("memes", "before", 60);
    s.update(|a, _, cx| a.debug_select_channel("memes", cx));
    s.until("read as it opens", |_| s.unread("memes") == 0);
    assert!(!s.see(|a| a.is_at_bottom()), "at its NEW line, not the newest");

    // On, by the switch in Privacy & Safety.
    s.update(|a, _, cx| a.debug_select_channel("general", cx));
    s.update(|_, w, cx| safety::open_user_settings(cx.entity(), w, cx));
    for _ in 0..4 {
        s.cx.executor().advance_clock(Duration::from_millis(150));
        s.draw();
    }
    // Down the page to it.
    let middle = point(px(WINDOW.0 / 2.), px(WINDOW.1 / 2.));
    let at = s.vcx().debug_bounds("read-at-newest").expect("the switch").center();
    s.vcx().simulate_event(ScrollEvent { position: middle, delta: ScrollDelta::Pixels(point(px(0.), middle.y - at.y)), ..Default::default() });
    s.draw();
    s.press("read-at-newest");
    assert!(s.demo.you.read_at_newest());
    s.vcx().update(|w, cx| gpui_kit::component::WindowExt::close_all_dialogs(w, cx));
    s.ada_posts("memes", "after", 60);
    s.update(|a, _, cx| a.debug_select_channel("memes", cx));
    s.until("at its NEW line", |a| a.new_line_at().is_some() && !a.is_at_bottom());
    for _ in 0..5 {
        s.draw();
    }
    assert_eq!(s.unread("memes"), 60, "not read above its newest");
    s.ada_posts("memes", "later", 1);
    s.until("the later one shown", |a| a.messages.iter().any(|m| m.body == "later 1"));
    assert_eq!(s.unread("memes"), 61);

    s.scroll_to(true);
    s.until("read at the newest", |_| s.unread("memes") == 0);
    s.until("its bar gone", |a| a.jumps.visit.as_ref().is_some_and(|v| v.dismissed));
    // At the newest it's read as it comes, as ever.
    s.ada_posts("memes", "at the end", 1);
    s.until("read as it comes", |a| a.messages.iter().any(|m| m.body == "at the end 1") && s.unread("memes") == 0);
    // Mark As Read needs no scrolling.
    s.scroll_to(false);
    s.ada_posts("memes", "up here", 1);
    s.until("shown below", |a| a.messages.iter().any(|m| m.body == "up here 1"));
    assert_eq!(s.unread("memes"), 1);
    s.update(|a, _, cx| a.dismiss_unread(cx));
    assert_eq!(s.unread("memes"), 0);
}

/// A chat that fits its window is at its newest as it opens.
#[gpui_kit::test]
fn a_short_chat_is_read_as_it_opens(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.front(true);
    s.demo.you.set_read_at_newest(true);
    let ada = s.demo.bots[0].clone();
    let you = s.demo.you.clone();
    let quiet = s.runtime.block_on(async { you.create_channel(&s.demo.server, "quiet", None, guild_core::manifest::ChannelKind::Text, guild_core::manifest::Visibility::Everyone).await.unwrap() });
    let start = Instant::now();
    while !ada.channels(&s.demo.server.0).categories.iter().flat_map(|c| &c.channels).any(|c| c.id == quiet.0 && c.joined) {
        assert!(start.elapsed() < crate::test_wait::WAIT, "Ada isn't in it");
        std::thread::sleep(Duration::from_millis(5));
    }
    s.ada_posts("quiet", "psst", 2);
    s.until("listed", |a| a.debug_group_b64("quiet").is_some());
    assert_eq!(s.unread("quiet"), 2);
    s.update(|a, _, cx| a.debug_select_channel("quiet", cx));
    s.until("read", |_| s.unread("quiet") == 0);
}

#[gpui_kit::test]
fn back_in_front_what_came_has_its_line(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.front(true);
    s.ada_posts("general", "old", 40);
    s.until("the old ones", |a| a.messages.iter().any(|m| m.body == "old 40"));
    s.scroll_to(true);
    s.until("read", |a| a.is_at_bottom() && s.unread("general") == 0);

    s.front(false);
    s.ada_posts("general", "new", 40);
    s.until("the new ones", |a| a.messages.iter().any(|m| m.body == "new 40"));
    assert_eq!(s.unread("general"), 40, "not seen, behind another window");
    s.front(true);
    s.until("read now", |_| s.unread("general") == 0);
    let line = |a: &GuildApp| a.new_line_at().map(|ix| a.messages[ix].body.clone());
    assert_eq!(s.see(line).as_deref(), Some("new 1"));
    s.until("at the line, not past it", |a| a.jumps.want.is_none() && !a.is_at_bottom());
    assert_eq!(s.top().as_deref(), Some("new 1"));

    // Again, scrolled up: the new line, but nothing moves.
    s.front(false);
    s.ada_posts("general", "newer", 3);
    s.until("the newer ones", |a| a.messages.iter().any(|m| m.body == "newer 3"));
    s.front(true);
    s.until("read too", |_| s.unread("general") == 0);
    assert_eq!(s.see(line).as_deref(), Some("newer 1"));
    assert_eq!(s.top().as_deref(), Some("new 1"));

    // Nothing came: the line stays where it was.
    s.front(false);
    s.front(true);
    s.draw();
    assert_eq!(s.see(line).as_deref(), Some("newer 1"));
}

/// To a chat in another server: only that one is opened, and read.
#[gpui_kit::test]
fn another_servers_first_channel_isnt_read_on_the_way(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.front(true);
    s.update(|a, _, cx| a.select_server(HOME.into(), cx));
    s.draw();
    s.ada_posts("general", "in general", 2);
    s.ada_posts("memes", "in memes", 2);
    let (first, waiting) = s.see(|a| (a.client.channels(&s.demo.server.0).categories.iter().flat_map(|c| &c.channels).find(|c| c.joined && c.kind != "voice").map(|c| c.name.clone()), a.selected_server.clone()));
    assert_eq!(waiting, HOME);
    let first = first.expect("a first channel");
    assert_ne!(first, "memes");
    if first != "general" {
        s.ada_posts("general", "more", 1);
    }
    let before = s.unread(&first);
    let g = s.gid("memes").to_base64();
    s.click_note(&g);
    s.until("#memes read", |a| a.selected_group.as_ref() == Some(&g) && s.unread("memes") == 0);
    assert!(s.unread("general") >= 2, "nobody was there");
    assert_eq!(s.unread(&first), before);
    // Back is Home, not the server's first channel.
    s.update(|a, w, cx| a.go_history(true, w, cx));
    assert_eq!(s.see(|a| a.selected_server.clone()), HOME);
}

/// A notification's click, whatever is open over the chat.
#[gpui_kit::test]
fn a_notifications_chat_isnt_left_under_what_was_open(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.front(true);
    let g = s.gid("memes").to_base64();
    s.ada_posts("memes", "look", 1);
    let photo = std::env::temp_dir().join(format!("sigcord-over-{}.png", std::process::id()));
    std::fs::write(&photo, guild_core::png::encode_rgba(30, 12, &vec![200u8; 30 * 12 * 4])).unwrap();
    s.update(|a, w, cx| {
        a.stage_files(paste::Stage::Channel, vec![photo.clone()], cx);
        a.debug_view_unsent(0, w, cx);
        assert!(a.viewing.open.is_some());
        a.toggle_inbox(cx);
        a.open_switcher(w, cx);
        a.open_stories(None, w, cx);
    });
    s.draw();
    s.click_note(&g);
    s.until("#memes", |a| a.selected_group.as_ref() == Some(&g));
    assert!(s.see(|a| a.nav.inbox.is_none() && a.nav.switcher.is_none() && a.stories.open.is_none() && a.viewing.open.is_none() && a.map.is_none()));

    let _ = std::fs::remove_file(photo);

    // Its own chat, open and behind: at what's new.
    s.scroll_to(true);
    s.front(false);
    s.ada_posts("memes", "and this", 40);
    s.until("shown", |a| a.messages.iter().any(|m| m.body == "and this 40"));
    s.click_note(&g);
    s.front(true);
    s.until("at the line", |a| a.jumps.want.is_none() && !a.is_at_bottom());
    assert_eq!(s.top().as_deref(), Some("and this 1"));
    assert_eq!(s.unread("memes"), 0);
}

/// The message it's for is in a thread: that opens too, at the message.
#[gpui_kit::test]
fn a_threads_notification_opens_the_thread(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.front(true);
    let (g, ada, you, sid) = (s.gid("memes"), s.demo.bots[0].clone(), s.demo.you.clone(), s.demo.server.clone());
    s.ada_posts("memes", "owls", 1);
    let root = you.messages(&g, 5, None).iter().find(|m| m.body == "owls 1").map(|m| MessageRef { group: g, author: Aci(m.author.clone()), sent_at: m.sent_at }).unwrap();
    let id = s.runtime.block_on(async { you.create_thread(&root, "Owls").await.unwrap() });
    let start = Instant::now();
    while !ada.threads(&g).iter().any(|t| t.id == id) {
        assert!(start.elapsed() < crate::test_wait::WAIT, "Ada's thread");
        std::thread::sleep(Duration::from_millis(5));
    }
    s.runtime.block_on(async { ada.send_in_thread(&sid, &id, "a barn owl", None).await.unwrap() });
    let start = Instant::now();
    while you.notified_thread(&g, None).is_none() {
        assert!(start.elapsed() < crate::test_wait::WAIT, "timed out waiting to hear it");
        std::thread::sleep(Duration::from_millis(5));
    }
    // Ours since, from the phone say: the message isn't at its end.
    s.runtime.block_on(async {
        for i in 1..=40 {
            you.send_in_thread(&sid, &id, &format!("ours {i}"), None).await.unwrap();
        }
    });
    s.click_note(&g.to_base64());
    let at = s.see(|a| a.thread.as_ref().filter(|t| t.id == id).and_then(|t| t.messages.iter().position(|m| m.body == "a barn owl")));
    let at = at.expect("the thread, with the message");
    s.until("lined up at the message", |a| a.thread.as_ref().is_some_and(|t| t.scroll.logical_scroll_top().0 == unread::thread_item(at)));
    assert_eq!(s.see(|a| a.flash.as_ref().map(|(r, _)| r.sent_at)), s.see(|a| a.thread.as_ref().map(|t| t.messages[at].sent_at)), "flashed");
    assert_eq!(s.see(|a| a.selected_group.clone()), Some(g.to_base64()));
}

/// Pictures nobody told us the size of, above where a jump goes, come in
/// after it and change height: its message stays at the top (hold.rs),
/// where it slid away before, till the list is scrolled.
#[gpui_kit::test]
fn a_jump_stays_at_its_message_as_pictures_above_come_in(cx: &mut TestAppContext) {
    for note in [true, false] {
        let mut s = Sweep::new(cx);
        s.open(Scene::General);
        s.front(true);
        let (g, you) = (s.gid("memes"), s.demo.you.clone());
        you.mark_read(&g);
        s.ada_posts("memes", "and this", 90);
        let first = you.messages(&g, 100, None).into_iter().find(|m| m.body == "and this 1").unwrap();
        if note {
            s.click_note(&g.to_base64());
        } else {
            you.mark_read(&g);
            s.update(|a, _, cx| {
                a.debug_select_channel("memes", cx);
                a.jump_to(&MessageRef { group: g, author: Aci(first.author.clone()), sent_at: first.sent_at }, cx);
            });
            // Drawn there once, before they're here.
            let (top, height) = (s.top(), s.see(|a| a.scroll.max_offset().y));
            assert_eq!(top.as_deref(), Some("and this 1"));
            s.until("the pictures, of another height", |a| a.scroll.max_offset().y != height);
        }
        s.until("the pictures", |a| !a.attachments.is_empty() && a.pending_attachments.is_empty());
        s.draw();
        assert_eq!(s.top().as_deref(), Some("and this 1"), "from a notification: {note}");
        // Scrolled, by however little, it's left there.
        let (middle, y) = (s.see(|a| a.scroll.bounds().center()), s.see(|a| a.scroll.offset().y));
        s.vcx().simulate_event(ScrollEvent { position: middle, delta: ScrollDelta::Pixels(point(px(0.), px(0.25))), ..Default::default() });
        for _ in 0..3 {
            s.draw();
        }
        assert_eq!(s.see(|a| a.scroll.offset().y), y + px(0.25));
    }
}

/// Scrolled up by hand, what's read stays to the pixel as pictures above it
/// go back to our box and come in again, in a chat and in a thread
/// (place.rs); and in a thread, as in a chat, when someone else writes.
#[gpui_kit::test]
fn the_place_read_stays_as_pictures_above_come_in(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.front(true);
    let (g, you, sid) = (s.gid("memes"), s.demo.you.clone(), s.demo.server.clone());
    let file = std::env::temp_dir().join(format!("sigcord-place-{}.png", std::process::id()));
    std::fs::write(&file, guild_core::png::draw_emoji(64, 0x8E6E53, guild_core::png::Face::Eyes)).unwrap();
    let ada = s.demo.bots[0].clone();
    let owl = s.runtime.block_on(ada.send_attachment(&g, file.to_str().unwrap(), "owl")).unwrap();
    let _ = std::fs::remove_file(&file);
    s.ada_posts("memes", "and this", 60);
    you.mark_read(&g);
    s.update(|a, _, cx| a.debug_select_channel("memes", cx));
    let there = |s: &Sweep, body: &str| {
        s.see(|a| {
            let ix = a.messages.iter().position(|m| m.body == body)?;
            Some(a.scroll.bounds_for_item(a.item_of(ix))?.top() + a.scroll.offset().y - a.scroll.bounds().top())
        })
    };
    let wheel = |s: &mut Sweep, thread: bool, by: Pixels| {
        let middle = s.see(|a| if thread { a.thread.as_ref().unwrap().scroll.bounds().center() } else { a.scroll.bounds().center() });
        s.vcx().simulate_event(ScrollEvent { position: middle, delta: ScrollDelta::Pixels(point(px(0.), by)), ..Default::default() });
        s.draw();
    };
    let loaded = |s: &mut Sweep| s.until("the picture", |a| a.messages.iter().any(|m| m.sent_at == owl && m.attachments.iter().any(|x| matches!(a.attachments.get(&x.id), Some(Loaded::Image(..))))));
    s.draw();
    // On their way, each is our box; `had` is what they are once here.
    let on_their_way = |s: &Sweep| {
        let had = s.update(|a, _, cx| {
            let had = std::mem::take(&mut a.attachments);
            a.pending_attachments = had.keys().cloned().collect();
            cx.notify();
            had
        });
        s.draw();
        had
    };
    let here = |s: &Sweep, had| {
        s.update(|a, _, cx| {
            a.pending_attachments.clear();
            a.attachments = had;
            cx.notify();
        });
        s.draw();
    };
    loaded(&mut s);
    // Up to the 20th, a little under the top.
    let to = there(&s, "and this 20").unwrap();
    wheel(&mut s, false, px(30.5) - to);
    let (at, height) = (there(&s, "and this 20").unwrap(), s.see(|a| a.scroll.max_offset().y));
    assert!((at - px(30.5)).abs() < px(0.1), "{at:?}");
    let near = |a: Pixels, b: Pixels| (a - b).abs() < px(0.1);
    let had = on_their_way(&s);
    assert_ne!(s.see(|a| a.scroll.max_offset().y), height, "our boxes, of another height");
    assert!(near(there(&s, "and this 20").unwrap(), at));
    here(&s, had);
    assert_eq!(s.see(|a| a.scroll.max_offset().y), height);
    assert!(near(there(&s, "and this 20").unwrap(), at), "{:?}", there(&s, "and this 20"));

    // The thread of a picture, scrolled till it's out of sight.
    let root = MessageRef { group: g.clone(), author: ada.me(), sent_at: owl };
    let id = s.runtime.block_on(async {
        let id = you.create_thread(&root, "Which").await.unwrap();
        for i in 1..=40 {
            you.send_in_thread(&sid, &id, &format!("of these {i}"), None).await.unwrap();
        }
        id
    });
    s.update(|a, w, cx| a.open_thread(id.clone(), w, cx));
    let there = |s: &Sweep, body: &str| {
        s.see(|a| {
            let t = a.thread.as_ref()?;
            let ix = t.messages.iter().position(|m| m.body == body)?;
            Some(t.scroll.bounds_for_item(unread::thread_item(ix))?.top() + t.scroll.offset().y - t.scroll.bounds().top())
        })
    };
    s.until("the thread", |a| a.thread.as_ref().is_some_and(|t| t.messages.len() > 40 && at_newest(&t.scroll) && t.scroll.max_offset().y > px(200.)));
    let to = there(&s, "of these 10").unwrap();
    wheel(&mut s, true, px(12.) - to);
    let height = s.see(|a| a.thread.as_ref().unwrap().scroll.max_offset().y);
    let had = on_their_way(&s);
    assert_ne!(s.see(|a| a.thread.as_ref().unwrap().scroll.max_offset().y), height);
    assert!(near(there(&s, "of these 10").unwrap(), px(12.)));
    here(&s, had);
    assert!(near(there(&s, "of these 10").unwrap(), px(12.)));
    s.runtime.block_on(ada.send_in_thread(&sid, &id, "that one", None)).unwrap();
    s.until("Ada's", |a| a.thread.as_ref().is_some_and(|t| t.messages.last().is_some_and(|m| m.body == "that one")));
    s.draw();
    assert!(near(there(&s, "of these 10").unwrap(), px(12.)), "still there: {:?}", there(&s, "of these 10"));
    // Ours takes us to it.
    s.runtime.block_on(you.send_in_thread(&sid, &id, "agreed", None)).unwrap();
    s.until("ours", |a| a.thread.as_ref().is_some_and(|t| t.messages.last().is_some_and(|m| m.body == "agreed") && at_newest(&t.scroll)));
}

/// Replying puts a line over the box and makes the list shorter: at the
/// newest message, that one is still in full view.
#[gpui_kit::test]
fn the_newest_stays_in_view_as_the_list_gets_shorter(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.front(true);
    s.ada_posts("memes", "and this", 60);
    s.demo.you.mark_read(&s.gid("memes"));
    s.update(|a, _, cx| a.debug_select_channel("memes", cx));
    s.draw();
    let under = |s: &Sweep| s.see(|a| a.scroll.max_offset().y + a.scroll.offset().y);
    let height = |s: &Sweep| s.see(|a| a.scroll.bounds().size.height);
    assert_eq!(under(&s), px(0.));
    let tall = height(&s);
    s.update(|a, _, cx| {
        let m = a.messages.last().unwrap();
        a.reply = Some(Reply { target: a.message_ref(m).unwrap(), author_name: "Ada".into(), text: "and this 60".into() });
        cx.notify();
    });
    s.draw();
    assert!(height(&s) < tall && under(&s) < px(0.5), "{:?}", under(&s));
}

/// At the top of what's shown, more come in above it: what's read stays to
/// the pixel (it went to the top of the view).
#[gpui_kit::test]
fn the_place_read_stays_as_older_ones_come_in(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.front(true);
    s.ada_posts("memes", "and this", 150);
    s.demo.you.mark_read(&s.gid("memes"));
    s.update(|a, _, cx| {
        a.debug_select_channel("memes", cx);
        a.held.limit = 60;
        a.reload_messages();
    });
    s.draw();
    let (first, shown) = s.see(|a| (a.messages[0].body.clone(), a.messages.len()));
    let there = |s: &Sweep| {
        s.see(|a| {
            let ix = a.messages.iter().position(|m| m.body == first).unwrap();
            a.scroll.bounds_for_item(a.item_of(ix)).unwrap().top() + a.scroll.offset().y
        })
    };
    let top = s.see(|a| a.scroll.max_offset().y);
    // To just under the top, then the rest of the way.
    s.update(|a, _, cx| {
        a.scroll.set_offset(point(px(0.), px(-5.)));
        cx.notify();
    });
    s.draw();
    let (at, middle) = (there(&s), s.see(|a| a.scroll.bounds().center()));
    s.vcx().simulate_event(ScrollEvent { position: middle, delta: ScrollDelta::Pixels(point(px(0.), px(3.))), ..Default::default() });
    s.until("more above it", |a| a.messages.len() > shown);
    s.draw();
    assert!(s.see(|a| a.scroll.max_offset().y) > top);
    assert!((there(&s) - at - px(3.)).abs() < px(0.1), "{:?}, from {at:?}", there(&s));
}

/// One for reactions to a message of ours: at that message, a long way up
/// or in its thread.
#[gpui_kit::test]
fn a_reactions_notification_opens_at_the_message(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.front(true);
    let (g, you, sid) = (s.gid("memes"), s.demo.you.clone(), s.demo.server.clone());
    let at = s.runtime.block_on(async { you.send_text(&g, "who has the ladder?", None).await.unwrap() });
    s.ada_posts("memes", "since", 90);
    you.mark_read(&g);
    s.click_note(&format!("reactions:{}:{at}", g.to_base64()));
    s.until("at the message", |a| a.jumps.want.is_none() && a.flash.as_ref().is_some_and(|(r, _)| r.sent_at == at));
    assert_eq!(s.see(|a| a.selected_group.clone()), Some(g.to_base64()));
    assert_eq!(s.top().as_deref(), Some("who has the ladder?"));

    let root = MessageRef { group: g, author: you.me(), sent_at: at };
    let (id, t) = s.runtime.block_on(async {
        let id = you.create_thread(&root, "Ladder").await.unwrap();
        let t = you.send_in_thread(&sid, &id, "found it", None).await.unwrap();
        (id, t)
    });
    s.update(|a, _, cx| a.debug_select_channel("general", cx));
    s.click_note(&format!("reactions:{}:{t}", g.to_base64()));
    s.until("in its thread", |a| a.thread.as_ref().is_some_and(|x| x.id == id) && a.flash.as_ref().is_some_and(|(r, _)| r.sent_at == t));
}

/// Where reactions notify, in Privacy & Safety.
#[gpui_kit::test]
fn where_reactions_notify_is_a_setting(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let on = |s: &Sweep| s.demo.you.reaction_notify_choices().into_iter().find(|c| c.on).unwrap().label;
    assert_eq!(on(&s), "Direct messages and groups");
    s.update(|_, w, cx| safety::open_user_settings(cx.entity(), w, cx));
    for _ in 0..4 {
        s.cx.executor().advance_clock(Duration::from_millis(150));
        s.draw();
    }
    let middle = point(px(WINDOW.0 / 2.), px(WINDOW.1 / 2.));
    let at = s.vcx().debug_bounds("reaction-notify-Everywhere").expect("the choice").center();
    s.vcx().simulate_event(ScrollEvent { position: middle, delta: ScrollDelta::Pixels(point(px(0.), middle.y - at.y)), ..Default::default() });
    s.draw();
    for (choice, label) in [("reaction-notify-Everywhere", "Everywhere"), ("reaction-notify-Never", "Never")] {
        s.press(choice);
        assert_eq!(on(&s), label);
    }
}

/// A thread has its own box: what's half typed there waits for it, though
/// a notification led elsewhere.
#[gpui_kit::test]
fn a_thread_keeps_its_draft(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.front(true);
    s.open_thread_on("owls?");
    let id = s.see(|a| a.thread.as_ref().unwrap().id.clone());
    s.type_in_thread("half said");
    let photo = std::env::temp_dir().join(format!("sigcord-thread-{}.png", std::process::id()));
    std::fs::write(&photo, guild_core::png::encode_rgba(30, 12, &vec![200u8; 30 * 12 * 4])).unwrap();
    s.update(|a, _, cx| a.stage_files(paste::Stage::Thread, vec![photo.clone()], cx));
    let files = |a: &GuildApp| a.thread.as_ref().map(|t| t.files.len());
    assert_eq!(s.see(files), Some(1));

    let (general, memes) = (s.gid("general").to_base64(), s.gid("memes").to_base64());
    s.ada_posts("memes", "look", 1);
    s.click_note(&memes);
    s.until("#memes, no thread", |a| a.selected_group.as_ref() == Some(&memes) && a.thread.is_none());
    assert_eq!(s.box_text(), "", "not in the chat's box");
    assert!(s.see(|a| a.drafts.any()), "an update waits for it");

    s.click_note(&general);
    s.open_thread_on("bats?");
    assert_eq!(s.thread_text(), "", "nor in another thread's");
    // Straight from one thread to the other.
    s.update(|a, w, cx| a.debug_open_thread(&id, w, cx));
    s.draw();
    assert_eq!((s.thread_text().as_str(), s.see(files)), ("half said", Some(1)));
    // It still sends, once.
    s.key("enter");
    s.until("sent", |a| a.thread.as_ref().is_some_and(|t| t.files.is_empty() && t.messages.len() == 2));
    assert_eq!(s.thread_text(), "");
    s.update(|a, _, cx| a.close_thread(cx));
    s.draw();
    assert!(!s.see(|a| a.drafts.any()), "nothing waits now");
    let _ = std::fs::remove_file(photo);
}

#[gpui_kit::test]
fn a_gone_chats_notification_says_so_and_stays_put(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.front(true);
    let at = s.see(|a| (a.selected_server.clone(), a.selected_group.clone()));
    s.click_note(&GroupId([9; 32]).to_base64());
    assert_eq!(s.see(|a| (a.selected_server.clone(), a.selected_group.clone())), at);
    assert_eq!(s.see(|a| a.notice.as_ref().map(|n| n.0.clone())).as_deref(), Some(guild_core::engine::arrive::GONE.text()));
}

#[gpui_kit::test]
fn each_chat_keeps_its_own_draft(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let file = std::env::temp_dir().join(format!("sigcord-draft-{}.txt", std::process::id()));
    std::fs::write(&file, b"hi").unwrap();
    s.typing("for general");
    s.update(|a, _, cx| a.stage_files(paste::Stage::Channel, vec![file.clone()], cx));
    let go = |s: &Sweep, name: &str| {
        s.update(|a, _, cx| a.debug_select_channel(name, cx));
        s.draw();
    };
    let files = |s: &Sweep| s.see(|a| a.pending_files.len());
    go(&s, "memes");
    assert_eq!((s.typed().as_str(), files(&s)), ("", 0));
    // It'd be lost with a restart, so an update waits for it.
    assert!(s.update(|a, w, cx| a.update_snapshot(w, cx).0.unsent));
    s.typing("for memes");
    // By way of another server, and two chats between two frames.
    let sid = s.demo.server.0.clone();
    s.update(|a, _, cx| {
        a.select_server(HOME.into(), cx);
        a.select_server(sid, cx);
        a.debug_select_channel("general", cx);
    });
    s.draw();
    assert_eq!((s.typed().as_str(), files(&s)), ("for general", 1));
    // The same chat again: nothing lost.
    go(&s, "general");
    assert_eq!((s.typed().as_str(), files(&s)), ("for general", 1));
    go(&s, "memes");
    assert_eq!((s.typed().as_str(), files(&s)), ("for memes", 0));
    s.typing("");
    go(&s, "general");
    s.typing("");
    s.update(|a, _, cx| {
        a.pending_files.clear();
        cx.notify();
    });
    go(&s, "memes");
    assert!(!s.see(|a| a.drafts.any()), "nothing kept of an empty box");

    // Refused after its chat was left: back in that chat, not in this one.
    s.update(|a, w, cx| {
        let general = a.debug_group_b64("general").unwrap();
        let restore = screening::Restore { input: a.composer.clone(), text: "refused".into(), files: vec![], reply: None, thread_reply: None };
        a.send_refused(guild_core::ClientError::Invalid("no".into()), general, None, Some(restore), w, cx);
    });
    s.draw();
    assert_eq!(s.typed(), "");
    go(&s, "general");
    assert_eq!(s.typed(), "refused");
    let _ = std::fs::remove_file(file);
}
