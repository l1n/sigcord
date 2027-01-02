//! What heads a chat (older.rs): its welcome only where it's known to begin.
//! On the demo's bridge, which has copied a past that's under more than a
//! page of posts since.

use super::*;
use guild_core::demo::past;

fn has(a: &GuildApp, body: &str) -> bool {
    a.messages.iter().any(|m| m.body == body)
}

/// Up by hand until `there`, past what's held as often as it takes.
fn read_up(s: &Sweep, what: &str, there: impl Fn(&GuildApp) -> bool) {
    s.draw();
    let middle = s.see(|a| a.scroll.bounds().center());
    for _ in 0..40 {
        s.update(|a, _, cx| {
            a.scroll.set_offset(point(px(0.), px(-5.)));
            cx.notify();
        });
        s.draw();
        s.vcx().simulate_event(ScrollEvent { position: middle, delta: ScrollDelta::Pixels(point(px(0.), px(3.))), ..Default::default() });
        s.draw();
        if s.see(&there) {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("never: {what}");
}

/// At the top of what's held.
fn to_the_top(s: &Sweep) {
    s.update(|a, _, cx| {
        a.scroll.set_offset(point(px(0.), px(0.)));
        cx.notify();
    });
    s.draw();
}

#[gpui_kit::test]
fn a_past_under_a_page_of_newer_posts_is_read_up_to(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.front(true);
    s.until("the demo's own beginning", |a| a.top().is_some_and(|t| t.begins));
    s.update(|a, _, cx| a.debug_select_channel("memes", cx));
    let (general, ada, you, sid) = (s.gid("general"), s.demo.bots[0].clone(), s.demo.you.clone(), s.demo.server.clone());
    // The first hundred are still being copied.
    ada.set_history_hold(&general, Some(guild_core::now_ms() - 365 * 86_400_000 + 100 * 60_000 + 30_000));
    s.runtime.block_on(past::copied(&ada, &sid, &general, 150, 210)).unwrap();
    s.until("the posts since", |_| you.messages(&general, 1, None)[0].body == "since 210");
    assert!(!you.messages(&general, 1000, None).iter().any(|m| m.body.starts_with("old ")), "a page of its latest has none");

    s.update(|a, _, cx| a.debug_select_channel("general", cx));
    read_up(&s, "what's copied by now", |a| has(a, "old 101"));
    to_the_top(&s);
    assert!(!s.see(|a| has(a, "old 100")));
    assert!(s.vcx().debug_bounds("older-line").is_some(), "there may be more");
    assert!(s.vcx().debug_bounds("welcome-icon").is_none(), "so it doesn't begin here");

    ada.set_history_hold(&general, None);
    s.runtime.block_on(ada.announce_history(&sid, vec![general])).unwrap();
    read_up(&s, "the rest", |a| has(a, "old 1"));
    s.until("its beginning", |a| a.top().is_some_and(|t| t.begins));
    to_the_top(&s);
    assert!(s.vcx().debug_bounds("older-line").is_none());
    assert!(s.vcx().debug_bounds("welcome-icon").is_some());
}
