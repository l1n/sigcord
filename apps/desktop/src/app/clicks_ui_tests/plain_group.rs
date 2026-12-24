//! A plain Signal group's menu, header buttons, Group settings and Add
//! people (app/plain_group.rs) under the click sweep, and the composer's
//! built-in commands (app/builtin_cmds.rs) there: what's offered, what
//! asks first, what sends.

use super::*;
use gpui_kit::component::WindowExt as _;

/// Where the sweep opens Family's menu.
const MENU_AT: (f32, f32) = (200., 160.);

impl Sweep {
    /// Home's Family open, and what `scene` adds. False once a click has
    /// taken it from us (left it, or made us not its admin).
    pub(super) fn set_up_plain_group(&mut self, scene: Scene) -> bool {
        self.update(|a, _, cx| {
            a.select_server(HOME.into(), cx);
            a.debug_select_channel("Family", cx);
        });
        let ours = |a: &GuildApp| {
            a.current_channel().filter(|c| c.name == "Family").and_then(|c| group_id(&c.group).ok()).and_then(|g| a.client.plain_group(&g).ok()).is_some_and(|v| v.powers.admin)
        };
        let start = Instant::now();
        loop {
            self.cx.executor().advance_clock(Duration::from_millis(50));
            self.draw();
            let app = self.app();
            if self.cx.read(|cx| ours(app.read(cx))) {
                break;
            }
            if start.elapsed() > Duration::from_secs(3) {
                return false;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        match scene {
            Scene::PlainGroupMenu => self.update(|a, _, cx| a.debug_chan_menu("Family", point(px(MENU_AT.0), px(MENU_AT.1)), cx)),
            Scene::GroupSettings => self.update(|a, w, cx| {
                a.debug_group_settings("Family", w, cx);
            }),
            Scene::AddPeople => self.update(|a, w, cx| {
                a.debug_add_people("Family", w, cx);
            }),
            _ => {}
        }
        true
    }

    pub(super) fn asking(&self) -> bool {
        self.vcx().update(|window, cx| window.has_active_dialog(cx))
    }

    /// Until a dialog is up (core's answer comes from tokio).
    fn until_asking(&self, what: &str) {
        let start = Instant::now();
        while !self.asking() {
            assert!(start.elapsed() < crate::test_wait::WAIT, "timed out waiting for: {what}");
            self.cx.executor().advance_clock(Duration::from_millis(50));
            self.draw();
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn close_dialogs(&self) {
        self.vcx().update(|window, cx| window.close_all_dialogs(cx));
        self.draw();
    }

    /// Type `text` into the composer and press Enter's send.
    fn send_typed(&self, text: &str) {
        self.update(|a, w, cx| {
            a.debug_type(text, w, cx);
            a.send(w, cx);
        });
    }
}

#[gpui_kit::test]
fn every_plain_group_menu_item_clicks(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    // Invite people, Copy group link (the demo's is off), Group settings…,
    // under the notification rows.
    s.sweep(Scene::PlainGroupMenu, area(MENU_AT.0, MENU_AT.1, 232., 440.), 8., 4);
}

#[gpui_kit::test]
fn every_plain_group_header_button_clicks(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.sweep(Scene::PlainGroup, at(CHANNEL_HEADER), 8., 3);
}

#[gpui_kit::test]
fn every_group_settings_spot_clicks(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.sweep(Scene::GroupSettings, dialog(520.), 12., 4);
}

#[gpui_kit::test]
fn every_add_people_spot_clicks(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.sweep(Scene::AddPeople, dialog(460.), 12., 2);
}

/// Family's settings, as core gives them: we're an admin, so everything
/// is ours to change; Linus's Remove asks core's question first.
#[gpui_kit::test]
fn group_settings_say_what_we_may_do(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::PlainGroup);
    let form = s.update(|a, w, cx| a.debug_group_settings("Family", w, cx)).expect("Family's settings");
    s.draw();
    let v = s.cx.read(|cx| form.read(cx).debug_view()).expect("the view");
    assert!(v.powers.admin && v.powers.add && v.powers.edit_details, "{:?}", v.powers);
    let linus = v.members.iter().find(|m| m.name == "Linus").expect("Linus");
    assert_eq!(linus.remove.as_ref().map(|q| q.title.as_str()), Some("Remove Linus?"));
    assert!(v.permissions.iter().all(|p| p.can_change));
    assert!(s.asking(), "the dialog is up");
}

/// The composer in a plain group: the popup offers the built-in commands;
/// /shrug sends Discord's face after the text; /kick and /leave ask first
/// and do nothing until answered; /invite opens Add people; anything else
/// that starts with "/" goes as typed.
#[gpui_kit::test]
fn built_in_commands_from_the_composer(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::PlainGroup);
    s.update(|a, w, cx| a.debug_type("/sh", w, cx));
    s.draw();
    assert!(s.cx.read(|cx| s.app().read(cx).slash.is_some()), "the popup offers /shrug");

    s.send_typed("/shrug so it goes");
    s.until("the shrug is sent", |a| a.messages.iter().any(|m| m.body == "so it goes ¯\\_(ツ)_/¯"));
    s.send_typed("/notacommand hi");
    s.until("sent as typed", |a| a.messages.iter().any(|m| m.body == "/notacommand hi"));

    s.send_typed("/kick Linus");
    s.until_asking("/kick asks first");
    s.close_dialogs();
    let family = s.cx.read(|cx| s.app().read(cx).current_channel().map(|c| c.group.clone())).expect("Family");
    let linus_in = |s: &Sweep| s.demo.you.plain_group(&group_id(&family).unwrap()).is_ok_and(|v| v.members.iter().any(|m| m.name == "Linus"));
    assert!(linus_in(&s), "Cancel keeps him");

    s.send_typed("/invite");
    s.until_asking("/invite opens Add people");
    s.close_dialogs();
}
