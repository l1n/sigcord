//! Notification profiles on the demo, in a headless window: one made,
//! filled and given its hours, one turned on from our own menu, and a
//! group's ring it holds back.

use super::*;
use guild_core::calls::{CallEvent, RingUpdate};
// gpui's glob exports its own `test`; the `#[test]` its macro writes must be
// Rust's.
use core::prelude::v1::test;

struct World {
    _runtime: tokio::runtime::Runtime,
    _demo: guild_core::demo::Demo,
    app: Entity<GuildApp>,
}

impl World {
    fn client(&self, cx: &mut VisualTestContext) -> Client {
        cx.update(|_, cx| self.app.read(cx).client.clone())
    }

    fn page(&self, name: &str, cx: &mut VisualTestContext) -> Page {
        let c = self.client(cx);
        let id = c.notify_profiles(false).rows.into_iter().find(|r| r.name == name).unwrap_or_else(|| panic!("{name} is one")).id;
        c.notify_profile(&id, false).unwrap()
    }

    /// The one that's on.
    fn on(&self, cx: &mut VisualTestContext) -> Option<String> {
        self.client(cx).notify_profile_on(false).map(|s| s.name)
    }
}

fn open(cx: &mut TestAppContext) -> (World, &mut VisualTestContext) {
    cx.executor().allow_parking();
    cx.update(gpui_kit::init);
    cx.update(crate::forms::init);
    cx.update(|cx| crate::appearance::init(None, cx));
    notify::disable_system_notifications();
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().worker_threads(2).build().unwrap();
    let demo = runtime.block_on(guild_core::demo::start(None, false)).unwrap();
    let client = demo.you.clone();
    let rt = crate::bridge::Rt::new(runtime.handle().clone());
    let mut app = None;
    let window = cx.open_window(size(px(1320.), px(1000.)), |window, cx| {
        let view = cx.new(|cx| GuildApp::new(client, rt, CallSetup::default(), window, cx));
        app = Some(view.clone());
        gpui_kit::base::Root::new(view, window, cx)
    });
    let cx = VisualTestContext::from_window(window.into(), cx).into_mut();
    let w = World { _runtime: runtime, _demo: demo, app: app.unwrap() };
    draw(cx);
    (w, cx)
}

fn draw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    // What a render changed (a list's height, a dialog's) shows in the next.
    for _ in 0..2 {
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
    }
}

fn drawn(cx: &mut VisualTestContext, selector: &str) -> bool {
    cx.debug_bounds(Box::leak(selector.to_string().into_boxed_str())).is_some()
}

fn click(cx: &mut VisualTestContext, selector: &str) {
    let at = cx.debug_bounds(Box::leak(selector.to_string().into_boxed_str())).unwrap_or_else(|| panic!("{selector} is drawn")).center();
    cx.simulate_click(at, Modifiers::default());
    draw(cx);
}

/// Work, with Book Club let through.
fn work(w: &World, cx: &mut VisualTestContext) -> String {
    let c = w.client(cx);
    let id = c.change_notify_profile(&Op::Look { id: None, name: "Work".into(), emoji: "💪".into(), color: None }).unwrap().unwrap();
    let op = c.notify_profile_places(&id, "book club")[0].op.clone().unwrap();
    c.change_notify_profile(&op).unwrap();
    draw(cx);
    id
}

