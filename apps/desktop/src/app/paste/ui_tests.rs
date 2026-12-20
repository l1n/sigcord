//! ⌘V in the composers, the app on the demo world in a headless window:
//! GPUI's test platform, whose clipboard is its own (never the person's).
//! A picture; a picture with its address, as a browser copies one, both as
//! GPUI's test platform gives it and as its macOS reader does (the address
//! alone); real text; in the channel, a thread, a forum post and a DM; with
//! a reply; with nothing focused; and a paste that can't go.

use super::*;
// gpui's glob exports its own `test`; the `#[test]` its macro writes must be
// Rust's.
use core::prelude::v1::test;
use guild_core::client::ChannelEdit;
use guild_core::{ChannelKind, Visibility};
use std::time::Duration;

const ADDRESS: &str = "https://upload.example.org/owl.jpg";

struct World {
    runtime: tokio::runtime::Runtime,
    demo: guild_core::demo::Demo,
    app: Entity<GuildApp>,
}

impl World {
    fn you(&self) -> &Client {
        &self.demo.you
    }

    /// Run `f` on the client's runtime, to its end.
    fn block<T>(&self, f: impl std::future::Future<Output = T>) -> T {
        self.runtime.block_on(f)
    }
}

impl Drop for World {
    fn drop(&mut self) {
        TEST_PASTEBOARD.with(|p| p.borrow_mut().take());
    }
}

/// The app on a fresh demo world, in #general.
fn open(cx: &mut TestAppContext) -> (World, &mut VisualTestContext) {
    // The client runs on tokio, whose threads wake the window's tasks:
    // not GPUI's deterministic schedule.
    cx.executor().allow_parking();
    cx.update(gpui_kit::init);
    // Toasts, never the OS's notifications (the test platform has no app
    // bundle to ask about anyway).
    notify::disable_system_notifications();
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().worker_threads(2).build().unwrap();
    let demo = runtime.block_on(guild_core::demo::start(None, false)).unwrap();
    let (client, rt) = (demo.you.clone(), crate::bridge::Rt::new(runtime.handle().clone()));
    let mut app = None;
    let window = cx.open_window(size(px(1320.), px(840.)), |window, cx| {
        let view = cx.new(|cx| GuildApp::new(client, rt, CallSetup::default(), window, cx));
        app = Some(view.clone());
        gpui_kit::base::Root::new(view, window, cx)
    });
    let cx = VisualTestContext::from_window(window.into(), cx).into_mut();
    let w = World { runtime, demo, app: app.unwrap() };
    let app = w.app.clone();
    cx.update(|_, cx| app.update(cx, |a, cx| a.debug_select_channel("general", cx)));
    draw(cx);
    (w, cx)
}

fn draw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
}

