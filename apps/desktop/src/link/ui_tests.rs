//! The link window (main.rs opens it at 560 by 720).

use super::{LinkState, LinkView, Stop};
use gpui_kit::{px, size, Bounds, Entity, Pixels, Modifiers, TestAppContext, VisualTestContext};

/// As long as a real one: a fresh id and a public key.
const CODE: &str = "sgnl://linkdevice?uuid=0123456789abcdef0123456789abcdef&pub_key=BQAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA&capabilities=backup5%2Cbackup4";

/// The window as it opens, showing a code.
pub(super) fn open(cx: &mut TestAppContext) -> (Entity<LinkView>, &mut VisualTestContext) {
    cx.update(gpui_kit::init);
    let (view, cx) = cx.add_window_view(|_, _| LinkView::new("Link sigcord to Signal"));
    cx.simulate_resize(size(px(560.), px(720.)));
    view.update(cx, |v, cx| v.show_url(CODE.into(), cx));
    cx.run_until_parked();
    (view, cx)
}

/// `selector`'s bounds, all of it inside the window.
pub(super) fn inside(cx: &mut VisualTestContext, selector: &'static str) -> Bounds<Pixels> {
    let b = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is drawn"));
    assert!(b.top() >= px(0.) && b.bottom() <= px(720.) && b.left() >= px(0.) && b.right() <= px(560.), "{selector} is cut off: {b:?}");
    b
}

/// Before anyone links, it says whose app this isn't, and the code still
/// fits; once linked there's nothing left to decide.
#[gpui_kit::test]
fn says_it_isnt_signals_before_anyone_links(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    inside(cx, "link-title");
    let code = inside(cx, "link-code");
    assert!(inside(cx, "link-independent").top() >= code.bottom());
    view.update(cx, |v, cx| {
        v.state = LinkState::Finishing;
        cx.notify()
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("link-independent").is_none());
}

/// A store's build: the demo under the code, all of it still in the
/// window; pressing it asks for the demo, and there's nothing to press once
/// it's opening.
#[gpui_kit::test]
fn a_store_build_offers_the_demo(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    assert!(cx.debug_bounds("link-demo").is_none(), "ours only links");
    let pressed = std::rc::Rc::new(std::cell::Cell::new(0));
    let p = pressed.clone();
    view.update(cx, |v, cx| {
        v.offer_demo(std::rc::Rc::new(move |view, cx| {
            p.set(p.get() + 1);
            view.update(cx, |v, _| v.state = LinkState::OpeningDemo);
        }));
        cx.notify()
    });
    cx.run_until_parked();
    inside(cx, "link-title");
    let (code, demo) = (inside(cx, "link-code"), inside(cx, "link-demo"));
    assert!(demo.top() >= code.bottom());
    inside(cx, "link-independent");
    cx.simulate_click(gpui_kit::point(demo.center().x, demo.top() + px(8.)), Modifiers::default());
    cx.run_until_parked();
    assert_eq!(pressed.get(), 1);
    view.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert!(cx.debug_bounds("link-demo").is_none());
}

/// Zoomed in on a small screen the window is lower than the page: a wheel
/// brings its ends.
#[gpui_kit::test]
fn a_low_window_scrolls(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    view.update(cx, |v, cx| {
        v.offer_demo(std::rc::Rc::new(|_, _| ()));
        cx.notify()
    });
    cx.simulate_resize(crate::zoom::LEAST);
    cx.run_until_parked();
    let shown = |cx: &mut VisualTestContext, what| cx.debug_bounds(what).is_some_and(|b| b.top() >= px(0.) && b.bottom() <= crate::zoom::LEAST.height);
    assert!(shown(cx, "link-title") && !shown(cx, "link-independent"), "from its top");
    let (position, delta) = (gpui_kit::point(px(250.), px(200.)), gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(-600.))));
    cx.simulate_event(gpui_kit::ScrollEvent { position, delta, ..Default::default() });
    cx.run_until_parked();
    assert!(shown(cx, "link-independent"), "to its bottom");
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
