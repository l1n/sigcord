//! The link window: core's screens (guild_core::entry) drawn whole at the
//! size it opens (main.rs), each with its way on, and what comes while it
//! waits.

use super::{At, LinkView, Stop, SIZE};
use gpui_kit::{point, px, size, Bounds, Entity, Modifiers, Pixels, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext};
use guild_core::linking::{Code, Trouble, Waiting};
use std::cell::Cell;
use std::rc::Rc;

/// As long as a real one: a fresh id and a public key.
const CODE: &str = "sgnl://linkdevice?uuid=0123456789abcdef0123456789abcdef&pub_key=BQAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA&capabilities=backup5%2Cbackup4";

fn code() -> Waiting {
    Waiting::Code(Code { url: CODE.into(), until: guild_core::ids::now_ms() + 90_000 })
}

/// The window as it opens, showing a code.
fn open(cx: &mut TestAppContext) -> (Entity<LinkView>, &mut VisualTestContext) {
    cx.update(gpui_kit::init);
    let (view, cx) = cx.add_window_view(|_, _| LinkView::new(None));
    cx.simulate_resize(size(px(SIZE.0), px(SIZE.1)));
    view.update(cx, |v, cx| v.waiting(code(), cx));
    cx.run_until_parked();
    (view, cx)
}

/// `selector`'s bounds, all of it inside the window.
fn inside(cx: &mut VisualTestContext, selector: &'static str) -> Bounds<Pixels> {
    let b = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is drawn"));
    assert!(b.top() >= px(0.) && b.bottom() <= px(SIZE.1) && b.left() >= px(0.) && b.right() <= px(SIZE.0), "{selector} is cut off: {b:?}");
    b
}

fn press(cx: &mut VisualTestContext, selector: &'static str) {
    let b = inside(cx, selector);
    cx.simulate_click(b.center(), Modifiers::default());
    cx.run_until_parked();
}

/// Before anyone links it says whose app this isn't, and all of it fits:
/// the code, where to tap, the picture that moves, a store's demo.
#[gpui_kit::test]
fn the_first_window_fits_whole(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    for s in ["entry-title", "moving", "entry-steps", "link-code", "entry-link", "link-independent"] {
        inside(cx, s);
    }
    assert!(cx.debug_bounds("entry-other").is_none(), "ours only links");
    let pressed = Rc::new(Cell::new(0));
    let p = pressed.clone();
    view.update(cx, |v, cx| {
        v.offer_demo(Rc::new(move |view, cx| {
            p.set(p.get() + 1);
            view.update(cx, |v, cx| v.opening_demo(cx));
        }));
        cx.notify()
    });
    cx.run_until_parked();
    let (code, demo) = (inside(cx, "link-code"), inside(cx, "entry-other"));
    assert!(demo.top() >= code.bottom());
    assert!(inside(cx, "entry-steps").bottom() <= inside(cx, "link-independent").top());
    press(cx, "entry-other");
    assert_eq!(pressed.get(), 1);
    assert!(cx.debug_bounds("entry-other").is_none(), "nothing to press while it opens");
}

/// "Something else happened", then each answer, then back to the code.
#[gpui_kit::test]
fn every_trouble_has_a_way_on(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    for i in ["entry-choice-0", "entry-choice-1", "entry-choice-2", "entry-choice-3", "entry-choice-4"] {
        press(cx, "entry-link");
        press(cx, i);
        inside(cx, "entry-title");
        inside(cx, "entry-back");
        press(cx, "entry-main");
        view.update(cx, |v, _| assert_eq!(v.at, At::Window, "{i}"));
        view.update(cx, |v, cx| v.waiting(code(), cx));
        cx.run_until_parked();
        inside(cx, "link-code");
    }
}

/// Offline it says so and comes back by itself; read help isn't taken away.
#[gpui_kit::test]
fn offline_comes_and_goes(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let at = |view: &Entity<LinkView>, cx: &mut VisualTestContext| view.read_with(cx, |v, _| v.at);
    view.update(cx, |v, cx| v.waiting(Waiting::Offline, cx));
    assert_eq!(at(&view, cx), At::Offline);
    view.update(cx, |v, cx| v.waiting(code(), cx));
    assert_eq!(at(&view, cx), At::Window);
    view.update(cx, |v, cx| v.show(At::Help, cx));
    view.update(cx, |v, cx| v.waiting(Waiting::Offline, cx));
    assert_eq!(at(&view, cx), At::Help);
}

