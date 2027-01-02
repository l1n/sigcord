//! Words core decides for a thread's composer and a group chat's call
//! button (guild_core::thread_words::gate, stage_words::call_button), the
//! phone's too. The desktop wrote its own: "Start call" where the phone
//! said a tooltip, and an archived thread's box the phone didn't have.

use super::*;
use guild_core::{stage_words, thread_words};

/// What `debug_bounds` wants: a selector that lives as long as the test.
fn sel(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

#[gpui_kit::test]
fn a_threads_gate_says_cores_words(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let you = s.demo.you.clone();
    let sid = s.demo.server.clone();
    let app = s.app();
    let general = s.cx.read(|cx| app.read(cx).selected_gid()).expect("#general");
    s.runtime.block_on(you.send_text(&general, "who's up for a picnic?", None)).unwrap();
    s.until("our message", |a| a.debug_ref_containing("picnic").is_some());
    let root = s.cx.read(|cx| app.read(cx).debug_ref_containing("picnic")).unwrap();
    let id = s.runtime.block_on(you.create_thread(&root, "Saturday picnic")).unwrap();
    s.update(|a, w, cx| a.debug_open_thread(&id, w, cx));
    s.until("the thread", |a| a.thread.as_ref().is_some_and(|t| t.view.is_some()));
    // Open to replies: no gate.
    assert_eq!(thread_words::gate(false, None, false, true), None);
    let archived = thread_words::gate(true, None, false, true).expect("an archived thread's gate");
    let at = sel(format!("thread-gate-{}", archived.text));
    assert!(s.vcx().debug_bounds(at).is_none());

    // Archived: core's words in the box's place, Unarchive ours to press.
    s.runtime.block_on(you.edit_thread(&sid, &id, None, Some(true))).unwrap();
    s.until("archived", |a| a.thread.as_ref().and_then(|t| t.view.as_ref()).is_some_and(|v| v.archived));
    s.draw();
    assert!(s.vcx().debug_bounds(at).is_some(), "core's gate, as on the phone");
    assert_eq!(archived.action.map(|a| a.label).as_deref(), Some("Unarchive"));
}

#[gpui_kit::test]
fn a_group_chats_call_button_says_cores_words(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::PlainGroup);
    s.draw();
    // Nobody in its call: start one, in core's words (Discord's casing).
    let b = stage_words::call_button("group", "Family", false, 0, false);
    assert_eq!((b.label.as_str(), b.action), ("Start Call", "start"));
    assert!(s.vcx().debug_bounds(sel(format!("call-button-{}", b.label))).is_some(), "core's label");
    assert!(s.vcx().debug_bounds("call-button-Start call").is_none(), "not the desktop's own");
}

/// Its admin ends it while it's open: core's line takes the box's place,
/// and there's no call to start.
#[gpui_kit::test]
fn an_ended_groups_chat_is_closed(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::PlainGroup);
    s.draw();
    let call = sel(format!("call-button-{}", stage_words::call_button("group", "Family", false, 0, false).label));
    let closed = sel(format!("composer-closed-{}", guild_core::ClientError::GroupEnded { server: false }.user_text(0)));
    assert!(s.vcx().debug_bounds(call).is_some());
    assert!(s.vcx().debug_bounds(closed).is_none());

    let app = s.app();
    let family = s.cx.read(|cx| app.read(cx).selected_gid()).expect("the group");
    s.demo.network.end_group(&family);
    s.until("the end", |a| a.current_channel().is_some_and(|c| c.ended));
    s.draw();
    assert!(s.vcx().debug_bounds(closed).is_some(), "core's words, the phone's too");
    assert!(s.vcx().debug_bounds(call).is_none(), "nobody could join it");
}

/// The made-up network never says it's Signal, and its line fits: a
/// longer one is cut off at the user panel's buttons.
#[gpui_kit::test]
fn the_demos_own_line_fits_the_user_panel(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let line = s.demo.you.my_presence_view().line;
    assert_eq!(line, guild_core::presence::DEMO_LINE.text());
    let room = s.vcx().debug_bounds("self-line").expect("the line under our name").size.width;
    let words = s.vcx().update(|w, _| {
        let run = w.text_style().to_run(line.len());
        w.text_system().shape_line(line.into(), px(12.), &[run], None).width
    });
    assert!(words <= room + px(1.), "{words} of words in {room}");
}
