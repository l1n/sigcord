//! Discord's mark (app/name_tag.rs) on the demo's bridge: after Dee's name,
//! where a webhook's post has APP, and on #general.

use super::*;
use guild_core::name_tag::{self, Mark};

#[gpui_kit::test]
fn on_dee_and_on_general(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.until("a post of Dee's", |a| a.messages.iter().any(|m| m.tag.as_ref().is_some_and(|t| t.mark == Mark::Discord)));
    s.draw();
    assert!(s.shows("name-tag"), "her mark");
    assert!(s.shows("bridged") && s.shows("open-bridged"), "#general's, in the list and over the chat");
    // A reply to her has it in the box.
    s.update(|a, _, cx| {
        let m = a.messages.iter().rev().find(|m| m.webhook.is_some()).unwrap();
        a.reply = Some(Reply { target: a.message_ref(m).unwrap(), author_name: "Dee".into(), text: "owls?".into() });
        cx.notify();
    });
    s.draw();
    assert!(s.shows("replied-tag"));

    // As a webhook's posts, in a channel nothing bridges: APP, and no mark.
    s.update(|a, _, cx| {
        a.reply = None;
        for m in a.messages.iter_mut() {
            m.quote = None;
            m.tag = name_tag::of_post(m.webhook.is_some(), None);
        }
        for c in a.tree.categories.iter_mut().flat_map(|c| c.channels.iter_mut()) {
            c.bridged = None;
        }
        cx.notify();
    });
    s.draw();
    for mark in ["name-tag", "replied-tag", "bridged", "open-bridged"] {
        assert!(!s.shows(mark), "{mark}");
    }
}

/// Every icon drawn by name is there: ours too, on top of the kit's.
#[test]
fn the_icons_are_there() {
    use gpui_kit::AssetSource;
    let all = crate::icons::WithOurs(gpui_kit::assets::AllAssets);
    for name in ["discord", "link", "pin"] {
        let svg = all.load(&format!("icons/{name}.svg")).unwrap().expect(name);
        assert!(std::str::from_utf8(&svg).unwrap().contains("viewBox=\"0 0 24 24\""), "{name}");
    }
}
