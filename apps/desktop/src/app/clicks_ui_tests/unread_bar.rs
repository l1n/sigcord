//! The bar over the messages keeps all its words in the smallest window,
//! which is also a bigger one zoomed in: since when is at their end, and
//! an ellipsis took it.

use super::*;

/// The bar, its words and its button; and the words' one line, in a wide
/// window.
fn bar(s: &Sweep) -> [Bounds<Pixels>; 3] {
    ["unread-bar", "unread-bar-words", "unread-bar-read"].map(|what| s.vcx().debug_bounds(what).unwrap_or_else(|| panic!("no {what}")))
}

#[gpui_kit::test]
fn the_unread_bar_says_since_when_in_a_small_window(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.ada_posts("memes", "line", 3);
    s.update(|a, _, cx| {
        a.debug_select_channel("memes", cx);
        // The most it has to say in English: another year.
        let v = a.jumps.visit.as_mut().expect("something new");
        (v.marker.count, v.marker.more, v.marker.sent_at) = (50, true, v.marker.sent_at - 400 * 24 * 3_600_000);
        cx.notify();
    });
    s.draw();
    let [wide, words, read] = bar(&s);
    assert_eq!(wide.size.height, px(28.), "one line, in a wide window");
    assert!(wide.contains(&words.center()) && read.left() > words.left());

    let mut lines = vec![];
    for w in [f32::from(crate::zoom::LEAST.width), 560., 640., 800., 960.] {
        s.vcx().simulate_resize(size(px(w), crate::zoom::LEAST.height));
        s.draw();
        let [all, words, read] = bar(&s);
        for part in [words, read] {
            assert!(part.left() >= all.left() && part.right() <= all.right() && part.top() >= all.top() && part.bottom() <= all.bottom(), "{w}: {part:?} in {all:?}");
        }
        assert!(words.right() <= read.left() || words.bottom() <= read.top(), "{w}: {words:?} over {read:?}");
        lines.push(f32::from(words.size.height));
    }
    assert!(lines.iter().any(|h| *h > 30.), "it wraps where there's no room: {lines:?}");
    // And its button, where it went.
    let at = bar(&s)[2].center();
    s.vcx().simulate_click(at, Modifiers::default());
    s.until("the bar is put away", |a| !a.unread_bar_up());
}