/// The phone said yes: hello, and in once the account is open.
#[gpui_kit::test]
fn hello_then_in(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    view.update(cx, |v, cx| v.linked(true, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("link-code").is_none());
    assert!(cx.debug_bounds("entry-back").is_none(), "there's no way back from linked");
    assert!(cx.debug_bounds("entry-main").is_none(), "not open yet");
    let entered = Rc::new(Cell::new(false));
    let e = entered.clone();
    view.update(cx, |v, cx| v.name("Robin".into(), cx));
    view.update(cx, |v, cx| v.ready(Box::new(move |_| e.set(true)), cx));
    cx.run_until_parked();
    press(cx, "entry-main");
    assert!(entered.get());
}

/// What Signal said no to is said, and a new code can be had.
#[gpui_kit::test]
fn a_stop_says_why(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    for (t, at) in [(Trouble::NoRoom, At::NoRoom), (Trouble::NoNumber, At::NoNumber), (Trouble::RanOut, At::RanOut), (Trouble::Full, At::Full), (Trouble::Other, At::Failed)] {
        view.update(cx, |v, cx| v.stopped(t, cx));
        cx.run_until_parked();
        view.read_with(cx, |v, _| assert_eq!(v.at, at));
        press(cx, "entry-main");
        view.read_with(cx, |v, _| assert_eq!(v.at, At::Window));
    }
}

/// Linked but not opened: tried again, on the way to the same hello, and
/// never with a code to link once more.
#[gpui_kit::test]
fn an_account_that_didnt_open_is_tried_again(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    view.update(cx, |v, cx| v.linked(false, cx));
    view.update(cx, |v, cx| v.stopped(Trouble::NotOpen, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("entry-back").is_none() && cx.debug_bounds("link-code").is_none());
    press(cx, "entry-main");
    view.read_with(cx, |v, _| assert_eq!((v.at, v.busy.is_some()), (At::Hello, true)));
}

/// Moving, it asks for its next frame itself; with Reduce Motion never.
#[gpui_kit::test]
fn the_picture_stands_still_when_asked(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    cx.run_until_parked();
    let waits = |view: &Entity<LinkView>, cx: &mut VisualTestContext| view.read_with(cx, |v, cx| v.moving.as_ref().unwrap().1.read(cx).is_waiting());
    let reduced = crate::app::burst::reduced_motion();
    assert_eq!(waits(&view, cx), !reduced);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    cx.executor().advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    assert!(!waits(&view, cx) || std::env::var_os("SIGNAL_GUILDS_REDUCE_MOTION").is_some());
}

/// The demo stops linking, but never once the phone has said yes: that
/// would leave this computer on its list, linked to nothing.
#[test]
fn linking_stops_until_the_phone_said_yes() {
    let rt = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
    let registered = guild_core::linking::Registered::default();
    let task = rt.spawn(std::future::pending::<()>());
    let stop = Stop::new(registered.clone(), task.abort_handle());
    registered.set();
    assert!(!stop.now());
    let task = rt.block_on(async { tokio::time::timeout(std::time::Duration::ZERO, task).await });
    assert!(task.is_err(), "still going");
    let task = rt.spawn(std::future::pending::<()>());
    assert!(Stop::new(Default::default(), task.abort_handle()).now());
    assert!(rt.block_on(task).unwrap_err().is_cancelled());
}

/// Zoomed in, or made as small as it goes: one column, nothing past its
/// sides, and a wheel brings the end of it. The other screens too.
#[gpui_kit::test]
fn the_smallest_window_has_it_all_in_reach(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    view.update(cx, |v, cx| {
        v.offer_demo(Rc::new(|_, _| ()));
        cx.notify()
    });
    let least = crate::zoom::LEAST;
    cx.simulate_resize(least);
    cx.run_until_parked();
    let wheel = |cx: &mut VisualTestContext, by: f32| {
        cx.simulate_event(ScrollEvent { position: point(px(250.), px(200.)), delta: ScrollDelta::Pixels(point(px(0.), px(by))), ..Default::default() });
        cx.run_until_parked();
    };
    let shown = |cx: &mut VisualTestContext, what: &'static str| {
        let b = cx.debug_bounds(what).unwrap_or_else(|| panic!("{what} is drawn"));
        assert!(b.left() >= px(0.) && b.right() <= least.width, "{what} runs off the side: {b:?}");
        b.top() >= px(0.) && b.bottom() <= least.height
    };
    assert!(shown(cx, "entry-title") && !shown(cx, "link-independent"), "from its top");
    let code = cx.debug_bounds("link-code").unwrap();
    assert!(code.bottom() <= cx.debug_bounds("entry-steps").unwrap().top());
    wheel(cx, 20. - f32::from(code.top()));
    assert!(shown(cx, "link-code"), "the whole code at once, for a camera");
    wheel(cx, -2000.);
    for what in ["entry-other", "entry-link", "link-independent"] {
        assert!(shown(cx, what), "{what}, at its end");
    }
    for at in [At::Help, At::Offline, At::Hello] {
        view.update(cx, |v, cx| v.show(at, cx));
        cx.run_until_parked();
        wheel(cx, 2000.);
        assert!(shown(cx, "entry-title"), "{at:?}");
    }
}
