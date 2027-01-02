//! Scheduling on the demo, in a headless window: a right-click on the send
//! button has times, what's written goes to the schedule and comes back if
//! it's refused, and the list over the composer sends, puts off, edits and
//! deletes.

use super::*;
// gpui's glob exports its own `test`; the `#[test]` its macro writes must be
// Rust's.
use core::prelude::v1::test;

const HOUR: u64 = 3_600_000;

struct World {
    _runtime: tokio::runtime::Runtime,
    demo: guild_core::demo::Demo,
    app: Entity<GuildApp>,
}

/// The app as `who` of the demo, in #general.
fn open_as(cx: &mut TestAppContext, who: fn(&guild_core::demo::Demo) -> Client) -> (World, &mut VisualTestContext) {
    cx.executor().allow_parking();
    cx.update(gpui_kit::init);
    // Enter leaves a dialog be, as in the app: else it closes the one on top.
    cx.update(crate::forms::init);
    cx.update(|cx| crate::appearance::init(None, cx));
    notify::disable_system_notifications();
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().worker_threads(2).build().unwrap();
    let demo = runtime.block_on(guild_core::demo::start(None, false)).unwrap();
    let (client, rt) = (who(&demo), crate::bridge::Rt::new(runtime.handle().clone()));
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
        app.update(cx, |a, cx| {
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
    let start = Instant::now();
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

fn bounds(cx: &mut VisualTestContext, selector: &str) -> Option<Bounds<Pixels>> {
    cx.debug_bounds(Box::leak(selector.to_string().into_boxed_str()))
}

fn press(cx: &mut VisualTestContext, selector: &str, button: MouseButton) {
    let at = bounds(cx, selector).unwrap_or_else(|| panic!("{selector} is drawn")).center();
    cx.simulate_event(MouseMoveEvent { position: at, modifiers: Modifiers::default(), pressed_button: None });
    cx.simulate_event(MouseDownEvent { position: at, modifiers: Modifiers::default(), button, click_count: 1, first_mouse: false });
    cx.simulate_event(MouseUpEvent { position: at, modifiers: Modifiers::default(), button, click_count: 1 });
    draw(cx);
}

fn click(cx: &mut VisualTestContext, selector: &str) {
    press(cx, selector, MouseButton::Left)
}

/// What's waiting in the open chat: its texts and times. Core has it a moment
/// before the bar shows it, so what presses the bar waits for that.
fn waiting(w: &World, cx: &mut VisualTestContext) -> Vec<(u64, String, u64)> {
    let app = w.app.clone();
    cx.update(|_, cx| {
        let a = app.read(cx);
        a.client.scheduled(a.selected_gid().as_ref(), None).items.iter().map(|v| (v.id, v.source.clone(), v.due)).collect()
    })
}

fn typed(w: &World, cx: &mut VisualTestContext) -> String {
    let app = w.app.clone();
    cx.update(|_, cx| app.read(cx).composer.read(cx).value().to_string())
}

fn type_in(w: &World, cx: &mut VisualTestContext, text: &str) {
    let app = w.app.clone();
    cx.update(|window, cx| app.update(cx, |a, cx| a.composer.update(cx, |s, cx| s.focus(window, cx))));
    draw(cx);
    cx.simulate_input(text);
    draw(cx);
}

#[gpui_kit::test]
fn a_right_click_on_send_schedules(cx: &mut TestAppContext) {
    let (w, cx) = open_as(cx, |d| d.you.clone());
    assert!(bounds(cx, "send").is_none() && bounds(cx, "voice-mic").is_some(), "nothing to send: the microphone");
    type_in(&w, cx, "good morning");
    assert!(bounds(cx, "send").is_some() && bounds(cx, "voice-mic").is_none(), "the send button in its place");

    press(cx, "send", MouseButton::Right);
    let first = offers()[0].clone();
    click(cx, &format!("menu-item-{}", first.label));
    until(cx, "it waits", |cx| bounds(cx, "scheduled-bar").is_some());
    let one = waiting(&w, cx);
    assert_eq!((one.len(), one[0].1.as_str(), one[0].2), (1, "good morning", first.at));
    assert_eq!(typed(&w, cx), "", "out of the box");
    assert!(bounds(cx, "scheduled-bar").is_some() && bounds(cx, "send").is_none());

    // From the list: sent now, as any message, and the line goes.
    click(cx, "scheduled-bar");
    click(cx, &format!("scheduled-SendNow-{}", one[0].0));
    until(cx, "sent", |cx| {
        let app = w.app.clone();
        cx.update(|_, cx| app.read(cx).messages.last().is_some_and(|m| m.is_me && m.body == "good morning"))
    });
    assert!(waiting(&w, cx).is_empty());
    until(cx, "no line", |cx| bounds(cx, "scheduled-bar").is_none());
}

/// A right-click while "Send Message" is about to come up under the
/// pointer: it stays away from the menu, whose last row it covered.
#[gpui_kit::test]
fn no_tooltip_over_the_menu(cx: &mut TestAppContext) {
    let (w, cx) = open_as(cx, |d| d.you.clone());
    type_in(&w, cx, "later");
    let send = bounds(cx, "send").unwrap().center();
    let wait = |cx: &mut VisualTestContext| {
        cx.executor().advance_clock(Duration::from_secs(2));
        draw(cx);
    };
    cx.simulate_mouse_move(send, None, Modifiers::default());
    wait(cx);
    assert!(bounds(cx, "tip").is_some(), "left there, it comes");
    cx.simulate_mouse_move(point(px(600.), px(300.)), None, Modifiers::default());
    wait(cx);
    assert!(bounds(cx, "tip").is_none());
    cx.simulate_mouse_move(send, None, Modifiers::default());
    press(cx, "send", MouseButton::Right);
    wait(cx);
    assert!(bounds(cx, &format!("menu-item-{}", sched::PICK)).is_some());
    assert!(bounds(cx, "tip").is_none(), "over the menu");
}

#[gpui_kit::test]
fn the_time_can_be_picked_and_changed(cx: &mut TestAppContext) {
    let (w, cx) = open_as(cx, |d| d.you.clone());
    type_in(&w, cx, "later");
    press(cx, "send", MouseButton::Right);
    click(cx, &format!("menu-item-{}", sched::PICK));
    // Its time is on the person's clock, as the line under it is.
    cx.simulate_keystrokes("secondary-a secondary-c");
    let shown = cx.read_from_clipboard().and_then(|c| c.text()).expect("the time");
    assert!(events::parse_time(&shown).is_some(), "{shown}");
    assert_eq!(shown.contains('M'), !crate::local_time::clock24(), "{shown}");
    // Nothing selected: a pretend Enter also types its line break.
    cx.simulate_keystrokes("end");
    // It opens on the next five minutes, and Enter in the time takes it.
    let soon = sched::first_pick(notify::now_ms());
    cx.simulate_keystrokes("enter");
    until(cx, "it waits", |cx| bounds(cx, "scheduled-bar").is_some());
    let (id, _, due) = waiting(&w, cx).remove(0);
    assert!(due >= soon - 300_000 && due <= soon + 300_000, "{due} by {soon}");

    // Reschedule, to a day later. Held meanwhile; closed without a change,
    // it goes as it was.
    click(cx, "scheduled-bar");
    click(cx, &format!("scheduled-Reschedule-{id}"));
    assert!(bounds(cx, "schedule-when").is_some());
    cx.simulate_keystrokes("escape");
    until(cx, "the picker closed", |cx| bounds(cx, "schedule-when").is_none());
    assert_eq!(waiting(&w, cx)[0].2, due);
    click(cx, &format!("scheduled-Reschedule-{id}"));
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("25:00");
    draw(cx);
    cx.simulate_keystrokes("enter");
    draw(cx);
    assert!(bounds(cx, "schedule-when").is_some(), "not a time: it stays open");
    assert_eq!(waiting(&w, cx)[0].2, due);
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("23:59");
    draw(cx);
    cx.simulate_keystrokes("enter");
    draw(cx);
    let off = crate::local_time::offset_at(due);
    let to = waiting(&w, cx)[0].2;
    assert_eq!((events::date_str(to, off), events::time_str(to, off)), (events::date_str(due, off), events::time_str((23 * 60 + 59) * 60_000, 0)));
}

#[gpui_kit::test]
fn an_edit_whose_time_came_says_so(cx: &mut TestAppContext) {
    let (w, cx) = open_as(cx, |d| d.you.clone());
    let app = w.app.clone();
    cx.update(|window, cx| app.update(cx, |a, cx| a.debug_schedule("helo", notify::now_ms() + HOUR, window, cx)));
    until(cx, "it waits", |cx| bounds(cx, "scheduled-bar").is_some());
    let id = waiting(&w, cx)[0].0;
    click(cx, "scheduled-bar");
    click(cx, &format!("scheduled-Edit-{id}"));
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("hello");
    draw(cx);
    // Its time comes while it's open: it doesn't go.
    w.demo.you.debug_scheduled_due(id, notify::now_ms() - 1_000).unwrap();
    w.demo.you.go_due();
    draw(cx);
    assert_eq!(waiting(&w, cx)[0].1, "helo");
    cx.simulate_keystrokes("enter");
    draw(cx);
    assert_eq!(waiting(&w, cx)[0].1, "hello");
    let said = |cx: &mut VisualTestContext| cx.update(|_, cx| app.read(cx).schedules.said.clone());
    assert_eq!(said(cx).as_deref(), Some(sched::PASSED_MEANWHILE.text()));
    assert!(bounds(cx, "scheduled-said").is_some(), "by where it can be sent");
    // Closed without saving, the same: put off, and its time comes again.
    until(cx, "the box closed", |cx| bounds(cx, "scheduled-editing").is_none());
    assert!(bounds(cx, "scheduled-missed").is_some());
    w.demo.you.reschedule(id, notify::now_ms() + HOUR).unwrap();
    // The row is a line shorter, and its buttons higher.
    until(cx, "put off", |cx| bounds(cx, "scheduled-missed").is_none());
    click(cx, &format!("scheduled-Edit-{id}"));
    assert_eq!(said(cx), None);
    w.demo.you.debug_scheduled_due(id, notify::now_ms() - 1_000).unwrap();
    cx.simulate_keystrokes("escape");
    until(cx, "told", |cx| said(cx).as_deref() == Some(sched::PASSED_MEANWHILE.text()));
    until(cx, "the box closed again", |cx| bounds(cx, "scheduled-editing").is_none());

    // Deleted, after the question.
    click(cx, &format!("scheduled-Delete-{id}"));
    assert_eq!(waiting(&w, cx).len(), 1, "asks first");
    click(cx, "ask-ok");
    draw(cx);
    assert!(waiting(&w, cx).is_empty());
}

/// The box one is edited in suggests people and emoji as the composer
/// does: those of the chat it's for, whichever is open.
#[gpui_kit::test]
fn an_edit_has_the_composers_lists(cx: &mut TestAppContext) {
    let (w, cx) = open_as(cx, |d| d.you.clone());
    let app = w.app.clone();
    cx.update(|window, cx| app.update(cx, |a, cx| a.debug_schedule("see you", notify::now_ms() + HOUR, window, cx)));
    until(cx, "it waits", |cx| !waiting(&w, cx).is_empty());
    let id = waiting(&w, cx)[0].0;
    // From Home, which lists every chat's.
    cx.update(|window, cx| {
        app.update(cx, |a, cx| {
            let general = a.selected_gid();
            a.select_server(HOME.into(), cx);
            assert_ne!(a.selected_gid(), general);
            a.open_scheduled_list(Where(None), window, cx);
        })
    });
    draw(cx);
    click(cx, &format!("scheduled-Edit-{id}"));
    let asking = |cx: &mut VisualTestContext| cx.update(|_, cx| app.read(cx).mention.is_some());
    let source = || w.demo.you.scheduled(None, None).items.into_iter().find(|v| v.id == id).unwrap().source;
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("/s");
    draw(cx);
    assert!(cx.update(|_, cx| app.read(cx).slash.is_none()), "commands can't be scheduled");
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("bring cake @grac");
    draw(cx);
    assert!(asking(cx));
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert!(!asking(cx) && bounds(cx, "scheduled-editing").is_some(), "Escape closed the list alone");
    cx.simulate_input("e");
    draw(cx);
    assert!(asking(cx));
    cx.simulate_keystrokes("enter");
    draw(cx);
    assert_eq!(source(), "see you", "Enter picked them, and saved nothing");
    cx.simulate_input(":tada");
    draw(cx);
    cx.simulate_keystrokes("enter");
    draw(cx);
    cx.simulate_keystrokes("enter");
    until(cx, "saved", |_| source() != "see you");
    let grace = w.demo.bots[1].me();
    assert_eq!(source().trim_end(), format!("bring cake <@{}> 🎉", grace.0));
}

/// One that couldn't be read back is on Home until its list has been
/// opened and closed.
#[gpui_kit::test]
fn one_that_cant_be_read_is_on_home_until_seen(cx: &mut TestAppContext) {
    let (w, cx) = open_as(cx, |d| d.you.clone());
    let app = w.app.clone();
    cx.update(|_, cx| app.update(cx, |a, cx| a.select_server(HOME.into(), cx)));
    draw(cx);
    assert!(bounds(cx, "scheduled-home").is_none());
    w.demo.you.debug_unreadable(sched::Unreadable { title: "Ada".into(), ..Default::default() });
    until(cx, "Home's line", |cx| bounds(cx, "scheduled-home").is_some());
    click(cx, "scheduled-home");
    until(cx, "the list says so", |cx| bounds(cx, "scheduled-unreadable").is_some());
    assert_eq!(w.demo.you.scheduled(None, None).unreadable.len(), 1, "still there while it's read");
    cx.simulate_keystrokes("escape");
    until(cx, "seen", |cx| bounds(cx, "scheduled-home").is_none());
    assert!(w.demo.you.scheduled(None, None).unreadable.is_empty());
}

/// Refused (a command can't wait): what was typed comes back, with why.
#[gpui_kit::test]
fn a_refusal_gives_the_text_back(cx: &mut TestAppContext) {
    let (w, cx) = open_as(cx, |d| d.you.clone());
    let app = w.app.clone();
    cx.update(|window, cx| app.update(cx, |a, cx| a.debug_schedule("/shrug", notify::now_ms() + HOUR, window, cx)));
    until(cx, "refused", |cx| cx.update(|_, cx| app.read(cx).notice.is_some()));
    assert_eq!(typed(&w, cx), "/shrug");
    let said = cx.update(|_, cx| app.read(cx).notice.clone().map(|n| n.0));
    assert_eq!(said.as_deref(), Some(sched::NO_COMMANDS.text()));
    assert!(waiting(&w, cx).is_empty());
}
