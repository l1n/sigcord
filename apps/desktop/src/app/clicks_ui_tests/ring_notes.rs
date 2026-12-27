//! A ring's system notification (app/ring_note.rs): its own, by the ring's
//! key from core, never its chat's; taken down exactly when that ring
//! stops ringing, here or on another of our devices; a click opens the
//! call's chat.

use super::*;
use guild_core::calls::session::{call_key, ring_key};

impl Sweep {
    /// Post to the OS, as from the app bundle.
    pub(super) fn post_to_the_system(&self) {
        self.cx.update(|cx| cx.set_app_identity("org.signalguilds.desktop", "sigcord"));
        self.update(|a, _, _| a.system_notify = true);
    }

    /// The rings' notifications up now, by tag (not a chat's).
    fn ring_notes_up(&self) -> Vec<String> {
        let up = self.cx.delivered_system_notifications().into_iter().map(|n| n.tag.to_string());
        up.filter(|t| t.starts_with("call-") || t.starts_with("ring-")).collect()
    }

    fn taken_down(&self) -> Vec<String> {
        self.cx.dismissed_system_notifications().into_iter().map(|t| t.to_string()).collect()
    }
}

#[gpui_kit::test]
fn a_rings_notification_goes_with_its_ring(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.post_to_the_system();
    let calls = s.calls.clone().expect("a window");
    let (ada, grace) = (s.demo.bots[0].me(), s.demo.bots[1].me());

    // Grace calls: the call's own notification, by its id. Answered on
    // another of our devices, it goes.
    let id = {
        let _in = s.runtime.enter();
        calls.ring(&grace)
    };
    let call = call_key(id);
    s.until("Grace's call ringing", |a| a.call.state.ringing_keys() == [call.clone()]);
    assert_eq!(s.ring_notes_up(), [call.clone()]);
    {
        let _in = s.runtime.enter();
        calls.remote_end("RemoteHangupAccepted");
    }
    s.until("her call over", |a| a.call.state.ringing_keys().is_empty() && a.call.ring_notes.is_empty());
    assert_eq!(s.taken_down(), [call.clone()]);
    assert!(s.ring_notes_up().is_empty());

    // Ada rings Family while we're in a server's chat: the ring's own,
    // not the chat's (its messages keep theirs).
    s.update(|a, _, cx| {
        a.select_server(HOME.into(), cx);
        a.debug_select_channel("Family", cx);
    });
    s.until("Family open", |a| a.current_channel().is_some_and(|c| c.name == "Family"));
    let family = s.cx.read(|cx| s.app().read(cx).current_channel().map(|c| c.group.clone())).expect("Family");
    let sid = s.demo.server.0.clone();
    s.update(|a, _, cx| {
        a.select_server(sid, cx);
        a.debug_select_channel("general", cx);
    });
    s.until("#general open", |a| a.current_channel().is_some_and(|c| c.name == "general"));
    let g = group_id(&family).unwrap();
    let n = {
        let _in = s.runtime.enter();
        calls.ring_from(&g, &ada)
    };
    let ring = ring_key(&g, n);
    s.until("Family's ring", |a| a.call.state.ringing_keys() == [ring.clone()]);
    assert_eq!(s.ring_notes_up(), [ring.clone()]);
    assert_ne!(ring, family, "not the chat's tag");
    // A click on it opens the call's chat.
    s.update(|a, _, cx| a.open_notified(&ring, cx));
    s.until("Family open from the ring", |a| a.selected_group.as_deref() == Some(family.as_str()));
    // Declined here: it goes, and only it.
    s.update(|a, _, cx| a.debug_decline_ring(cx));
    s.until("Family's ring over", |a| a.call.state.ringing_keys().is_empty() && a.call.ring_notes.is_empty());
    assert_eq!(s.taken_down(), [call, ring]);
    assert!(s.ring_notes_up().is_empty());
}