#[gpui_kit::test]
fn one_is_made_filled_and_given_its_hours(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    click(cx, "user-panel");
    click(cx, "notify-profiles");
    click(cx, "profile-new");
    assert!(!drawn(cx, "notify-profiles"), "the menu made way for the box");
    // No name: core says why, and the box stays.
    cx.simulate_input(" ");
    cx.simulate_keystrokes("enter");
    draw(cx);
    assert!(drawn(cx, "profile-name-error"));
    click(cx, "profile-suggested-Work");
    cx.simulate_keystrokes("enter");
    draw(cx);
    let v = w.page("Work", cx);
    assert_eq!((v.row.emoji.as_str(), v.row.on, v.allowed.len()), ("💪", false, 0));

    // On to its page: who's allowed.
    click(cx, "profile-allow");
    cx.simulate_input("book club");
    draw(cx);
    click(cx, "place-Book Club");
    assert_eq!(w.page("Work", cx).allowed[0].place.name, "Book Club");
    click(cx, "profile-picked");
    assert!(drawn(cx, "allowed-Book Club"));
    let calls = v.calls.on;
    click(cx, "profile-calls");
    assert_eq!(w.page("Work", cx).calls.on, !calls);

    // Its days and hours, typed.
    assert!(!drawn(cx, "profile-day-S"), "no schedule yet");
    click(cx, "profile-automatic");
    let before = w.page("Work", cx).times;
    assert!(before.schedule.on);
    let first = &before.days[0];
    click(cx, &format!("profile-day-{}", first.label));
    let v = w.page("Work", cx).times;
    assert_ne!(v.schedule.days, before.schedule.days);
    let id = w.page("Work", cx).row.id;
    cx.update(|window, cx| {
        window.close_dialog(cx);
        let page = w.app.update(cx, |a, cx| a.open_profile(&id, window, cx)).unwrap();
        page.update(cx, |p, cx| {
            p.set_time(false, "not a time", cx);
            p.set_time(true, "18:30", cx);
        });
    });
    draw(cx);
    let v = w.page("Work", cx).times;
    assert_eq!((v.start.minute, v.end.minute), (before.start.minute, 18 * 60 + 30), "and one that's not a time changes nothing");

    // And away again, asked first.
    click(cx, "allowed-Book Club");
    assert_eq!(w.page("Work", cx).allowed.len(), 1, "only its own button takes one out");
    click(cx, "remove-Book Club");
    assert!(w.page("Work", cx).allowed.is_empty());
    click(cx, "profile-delete");
    click(cx, "ask-ok");
    assert!(w.client(cx).notify_profiles(false).rows.iter().all(|r| r.name != "Work"));
}

#[gpui_kit::test]
fn our_menu_turns_one_on_and_a_sign_says_so(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    work(&w, cx);
    assert!(!drawn(cx, "profile-sign"));
    click(cx, "user-panel");
    click(cx, "notify-profiles");
    click(cx, "profile-Work");
    assert_eq!(w.on(cx).as_deref(), Some("Work"));
    assert!(drawn(cx, "profile-sign"));
    // The other one, for an hour: Work gives way.
    click(cx, "profile-times-Sleep");
    click(cx, "profile-for-0");
    assert_eq!(w.on(cx).as_deref(), Some("Sleep"));
    assert!(!drawn(cx, "profile-for-0"), "its times closed again");
    // A press on the sign goes to where it's turned off.
    cx.simulate_keystrokes("escape");
    cx.update(|_, cx| w.app.update(cx, |a, cx| {
        a.faces.menu = false;
        cx.notify();
    }));
    draw(cx);
    click(cx, "profile-sign");
    click(cx, "profile-Sleep");
    assert_eq!(w.on(cx), None);
    assert!(!drawn(cx, "profile-sign"));
}

#[gpui_kit::test]
fn signals_own_is_shown_and_not_changed(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let id = w.page("Sleep", cx).row.id;
    cx.update(|window, cx| w.app.update(cx, |a, cx| a.open_profile(&id, window, cx).map(drop)));
    draw(cx);
    assert!(drawn(cx, "allowed-Family"));
    for no in ["profile-edit", "profile-allow", "profile-delete", "remove-Family"] {
        assert!(!drawn(cx, no), "{no}");
    }
    let before = w.page("Sleep", cx);
    click(cx, "allowed-Family");
    click(cx, "profile-calls");
    let after = w.page("Sleep", cx);
    assert_eq!((after.allowed.len(), after.calls.on), (before.allowed.len(), before.calls.on));
    // But it can be turned on here.
    click(cx, "profile-on");
    assert_eq!(w.on(cx).as_deref(), Some("Sleep"));
}

#[gpui_kit::test]
fn a_ring_it_holds_back_never_shows(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let id = work(&w, cx);
    let c = w.client(cx);
    if c.notify_profile(&id, false).unwrap().calls.on {
        c.change_notify_profile(&Op::Calls { id: id.clone(), on: false }).unwrap();
    }
    c.change_notify_profile(&Op::On { id: id.clone(), how: guild_core::notify_profiles::How::Open }).unwrap();
    let from = w._demo.bots[0].me();
    let mut ring = |name: &str, n: i64| {
        let group = group_id(c.notify_profile_places(&id, name)[0].place.group.as_ref().expect("a chat")).unwrap();
        let ev = CallEvent::GroupRing { group, ring: n, from: from.clone(), update: RingUpdate::Requested };
        cx.update(|_, cx| {
            w.app.update(cx, |a, cx| {
                a.group_event(&ev, cx);
                a.call.state.rings.iter().any(|r| r.group == group)
            })
        })
    };
    assert!(!ring("Family", 1), "Family isn't let through");
    assert!(ring("Book Club", 2), "Book Club is");
}
