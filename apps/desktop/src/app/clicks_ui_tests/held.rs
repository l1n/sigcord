//! A long way up a chat: how much of it the list holds (held.rs), what's
//! read staying where it is, and the ways back to the newest.

use super::*;
use guild_core::present::HELD_MOST;

/// Its row's top, in the window.
fn row(s: &Sweep, body: &str) -> Option<Pixels> {
    s.see(|a| {
        let ix = a.messages.iter().position(|m| m.body == body)?;
        Some(a.scroll.bounds_for_item(a.item_of(ix))?.top() + a.scroll.offset().y)
    })
}

/// The first message whose row begins in view, and where.
fn read(s: &Sweep) -> (String, Pixels) {
    let top = s.see(|a| a.scroll.bounds().top());
    let bodies: Vec<String> = s.see(|a| a.messages.iter().map(|m| m.body.clone()).collect());
    bodies.into_iter().find_map(|b| row(s, &b).filter(|y| *y >= top).map(|y| (b, y))).expect("a message in view")
}

fn first(s: &Sweep) -> String {
    s.see(|a| a.messages[0].body.clone())
}

fn held(s: &Sweep) -> usize {
    s.see(|a| a.messages.len())
}

/// To just under the top of what's held, then over it: a page more. What's
/// read stays, to the pixel.
fn a_page_up(s: &Sweep) {
    s.update(|a, _, cx| {
        a.scroll.set_offset(point(px(0.), px(-5.)));
        cx.notify();
    });
    s.draw();
    let (was, (reading, y), middle) = (first(s), read(s), s.see(|a| a.scroll.bounds().center()));
    s.vcx().simulate_event(ScrollEvent { position: middle, delta: ScrollDelta::Pixels(point(px(0.), px(3.))), ..Default::default() });
    s.until("a page more", |a| a.messages[0].body != was);
    s.draw();
    let now = row(s, &reading).expect("still held");
    assert!((now - y - px(3.)).abs() < px(0.1), "{reading}: {y:?}, then {now:?}");
}

/// To half a screen from the end of what's held. What's read there stays,
/// to the pixel, as the next page comes in under it.
fn a_page_down(s: &Sweep) {
    s.update(|a, _, cx| {
        let y = a.scroll.max_offset().y - a.scroll.bounds().size.height / 2.;
        a.scroll.set_offset(point(px(0.), -y));
        cx.notify();
    });
    // As the last draw left it: this one brings the page.
    let (reading, y) = read(s);
    s.draw();
    s.draw();
    let now = row(s, &reading).expect("still held");
    assert!((now - y).abs() < px(0.1), "{reading}: {y:?}, then {now:?}");
}

fn long_chat(cx: &mut TestAppContext) -> Sweep {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.front(true);
    s.ada_posts("memes", "line", HELD_MOST + 350);
    s.demo.you.mark_read(&s.gid("memes"));
    s.update(|a, _, cx| a.debug_select_channel("memes", cx));
    s.draw();
    s
}

fn way_up(s: &Sweep) {
    while !s.see(|a| a.messages.iter().any(|m| m.body == "line 100")) {
        a_page_up(s);
        assert!(held(s) <= HELD_MOST, "{} held", held(s));
    }
}

/// Up a long way, and down again: never more than three pages, what's read
/// never moves, and the end of what's held isn't taken for the newest.
#[gpui_kit::test]
fn a_long_way_up_lets_go_of_what_is_far(cx: &mut TestAppContext) {
    let s = long_chat(cx);
    way_up(&s);
    assert!(s.see(|a| a.more_below()));
    assert!(s.vcx().debug_bounds("present-bar").is_some());

    // Others write: counted, and nothing moves.
    let (reading, y) = read(&s);
    s.ada_posts("memes", "since", 2);
    s.until("both counted", |a| a.jumps.unseen == 2);
    assert_eq!(row(&s, &reading), Some(y));
    assert!(s.see(|a| a.messages.iter().all(|m| !m.body.starts_with("since"))));

    let mut pages = 0;
    while s.see(|a| a.more_below()) {
        assert!(!s.see(|a| a.is_at_bottom()));
        a_page_down(&s);
        assert!(held(&s) <= HELD_MOST, "{} held", held(&s));
        pages += 1;
        assert!(pages < 20);
    }
    assert!(first(&s) != "line 1", "what's far above went");
    assert_eq!(s.see(|a| (a.messages.last().unwrap().body.clone(), a.jumps.unseen)), ("since 2".into(), 2));
    s.update(|a, _, cx| {
        a.scroll.scroll_to_bottom();
        cx.notify();
    });
    s.draw();
    s.draw();
    assert!(s.see(|a| a.is_at_bottom() && a.jumps.unseen == 0));
    // Nothing missing or twice.
    let numbers: Vec<usize> = s.see(|a| a.messages.iter().filter_map(|m| m.body.strip_prefix("line ")?.parse().ok()).collect());
    assert_eq!(numbers, (numbers[0]..=HELD_MOST + 350).collect::<Vec<_>>());
}

/// Jump to Present and a message of our own go to the newest, a page of it.
#[gpui_kit::test]
fn from_a_long_way_up_to_the_newest_at_once(cx: &mut TestAppContext) {
    let s = long_chat(cx);
    way_up(&s);
    let bar = s.vcx().debug_bounds("present-bar").expect("the bar").center();
    s.vcx().simulate_click(bar, Modifiers::default());
    s.until("the newest", |a| a.is_at_bottom());
    assert_eq!(s.see(|a| (a.messages.len(), a.messages.last().unwrap().body.clone())), (guild_core::limits::MESSAGE_PAGE, format!("line {}", HELD_MOST + 350)));

    // From another device of ours.
    way_up(&s);
    let (you, g) = (s.demo.you.clone(), s.gid("memes"));
    s.runtime.block_on(async { you.send_text(&g, "from my phone", None).await.unwrap() });
    s.until("ours", |a| a.is_at_bottom() && a.messages.last().is_some_and(|m| m.body == "from my phone"));
}

/// A jump far back holds what's around its message, not all that came since.
#[gpui_kit::test]
fn a_jump_far_back_holds_what_is_around_it(cx: &mut TestAppContext) {
    let s = long_chat(cx);
    let g = s.gid("memes");
    let old = s.demo.you.messages(&g, 5000, None).into_iter().find(|m| m.body == "line 30").unwrap();
    let to = MessageRef { group: g, author: Aci(old.author.clone()), sent_at: old.sent_at };
    s.update(|a, _, cx| {
        assert!(a.reveal(&to));
        cx.notify();
    });
    s.draw();
    s.draw();
    assert_eq!(read(&s).0, "line 30");
    assert!(held(&s) <= HELD_MOST && s.see(|a| a.more_below()), "{} held", held(&s));
    a_page_down(&s);
    assert!(s.see(|a| a.messages.iter().any(|m| m.body == "line 300")));
}
