//! A call that rings: its card is all in the window, in the middle, and its
//! buttons take a click where they're drawn. (Its wrapper had no width for a
//! while, so the card hung off the window's right edge, and Accept with it.)

use super::*;
use core::prelude::v1::test;
use guild_core::backend::Backend as _;
use guild_core::calls::Card;
use guild_core::ids::Aci;

/// A name no card is wide enough for.
const LONG: &str = "Wilhelmina Featherstonehaugh-Cholmondeley of the Upper Meadow Observatory";

/// The window as it opens, and the smallest there is.
fn sizes() -> [Size<Pixels>; 2] {
    [size(px(1320.), px(868.)), crate::zoom::LEAST]
}

/// Where a part of the card is, whole in the window and in the card.
fn at(s: &Sweep, part: &'static str, card: &'static str) -> Bounds<Pixels> {
    let mut cx = s.vcx();
    let (is, card) = (cx.debug_bounds(part).unwrap_or_else(|| panic!("no {part}")), cx.debug_bounds(card).expect("the card"));
    let window = Bounds { origin: point(px(0.), px(0.)), size: cx.update(|w, _| w.viewport_size()) };
    let inside = |of: &Bounds<Pixels>| is.left() >= of.left() && is.right() <= of.right() && is.top() >= of.top() && is.bottom() <= of.bottom();
    assert!(inside(&window) && inside(&card), "{part} at {is:?}, the card at {card:?}, the window {window:?}");
    assert!((card.center().x - window.center().x).abs() < px(1.), "{card:?} isn't in the middle of {window:?}");
    is
}

fn click(s: &Sweep, place: Bounds<Pixels>) {
    s.vcx().simulate_click(place.center(), Modifiers::default());
    s.draw();
}

/// Someone who calls us, with a name too long for the card.
fn long(s: &Sweep) -> Aci {
    let aci = s.demo.network.account(LONG).me();
    let (start, you) = (Instant::now(), &s.demo.you);
    while you.display_name(&aci) != LONG {
        assert!(start.elapsed() < crate::test_wait::WAIT, "their name never came: {}", you.display_name(&aci));
        std::thread::sleep(Duration::from_millis(10));
    }
    aci
}

fn direct(s: &Sweep, peer: &Aci) {
    {
        let _in = s.runtime.enter();
        s.calls.as_ref().expect("a window").ring(peer);
    }
    s.until("their call on top", |a| a.call.state.card() == Some(Card::Incoming));
}

#[gpui_kit::test]
fn a_ringing_call_is_all_in_the_window(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    let (grace, long) = (s.demo.bots[1].me(), long(&s));
    for window in sizes() {
        for peer in [&grace, &long] {
            doing(format!("ringing in {window:?} by {peer:?}"));
            s.open(Scene::General);
            s.vcx().simulate_resize(window);
            direct(&s, peer);
            at(&s, "incoming-call", "incoming-call");
            at(&s, "incoming-name", "incoming-call");
            at(&s, "call-decline", "incoming-call");
            let accept = at(&s, "call-accept", "incoming-call");
            click(&s, accept);
            s.until("answered", |a| a.debug_call_phase().as_deref() == Some("Connected") && a.call.state.card().is_none());
        }
        s.open(Scene::General);
        s.vcx().simulate_resize(window);
        direct(&s, &grace);
        let decline = at(&s, "call-decline", "incoming-call");
        click(&s, decline);
        s.until("declined", |a| a.call.state.direct.live.is_none() && a.call.state.card().is_none());
    }
    doing(String::new());
}

#[gpui_kit::test]
fn a_ringing_group_is_all_in_the_window(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    let (ada, long) = (s.demo.bots[0].me(), long(&s));
    s.open(Scene::PlainGroup);
    let family = s.update(|a, _, _| a.debug_group_of("Family")).expect("Family");
    for window in sizes() {
        for (from, join) in [(&ada, false), (&ada, true), (&long, false)] {
            doing(format!("a group ringing in {window:?} by {from:?}"));
            s.open(Scene::General);
            s.vcx().simulate_resize(window);
            {
                let _in = s.runtime.enter();
                s.calls.as_ref().expect("a window").ring_from(&family, from);
            }
            s.until("the group's ring on top", |a| a.call.state.card() == Some(Card::Ring));
            for part in ["group-ring", "group-ring-name", "group-ring-from"] {
                at(&s, part, "group-ring");
            }
            let (no, yes) = (at(&s, "group-ring-decline", "group-ring"), at(&s, "group-ring-join", "group-ring"));
            click(&s, if join { yes } else { no });
            s.until("the ring is over", |a| a.call.state.card().is_none());
            assert_eq!(s.update(|a, _, _| a.call.state.in_group(&family)), join);
        }
    }
    doing(String::new());
}
