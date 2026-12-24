//! A 1:1 chat's and New Message's words are core's (guild_core::dm_words,
//! new_message, the phone's too). New Message's username search asks core
//! what to say (`Client::find_person`) instead of working it out from the
//! error.
//! And a channel's welcome draws the icon core names for its kind
//! (guild_core::channel_icon), as the phone's does.

use super::*;

/// No one has the username: core's notice, the phone's sheet's words.
/// Someone has it (Linus, the demo's plain Signal user, as the shots and
/// the phone's demo name him): their chat opens.
#[gpui_kit::test]
fn new_message_says_cores_words(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.demo.network.set_username(&s.demo.vanilla, "linus.42");
    let people = s.runtime.block_on(s.demo.you.new_message_people());
    let form = s.update(|a, w, cx| a.debug_new_message_with(people, w, cx));
    s.draw();
    let lookup = |s: &Sweep| s.vcx().update(|_, cx| form.read(cx).debug_lookup());
    assert_eq!(lookup(&s), None, "nothing said before a search");

    s.vcx().update(|w, cx| {
        form.update(cx, |f, cx| {
            f.debug_username("nobody.11", w, cx);
            f.find(w, cx)
        })
    });
    let start = std::time::Instant::now();
    while !matches!(lookup(&s), Some(Some(_))) {
        assert!(start.elapsed() < crate::test_wait::WAIT, "no answer: {:?}", lookup(&s));
        s.draw();
        std::thread::sleep(Duration::from_millis(10));
    }
    let want = guild_core::new_message::lookup_notice("nobody.11", &guild_core::new_message::Lookup::NotFound);
    assert_eq!(lookup(&s), Some(want));

    s.vcx().update(|w, cx| {
        form.update(cx, |f, cx| {
            f.debug_username("@Linus.42", w, cx);
            f.find(w, cx)
        })
    });
    s.until("Linus's chat", |a| a.current_channel().is_some_and(|c| c.kind == "dm" && c.name.contains("Linus")));
}

/// A channel's welcome draws the icon core names for its kind, as the
/// phone's does; a 1:1 chat's draws the person instead. The computer's
/// welcome had no icon.
#[gpui_kit::test]
fn the_welcome_draws_cores_icon(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.draw();
    assert!(s.vcx().debug_bounds("welcome-icon").is_some(), "#general's welcome");
    let ada = s.demo.bots[0].me();
    s.update(|a, _, cx| a.open_dm_with(ada, cx));
    s.until("Ada's chat", |a| a.current_channel().is_some_and(|c| c.kind == "dm"));
    s.draw();
    assert!(s.vcx().debug_bounds("welcome-icon").is_none(), "a 1:1 chat's welcome is the person");
}
