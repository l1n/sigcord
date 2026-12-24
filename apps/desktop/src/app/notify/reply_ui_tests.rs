//! A reply typed in a chat's notification that core refuses, on the demo in
//! a headless window: why, in a notification under core's tag for it
//! (`notify_fold::reply_failed`, the phone's id), beside the chat's rather
//! than in its place, as every other notification's tag is core's. A click
//! opens the chat; its Mark as Read reads it.

use super::*;
// gpui's glob exports its own `test`; the `#[test]` its macro writes must be
// Rust's.
use core::prelude::v1::test;
use std::time::Duration;

struct World {
    _runtime: tokio::runtime::Runtime,
    demo: guild_core::demo::Demo,
    app: Entity<GuildApp>,
}

/// The app as Grace (who may read #announcements, not post there), in
/// #general, posting to the OS as from the app bundle.
fn open(cx: &mut TestAppContext) -> (World, &mut VisualTestContext) {
    cx.executor().allow_parking();
    cx.update(gpui_kit::init);
    cx.update(|cx| crate::appearance::init(None, cx));
    disable_system_notifications();
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().worker_threads(2).build().unwrap();
    let demo = runtime.block_on(guild_core::demo::start(None, false)).unwrap();
    let (client, rt) = (demo.bots[1].clone(), crate::bridge::Rt::new(runtime.handle().clone()));
    let mut app = None;
    let window = cx.open_window(size(px(1320.), px(840.)), |window, cx| {
        let view = cx.new(|cx| GuildApp::new(client, rt, CallSetup::default(), window, cx));
        app = Some(view.clone());
        gpui_kit::base::Root::new(view, window, cx)
    });
    let cx = VisualTestContext::from_window(window.into(), cx).into_mut();
    let w = World { _runtime: runtime, demo, app: app.unwrap() };
    let (app, sid) = (w.app.clone(), w.demo.server.0.clone());
    cx.update(|_, cx| {
        cx.set_app_identity("org.signalguilds.desktop", "sigcord");
        app.update(cx, |a, cx| {
            a.system_notify = true;
            a.select_server(sid, cx);
            a.debug_select_channel("general", cx);
        })
    });
    until(cx, "#general open", |cx| cx.update(|_, cx| app.read(cx).current_channel().is_some_and(|c| c.name == "general")));
    (w, cx)
}

fn draw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
}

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

fn up(cx: &mut VisualTestContext) -> Vec<SystemNotification> {
    cx.delivered_system_notifications()
}

fn respond(w: &World, cx: &mut VisualTestContext, tag: &str, action: Option<&'static str>) {
    let app = w.app.clone();
    let resp = SystemNotificationResponse { tag: tag.to_string().into(), action_id: action.map(Into::into) };
    cx.update(|window, cx| app.update(cx, |a, cx| a.notification_response(resp, window, cx)));
    draw(cx);
}

