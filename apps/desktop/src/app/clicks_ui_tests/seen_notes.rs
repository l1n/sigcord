//! A chat's system notification goes once the chat is on screen: opened
//! with the window in front, or the window coming back to it open, as the
//! phone's goes (notify.dart, _clear). It stayed in Notification Center
//! after the chat was read here.

use super::*;

impl Sweep {
    fn dismissed(&self) -> Vec<String> {
        self.cx.dismissed_system_notifications().into_iter().map(|t| t.to_string()).collect()
    }

    fn group_of(&self, name: &str) -> String {
        self.cx.read(|cx| self.app().read(cx).tree.categories.iter().flat_map(|c| &c.channels).find(|c| c.name == name).map(|c| c.group.clone())).expect("the channel")
    }
}

#[gpui_kit::test]
fn a_chats_notification_goes_when_the_chat_is_seen(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.cx.update(|cx| cx.set_app_identity("org.signalguilds.desktop", "sigcord"));
    s.update(|a, _, _| a.system_notify = true);
    let (general, memes) = (s.group_of("general"), s.group_of("memes"));

    // Behind another window: opened, but not seen.
    s.update(|a, _, cx| a.debug_select_channel("memes", cx));
    s.until("#memes open", |a| a.selected_group.as_deref() == Some(memes.as_str()));
    assert!(!s.dismissed().contains(&memes), "not seen yet");

    // In front again: seen.
    s.update(|_, w, _| w.activate_window());
    s.until("in front", |a| a.window_active);
    assert!(s.dismissed().contains(&memes));

    // Opened in front: seen at once.
    s.update(|a, _, cx| a.debug_select_channel("general", cx));
    s.until("#general open", |a| a.selected_group.as_deref() == Some(general.as_str()));
    assert!(s.dismissed().contains(&general));
}
