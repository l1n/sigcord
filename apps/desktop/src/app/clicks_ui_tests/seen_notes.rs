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

/// Where the system shows none, our own window's notice goes as it does:
/// at once. It stayed a moment over what it spoke of, until core had heard
/// that the chat was read.
#[gpui_kit::test]
fn a_chats_toast_goes_when_the_chat_is_seen(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.front(true);
    s.update(|a, _, _| a.system_notify = false);
    let (general, memes) = (s.group_of("general"), s.group_of("memes"));
    let up = |s: &Sweep| s.see(|a| a.toasts.iter().map(|(t, _)| t.tag.clone()).collect::<Vec<_>>());

    // A way in each: a click on the channel, its server's icon, the
    // window coming back, and the map put away.
    let server = s.demo.server.0.clone();
    for way in ["channel", "server", "window", "map"] {
        let (name, tag) = if way == "channel" { ("memes", &memes) } else { ("general", &general) };
        match way {
            "channel" => s.update(|a, _, cx| a.debug_select_channel("general", cx)),
            "server" => s.update(|a, _, cx| a.select_server(HOME.into(), cx)),
            "map" => drop(s.vcx().update(|w, cx| crate::friend_map::open(s.app(), w, cx))),
            _ => s.front(false),
        }
        s.ada_posts(name, way, 1);
        s.until("its toast", |a| a.toasts.iter().any(|(t, _)| t.tag == *tag && t.body.contains(way)));
        // Another chat's stays.
        s.update(|a, _, _| a.push_toast(notify::Toast::from(guild_core::notify_fold::reply_failed(tag, None, "no".into()))));
        match way {
            "channel" => s.update(|a, _, cx| a.debug_select_channel("memes", cx)),
            "server" => s.update(|a, _, cx| a.select_server(server.clone(), cx)),
            "map" => s.update(|a, _, cx| a.leave_map(cx)),
            _ => s.front(true),
        }
        // Gone with the same step, not when core has heard of it.
        assert_eq!(up(&s), [format!("reply-failed:{tag}")], "{way}");
        s.update(|a, _, _| a.toasts.clear());
    }
}

/// A small window shows a thread in its chat's place. What comes in it is in
/// front of who's there, and what had come is up no longer.
#[gpui_kit::test]
fn a_thread_in_the_chats_place_is_seen(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.cx.update(|cx| crate::zoom::init(None, cx));
    s.open(Scene::General);
    s.front(true);
    s.update(|a, _, _| a.system_notify = false);
    let (general, g, sid) = (s.group_of("general"), s.gid("general"), s.demo.server.clone());
    let (you, ada) = (s.demo.you.clone(), s.demo.bots[0].clone());
    s.ada_posts("general", "owls", 1);
    let root = you.messages(&g, 5, None).iter().find(|m| m.body == "owls 1").map(|m| MessageRef { group: g, author: Aci(m.author.clone()), sent_at: m.sent_at }).unwrap();
    let id = s.runtime.block_on(you.create_thread(&root, "Owls")).unwrap();
    s.until("Ada's thread", |_| ada.threads(&g).iter().any(|t| t.id == id));
    s.vcx().simulate_resize(crate::zoom::LEAST);
    s.update(|a, _, cx| a.show_channels(true, cx));
    s.draw();
    let toasts = |s: &Sweep| s.see(|a| a.toasts.iter().filter(|(t, _)| t.tag == general).map(|(t, _)| t.body.clone()).collect::<Vec<_>>());

    // The channels are in the chat's place, so it isn't seen.
    s.runtime.block_on(ada.send_in_thread(&sid, &id, "a barn owl", None)).unwrap();
    s.until("its toast", |a| a.toasts.iter().any(|(t, _)| t.body.contains("a barn owl")));
    s.update(|a, w, cx| a.debug_open_thread(&id, w, cx));
    s.draw();
    assert_eq!(toasts(&s), Vec::<String>::new());

    // In front: no word of its own messages.
    s.runtime.block_on(ada.send_in_thread(&sid, &id, "and a tawny owl", None)).unwrap();
    s.until("it in the thread", |a| a.thread.as_ref().is_some_and(|t| t.messages.iter().any(|m| m.body == "and a tawny owl")));
    s.until("the batch folded", |a| !a.notes_gathering);
    assert_eq!(toasts(&s), Vec::<String>::new());

    // Back to it from the channels, which cover it too.
    s.update(|a, _, cx| a.show_channels(true, cx));
    s.draw();
    s.runtime.block_on(ada.send_in_thread(&sid, &id, "a third", None)).unwrap();
    s.until("its toast", |a| a.toasts.iter().any(|(t, _)| t.body.contains("a third")));
    s.update(|a, _, cx| a.show_channels(false, cx));
    assert_eq!(toasts(&s), Vec::<String>::new());
}
