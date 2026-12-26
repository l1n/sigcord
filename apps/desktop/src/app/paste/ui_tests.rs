//! ⌘V in the composers, the app on the demo world in a headless window:
//! GPUI's test platform, whose clipboard is its own (never the person's).
//! A picture; a picture with its address, as a browser copies one, both as
//! GPUI's test platform gives it and as its macOS reader does (the address
//! alone); real text; in the channel, a thread, a forum post and a DM; with
//! a reply; with nothing focused; a paste that can't go; and into the
//! inline edit box, where a picture or files wait as a new message.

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
    /// Where its pasted pictures wait.
    pasted: PathBuf,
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
        let _ = std::fs::remove_dir_all(&self.pasted);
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
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let pasted = std::env::temp_dir().join(format!("sg-paste-ui-{}-{}-{n}", std::process::id(), notify::now_ms()));
    client.picked_in(pasted.clone(), None);
    let mut app = None;
    let window = cx.open_window(size(px(1320.), px(840.)), |window, cx| {
        let view = cx.new(|cx| GuildApp::new(client, rt, CallSetup::default(), window, cx));
        app = Some(view.clone());
        gpui_kit::base::Root::new(view, window, cx)
    });
    let cx = VisualTestContext::from_window(window.into(), cx).into_mut();
    let w = World { runtime, demo, app: app.unwrap(), pasted };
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

/// ⌘V (Ctrl+V off a Mac) with `item` on the (test platform's) clipboard.
fn paste(cx: &mut VisualTestContext, item: ClipboardItem) {
    cx.write_to_clipboard(item);
    cx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-v" } else { "ctrl-v" });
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

    // Enter sends them, the text as the first one's caption, and none of
    // what was saved to paste them is left.
    let g = group_of(&w, "general");
    let saved = || std::fs::read_dir(&w.pasted).map(|d| d.count()).unwrap_or(0);
    assert_eq!(saved(), 3);
    cx.simulate_keystrokes("enter");
    until(cx, "three pictures sent", |_| w.you().messages(&g, 50, None).iter().filter(|m| m.is_me && m.attachments.len() == 1 && m.sending.is_none()).count() >= 3);
    assert!(staged(&w, cx, Stage::Channel).is_empty());
    assert!(w.you().messages(&g, 50, None).iter().any(|m| m.is_me && m.body == "Ada 3 Grace 5" && m.attachments.len() == 1));
    until(cx, "their files gone", |_| saved() == 0);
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

/// The open edit's text, or None with no edit open.
fn edit_text(w: &World, cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| w.app.read(cx).editing.as_ref().map(|e| e.input.read(cx).value().to_string()))
}

fn notice(w: &World, cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| w.app.read(cx).notice.as_ref().map(|n| n.0.clone()))
}

/// Start editing our message `sent_at` in `g`, the edit box focused.
fn start_edit(w: &World, cx: &mut VisualTestContext, g: GroupId, sent_at: u64, text: &str) {
    let app = w.app.clone();
    let me = w.you().me();
    let text = text.to_string();
    cx.update(|window, cx| app.update(cx, |a, cx| a.start_edit(MessageRef { group: g, author: me, sent_at }, text.clone(), text, window, cx)));
    draw(cx);
}

