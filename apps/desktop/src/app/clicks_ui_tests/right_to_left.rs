//! Arabic and Hebrew messages (docs/design/right-to-left.md): where their
//! words stand, and that links, mentions and spoilers in them are still
//! what a click meets. Every sentence is made up.

use super::*;
#[cfg(target_os = "linux")]
use core::prelude::v1::test;

impl Sweep {
    /// `#memes` with `said` in it, by Ada, in turn.
    fn hears(cx: &mut TestAppContext, said: &[&str]) -> Sweep {
        let mut s = Sweep::new(cx);
        s.open(Scene::General);
        s.front(true);
        let (g, ada) = (s.gid("memes"), s.demo.bots[0].clone());
        s.runtime.block_on(async {
            for text in said {
                ada.send_text(&g, text, None).await.unwrap();
            }
        });
        s.update(|a, _, cx| a.debug_select_channel("memes", cx));
        let n = said.len();
        s.until("what Ada said", |a| a.messages.iter().rev().take_while(|m| m.author == ada.me().0).count() >= n);
        s.draw();
        s
    }

    pub(super) fn word(&self, word: &str) -> Bounds<Pixels> {
        let selector: &'static str = Box::leak(format!("word-{word}").into_boxed_str());
        self.vcx().debug_bounds(selector).unwrap_or_else(|| panic!("no {word:?}"))
    }

    /// Each of `words` is on one row, and the next of them right of it.
    fn from_left(&self, words: &[&str]) {
        for two in words.windows(2) {
            let (a, b) = (self.word(two[0]), self.word(two[1]));
            assert!((a.center().y - b.center().y).abs() < px(2.) && a.right() <= b.left() + px(0.6), "{two:?}: {a:?}, then {b:?}");
        }
    }

    pub(super) fn press_word(&self, word: &str) {
        let at = self.word(word).center();
        let mut cx = self.vcx();
        cx.simulate_event(hover(at));
        cx.simulate_event(press(at));
        cx.simulate_event(release(at));
        self.draw();
    }
}

#[gpui_kit::test]
fn words_from_the_right_stand_in_their_order(cx: &mut TestAppContext) {
    let s = Sweep::hears(
        cx,
        &["plain words (41) here", "אחת שתיים, שלוש (47) `let owls` ארבע", "these say חמש שש (48) ok", "- שבע\n- eight תשע\n\nעשר"],
    );
    s.from_left(&["plain ", "words ", "(41) ", "here"]);
    // Brackets are turned to face what's in them, and code isn't.
    s.from_left(&["ארבע", "let", "owls", "47", "שלוש", "שתיים", "אחת"]);
    s.from_left(&["these", "say", "48", "שש", "חמש", "ok"]);
    // A line from the right starts at the right edge, each by its own first
    // letter; English where it did.
    let (left, right) = (s.word("plain ").left(), s.word("אחת").right());
    assert!(right - left > px(400.), "{left:?} to {right:?}");
    assert_eq!(s.word("these").left(), left);
    assert_eq!(s.word("עשר").right(), right);
    assert!(s.word("שבע").right() > right - px(20.) && s.word("שבע").right() < right);
    s.from_left(&["eight", "תשע"]);
    assert!(s.word("eight").left() < left + px(20.));
    // The empty line between.
    assert!(s.word("עשר").top() - s.word("תשע").bottom() > px(15.));
}

/// A long one: its first word at the top right, and each row filled from
/// there.
#[gpui_kit::test]
fn rows_go_down_as_they_are_read(cx: &mut TestAppContext) {
    let words: Vec<String> = (0..40).map(|i| format!("מילה{}", char::from_u32(0x5d0 + i % 27).unwrap().to_string().repeat(1 + i as usize / 27))).collect();
    let s = Sweep::hears(cx, &[&words.join(" ")]);
    let at: Vec<Bounds<Pixels>> = words.iter().map(|w| s.word(w)).collect();
    let rows = at.windows(2).filter(|two| two[1].top() > two[0].top() + px(5.)).count();
    assert!(rows >= 1, "all on one row");
    for two in at.windows(2) {
        let same = (two[0].top() - two[1].top()).abs() < px(1.);
        assert!(if same { two[1].right() < two[0].left() } else { two[1].top() > two[0].top() && two[1].right() == at[0].right() }, "{two:?}");
    }
}

#[gpui_kit::test]
fn what_can_be_pressed_still_can(cx: &mut TestAppContext) {
    let s = Sweep::hears(cx, &["הקישור https://example.org/owls וגם ||סוד גדול|| כאן"]);
    s.from_left(&["כאן", "גדול", "סוד", "וגם", "https://example.org/owls", "הקישור"]);
    s.press_word("https://example.org/owls");
    assert_eq!(s.cx.opened_url().as_deref(), Some("https://example.org/owls"));
    assert!(s.see(|a| a.revealed.is_empty()));
    s.press_word("גדול");
    assert_eq!(s.see(|a| a.revealed.len()), 1, "all of it at once");
}

