//! Someone new writes, and their name is found only then
//! (docs/design/names.md): the open chat's list row, header and messages
//! say it, and an open card gets their About, with no restart.

use super::*;
use guild_core::backend::{Backend, OutgoingMessage};

#[gpui_kit::test]
fn a_name_found_later_shows_in_the_open_chat(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let net = s.demo.network.clone();
    let nia = net.stranger("Nia");
    net.set_profile(&nia, Some("Night owl"), None, None);
    let me = guild_core::ids::dm_group(&s.demo.you.me()).unwrap();
    s.runtime.block_on(nia.send(&me, OutgoingMessage { body: "hello".into(), ..Default::default() })).unwrap();
    let who = nia.me();
    let chat = guild_core::ids::dm_group(&who).unwrap();
    let start = Instant::now();
    while s.demo.you.messages(&chat, 1, None).is_empty() {
        assert!(start.elapsed() < crate::test_wait::WAIT, "her message");
        std::thread::sleep(Duration::from_millis(10));
    }
    s.update(|a, _, cx| {
        a.open_dm_with(who.clone(), cx);
        a.show_user(who.0.clone(), Point::default(), cx);
    });
    let shown = |a: &GuildApp| (a.current_channel().map(|c| c.name.clone()), a.messages.last().map(|m| m.author_name.clone()));
    s.until("her chat, before there's a name", |a| matches!(shown(a), (Some(c), Some(m)) if c == m && c.starts_with("User ")) && a.faces.profiles.contains_key(&who.0));
    net.introduce(&nia);
    let named = Some("Nia".to_string());
    s.until("her name", |a| shown(a) == (named.clone(), named.clone()) && a.faces.profiles.get(&who.0).is_some_and(|p| p.about == "Night owl"));
}