/// Until `f` holds, letting the client's changes reach the window.
fn until(cx: &mut VisualTestContext, what: &str, mut f: impl FnMut(&mut VisualTestContext) -> bool) {
    let start = std::time::Instant::now();
    loop {
        cx.executor().advance_clock(Duration::from_millis(50));
        draw(cx);
        if f(cx) {
            return;
        }
        assert!(start.elapsed() < crate::test_wait::WAIT, "timed out waiting for: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn picture() -> Image {
    Image::from_bytes(ImageFormat::Tiff, super::tests::tiff(6, 4))
}

fn text(s: &str) -> ClipboardEntry {
    ClipboardEntry::String(ClipboardString::new(s.into()))
}

/// ⌘V with `item` on the (test platform's) clipboard.
fn paste(cx: &mut VisualTestContext, item: ClipboardItem) {
    cx.write_to_clipboard(item);
    cx.simulate_keystrokes("cmd-v");
    draw(cx);
}

fn focus_composer(w: &World, cx: &mut VisualTestContext) {
    let app = w.app.clone();
    cx.update(|window, cx| app.update(cx, |a, cx| a.composer.update(cx, |s, cx| s.focus(window, cx))));
    draw(cx);
}

fn staged(w: &World, cx: &mut VisualTestContext, at: Stage) -> Vec<PathBuf> {
    cx.update(|_, cx| w.app.read(cx).staged(at).iter().map(|f| f.path.clone()).collect())
}

fn typed(w: &World, cx: &mut VisualTestContext, at: Stage) -> String {
    cx.update(|_, cx| {
        let a = w.app.read(cx);
        let input = match at {
            Stage::Channel => a.composer.clone(),
            Stage::Thread => a.thread.as_ref().unwrap().composer.clone(),
        };
        input.read(cx).value().to_string()
    })
}

/// The `n`th staged card is drawn, above that composer's text.
fn card_above_composer(cx: &mut VisualTestContext, at: Stage, n: usize) {
    let (card, composer) = match at {
        Stage::Channel => (format!("unstage-card-{n}"), "channel-composer"),
        Stage::Thread => (format!("thread-unstage-card-{n}"), "thread-composer"),
    };
    let card = cx.debug_bounds(Box::leak(card.into_boxed_str())).expect("the staged card is drawn");
    let composer = cx.debug_bounds(composer).expect("the composer is drawn");
    assert!(card.bottom() <= composer.top(), "card {card:?} above composer {composer:?}");
    assert!(card.size.width > px(0.) && card.size.height > px(0.));
}

fn group_of(w: &World, name: &str) -> GroupId {
    let tree = w.you().channels(w.demo.server.as_str());
    let ch = tree.categories.iter().flat_map(|c| c.channels.iter()).find(|c| c.name == name).unwrap();
    group_id(&ch.group).unwrap()
}

/// Our newest message in `g` once it has gone, with a file.
fn sent_file(w: &World, g: &GroupId) -> Option<MessageView> {
    w.you().messages(g, 50, None).into_iter().rev().find(|m| m.is_me && !m.attachments.is_empty() && m.sending.is_none())
}

#[gpui_kit::test]
fn a_picture_pastes_above_the_channel_composer_and_text_stays_text(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    focus_composer(&w, cx);

    // A picture alone (a screenshot to the clipboard, Preview's Copy).
    paste(cx, ClipboardItem::from(picture()));
    let files = staged(&w, cx, Stage::Channel);
    assert_eq!(files.len(), 1);
    assert!(files[0].is_file() && files[0].extension().is_some_and(|e| e == "png"), "{files:?}");
    assert_eq!(typed(&w, cx, Stage::Channel), "", "nothing typed");
    card_above_composer(cx, Stage::Channel, 0);

    // A browser's Copy Image: the picture and its address. The picture,
    // and not the address.
    paste(cx, ClipboardItem { entries: vec![ClipboardEntry::Image(picture()), text(ADDRESS)] });
    assert_eq!(staged(&w, cx, Stage::Channel).len(), 2);
    assert_eq!(typed(&w, cx, Stage::Channel), "");

    // The same as GPUI's macOS reader gives it: the address alone, the
    // picture still on the pasteboard beside it.
    TEST_PASTEBOARD.with(|p| *p.borrow_mut() = Some(picture()));
    paste(cx, ClipboardItem::new_string(ADDRESS.into()));
    assert_eq!(staged(&w, cx, Stage::Channel).len(), 3);
    assert_eq!(typed(&w, cx, Stage::Channel), "");
    card_above_composer(cx, Stage::Channel, 2);

    // An address with no picture beside it is text.
    TEST_PASTEBOARD.with(|p| p.borrow_mut().take());
    paste(cx, ClipboardItem::new_string(ADDRESS.into()));
    assert_eq!(typed(&w, cx, Stage::Channel), ADDRESS);
    assert_eq!(staged(&w, cx, Stage::Channel).len(), 3);
    let app = w.app.clone();
    cx.update(|window, cx| app.update(cx, |a, cx| a.composer.update(cx, |s, cx| s.set_value("", window, cx))));

    // Real text with a picture (cells from a spreadsheet): the text.
    paste(cx, ClipboardItem { entries: vec![ClipboardEntry::Image(picture()), text("Ada 3 Grace 5")] });
    assert_eq!(typed(&w, cx, Stage::Channel), "Ada 3 Grace 5");
    assert_eq!(staged(&w, cx, Stage::Channel).len(), 3);

    // Enter sends them, the text as the first one's caption.
    let g = group_of(&w, "general");
    cx.simulate_keystrokes("enter");
    until(cx, "three pictures sent", |_| w.you().messages(&g, 50, None).iter().filter(|m| m.is_me && m.attachments.len() == 1 && m.sending.is_none()).count() >= 3);
    assert!(staged(&w, cx, Stage::Channel).is_empty());
    assert!(w.you().messages(&g, 50, None).iter().any(|m| m.is_me && m.body == "Ada 3 Grace 5" && m.attachments.len() == 1));
}

#[gpui_kit::test]
fn copied_files_paste_as_themselves_not_their_names_or_icons(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    focus_composer(&w, cx);
    let dir = std::env::temp_dir().join(format!("sg-paste-ui-{}-{}", std::process::id(), notify::now_ms()));
    std::fs::create_dir_all(&dir).unwrap();
    let notes = dir.join("notes.txt");
    std::fs::write(&notes, "bring a blanket").unwrap();
    // Finder's Copy: the file, its name, its icon.
    paste(cx, ClipboardItem { entries: vec![ClipboardEntry::ExternalPaths(ExternalPaths(vec![notes.clone()].into())), text("notes.txt"), ClipboardEntry::Image(picture())] });
    assert_eq!(staged(&w, cx, Stage::Channel), vec![notes]);
    assert_eq!(typed(&w, cx, Stage::Channel), "");
    card_above_composer(cx, Stage::Channel, 0);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A thread's composer takes a paste too (it had none), staged above it,
/// and sends it in the thread; the channel's composer is left alone.
#[gpui_kit::test]
fn a_picture_pastes_in_a_thread_and_goes_in_it(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let (g, sid) = (group_of(&w, "general"), w.demo.server.clone());
    let you = w.you().clone();
    let id = w.block(async {
        let root = you.send_text(&g, "picnic on the hill saturday?", None).await.unwrap();
        you.create_thread(&MessageRef { group: g, author: you.me(), sent_at: root }, "Picnic").await.unwrap()
    });
    let app = w.app.clone();
    until(cx, "the app has the thread", |cx| cx.update(|_, cx| app.update(cx, |a, _| a.client.threads(&g).iter().any(|t| t.id == id))));
    let tid = id.clone();
    cx.update(|window, cx| app.update(cx, |a, cx| a.open_thread(tid, window, cx)));
    draw(cx);

    paste(cx, ClipboardItem { entries: vec![ClipboardEntry::Image(picture()), text(ADDRESS)] });
    assert_eq!(staged(&w, cx, Stage::Thread).len(), 1);
    assert!(staged(&w, cx, Stage::Channel).is_empty(), "the channel's composer has none");
    assert_eq!(typed(&w, cx, Stage::Thread), "");
    card_above_composer(cx, Stage::Thread, 0);

    // The macOS reader's form works here too.
    TEST_PASTEBOARD.with(|p| *p.borrow_mut() = Some(picture()));
    paste(cx, ClipboardItem::new_string(ADDRESS.into()));
    assert_eq!(staged(&w, cx, Stage::Thread).len(), 2);

    cx.simulate_input("the hill at noon");
    cx.simulate_keystrokes("enter");
    until(cx, "both in the thread, sent", |_| you.thread_messages(&sid, &id).iter().filter(|m| m.is_me && m.attachments.len() == 1 && m.sending.is_none()).count() == 2);
    let msgs = you.thread_messages(&sid, &id);
    assert!(msgs.iter().any(|m| m.is_me && m.body == "the hill at noon" && m.attachments.len() == 1), "the text is the first one's caption");
    assert!(staged(&w, cx, Stage::Thread).is_empty());
    assert!(!you.messages(&g, 50, None).iter().any(|m| m.is_me && !m.attachments.is_empty()), "nothing in the channel itself");
}

/// A reply in progress, a picture alone: it answers, as Signal's apps send
/// one (the reply was dropped before when there was no text).
#[gpui_kit::test]
fn a_picture_alone_goes_as_the_reply(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let g = group_of(&w, "general");
    let you = w.you().clone();
    let target = w.block(async { you.send_text(&g, "which owl?", None).await.unwrap() });
    let target = MessageRef { group: g, author: you.me(), sent_at: target };
    let app = w.app.clone();
    let t = target.clone();
    cx.update(|_, cx| app.update(cx, |a, _| a.reply = Some(Reply { target: t, author_name: "You".into(), text: "which owl?".into() })));
    focus_composer(&w, cx);
    paste(cx, ClipboardItem::from(picture()));
    assert_eq!(staged(&w, cx, Stage::Channel).len(), 1, "a reply in progress doesn't stop a paste");
    cx.simulate_keystrokes("enter");
    until(cx, "sent as the reply", |_| sent_file(&w, &g).is_some_and(|m| m.quote.as_ref().is_some_and(|q| q.sent_at == target.sent_at)));
    assert!(cx.update(|_, cx| app.read(cx).reply.is_none()));
}

/// In a DM, and after switching chats: the same.
#[gpui_kit::test]
fn a_picture_pastes_in_a_dm_and_after_switching(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let app = w.app.clone();
    cx.update(|_, cx| app.update(cx, |a, cx| a.select_server(HOME.into(), cx)));
    let dm = cx.update(|_, cx| app.read(cx).tree.categories.iter().flat_map(|c| c.channels.iter()).find(|c| c.kind == "dm" && c.can_send && !c.request).map(|c| c.group.clone()));
    let dm = dm.expect("the demo has a DM");
    cx.update(|_, cx| app.update(cx, |a, cx| a.debug_select_channel_group(&dm, cx)));
    focus_composer(&w, cx);
    paste(cx, ClipboardItem::from(picture()));
    assert_eq!(staged(&w, cx, Stage::Channel).len(), 1, "in a DM");
    card_above_composer(cx, Stage::Channel, 0);

    // Switching drops what was staged, and the next chat takes a paste.
    cx.update(|_, cx| app.update(cx, |a, cx| a.select_server(w.demo.server.0.clone(), cx)));
    cx.update(|_, cx| app.update(cx, |a, cx| a.debug_select_channel("memes", cx)));
    draw(cx);
    assert!(staged(&w, cx, Stage::Channel).is_empty());
    paste(cx, ClipboardItem::from(picture()));
    assert_eq!(staged(&w, cx, Stage::Channel).len(), 1, "after switching");
}

/// Nothing focused (as when the app has just opened, or a thread was
/// closed): ⌘V still pastes into the composer, as typing already went there.
#[gpui_kit::test]
fn a_paste_with_nothing_focused_goes_to_the_composer(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let app = w.app.clone();
    assert!(!cx.update(|window, cx| app.read(cx).composer.read(cx).focus_handle(cx).is_focused(window)), "a fresh window: nothing focused");
    paste(cx, ClipboardItem::from(picture()));
    assert_eq!(staged(&w, cx, Stage::Channel).len(), 1);
    assert!(cx.update(|window, cx| app.read(cx).composer.read(cx).focus_handle(cx).is_focused(window)), "and the composer has it now");
    // Text goes in as text.
    cx.update(|window, cx| window.blur(cx));
    draw(cx);
    paste(cx, ClipboardItem::new_string("see you there".into()));
    assert_eq!(typed(&w, cx, Stage::Channel), "see you there");
}

/// Where files can't go, a paste with a picture says why instead of
/// pasting nothing; text still pastes. A forum's post takes files in its
/// thread, though its channel's composer doesn't.
#[gpui_kit::test]
fn a_picture_that_cant_go_says_why(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let (you, sid) = (w.you().clone(), w.demo.server.clone());
    let post = w.block(async {
        let ch = you.create_channel(&sid, "help", None, ChannelKind::Text, Visibility::Everyone).await.unwrap();
        you.edit_channel(&sid, &ch, ChannelEdit { forum: Some(true), ..Default::default() }).await.unwrap();
        let g = you.manifest(&sid).unwrap().channel(&ch).unwrap().group.id;
        you.create_post(&g, "Stickers don't show", "a blank square", &[]).await.unwrap()
    });
    let app = w.app.clone();
    until(cx, "the app has the forum", |cx| cx.update(|_, cx| app.read(cx).tree.categories.iter().flat_map(|c| c.channels.iter()).any(|c| c.name == "help" && c.kind == "forum")));
    cx.update(|_, cx| app.update(cx, |a, cx| a.debug_select_channel("help", cx)));
    draw(cx);

    let took = cx.update(|_, cx| app.update(cx, |a, cx| a.paste_into(Stage::Channel, &ClipboardItem::from(picture()), cx)));
    assert!(took, "the picture isn't left to paste as nothing");
    let notice = cx.update(|_, cx| app.read(cx).notice.as_ref().map(|n| n.0.clone()));
    assert_eq!(notice.as_deref(), Some("Files go in a post here: start one with New Post."));
    assert!(staged(&w, cx, Stage::Channel).is_empty());
    let text_took = cx.update(|_, cx| app.update(cx, |a, cx| a.paste_into(Stage::Channel, &ClipboardItem::new_string("hi".into()), cx)));
    assert!(!text_took, "text is the input's");
    assert!(!cx.update(|_, cx| app.read(cx).can_upload()), "nor ⌘⇧U");

    // The post's thread takes it.
    cx.update(|window, cx| app.update(cx, |a, cx| a.open_thread(post.clone(), window, cx)));
    draw(cx);
    paste(cx, ClipboardItem::from(picture()));
    assert_eq!(staged(&w, cx, Stage::Thread).len(), 1, "a forum post's replies take files");
    card_above_composer(cx, Stage::Thread, 0);

    // Archived, the thread's paste says so (its composer is gone then, but
    // a paste already on its way must not slip through).
    let (s2, p2) = (sid.clone(), post.clone());
    w.block(async { you.edit_thread(&s2, &p2, None, Some(true)).await.unwrap() });
    until(cx, "archived", |cx| cx.update(|_, cx| app.update(cx, |a, _| {
        a.reload_thread();
        a.thread.as_ref().and_then(|t| t.view.as_ref()).is_some_and(|v| v.archived)
    })));
    let took = cx.update(|_, cx| app.update(cx, |a, cx| a.paste_into(Stage::Thread, &ClipboardItem::from(picture()), cx)));
    assert!(took);
    assert_eq!(cx.update(|_, cx| app.read(cx).notice.as_ref().map(|n| n.0.clone())).as_deref(), Some("This thread is archived."));
}
