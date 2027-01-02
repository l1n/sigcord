//! A member's right-click menu on the demo, in a headless window: its
//! timeout rows are core's `member_actions` as they are, the phone's
//! sheet's too. While someone is timed out, Remove Timeout and the lengths
//! to change it to; the lengths were hidden then, so a timeout couldn't
//! be changed here.

use super::*;
// gpui's glob exports its own `test`; the `#[test]` its macro writes must be
// Rust's.
use core::prelude::v1::test;
use gpui_kit::component::WindowExt as _;
use std::time::Duration;

struct World {
    runtime: tokio::runtime::Runtime,
    demo: guild_core::demo::Demo,
    app: Entity<GuildApp>,
}

/// The app on a fresh demo world, in #general, its members listed.
fn open(cx: &mut TestAppContext) -> (World, &mut VisualTestContext) {
    open_as(cx, |d| d.you.clone())
}

/// The same, as `who` of the demo (Ada, a bot, isn't a moderator).
fn open_as(cx: &mut TestAppContext, who: fn(&guild_core::demo::Demo) -> Client) -> (World, &mut VisualTestContext) {
    cx.executor().allow_parking();
    cx.update(gpui_kit::init);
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
    let w = World { runtime, demo, app: app.unwrap() };
    let (app, sid) = (w.app.clone(), w.demo.server.0.clone());
    cx.update(|_, cx| {
        app.update(cx, |a, cx| {
            a.select_server(sid, cx);
            a.debug_select_channel("general", cx);
        })
    });
    until(cx, "Grace in the member list", |cx| cx.update(|_, cx| app.read(cx).debug_member_aci("Grace").is_some()));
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

fn drawn(cx: &mut VisualTestContext, label: &str) -> bool {
    cx.debug_bounds(Box::leak(format!("menu-item-{label}").into_boxed_str())).is_some()
}

fn open_menu(w: &World, cx: &mut VisualTestContext) {
    let app = w.app.clone();
    cx.update(|_, cx| app.update(cx, |a, cx| a.debug_member_menu("Grace", cx)));
    draw(cx);
}

#[gpui_kit::test]
fn a_timed_out_members_menu_can_remove_or_change_it(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    open_menu(&w, cx);
    assert!(drawn(cx, "1 Hour"), "Grace can be timed out");
    assert!(!drawn(cx, "Remove Timeout"), "she isn't yet");

    let app = w.app.clone();
    let grace = cx.update(|_, cx| app.read(cx).debug_member_aci("Grace")).unwrap();
    let until_ms = notify::now_ms() + 3_600_000;
    w.runtime.block_on(w.demo.you.timeout_member(&w.demo.server, &grace, Some(until_ms))).unwrap();
    until(cx, "Grace timed out in the member list", |cx| {
        cx.update(|_, cx| app.read(cx).members.sections.iter().flat_map(|s| &s.members).any(|m| m.aci == grace.0 && m.timed_out_until.is_some()))
    });
    open_menu(&w, cx);
    assert!(drawn(cx, "Remove Timeout"));
    assert!(drawn(cx, "1 Hour"), "and the lengths, to change it to");
}

/// A send core refuses gives back what went with it: the text and the
/// reply bar (the reply closed for good before).
#[gpui_kit::test]
fn a_refused_send_gives_back_its_text_and_reply(cx: &mut TestAppContext) {
    let (w, cx) = open_as(cx, |d| d.bots[0].clone());
    w.runtime.block_on(w.demo.you.set_automod(&w.demo.server, vec!["spoilers".into()], Default::default())).unwrap();
    let ada = w.demo.bots[0].clone();
    until(cx, "Ada's copy of the filter", |_| ada.manifest(&w.demo.server).is_some_and(|m| !m.automod.words.is_empty()));
    let app = w.app.clone();
    until(cx, "#general's messages", |cx| cx.update(|_, cx| !app.read(cx).messages.is_empty()));
    let target = cx.update(|_, cx| {
        let m = app.read(cx).messages.last().cloned().unwrap();
        MessageRef { group: group_id(&m.group).unwrap(), author: Aci(m.author.clone()), sent_at: m.sent_at }
    });
    cx.update(|window, cx| {
        app.update(cx, |a, cx| {
            a.reply = Some(Reply { target: target.clone(), author_name: "Ada".into(), text: "hi".into() });
            a.debug_send_text("no spoilers please", window, cx);
        })
    });
    until(cx, "AutoMod's refusal", |cx| cx.update(|_, cx| app.read(cx).automod_block.is_some()));
    let (text, reply) = cx.update(|_, cx| (app.read(cx).composer.read(cx).value().to_string(), app.read(cx).reply.as_ref().map(|r| r.target.clone())));
    assert_eq!(text, "no spoilers please");
    assert_eq!(reply, Some(target), "the reply bar is back");
}

fn has(cx: &mut VisualTestContext, selector: &str) -> bool {
    cx.debug_bounds(Box::leak(selector.to_string().into_boxed_str())).is_some()
}

/// Timed out, the composer's place is core's gate, naming the server (the
/// phone's gate didn't), its end as core says it.
#[gpui_kit::test]
fn a_timeout_gate_draws_cores_words_naming_the_server(cx: &mut TestAppContext) {
    let (w, cx) = open_as(cx, |d| d.bots[0].clone());
    let ada = w.demo.bots[0].me();
    w.runtime.block_on(w.demo.you.timeout_member(&w.demo.server, &ada, Some(notify::now_ms() + 3_600_000))).unwrap();
    let app = w.app.clone();
    until(cx, "Ada sees her timeout", |cx| cx.update(|_, cx| app.read(cx).my_timeout().is_some()));
    let server = cx.update(|_, cx| app.read(cx).server_name());
    let until_ms = cx.update(|_, cx| app.read(cx).my_timeout()).unwrap();
    let now = crate::local_time::local(crate::local_time::now_ms());
    let gate = guild_core::composer_note::timeout_gate(crate::local_time::local(until_ms), now, crate::local_time::clock24(), &server);
    assert!(gate.body.contains(&server), "{gate:?}");
    until(cx, "the gate drawn", |cx| has(cx, &format!("timeout-gate: {}", gate.body)));
}

/// Slowmode's note is core's: the owner manages channels, so it says it
/// doesn't hold her (the phone said nothing of it).
#[gpui_kit::test]
fn the_slowmode_note_says_who_it_holds(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let ch = w.demo.you.manifest(&w.demo.server).unwrap().channels.iter().find(|c| c.name == "general").cloned().unwrap();
    let edit = guild_core::client::ChannelEdit { slowmode: Some(30), ..Default::default() };
    w.runtime.block_on(w.demo.you.edit_channel(&w.demo.server, &ch.id, edit)).unwrap();
    let app = w.app.clone();
    until(cx, "the owner's exempt note", |cx| has(cx, "slowmode-note-Slowmode is enabled, but you're exempt"));
    assert!(cx.update(|_, cx| app.read(cx).current_channel().is_some_and(|c| c.slowmode_exempt)), "core's flag");
    assert!(!has(cx, "slowmode-note-Slowmode is enabled"));
}

/// A muted channel's menu says Unmute Channel, cased as Discord's (the
/// phone said "Unmute channel"), with core's until line.
#[gpui_kit::test]
fn a_muted_channels_menu_unmutes_in_discords_words(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let app = w.app.clone();
    let group = cx.update(|_, cx| app.read(cx).current_channel().map(|c| c.group.clone())).unwrap();
    w.demo.you.set_notify(&group, guild_core::views::NotifySetting { muted_until: Some(u64::MAX), ..Default::default() });
    cx.update(|_, cx| app.update(cx, |a, cx| a.debug_chan_menu("general", point(px(300.), px(200.)), cx)));
    draw(cx);
    assert!(has(cx, "menu-item-Unmute Channel"), "core's casing");
    assert!(has(cx, "menu-item-Notification Settings"));
    assert!(!has(cx, "menu-item-Mute Channel"), "only Unmute while muted");
}

/// A member's menu in core's words (menu_words, the phone's sheet's too):
/// Profile, Message, Report, and while they're timed out core's Remove
/// Timeout and "Timed out until …".
#[gpui_kit::test]
fn a_members_menu_says_cores_words(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    open_menu(&w, cx);
    for label in [guild_core::menu_words::PROFILE.text(), guild_core::menu_words::MESSAGE.text(), guild_core::report_words::REPORT.text()] {
        assert!(drawn(cx, label), "{label}");
    }
    let app = w.app.clone();
    let grace = cx.update(|_, cx| app.read(cx).debug_member_aci("Grace")).unwrap();
    let labels = cx.update(|_, cx| app.read(cx).client.member_actions(&w.demo.server, &grace).labels);
    assert_eq!((labels.kick.as_str(), labels.time_out.as_str()), ("Kick Grace", "Time Out Grace"));
    w.runtime.block_on(w.demo.you.timeout_member(&w.demo.server, &grace, Some(notify::now_ms() + 3_600_000))).unwrap();
    until(cx, "Grace timed out in the member list", |cx| {
        cx.update(|_, cx| app.read(cx).members.sections.iter().flat_map(|s| &s.members).any(|m| m.aci == grace.0 && m.timed_out_until.is_some()))
    });
    let labels = cx.update(|_, cx| app.read(cx).client.member_actions(&w.demo.server, &grace).labels);
    assert_eq!(labels.time_out, "Change Timeout");
    open_menu(&w, cx);
    assert!(drawn(cx, &labels.remove_timeout));
}

/// Her app, in core's words, on the member list's view.
#[gpui_kit::test]
fn the_member_lists_app_line_is_cores(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let app = w.app.clone();
    let lines: Vec<(bool, bool, String)> = cx.update(|_, cx| app.read(cx).members.sections.iter().flat_map(|s| &s.members).map(|m| (m.uses_client, m.syncs, m.client_line.clone())).collect());
    assert!(!lines.is_empty());
    for (uses, syncs, line) in lines {
        assert!([true, false].iter().any(|h| line == guild_core::menu_words::client_line(uses, syncs, *h)), "{line}");
    }
}

/// Leave Server is in the server menu where the tree's can_leave says
/// (the phone's menus too): not for the owner; for Ada, below.
#[gpui_kit::test]
fn leave_server_is_where_core_says(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let app = w.app.clone();
    assert!(!cx.update(|_, cx| app.read(cx).tree().can_leave), "the owner hands it on first");
    cx.update(|_, cx| app.update(cx, |a, cx| a.debug_server_menu(cx)));
    draw(cx);
    assert!(has(cx, "server-menu-menu-profile"), "the menu is drawn");
    assert!(!has(cx, "server-menu-menu-leave"));
}

#[gpui_kit::test]
fn leave_server_is_ours_to_leave_where_we_dont_own_it(cx: &mut TestAppContext) {
    let (w, cx) = open_as(cx, |d| d.bots[0].clone());
    let app = w.app.clone();
    until(cx, "Ada's tree", |cx| cx.update(|_, cx| app.read(cx).tree().can_leave));
    cx.update(|_, cx| app.update(cx, |a, cx| a.debug_server_menu(cx)));
    draw(cx);
    assert!(has(cx, "server-menu-menu-leave"));
}

/// The nickname form is core's (member_actions' nickname_form): Grace's,
/// empty (she has no nickname), opens; ours is Edit Server Profile.
#[gpui_kit::test]
fn the_nickname_form_is_cores(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let app = w.app.clone();
    let grace = cx.update(|_, cx| app.read(cx).debug_member_aci("Grace")).unwrap();
    let form = cx.update(|_, cx| app.read(cx).client.member_actions(&w.demo.server, &grace).nickname_form).expect("the owner may");
    assert_eq!((form.title.as_str(), form.current.as_str()), (guild_core::menu_words::CHANGE_NICKNAME.text(), ""));
    cx.update(|window, cx| app.update(cx, |a, cx| crate::forms::open_nickname(cx.entity(), a, grace.clone(), window, cx)));
    draw(cx);
    assert!(cx.update(|window, cx| window.has_active_dialog(cx)), "core's form opens");
    let mine = w.demo.you.member_actions(&w.demo.server, &w.demo.you.me()).nickname_form.expect("our own");
    assert_eq!(mine.title, guild_core::menu_words::EDIT_SERVER_PROFILE.text());
}
