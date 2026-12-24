//! Ctrl/⌘+Shift+L, the phone's shake on a computer: the debug log in a
//! dialog of its own, from wherever focus is, once, and never over another
//! dialog. The app on the demo world in a headless window (GPUI's test
//! platform); nothing is sent.

use super::super::*;
use gpui_kit::component::WindowExt as _;
// gpui's glob exports its own `test`; the `#[test]` its macro writes must be
// Rust's.
use core::prelude::v1::test;

struct World {
    _runtime: tokio::runtime::Runtime,
    _demo: guild_core::demo::Demo,
    app: Entity<GuildApp>,
}

/// The app on a fresh demo world, in #general.
fn open(cx: &mut TestAppContext) -> (World, &mut VisualTestContext) {
    // The client runs on tokio, whose threads wake the window's tasks.
    cx.executor().allow_parking();
    cx.update(gpui_kit::init);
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
    let w = World { _runtime: runtime, _demo: demo, app: app.unwrap() };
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

fn dialog(cx: &mut VisualTestContext) -> bool {
    cx.update(|window, cx| window.has_active_dialog(cx))
}

fn close(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.close_dialog(cx));
    draw(cx);
}

#[gpui_kit::test]
fn cmd_shift_l_opens_the_debug_log_once_from_anywhere(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    assert!(!dialog(cx));

    // Nothing focused.
    cx.simulate_keystrokes(super::DEBUG_LOG_KEY);
    draw(cx);
    assert!(dialog(cx), "the debug log opened");
    assert!(cx.debug_bounds("debug-log-tail").is_some(), "with its last lines");

    // Again while it's open: no second one, so one close leaves none.
    cx.simulate_keystrokes(super::DEBUG_LOG_KEY);
    draw(cx);
    close(cx);
    assert!(!dialog(cx), "it opened once");

    // Typing in the composer: the key is still ours, and nothing is typed.
    let app = w.app.clone();
    cx.update(|window, cx| app.update(cx, |a, cx| a.composer.update(cx, |s, cx| s.focus(window, cx))));
    draw(cx);
    cx.simulate_keystrokes(super::DEBUG_LOG_KEY);
    draw(cx);
    assert!(dialog(cx), "opened from the composer");
    assert_eq!(cx.update(|_, cx| app.read(cx).composer.read(cx).value().to_string()), "");
    close(cx);
}

#[gpui_kit::test]
fn not_over_another_dialog(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    // The shortcuts list (Ctrl/⌘+/) is a dialog: the key leaves it be.
    cx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-/" } else { "ctrl-/" });
    draw(cx);
    assert!(dialog(cx));
    cx.simulate_keystrokes(super::DEBUG_LOG_KEY);
    draw(cx);
    assert!(cx.debug_bounds("debug-log-tail").is_none(), "no debug log over it");
    // Help → Debug Log is the same: nothing over a dialog either.
    let app = w.app.clone();
    cx.update(|window, cx| app.update(cx, |a, cx| a.open_debug_log(window, cx)));
    draw(cx);
    assert!(cx.debug_bounds("debug-log-tail").is_none());
    close(cx);
    assert!(!dialog(cx), "only the shortcuts were open");

    // Then it opens.
    cx.update(|window, cx| app.update(cx, |a, cx| a.open_debug_log(window, cx)));
    draw(cx);
    assert!(cx.debug_bounds("debug-log-tail").is_some());
}
