//! Call links we made (app/call_links.rs, app/call_requests.rs): the list,
//! a rename that fails and one that's saved, Require admin approval,
//! Delete's question, and in a call on one, people asking to join.

use super::*;
use gpui_kit::component::WindowExt as _;
use guild_core::calls::links::{LinkChange, LinkFail, LinkView, WORDS};
use guild_core::calls::GroupCallPhase;

impl Sweep {
    pub(super) fn open_call_links(&self, title: &str) {
        self.update(|a, w, cx| a.open_call_links(w, cx)).expect("a call engine");
        // Their names are in the list from the start.
        let room = self.link(title).room;
        self.links(|l, _, cx| l.show(room, cx));
        self.draw();
    }

    fn links<R>(&self, f: impl FnOnce(&mut crate::app::call_links::CallLinks, &mut Window, &mut Context<crate::app::call_links::CallLinks>) -> R) -> R {
        let l = self.cx.read(|cx| self.app().read(cx).call.links_open.clone()).and_then(|l| l.upgrade()).expect("the dialog");
        self.vcx().update(|w, cx| l.update(cx, |l, cx| f(l, w, cx)))
    }

    fn link(&self, title: &str) -> LinkView {
        self.links(|l, _, _| l.links.iter().find(|v| v.title == title).cloned()).unwrap_or_else(|| panic!("no {title}"))
    }

    pub(super) fn click_on(&self, selector: &'static str) {
        self.draw();
        let mut cx = self.vcx();
        let b = cx.debug_bounds(selector).unwrap_or_else(|| panic!("no {selector} on screen"));
        cx.simulate_event(hover(b.center()));
        self.draw();
        cx.simulate_click(b.center(), Modifiers::default());
        self.draw();
    }

    /// Until the list in the dialog is as `f` wants it.
    fn until_links(&self, what: &str, f: impl Fn(&crate::app::call_links::CallLinks) -> bool) {
        let start = Instant::now();
        while !self.links(|l, _, _| f(l)) {
            assert!(start.elapsed() < crate::test_wait::WAIT, "timed out waiting for: {what}");
            std::thread::sleep(Duration::from_millis(10));
            self.draw();
        }
    }

    fn dialogs_open(&self) -> bool {
        self.vcx().update(|w, cx| w.has_active_dialog(cx))
    }
}

#[gpui_kit::test]
fn every_call_links_spot_clicks(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.sweep(Scene::CallLinks, dialog(480.), 12., 8);
}

#[gpui_kit::test]
fn a_link_is_renamed_changed_and_deleted(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::CallLinks);
    let calls = s.calls.clone().expect("a window");
    let (board, lost) = (s.link("Board meeting"), s.link("Reading group"));
    assert!(lost.warning.is_some() && !lost.can_change && !lost.can_delete);
    let type_name = |name: &str| {
        s.links(|l, w, cx| {
            if l.renaming.is_none() {
                l.rename(&board, w, cx);
            }
            l.renaming.clone().unwrap().update(cx, |f, cx| f.set_value(name.to_string(), w, cx));
            l.save_name(board.room, cx);
        })
    };

    // Offline: the old name stays, what was typed too, and it's said.
    calls.fail_next_link(LinkFail::Offline);
    type_name("Chess");
    s.until_links("why not", |l| l.said.is_some());
    s.links(|l, _, cx| {
        assert_eq!(l.said.as_ref().unwrap().1, LinkFail::Offline.words());
        assert_eq!(l.renaming.as_ref().unwrap().read(cx).value().to_string(), "Chess");
    });
    assert_eq!(s.link("Board meeting").room, board.room);
    type_name("Chess");
    s.until_links("renamed", |l| l.renaming.is_none() && l.links.iter().any(|v| v.title == "Chess"));

    assert!(s.link("Chess").approval);
    s.links(|l, _, cx| l.change(board.room, LinkChange::Approval { on: false }, cx));
    s.until_links("approval off", |l| l.links.iter().any(|v| v.room == board.room && !v.approval));

    // Delete asks; closing the question keeps the link.
    let chess = s.link("Chess");
    s.links(|l, w, cx| l.delete(&chess, w, cx));
    s.draw();
    s.vcx().update(|w, cx| w.close_dialog(cx));
    s.draw();
    assert_eq!(s.link("Chess").room, board.room);
    // While someone's in its call the server won't: it stays, saying so.
    calls.fail_next_link(LinkFail::Status(409));
    s.links(|l, _, cx| l.change(board.room, LinkChange::Delete, cx));
    s.until_links("in use", |l| l.said.as_ref().is_some_and(|(_, w, bad)| *bad && w.contains("call is on")));
    s.links(|l, _, cx| l.change(board.room, LinkChange::Delete, cx));
    s.until_links("deleted", |l| l.links.iter().all(|v| v.room != board.room));
    assert_eq!(s.cx.read(|cx| s.app().read(cx).call.note.clone()).unwrap().0, WORDS.deleted.text());
    assert!(s.demo.you.link_passkey(&board.room).unwrap().is_none());
}

/// Two ask to join a call on our link: one is refused, one let in, then
/// removed. On someone else's we wait to be let in, and see none of it.
#[gpui_kit::test]
fn people_ask_to_join_our_link(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::CallLinks);
    let board = s.link("Board meeting");
    s.update(|a, w, cx| {
        w.close_all_dialogs(cx);
        a.join_call_link(board.link, None, cx)
    });
    s.until("two asking", |a| a.call.state.requests.as_ref().is_some_and(|r| r.len() == 2) && a.call_view_open());
    let asking = s.cx.read(|cx| s.app().read(cx).call.state.requests.clone()).unwrap();
    s.click_on("call-refuse-1");
    s.until("one refused", |a| a.call.state.requests.as_deref() == Some(&asking[1..]));
    // From another chat: a line in the panel, which leads back.
    s.update(|a, _, cx| {
        a.call.view = None;
        cx.notify();
    });
    s.click_on("call-asking-line");
    s.until("the call in view", |a| a.call_view_open());
    s.click_on("call-let-in-1");
    let inside = |a: &GuildApp| a.call.state.live.as_ref().unwrap().people.iter().map(|p| p.who.clone()).collect::<Vec<_>>();
    s.until("let in", |a| inside(a) == asking[1..] && a.call.state.requests.as_deref() == Some(&[]));
    s.click_on("call-remove");
    assert!(s.dialogs_open(), "it asks first");
    let app = s.app();
    s.vcx().update(|w, cx| {
        w.close_dialog(cx);
        app.update(cx, |a, cx| a.group_input(guild_core::calls::CallInput::RemoveFromCall { who: asking[1].clone(), block: false }, cx));
    });
    s.until("removed", |a| inside(a).is_empty());
    s.update(|a, _, cx| a.leave_group_call(cx));
    s.until("left", |a| !a.in_any_call());

    s.update(|a, _, cx| a.join_call_link(guild_core::calls::their_demo_link(), None, cx));
    s.until("waiting", |a| a.call.state.live.as_ref().is_some_and(|l| l.phase == GroupCallPhase::Waiting));
    s.until("let in", |a| a.call.state.live.as_ref().is_some_and(|l| l.phase == GroupCallPhase::Joined));
    assert!(s.cx.read(|cx| s.app().read(cx).call.state.requests.is_none()));
}
