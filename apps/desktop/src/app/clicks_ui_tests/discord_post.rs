//! A post from Discord as it's drawn (text_blocks.rs,
//! docs/design/bridges-markdown.md): on the demo's bridge, its blocks in
//! their places, and that links and spoilers in them are what a click meets.

use super::*;

impl Sweep {
    /// `#general` with `said` in it, each by Dee on Discord, in turn.
    fn bridged(cx: &mut TestAppContext, said: &[&str]) -> Sweep {
        let mut s = Sweep::new(cx);
        s.open(Scene::General);
        s.front(true);
        let (g, ada) = (s.gid("general"), s.demo.bots[0].clone());
        let sent: Vec<u64> = s.runtime.block_on(async {
            let mut sent = vec![];
            for text in said {
                sent.push(ada.bridge_post(&g, "Dee", text, vec![], None).await.unwrap());
            }
            sent
        });
        s.until("what Dee said", |a| sent.iter().all(|at| a.messages.iter().any(|m| m.sent_at == *at)));
        s.draw();
        s
    }
}

#[gpui_kit::test]
fn each_block_in_its_place(cx: &mut TestAppContext) {
    let s = Sweep::bridged(cx, &["# Biggest\n## Bigger\nplainly\n-# tiny\n- outer\n  - inner\n8. eight\n9. nine\n10. ten\n> quoted\nafter\n```rust\nlet *owls* = 3;\n```"]);
    let tall = |w: &str| s.word(w).size.height;
    assert!(tall("Biggest") > tall("Bigger") && tall("Bigger") > tall("plainly") && tall("plainly") > tall("tiny"));
    assert_eq!(tall("plainly"), tall("outer"));
    let left = |w: &str| s.word(w).left();
    let edge = left("plainly");
    for at_edge in ["Biggest", "Bigger", "tiny", "after"] {
        assert_eq!(left(at_edge), edge, "{at_edge}");
    }
    assert!(left("outer") > edge && left("inner") > left("outer"));
    assert_eq!(left("eight"), left("nine"));
    // (A test's letters are wider than the app's, where this is none.)
    assert!((px(0.)..px(10.)).contains(&(left("ten") - left("nine"))), "one digit or two");
    assert!(left("quoted") > edge, "beside its bar");
    // One under the other, in their order.
    let down: Vec<Pixels> = ["Biggest", "Bigger", "plainly", "tiny", "outer", "inner", "eight", "nine", "ten", "quoted", "after"].map(|w| s.word(w).top()).to_vec();
    assert!(down.windows(2).all(|two| two[0] < two[1]), "{down:?}");
    assert_eq!(s.see(|a| a.messages.last().unwrap().blocks.last().unwrap().shape), guild_core::discord::Shape::Code);
}

#[gpui_kit::test]
fn a_link_says_where_it_goes(cx: &mut TestAppContext) {
    let s = Sweep::bridged(cx, &["- see [the log](https://example.org/log)\n- ||a present||", "הנה [היומן שלי](https://example.org/he) כאן"]);
    s.mouse_to(s.word("the ").center(), None);
    s.cx.executor().advance_clock(Duration::from_secs(2));
    s.draw();
    assert!(s.shown_at("tip").is_some(), "its address, over it");
    s.press_word("log");
    assert_eq!(s.cx.opened_url().as_deref(), Some("https://example.org/log"));
    // In a line that reads from the right too, by each of its words.
    s.press_word("שלי");
    assert_eq!(s.cx.opened_url().as_deref(), Some("https://example.org/he"));
    assert!(s.see(|a| a.revealed.is_empty()));
    s.press_word("present");
    assert_eq!(s.see(|a| a.revealed.len()), 1);
}

/// A quote's bar is where its words start: at the right of Hebrew. It was at
/// the left of any, the width of the chat away from them.
#[gpui_kit::test]
fn a_quotes_bar_is_where_it_starts(cx: &mut TestAppContext) {
    let s = Sweep::bridged(cx, &["> שלוש"]);
    let (bar, words) = (s.shown_at("quote-bar").unwrap(), s.word("שלוש"));
    assert!(bar.left() > words.right() && bar.left() < words.right() + px(20.), "{words:?}, and the bar at {bar:?}");
}

/// On a wallpaper's cards a post is as wide as its widest line, where those
/// from the right start, and not as all of them beside each other.
#[gpui_kit::test]
fn a_card_goes_by_the_widest_line(cx: &mut TestAppContext) {
    use guild_core::chat_style::{page::SwitchId, Paper, Place};
    let s = Sweep::bridged(cx, &["# אחת\n- שתיים\n> שלוש\nthe widest line of them all"]);
    let place = Place::Chat(s.gid("general"));
    s.demo.you.set_wallpaper(&place, Paper::Preset { id: "sunset".into() });
    s.demo.you.set_wallpaper_switch(&place, SwitchId::Dim, false);
    super::data_storage::until_drawn(&s, "message-card", true);
    let widest = s.word("all").right();
    // (What's quoted ends at its bar, 4 wide and 10 from it.)
    for (w, bar) in [("אחת", 0.), ("שלוש", 14.)] {
        assert!((s.word(w).right() + px(bar) - widest).abs() < px(2.), "{w}: {:?}, {widest:?}", s.word(w).right());
    }
}
