//! The app with no calling engine, as on signal-cli or where RingRTC
//! didn't start, on the demo in a headless window: being called neither
//! crashes nor offers what can't work, and nothing offers to start a call.

use super::*;
// gpui's glob exports its own `test`; the `#[test]` its macro writes must be
// Rust's.
use core::prelude::v1::test;
use guild_core::backend::{Backend as _, CallSignal, CallUpdate, HangupKind, OutgoingMessage, RequestAnswer};
use guild_core::desktop_os::{DesktopOs, Feature};

struct World {
    runtime: tokio::runtime::Runtime,
    demo: guild_core::demo::Demo,
    app: Entity<GuildApp>,
}

fn open(cx: &mut TestAppContext) -> (World, &mut VisualTestContext) {
    cx.executor().allow_parking();
    cx.update(gpui_kit::init);
    cx.update(|cx| crate::appearance::init(None, cx));
    notify::disable_system_notifications();
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().worker_threads(2).build().unwrap();
    let demo = runtime.block_on(guild_core::demo::start(None, false)).unwrap();
    let (client, rt) = (demo.you.clone(), crate::bridge::Rt::new(runtime.handle().clone()));
    let mut app = None;
    let window = cx.open_window(size(px(1320.), px(840.)), |window, cx| {
        // As main.rs sets an account up whose engine didn't start.
        let setup = CallSetup { engine: None, capture: Capture::Real, ..Default::default() };
        let view = cx.new(|cx| GuildApp::new(client, rt, setup, window, cx));
        app = Some(view.clone());
        gpui_kit::base::Root::new(view, window, cx)
    });
    let cx = VisualTestContext::from_window(window.into(), cx).into_mut();
    cx.update(|window, _| window.activate_window());
    (World { runtime, demo, app: app.unwrap() }, cx)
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

fn read<T>(w: &World, cx: &mut VisualTestContext, f: impl FnOnce(&GuildApp) -> T) -> T {
    let app = w.app.clone();
    cx.update(|_, cx| f(app.read(cx)))
}

/// Open `channel`, once the app has heard of it.
fn show(w: &World, cx: &mut VisualTestContext, server: &str, channel: &str) {
    let app = w.app.clone();
    cx.update(|_, cx| app.update(cx, |a, cx| a.select_server(server.to_string(), cx)));
    until(cx, channel, |cx| {
        cx.update(|_, cx| {
            app.update(cx, |a, cx| {
                a.debug_select_channel(channel, cx);
                a.current_channel().is_some_and(|c| c.name == channel)
            })
        })
    });
}

/// Linus's 1:1 chat, open: he writes, and we take his message request (one
/// we haven't can't ring us).
fn linus(w: &World, cx: &mut VisualTestContext) {
    let (you, linus) = (&w.demo.you, &w.demo.vanilla);
    let (theirs, ours) = (guild_core::dm_group(&you.me()).unwrap(), guild_core::dm_group(&linus.me()).unwrap());
    w.runtime.block_on(linus.send(&theirs, OutgoingMessage { body: "got a minute?".into(), ..Default::default() })).unwrap();
    show(w, cx, guild_core::HOME, "Linus");
    w.runtime.block_on(you.answer_request(&ours, RequestAnswer::Accept)).unwrap();
    until(cx, "Linus's chat, accepted", |cx| read(w, cx, |a| a.current_channel().is_some_and(|c| c.can_call)));
}

/// Click the middle of what `selector` marks.
fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let b = cx.debug_bounds(selector).unwrap_or_else(|| panic!("no {selector} on screen"));
    cx.simulate_click(b.center(), Modifiers::default());
    draw(cx);
}

fn note(w: &World, cx: &mut VisualTestContext) -> Option<String> {
    read(w, cx, |a| a.call.note.as_ref().map(|(text, _)| text.clone()))
}

/// The state and "· … on your phone" of the newest call's line here.
fn line(w: &World, cx: &mut VisualTestContext) -> Option<(String, bool)> {
    let state = read(w, cx, |a| a.messages.iter().rev().find_map(|m| m.call.as_ref()).map(|c| c.state.clone()))?;
    Some((state, cx.debug_bounds("call-elsewhere").is_some()))
}

/// Someone calls: everything Signal sends for it arrives (the offer, its
/// network paths, a group call's ring), with nothing here to take it. The
/// chat's line says it's ringing and where to answer; no card offers
/// Accept, nothing rings; and when they give up it's a missed call. The
/// app goes on.
#[gpui_kit::test]
fn a_call_that_cannot_be_taken_here(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    linus(&w, cx);
    let (me, linus) = (w.demo.you.me(), w.demo.vanilla.clone());
    let dm = guild_core::dm_group(&me).unwrap();
    let send = |signal: CallSignal| w.runtime.block_on(linus.send_call_signal(&me, None, signal)).unwrap();
    // The same call twice over: a caller who rings again within the minute
    // finds the app as it was.
    for id in [u64::MAX - 7, 78] {
        send(CallSignal::Offer { id, video: true, opaque: vec![1, 2, 3] });
        w.demo.network.call(&linus, &dm, guild_core::now_ms(), id, CallUpdate::Ringing { video: true });
        send(CallSignal::Ice { id, candidates: vec![vec![4], vec![5]] });
        send(CallSignal::Opaque { data: vec![6; 64], urgent: true });
        until(cx, "the ringing line", |cx| line(&w, cx) == Some(("ringing".into(), true)));
        assert!(read(&w, cx, |a| a.call.state.card().is_none() && a.call.rang.is_none() && !a.in_any_call()), "nothing to answer it with");

        send(CallSignal::Hangup { id, kind: HangupKind::Normal, device: 0 });
        w.demo.network.call(&linus, &dm, guild_core::now_ms(), id, CallUpdate::Ended { accepted: false });
        until(cx, "the missed line", |cx| line(&w, cx) == Some(("missed".into(), false)));
    }

    // It still works: a message from them shows.
    let hello = OutgoingMessage { body: "never mind, texting".into(), ..Default::default() };
    w.runtime.block_on(linus.send(&dm, hello)).unwrap();
    until(cx, "a message after the call", |cx| read(&w, cx, |a| a.messages.iter().any(|m| m.body == "never mind, texting")));
}

/// Where a call would start: a 1:1 chat's and a group chat's header, and a
/// voice channel, whose click would join it. Every build has calls, so
/// nothing says this one doesn't; Call links, all about calls, isn't
/// offered.
#[gpui_kit::test]
fn nothing_offers_a_call(cx: &mut TestAppContext) {
    let gap = DesktopOs::current().missing(Feature::Calls);
    assert_eq!(gap, None);
    let (w, cx) = open(cx);
    linus(&w, cx);
    for chat in ["Linus", "Family"] {
        show(&w, cx, guild_core::HOME, chat);
        draw(cx);
        assert!(cx.debug_bounds("calls-gap").is_none(), "{chat}");
        assert!(cx.debug_bounds("call-button-Start call").is_none(), "{chat} offers a call");
    }

    let server = w.demo.server.0.clone();
    show(&w, cx, &server, "general");
    click(cx, "chan-row-Lounge");
    assert_eq!(note(&w, cx), gap);
    let opened = read(&w, cx, |a| a.current_channel().map(|c| c.name.clone()));
    assert_eq!(opened.as_deref(), Some("general"));
    let app = w.app.clone();
    let links = cx.update(|window, cx| app.update(cx, |a, cx| a.open_call_links(window, cx).is_some()));
    assert!(!links && !read(&w, cx, |a| a.in_any_call()));
}