#[gpui_kit::test]
fn a_refused_reply_says_why_beside_its_chats_notification(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let app = w.app.clone();
    let ann = cx.update(|_, cx| app.read(cx).debug_group_b64("announcements")).expect("#announcements");
    // A post there, as core hands it over.
    let note = Notification { group: ann.clone(), server: Some(w.demo.server.0.clone()), title: "#announcements".into(), author: w.demo.you.me().0, author_name: "You".into(), body: "Movie night on Friday".into(), sent_at: 1, ..Default::default() };
    cx.update(|_, cx| app.update(cx, |a, cx| a.on_notifications(vec![note], cx)));
    until(cx, "the chat's notification", |cx| up(cx).iter().any(|n| *n.tag == *ann));

    // Grace types a reply in it; core refuses (announcements are the
    // admins').
    stash_typed(ann.clone(), "count me in".into());
    respond(&w, cx, &ann, Some(REPLY));
    let failed = format!("reply-failed:{ann}");
    until(cx, "the failed reply's notification", |cx| up(cx).iter().any(|n| *n.tag == *failed));
    let shown = up(cx);
    let f = shown.iter().find(|n| *n.tag == *failed).unwrap();
    assert_eq!(&*f.title, "Couldn’t send your reply");
    // Core's words, refused before anything went: it used to reach the
    // backend, whose own English ("not allowed: only admins can send to
    // this group") this said, and wait in the chat with a Retry that
    // could only fail again.
    assert_eq!(&*f.body, "Only admins can post in this announcement channel.");
    assert_eq!(f.actions.iter().map(|a| a.id.to_string()).collect::<Vec<_>>(), [MARK_READ], "no Reply that fails the same way");
    assert!(shown.iter().any(|n| *n.tag == *ann), "the chat's stays: it used to be replaced");
    let g = group_id(&ann).unwrap();
    assert!(!w.demo.bots[1].messages(&g, 20, None).iter().any(|m| m.body == "count me in"), "nothing waits in the chat");
    assert!(w.demo.bots[1].sending(&g).is_empty(), "nothing queued");

    // A click on it opens the chat, as the chat's does.
    respond(&w, cx, &failed, None);
    until(cx, "#announcements open", |cx| cx.update(|_, cx| app.read(cx).current_channel().is_some_and(|c| c.group == ann)));
    // Where the box would be, the same words (ChannelView::send_refusal,
    // the phone's hint too).
    assert!(cx.debug_bounds("composer-closed-Only admins can post in this announcement channel.").is_some(), "core's why in the composer's place");

    // Its Mark as Read reads the chat, and takes both down.
    respond(&w, cx, &failed, Some(MARK_READ));
    let down: Vec<String> = cx.dismissed_system_notifications().into_iter().map(|t| t.to_string()).collect();
    assert!(down.contains(&ann) && down.contains(&failed), "{down:?}");
}

/// The same through GPUI (the Mac's way for a build that posts no pictures):
/// read on another of Grace's devices, #general's goes. Its own message
/// brought it, and nothing here was pressed or opened.
#[gpui_kit::test]
fn a_chat_read_elsewhere_loses_its_notification(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let app = w.app.clone();
    let memes = cx.update(|_, cx| app.read(cx).debug_group_b64("memes")).expect("#memes");
    let g = group_id(&memes).unwrap();
    let ada = w.demo.bots[0].clone();
    let at = w._runtime.block_on(ada.send_text(&g, "one", None)).unwrap();
    until(cx, "#memes'", |cx| up(cx).iter().any(|n| *n.tag == *memes));
    w.demo.network.read_sync(&w.demo.bots[1].me(), &[(ada.me(), at)]);
    until(cx, "gone", |cx| !up(cx).iter().any(|n| *n.tag == *memes));
}

/// And in our own window, where the system shows none: the toast goes.
#[gpui_kit::test]
fn a_chat_read_elsewhere_loses_its_toast(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let app = w.app.clone();
    cx.update(|_, cx| app.update(cx, |a, _| a.system_notify = false));
    let memes = cx.update(|_, cx| app.read(cx).debug_group_b64("memes")).expect("#memes");
    let g = group_id(&memes).unwrap();
    let ada = w.demo.bots[0].clone();
    let toasts = |cx: &mut VisualTestContext| cx.update(|_, cx| app.read(cx).toasts.iter().filter(|(t, _)| t.tag == memes).map(|(t, _)| t.body.clone()).collect::<Vec<_>>());
    let one = w._runtime.block_on(ada.send_text(&g, "one", None)).unwrap();
    let two = w._runtime.block_on(ada.send_text(&g, "two", None)).unwrap();
    until(cx, "the toast", |cx| toasts(cx) == ["Ada: two (+1 more)"]);
    let grace = w.demo.bots[1].me();
    w.demo.network.read_sync(&grace, &[(ada.me(), one)]);
    until(cx, "what's left", |cx| toasts(cx) == ["Ada: two"]);
    w.demo.network.read_sync(&grace, &[(ada.me(), two)]);
    until(cx, "gone", |cx| toasts(cx).is_empty());
}