/// GPUI's own wrapping, for toasts, topics and the like
/// (third_party/gpui-pre, text_system/both_ways.rs): where each row starts
/// in the text, and whether they start at the right edge.
#[gpui_kit::test]
fn text_that_wraps_is_cut_as_it_is_read(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    let rows = |text: &str, wide: f32| -> (Vec<String>, bool) {
        let run = TextRun { len: text.len(), font: font("Inter"), color: black(), background_color: None, underline: None, strikethrough: None };
        let lines = s.vcx().update(|w, _| w.text_system().shape_text(text.to_string().into(), px(16.), &[run], Some(px(wide)), None)).unwrap();
        let line = &lines[0];
        let mut starts = vec![0];
        for (i, at) in line.wrap_boundaries.iter().enumerate() {
            let last = line.wrap_boundaries.get(i + 1).map_or(line.unwrapped_layout.runs.len(), |b| b.run_ix);
            starts.push(line.unwrapped_layout.runs[at.run_ix..last.max(at.run_ix + 1)].iter().flat_map(|r| r.glyphs.iter().map(|g| g.index)).min().unwrap());
        }
        let ends = starts.iter().skip(1).copied().chain([text.len()]);
        (starts.iter().zip(ends).map(|(a, b)| text[*a..b].trim_end().to_string()).collect(), line.from_right)
    };
    let hebrew = "אחת שתיים שלוש ארבע חמש שש שבע שמונה";
    let (cut, right) = rows(hebrew, 150.);
    assert!(right && cut.len() > 2, "{cut:?}");
    assert_eq!(cut.join(" "), hebrew, "no word parted, none lost");
    let (cut, right) = rows(&format!("{}: see you there, and bring a lamp", guild_core::bidi::apart("נועה")), 150.);
    assert!(!right && cut.len() > 1 && cut[0].contains("נועה"), "{cut:?}");
    // All other text is none of this.
    let (cut, right) = rows("see you there, and bring a lamp", 150.);
    assert!(!right && cut.len() > 1, "{cut:?}");
}

/// GPUI's own wrapping with Linux's own shaper, which gives the glyphs of a
/// line that starts at the right from there: GPUI found no width in it, and
/// all of a poll's question was on one row, off the card's edge.
#[cfg(target_os = "linux")]
#[test]
fn linux_cuts_a_line_from_the_right_into_rows() {
    let cx = gpui::HeadlessAppContext::new(gpui::Platform::text_system(&*gpui_linux::current_platform(true)));
    let system = gpui::WindowTextSystem::new(cx.text_system().clone());
    for text in [
        "איזה יום מתאים לכולם לביקור במצפה הכוכבים הישן שעל הגבעה, לפני שמכבים את האורות?",
        "הלילה Ada, which of the nights מתאים לכולם לביקור at the old observatory שעל הגבעה?",
        "Which of the nights after the new moon works for everyone at the observatory?",
    ] {
        let run = TextRun { len: text.len(), font: font("DejaVu Sans"), color: gpui::black(), background_color: None, underline: None, strikethrough: None };
        let lines = system.shape_text(SharedString::from(text), px(18.), &[run], Some(px(300.)), None).unwrap();
        let [line] = &lines[..] else { panic!("{text}: {} lines", lines.len()) };
        let whole = &line.unwrapped_layout;
        // Each glyph's place among the runs, in the text, and from the left.
        let glyphs: Vec<_> = whole.runs.iter().enumerate().flat_map(|(r, run)| run.glyphs.iter().enumerate().map(move |(g, glyph)| ((r, g), glyph.index, glyph.position.x))).collect();
        let starts: Vec<usize> = line.wrap_boundaries().iter().map(|b| glyphs.iter().position(|g| g.0 == (b.run_ix, b.glyph_ix)).unwrap()).collect();
        assert!(whole.width > px(600.) && starts.len() >= 2, "{text}: {:?} wide, cut at {starts:?}", whole.width);

        // No row is wider than there's room for, and each goes on where the
        // one over it stops.
        let edges: Vec<usize> = [0].into_iter().chain(starts).chain([glyphs.len()]).collect();
        let mut read = 0;
        for row in edges.windows(2) {
            let in_it = &glyphs[row[0]..row[1]];
            let wide = glyphs.get(row[1]).map_or(whole.width, |g| g.2) - in_it[0].2;
            // (GPUI lets the space a row ends in stand out.)
            assert!(wide > px(20.) && wide <= px(308.), "{text}: {row:?} is {wide:?} wide");
            let (first, last) = (in_it.iter().map(|g| g.1).min().unwrap(), in_it.iter().map(|g| g.1).max().unwrap());
            assert!(first >= read && last > first, "{text}: {row:?} says {first} to {last}, after {read}");
            read = last;
        }
    }
}