/// ⌘V in an edit with a picture: an edit carries text only, so the picture
/// waits in the composer under it to go as a new message, core says so, and
/// the edit stays open as it was (it did nothing at all before). Text still
/// pastes into the edit.
#[gpui_kit::test]
fn a_picture_pasted_into_an_edit_waits_below_as_a_new_message(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let g = group_of(&w, "general");
    let you = w.you().clone();
    let sent_at = w.block(async { you.send_text(&g, "deploying in 5 minutes", None).await.unwrap() });
    let app = w.app.clone();
    until(cx, "the app shows it", |cx| cx.update(|_, cx| app.read(cx).messages.iter().any(|m| m.sent_at == sent_at)));
    start_edit(&w, cx, g, sent_at, "deploying in 5 minutes");
    assert!(cx.update(|window, cx| app.read(cx).editing.as_ref().unwrap().input.read(cx).focus_handle(cx).is_focused(window)), "the edit has the keyboard");

    // A browser's Copy Image: the picture, not its address, and not in the edit.
    paste(cx, ClipboardItem { entries: vec![ClipboardEntry::Image(picture()), text(ADDRESS)] });
    assert_eq!(staged(&w, cx, Stage::Channel).len(), 1, "it waits in the channel's composer");
    assert_eq!(notice(&w, cx).as_deref(), Some("Edits can only change text. The picture is waiting below to send as a new message."));
    assert_eq!(edit_text(&w, cx).as_deref(), Some("deploying in 5 minutes"), "the edit stays open, its text as it was");
    assert_eq!(typed(&w, cx, Stage::Channel), "", "nothing typed in the composer either");
    card_above_composer(cx, Stage::Channel, 0);
    let (edit, card) = (cx.debug_bounds("edit-box").expect("the edit is drawn"), cx.debug_bounds("unstage-card-0").unwrap());
    assert!(edit.bottom() <= card.top(), "below the edit: edit {edit:?}, card {card:?}");

    // The macOS reader's form (the address alone, the picture beside it).
    TEST_PASTEBOARD.with(|p| *p.borrow_mut() = Some(picture()));
    paste(cx, ClipboardItem::new_string(ADDRESS.into()));
    assert_eq!(staged(&w, cx, Stage::Channel).len(), 2);
    assert_eq!(edit_text(&w, cx).as_deref(), Some("deploying in 5 minutes"));
    TEST_PASTEBOARD.with(|p| p.borrow_mut().take());

    // Copied files the same way, in their own words.
    let dir = std::env::temp_dir().join(format!("sg-edit-paste-{}-{}", std::process::id(), notify::now_ms()));
    std::fs::create_dir_all(&dir).unwrap();
    let (a, b) = (dir.join("notes.txt"), dir.join("plan.txt"));
    std::fs::write(&a, "bring a blanket").unwrap();
    std::fs::write(&b, "noon").unwrap();
    paste(cx, ClipboardItem { entries: vec![ClipboardEntry::ExternalPaths(ExternalPaths(vec![a.clone(), b.clone()].into())), text("notes.txt")] });
    assert_eq!(staged(&w, cx, Stage::Channel)[2..], [a, b]);
    assert_eq!(notice(&w, cx).as_deref(), Some("Edits can only change text. The files are waiting below to send as new messages."));

    // Text pastes into the edit, as it always did.
    paste(cx, ClipboardItem::new_string(" coffee first".into()));
    let changed = edit_text(&w, cx).unwrap();
    assert!(changed.contains("coffee first") && changed.contains("deploying") && changed.len() > "deploying in 5 minutes".len(), "{changed:?}");
    assert_eq!(staged(&w, cx, Stage::Channel).len(), 4);

    // Enter saves the edit, text alone; the files still wait.
    cx.simulate_keystrokes("enter");
    until(cx, "the edit has gone", |_| you.messages(&g, 50, None).iter().any(|m| m.sent_at == sent_at && m.body == changed.trim()));
    assert!(edit_text(&w, cx).is_none());
    let edited = you.messages(&g, 50, None).into_iter().find(|m| m.sent_at == sent_at).unwrap();
    assert!(edited.attachments.is_empty(), "the edit carries no files");
    assert_eq!(staged(&w, cx, Stage::Channel).len(), 4);

    // And the composer sends them, each a new message.
    let with_file = || you.messages(&g, 50, None).iter().filter(|m| m.is_me && m.attachments.len() == 1 && m.sending.is_none()).count();
    let before = with_file();
    focus_composer(&w, cx);
    cx.simulate_keystrokes("enter");
    until(cx, "four new messages with a file each", |_| with_file() == before + 4);
    assert!(staged(&w, cx, Stage::Channel).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// In a thread's panel, the edit's composer is the thread's: what's pasted
/// waits there, not in the channel's. Where it can't wait (archived), the
/// edit says why, as a paste there would, and stays open.
#[gpui_kit::test]
fn a_picture_pasted_into_an_edit_in_a_thread_waits_in_the_thread(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let (g, sid) = (group_of(&w, "general"), w.demo.server.clone());
    let you = w.you().clone();
    let (id, sent_at) = w.block(async {
        let root = you.send_text(&g, "picnic on the hill saturday?", None).await.unwrap();
        let id = you.create_thread(&MessageRef { group: g, author: you.me(), sent_at: root }, "Picnic").await.unwrap();
        let sent_at = you.send_in_thread(&sid, &id, "I'll bring the blanket", None).await.unwrap();
        (id, sent_at)
    });
    let app = w.app.clone();
    until(cx, "the app has the thread", |cx| cx.update(|_, cx| app.update(cx, |a, _| a.client.threads(&g).iter().any(|t| t.id == id))));
    let tid = id.clone();
    cx.update(|window, cx| app.update(cx, |a, cx| a.open_thread(tid, window, cx)));
    until(cx, "the thread shows our message", |cx| cx.update(|_, cx| app.read(cx).thread.as_ref().is_some_and(|t| t.messages.iter().any(|m| m.sent_at == sent_at))));
    start_edit(&w, cx, g, sent_at, "I'll bring the blanket");

    paste(cx, ClipboardItem::from(picture()));
    assert_eq!(staged(&w, cx, Stage::Thread).len(), 1, "in the thread's composer");
    assert!(staged(&w, cx, Stage::Channel).is_empty(), "not the channel's");
    assert_eq!(notice(&w, cx).as_deref(), Some("Edits can only change text. The picture is waiting below to send as a new message."));
    assert_eq!(edit_text(&w, cx).as_deref(), Some("I'll bring the blanket"));
    card_above_composer(cx, Stage::Thread, 0);

    // Archived: nothing more waits, and the edit says why.
    let (s2, i2) = (sid.clone(), id.clone());
    w.block(async { you.edit_thread(&s2, &i2, None, Some(true)).await.unwrap() });
    until(cx, "archived", |cx| cx.update(|_, cx| app.update(cx, |a, _| {
        a.reload_thread();
        a.thread.as_ref().and_then(|t| t.view.as_ref()).is_some_and(|v| v.archived)
    })));
    let took = cx.update(|_, cx| app.update(cx, |a, cx| a.paste_into_edit(Stage::Thread, &ClipboardItem::from(picture()), cx)));
    assert!(took, "not left to paste as nothing");
    assert_eq!(notice(&w, cx).as_deref(), Some("Edits can only change text. This thread is archived."));
    assert_eq!(staged(&w, cx, Stage::Thread).len(), 1);
    assert_eq!(edit_text(&w, cx).as_deref(), Some("I'll bring the blanket"), "the edit is still open");
}

/// Where the composer under it can't take files, an edit's paste says why
/// in the same words a paste there would, and nothing waits.
#[gpui_kit::test]
fn a_picture_pasted_into_an_edit_where_files_cant_go_says_why(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let (you, sid) = (w.you().clone(), w.demo.server.clone());
    w.block(async {
        let ch = you.create_channel(&sid, "help", None, ChannelKind::Text, Visibility::Everyone).await.unwrap();
        you.edit_channel(&sid, &ch, ChannelEdit { forum: Some(true), ..Default::default() }).await.unwrap();
    });
    let app = w.app.clone();
    until(cx, "the app has the forum", |cx| cx.update(|_, cx| app.read(cx).tree.categories.iter().flat_map(|c| c.channels.iter()).any(|c| c.name == "help" && c.kind == "forum")));
    cx.update(|_, cx| app.update(cx, |a, cx| a.debug_select_channel("help", cx)));
    draw(cx);
    let took = cx.update(|_, cx| app.update(cx, |a, cx| a.paste_into_edit(Stage::Channel, &ClipboardItem::from(picture()), cx)));
    assert!(took);
    assert_eq!(notice(&w, cx).as_deref(), Some("Edits can only change text. Files go in a post here: start one with New Post."));
    assert!(staged(&w, cx, Stage::Channel).is_empty());
    // Text is the edit's.
    assert!(!cx.update(|_, cx| app.update(cx, |a, cx| a.paste_into_edit(Stage::Channel, &ClipboardItem::new_string("hi".into()), cx))));
}

/// Slowmode holds the send, not the files (guild_core::paste::upload_refusal):
/// Enter during the wait says how long, and the text and the staged files
/// stay where they were, in the channel's composer and a thread's. The
/// channel's took the files before it asked, so they were lost; the
/// thread's cleared both before core refused. Once the wait is over, Enter
/// sends them.
#[gpui_kit::test]
fn slowmode_holds_the_send_not_the_staged_files(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let (g, sid) = (group_of(&w, "general"), w.demo.server.clone());
    let (you, ada) = (w.you().clone(), w.demo.bots[0].clone());
    // The demo's server exempts its owner (who manages channels): slowmode
    // on #general, then the server handed to Ada, leaves us a member it
    // holds. Our post just before starts the wait.
    let (id, cid) = w.block(async {
        let root = you.send_text(&g, "picnic on the hill saturday?", None).await.unwrap();
        let id = you.create_thread(&MessageRef { group: g, author: you.me(), sent_at: root }, "Picnic").await.unwrap();
        let cid = you.manifest(&sid).unwrap().channels.iter().find(|c| c.group.id == g).unwrap().id.clone();
        you.edit_channel(&sid, &cid, ChannelEdit { slowmode: Some(30), ..Default::default() }).await.unwrap();
        you.transfer_ownership(&sid, &ada.me()).await.unwrap();
        (id, cid)
    });
    let app = w.app.clone();
    until(cx, "slowmode holds us", |cx| {
        cx.update(|_, cx| {
            let a = app.read(cx);
            a.current_channel().is_some_and(|c| !c.slowmode_exempt && c.can_send && a.slowmode_left(c) > 0)
        })
    });
    let held = |w: &World, cx: &mut VisualTestContext| notice(w, cx).is_some_and(|n| n.starts_with("Slowmode is on"));

    // The channel's composer.
    focus_composer(&w, cx);
    paste(cx, ClipboardItem::from(picture()));
    let waiting = staged(&w, cx, Stage::Channel);
    assert_eq!(waiting.len(), 1);
    cx.simulate_input("the hill at noon");
    cx.simulate_keystrokes("enter");
    draw(cx);
    assert!(held(&w, cx), "{:?}", notice(&w, cx));
    assert_eq!(staged(&w, cx, Stage::Channel), waiting, "the picture still waits");
    assert_eq!(typed(&w, cx, Stage::Channel), "the hill at noon");
    card_above_composer(cx, Stage::Channel, 0);

    // A thread's, in the same channel: the same.
    cx.update(|_, cx| app.update(cx, |a, cx| a.debug_clear_notice(cx)));
    let tid = id.clone();
    cx.update(|window, cx| app.update(cx, |a, cx| a.open_thread(tid, window, cx)));
    draw(cx);
    paste(cx, ClipboardItem::from(picture()));
    let in_thread = staged(&w, cx, Stage::Thread);
    assert_eq!(in_thread.len(), 1);
    cx.simulate_input("bring the blanket");
    cx.simulate_keystrokes("enter");
    draw(cx);
    assert!(held(&w, cx), "{:?}", notice(&w, cx));
    assert_eq!(staged(&w, cx, Stage::Thread), in_thread);
    assert_eq!(typed(&w, cx, Stage::Thread), "bring the blanket");
    assert_eq!(staged(&w, cx, Stage::Channel), waiting, "the channel's are left alone");

    // Ada, the owner now, turns slowmode off: Enter takes them.
    w.block(async {
        for _ in 0..200 {
            if ada.edit_channel(&sid, &cid, ChannelEdit { slowmode: Some(0), ..Default::default() }).await.is_ok() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("Ada couldn't turn slowmode off");
    });
    until(cx, "slowmode off", |cx| cx.update(|_, cx| app.read(cx).current_channel().is_some_and(|c| c.slowmode == 0)));
    cx.update(|window, cx| app.update(cx, |a, cx| a.thread.as_ref().unwrap().composer.update(cx, |s, cx| s.focus(window, cx))));
    cx.simulate_keystrokes("enter");
    until(cx, "sent in the thread", |_| you.thread_messages(&sid, &id).iter().any(|m| m.is_me && m.body == "bring the blanket" && m.attachments.len() == 1 && m.sending.is_none()));
    assert!(staged(&w, cx, Stage::Thread).is_empty());
    focus_composer(&w, cx);
    cx.simulate_keystrokes("enter");
    until(cx, "sent in the channel", |_| you.messages(&g, 50, None).iter().any(|m| m.is_me && m.body == "the hill at noon" && m.attachments.len() == 1 && m.sending.is_none()));
    assert!(staged(&w, cx, Stage::Channel).is_empty());
}

/// Core's refusal doesn't depend on the picture, so it's asked before the
/// picture is read: where files can't go, a browser's Copy Image (its
/// address as text, the picture beside it on the Mac's pasteboard) says
/// why from the pasteboard's types alone, its picture never read, into an
/// edit too. Where files can go, the picture is read and waits.
#[gpui_kit::test]
fn a_paste_that_cant_go_never_reads_the_picture(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let (you, sid) = (w.you().clone(), w.demo.server.clone());
    let g = group_of(&w, "general");
    let sent_at = w.block(async {
        let ch = you.create_channel(&sid, "help", None, ChannelKind::Text, Visibility::Everyone).await.unwrap();
        you.edit_channel(&sid, &ch, ChannelEdit { forum: Some(true), ..Default::default() }).await.unwrap();
        you.send_text(&g, "deploying in 5 minutes", None).await.unwrap()
    });
    let app = w.app.clone();
    until(cx, "the app has the forum", |cx| cx.update(|_, cx| app.read(cx).tree.categories.iter().flat_map(|c| c.channels.iter()).any(|c| c.name == "help" && c.kind == "forum")));
    let reads = || TEST_PASTEBOARD_READS.with(|n| n.get());
    let address = || ClipboardItem::new_string(ADDRESS.into());

    // Allowed (#general): read, and it waits.
    TEST_PASTEBOARD.with(|p| *p.borrow_mut() = Some(picture()));
    let before = reads();
    assert!(cx.update(|_, cx| app.update(cx, |a, cx| a.paste_from_clipboard(Stage::Channel, &address(), cx))));
    assert_eq!(reads(), before + 1);
    assert_eq!(staged(&w, cx, Stage::Channel).len(), 1);

    // Refused (the forum's own composer): said, not read.
    cx.update(|_, cx| app.update(cx, |a, cx| a.debug_select_channel("help", cx)));
    draw(cx);
    let before = reads();
    assert!(cx.update(|_, cx| app.update(cx, |a, cx| a.paste_from_clipboard(Stage::Channel, &address(), cx))), "not pasted as its address");
    assert_eq!(notice(&w, cx).as_deref(), Some("Files go in a post here: start one with New Post."));
    assert_eq!(reads(), before, "the picture wasn't read");
    assert!(staged(&w, cx, Stage::Channel).is_empty());
    // No picture beside the address: it's text, pasted as text.
    TEST_PASTEBOARD.with(|p| p.borrow_mut().take());
    assert!(!cx.update(|_, cx| app.update(cx, |a, cx| a.paste_from_clipboard(Stage::Channel, &address(), cx))));

    // Into an edit over a composer that can't take files: an edit's words.
    TEST_PASTEBOARD.with(|p| *p.borrow_mut() = Some(picture()));
    cx.update(|_, cx| app.update(cx, |a, cx| a.debug_clear_notice(cx)));
    let before = reads();
    assert!(cx.update(|_, cx| app.update(cx, |a, cx| a.paste_from_clipboard_into_edit(Stage::Channel, &address(), cx))));
    assert_eq!(notice(&w, cx).as_deref(), Some("Edits can only change text. Files go in a post here: start one with New Post."));
    assert_eq!(reads(), before);

    // Back in #general, an edit's paste reads it and it waits below, after
    // the one that waited there all along (app/drafts.rs).
    cx.update(|_, cx| app.update(cx, |a, cx| a.debug_select_channel("general", cx)));
    until(cx, "the app shows ours", |cx| cx.update(|_, cx| app.read(cx).messages.iter().any(|m| m.sent_at == sent_at)));
    start_edit(&w, cx, g, sent_at, "deploying in 5 minutes");
    let before = reads();
    assert!(cx.update(|_, cx| app.update(cx, |a, cx| a.paste_from_clipboard_into_edit(Stage::Channel, &address(), cx))));
    assert_eq!(reads(), before + 1);
    assert_eq!(notice(&w, cx).as_deref(), Some("Edits can only change text. The picture is waiting below to send as a new message."));
    assert_eq!(staged(&w, cx, Stage::Channel).len(), 2);
}
