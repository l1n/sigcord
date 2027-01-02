//! A long chat, of which only the rows in view and round it are made
//! (docs/design/chat-list.md): how many that is, and that nobody can tell.

use super::*;
use crate::app::rows::Scroll;
use guild_core::present::HELD_MOST;

/// What a view and a screenful either way may take, with the shortest rows.
const MOST: usize = 130;

impl Sweep {
    /// The messages in this draw, by when they were sent: counted from the
    /// outside, so it says the same of a list that makes them all.
    fn rows_made(&self) -> Vec<u64> {
        let all: Vec<u64> = self.see(|a| a.messages.iter().map(|m| m.sent_at).collect());
        all.into_iter().filter(|at| self.message_drawn(*at).is_some()).collect()
    }

    pub(super) fn message_drawn(&self, at: u64) -> Option<Bounds<Pixels>> {
        self.vcx().debug_bounds(Box::leak(format!("message-{at}").into_boxed_str()))
    }

    /// Every message in view has been made, and none is anywhere else than
    /// the list says.
    fn all_in_view(&self, why: &str) {
        let (view, rows) = self.see(|a| {
            let (view, moved) = (a.scroll.bounds(), a.scroll.offset().y);
            let row = |ix: usize| a.scroll.bounds_for_item(a.item_of(ix)).map(|b| b + point(px(0.), moved));
            (view, a.messages.iter().enumerate().filter(|(_, m)| m.call.is_none()).filter_map(|(ix, m)| Some((m.body.clone(), m.sent_at, row(ix)?))).collect::<Vec<_>>())
        });
        let mut seen = 0;
        for (body, at, b) in rows.iter().filter(|(_, _, b)| b.top() < view.bottom() - px(1.) && b.bottom() > view.top() + px(1.)) {
            let drawn = self.message_drawn(*at).unwrap_or_else(|| panic!("{why}: {body:?} is in view, and empty"));
            // (The NEW line is in its message's row, over it.)
            assert!((drawn.bottom() - b.bottom()).abs() < px(1.), "{why}: {body:?} is at {drawn:?}, not {b:?}");
            seen += 1;
        }
        assert!(seen > 0, "{why}: nothing in view");
    }

    fn wheel(&self, by: Pixels) {
        let middle = self.see(|a| a.scroll.bounds().center());
        self.vcx().simulate_event(ScrollEvent { position: middle, delta: ScrollDelta::Pixels(point(px(0.), by)), ..Default::default() });
        // One draw, as the window has: `draw` lets another come first.
        self.vcx().update(|window, cx| window.draw(cx).clear(cx));
    }

    /// Where that message is in the window, if it's held.
    fn y_of(&self, body: &str) -> Option<Pixels> {
        self.see(|a| {
            let ix = a.messages.iter().position(|m| m.body == body)?;
            Some(a.scroll.bounds_for_item(a.item_of(ix))?.top() + a.scroll.offset().y)
        })
    }

    /// The first message whose row begins in view, and where.
    fn first_read(&self) -> (String, Pixels) {
        let top = self.see(|a| a.scroll.bounds().top());
        let bodies: Vec<String> = self.see(|a| a.messages.iter().map(|m| m.body.clone()).collect());
        bodies.into_iter().find_map(|b| self.y_of(&b).filter(|y| *y >= top).map(|y| (b, y))).expect("a message in view")
    }

    fn bare(&self) -> usize {
        self.see(|a| a.scroll.debug_made().1)
    }

    pub(super) fn to_newest(&self) {
        self.update(|a, _, cx| {
            a.scroll.scroll_to_bottom();
            cx.notify();
        });
        self.draw();
    }
}

/// Said by two people, long and short: rows of every height, which nobody
/// knows before they're made.
fn say(s: &Sweep, name: &str, n: usize) {
    let (g, them) = (s.gid(name), s.demo.bots.clone());
    let words = "which goes on for long enough to take more than a line, and on a bit more ";
    s.runtime.block_on(async {
        for i in 1..=n {
            let body = match i % 7 {
                0 => format!("{i}: {}", words.repeat(1 + i % 5)),
                3 => format!("{i}: one\ntwo\nthree"),
                _ => format!("{i}: ok"),
            };
            them[(i / 4) % 2].send_text(&g, &body, None).await.unwrap();
        }
    });
    let last = format!("{n}: ");
    let start = Instant::now();
    while !s.demo.you.messages(&g, 5, None).iter().any(|m| m.body.starts_with(&last)) {
        assert!(start.elapsed() < crate::test_wait::WAIT, "timed out waiting to hear them");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// #memes with that many held, read, at its newest.
fn a_chat_of(cx: &mut TestAppContext, n: usize) -> Sweep {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.front(true);
    say(&s, "memes", n);
    s.demo.you.mark_read(&s.gid("memes"));
    s.update(|a, _, cx| {
        a.debug_select_channel("memes", cx);
        a.held.limit = n + 50;
        a.reload_messages();
        cx.notify();
    });
    s.draw();
    assert!(s.see(|a| a.messages.len()) >= n, "{} held", s.see(|a| a.messages.len()));
    s
}

/// The point of it: with 600 held a frame makes no more than with 200,
/// whatever it's for.
#[gpui_kit::test]
fn a_frame_makes_only_the_rows_near_the_view(cx: &mut TestAppContext) {
    let s = a_chat_of(cx, HELD_MOST - 10);
    let few = |what: &str| {
        let made = s.rows_made().len();
        assert!(made <= MOST, "{what}: {made} rows made");
        s.all_in_view(what);
    };
    few("opened at its newest");
    s.update(|a, w, cx| message_box::put(&a.composer, "typing".to_string(), w, cx));
    s.draw();
    few("a word typed");
    s.ada_posts("memes", "and this", 1);
    s.until("the new one", |a| a.messages.last().is_some_and(|m| m.body == "and this 1"));
    few("one came in");
    for i in 0..40 {
        s.wheel(px(90.));
        few(&format!("scrolled up, {i}"));
    }
    // All the way up, by far more than a screenful at once.
    while s.see(|a| a.scroll.offset().y) < px(-3000.) {
        s.wheel(px(2500.));
        few("up by three screenfuls");
    }
    let old = s.see(|a| a.message_ref(&a.messages[a.messages.len() / 2])).unwrap();
    s.update(|a, _, cx| {
        assert!(a.reveal(&old));
        cx.notify();
    });
    s.draw();
    few("a jump to the middle");
    s.to_newest();
    few("back at the newest");
    assert_eq!(s.bare(), 0, "draws with an empty place in view");
}

/// Up through rows never made before, whose heights were a guess: what's
/// read moves by what the wheel did and no more, and down again.
#[gpui_kit::test]
fn a_scroll_moves_what_is_read_by_the_wheel_alone(cx: &mut TestAppContext) {
    let s = a_chat_of(cx, 300);
    for by in [90., 340., 700., -90., -700.] {
        for i in 0..14 {
            let (body, y) = s.first_read();
            let was = s.see(|a| (a.scroll.offset().y, a.scroll.max_offset().y));
            s.wheel(px(by));
            let now = s.y_of(&body).unwrap();
            let ends = was.0 + px(by) > px(0.) || -(was.0 + px(by)) > was.1;
            assert!(ends || (now - y - px(by)).abs() < px(0.1), "{by}, {i}: {body:?} went from {y:?} to {now:?}");
            s.all_in_view(&format!("{by}, {i}"));
            // Drawn again, nothing moves.
            s.draw();
            assert!((s.y_of(&body).unwrap() - now).abs() < px(0.1), "{by}, {i}: {body:?} moved by itself");
        }
    }
    assert_eq!(s.bare(), 0, "draws with an empty place in view");
}

/// A little up from the newest it still counts as there, and rows above are
/// made for the first time: what's in view doesn't move.
#[gpui_kit::test]
fn just_short_of_the_newest_nothing_moves(cx: &mut TestAppContext) {
    let s = a_chat_of(cx, 200);
    let last = s.see(|a| a.messages.last().unwrap().body.clone());
    // As if they'd never been made.
    s.wheel(px(20.));
    assert!(s.see(|a| a.is_at_bottom()));
    let y = s.y_of(&last).unwrap();
    s.update(|a, _, cx| {
        a.scroll.debug_forget();
        cx.notify();
    });
    s.draw();
    s.draw();
    assert!((s.y_of(&last).unwrap() - y).abs() < px(0.1), "{y:?}, then {:?}", s.y_of(&last));
    s.all_in_view("just short of the newest");
}

/// One that got higher since it was last made, and comes near the view as
/// those in it get lower: the newest stays where it is.
#[gpui_kit::test]
fn one_that_grew_out_of_sight_moves_nothing(cx: &mut TestAppContext) {
    let s = a_chat_of(cx, 200);
    for _ in 0..6 {
        s.wheel(px(300.));
    }
    s.to_newest();
    // The one above the first that's made round the newest.
    let made = s.rows_made();
    let first = s.see(|a| (1..a.messages.len()).rev().take_while(|i| made.contains(&a.messages[*i].sent_at)).last().unwrap());
    let edit = |ix: usize, to: &str| {
        let m = s.see(|a| a.message_ref(&a.messages[ix])).unwrap();
        let who = s.demo.bots.iter().find(|b| b.me() == m.author).unwrap().clone();
        s.runtime.block_on(who.edit_message(&m.group, m.sent_at, to)).unwrap();
        s.until("the edit", |a| a.messages[ix].body == to);
        s.draw();
        s.message_drawn(m.sent_at).is_some()
    };
    assert!(!edit(first - 1, "much more to say, ".repeat(120).trim_end()), "out of sight");
    for ix in (first..s.see(|a| a.messages.len())).rev() {
        edit(ix, "ok");
        assert!(s.see(|a| a.scroll.max_offset().y + a.scroll.offset().y) < px(0.5), "at the newest");
        let last = s.see(|a| a.messages.last().unwrap().sent_at);
        let (row, view) = (s.message_drawn(last).unwrap(), s.see(|a| a.scroll.bounds()));
        assert!(row.bottom() <= view.bottom() && row.bottom() > view.bottom() - px(40.), "{row:?} in {view:?}");
    }
    assert!(s.rows_made().contains(&s.see(|a| a.messages[first - 1].sent_at)), "made again");
}

/// Jumps to messages never made: at the top of the view at once, in the
/// first frame, wherever in the list; at its end, as near as it goes.
#[gpui_kit::test]
fn a_jump_lands_on_a_row_never_made(cx: &mut TestAppContext) {
    let s = a_chat_of(cx, 400);
    for ix in [3, 200, 57, 390, 120] {
        let (to, body) = s.see(|a| (a.message_ref(&a.messages[ix]).unwrap(), a.messages[ix].body.clone()));
        s.update(|a, _, cx| {
            assert!(a.reveal(&to));
            cx.notify();
        });
        s.vcx().update(|window, cx| window.draw(cx).clear(cx));
        for again in 0..3 {
            let (top, left) = s.see(|a| (a.scroll.bounds().top(), a.scroll.max_offset().y + a.scroll.offset().y));
            let y = s.y_of(&body).unwrap() - top;
            assert!(y.abs() < px(0.1) || (ix == 390 && left < px(0.1) && y > px(0.)), "{body:?} at {y:?}, draw {again}, {left:?} from the end");
            s.all_in_view(&format!("at {body:?}"));
            s.draw();
        }
        assert!(s.see(|a| a.is_flashing(&a.messages[ix])));
    }
    assert_eq!(s.bare(), 0, "draws with an empty place in view");
}

/// A chat opens at its NEW line, however far up that is.
#[gpui_kit::test]
fn a_long_chat_opens_at_its_new_line(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.front(true);
    say(&s, "memes", 40);
    s.demo.you.mark_read(&s.gid("memes"));
    s.ada_posts("memes", "new", 320);
    s.update(|a, _, cx| a.debug_select_channel("memes", cx));
    s.draw();
    let (line, top) = (s.vcx().debug_bounds("new-line").expect("the line"), s.see(|a| a.scroll.bounds().top()));
    assert!(line.top() >= top && line.top() < top + px(20.), "{line:?} under {top:?}");
    assert_eq!(s.first_read().0, "new 1");
    assert!(s.rows_made().len() <= MOST, "{}", s.rows_made().len());
    s.all_in_view("at the line");
}

/// The page keys go by a view at a time, over rows never made.
#[gpui_kit::test]
fn the_page_keys_go_by_a_view(cx: &mut TestAppContext) {
    let s = a_chat_of(cx, 300);
    let mut went = vec![];
    for _ in 0..8 {
        let (body, y) = s.first_read();
        s.vcx().simulate_keystrokes("pageup");
        s.draw();
        went.push((s.y_of(&body).unwrap() - y, body));
        s.all_in_view("a page up");
    }
    let by = went[0].0;
    assert!(by > px(300.), "{went:?}");
    assert!(went.iter().all(|w| (w.0 - by).abs() < px(0.1)), "{went:?}");
    for _ in 0..9 {
        s.vcx().simulate_keystrokes("pagedown");
        s.draw();
        s.all_in_view("a page down");
    }
    assert!(s.see(|a| a.is_at_bottom()));
}

/// The window narrower, then wide again: every row's height changes, and
/// the message read stays, or the newest does.
#[gpui_kit::test]
fn a_window_made_narrower_keeps_its_place(cx: &mut TestAppContext) {
    let s = a_chat_of(cx, 300);
    let to = |w: f32, h: f32| {
        s.vcx().simulate_resize(size(px(w), px(h)));
        s.draw();
    };
    for (w, h) in [(940., 840.), (1320., 840.), (1000., 640.), (WINDOW.0, WINDOW.1)] {
        to(w, h);
        assert!(s.see(|a| a.scroll.max_offset().y + a.scroll.offset().y) < px(0.5), "at the newest, {w} wide");
        s.all_in_view("at the newest");
    }
    for _ in 0..12 {
        s.wheel(px(400.));
    }
    for (w, h) in [(940., 840.), (1320., 840.), (1000., 640.), (WINDOW.0, WINDOW.1)] {
        let (body, y) = s.first_read();
        to(w, h);
        assert!((s.y_of(&body).unwrap() - y).abs() < px(0.6), "{body:?} at {:?}, not {y:?}, {w} wide", s.y_of(&body));
        s.all_in_view("up a way");
    }
    assert_eq!(s.bare(), 0, "draws with an empty place in view");
}

/// An edit scrolled out of sight is still open, with its words and the
/// keyboard; so is the emoji picker on a message.
#[gpui_kit::test]
fn an_edit_scrolled_away_keeps_its_words_and_the_keyboard(cx: &mut TestAppContext) {
    let s = a_chat_of(cx, 200);
    let (you, g) = (s.demo.you.clone(), s.gid("memes"));
    let at = s.runtime.block_on(async { you.send_text(&g, "the ladder's mine", None).await.unwrap() });
    s.ada_posts("memes", "after it", 5);
    s.until("them all", |a| a.messages.last().is_some_and(|m| m.body == "after it 5"));
    let it = |a: &GuildApp| a.messages.iter().find(|m| m.sent_at == at).unwrap().clone();
    s.update(|a, w, cx| {
        let m = it(a);
        a.start_edit(a.message_ref(&m).unwrap(), m.source.clone(), m.body.clone(), w, cx);
    });
    s.draw();
    s.vcx().simulate_input("!");
    for _ in 0..10 {
        s.wheel(px(900.));
    }
    assert!(s.message_drawn(at).is_some_and(|b| b.top() > s.see(|a| a.scroll.bounds().bottom()) + px(2000.)), "made, a long way down");
    s.vcx().simulate_input("!");
    s.draw();
    let app = s.app();
    let text = s.cx.read(|cx| app.read(cx).editing.as_ref().map(|e| e.input.read(cx).value().to_string()));
    assert_eq!(text.as_deref(), Some("the ladder's mine!!"));
    assert!(s.rows_made().len() <= MOST);

    s.update(|a, w, cx| {
        a.cancel_edit(w, cx);
        a.picker_for = a.message_ref(&it(a));
        cx.notify();
    });
    s.draw();
    assert!(s.message_drawn(at).is_some(), "the picker's");
    s.update(|a, _, cx| {
        a.picker_for = None;
        cx.notify();
    });
    s.draw();
    assert!(s.message_drawn(at).is_none(), "nothing needs it now");
}

/// ↑ from the newest: every message in turn, each in sight, also those
/// that weren't made when the keyboard set out; and from a message scrolled
/// away the next key goes on from there.
#[gpui_kit::test]
fn the_keyboard_goes_through_all_of_them(cx: &mut TestAppContext) {
    let s = a_chat_of(cx, 150);
    s.update(|a, w, cx| a.debug_focus_composer(w, cx));
    let press = |key: &str| {
        s.vcx().simulate_keystrokes(key);
        s.draw();
        s.draw();
    };
    press("shift-f6");
    let on = || s.see(|a| a.messages.iter().position(|m| a.keyboard_in(m)));
    let n = s.see(|a| a.messages.len());
    assert_eq!(on(), Some(n - 1), "the newest");
    for i in 1..100 {
        press("up");
        assert_eq!(on(), Some(n - 1 - i));
        let at = s.vcx().update(|window, cx| says::focused_at(window, cx)).expect("a message");
        let view = s.see(|a| a.scroll.bounds());
        assert!(at.top() >= view.top() && (at.bottom() <= view.bottom() || at.size.height > view.size.height - px(20.)), "{i} up: {at:?} is out of sight");
    }
    // Scrolled away from, and on from there.
    s.to_newest();
    assert_eq!(on(), Some(n - 100), "it still has the keyboard");
    press("down");
    assert_eq!(on(), Some(n - 99));
    let at = s.vcx().update(|window, cx| says::focused_at(window, cx)).expect("a message");
    let view = s.see(|a| a.scroll.bounds());
    assert!(at.top() >= view.top() && at.top() < view.bottom(), "{at:?} brought into sight, in {view:?}");
    assert!(s.rows_made().len() <= MOST);
}

/// A screen reader has every message held, made or not, in order and in the
/// words it always had; one far away is brought into sight as it's gone to.
#[gpui_kit::test]
fn a_screen_reader_has_the_ones_out_of_sight(cx: &mut TestAppContext) {
    let s = a_chat_of(cx, 250);
    let read: Vec<String> = s.stops().into_iter().filter(|x| x.role == "ListItem").map(|x| x.says).collect();
    let words: Vec<String> = s.see(|a| a.messages.iter().filter(|m| m.call.is_none()).map(says::message).collect());
    assert_eq!(read.len(), words.len());
    for (read, words) in read.iter().zip(&words) {
        assert_eq!(read, words);
    }
    assert!(s.rows_made().len() <= MOST, "{} made", s.rows_made().len());
    s.all_in_view("with a reader on");

    // As the reader's own "go to" does: the keyboard to it.
    let far = s.see(|a| a.messages[40].clone());
    s.update(|a, w, cx| a.debug_keyboard_to(&far, w, cx));
    s.draw();
    s.draw();
    let (view, at) = (s.see(|a| a.scroll.bounds()), s.message_drawn(far.sent_at).expect("made"));
    assert!(at.top() >= view.top() && at.top() < view.bottom(), "{at:?} in {view:?}");
    assert!(s.see(|a| a.keyboard_in(&far)));
    s.all_in_view("gone to it");
}

/// A thread holds all of its messages, however many, and makes as few.
#[gpui_kit::test]
fn a_long_thread_makes_only_the_rows_near_the_view(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.front(true);
    let (g, you, sid) = (s.gid("memes"), s.demo.you.clone(), s.demo.server.clone());
    let id = s.runtime.block_on(async {
        let at = you.send_text(&g, "a long one", None).await.unwrap();
        let id = you.create_thread(&MessageRef { group: g, author: you.me(), sent_at: at }, "Long").await.unwrap();
        for i in 1..=300 {
            you.send_in_thread(&sid, &id, &if i % 6 == 0 { format!("of these {i}, which goes on for more than the one line there is room for") } else { format!("of these {i}") }, None).await.unwrap();
        }
        id
    });
    s.update(|a, w, cx| {
        a.debug_select_channel("memes", cx);
        a.open_thread(id.clone(), w, cx);
    });
    s.until("the thread", |a| a.thread.as_ref().is_some_and(|t| t.messages.len() > 300 && at_newest(&t.scroll) && t.scroll.max_offset().y > px(200.)));
    let of = |f: &dyn Fn(&Scroll) -> f32| s.see(|a| f(&a.thread.as_ref().unwrap().scroll));
    let all: Vec<u64> = s.see(|a| a.thread.as_ref().unwrap().messages.iter().map(|m| m.sent_at).collect());
    let few = || {
        let made = all.iter().filter(|at| s.message_drawn(**at).is_some()).count();
        assert!(made <= MOST, "{made} rows made");
    };
    few();
    let y_of = |i: usize| of(&|t| f32::from(t.bounds_for_item(unread::thread_item(i)).unwrap().top() + t.offset().y - t.bounds().top()));
    let middle = s.see(|a| a.thread.as_ref().unwrap().scroll.bounds().center());
    for _ in 0..30 {
        let i = (0..all.len()).find(|i| y_of(*i) >= 0.).unwrap();
        let y = y_of(i);
        s.vcx().simulate_event(ScrollEvent { position: middle, delta: ScrollDelta::Pixels(point(px(0.), px(260.))), ..Default::default() });
        s.vcx().update(|window, cx| window.draw(cx).clear(cx));
        assert!((y_of(i) - y - 260.).abs() < 0.1, "message {i}: {y}, then {}", y_of(i));
        few();
    }
    // A reply's original, far up; and the newest again.
    let first = s.see(|a| a.thread.as_ref().unwrap().messages[20].clone());
    s.update(|a, _, cx| a.jump_to_quote(first.author.clone(), first.sent_at, true, cx));
    s.draw();
    assert!(y_of(20).abs() < 0.1, "{}", y_of(20));
    s.update(|a, _, cx| {
        a.thread.as_ref().unwrap().scroll.scroll_to_bottom();
        cx.notify();
    });
    s.draw();
    assert!(s.see(|a| at_newest(&a.thread.as_ref().unwrap().scroll)));
    few();
    assert_eq!(s.see(|a| a.thread.as_ref().unwrap().scroll.debug_made().1), 0, "draws with an empty place in view");
}

/// The files of messages held are fetched though they're far out of sight:
/// Signal's servers keep them for some 45 days only.
#[gpui_kit::test]
fn files_out_of_sight_are_still_fetched(cx: &mut TestAppContext) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.front(true);
    let (g, you, ada) = (s.gid("memes"), s.demo.you.clone(), s.demo.bots[0].clone());
    let file = std::env::temp_dir().join(format!("sigcord-rows-{}.png", std::process::id()));
    std::fs::write(&file, guild_core::png::encode_rgba(30, 12, &vec![200u8; 30 * 12 * 4])).unwrap();
    let at = s.runtime.block_on(ada.send_attachment(&g, file.to_str().unwrap(), "look")).unwrap();
    let _ = std::fs::remove_file(&file);
    s.ada_posts("memes", "since", 150);
    you.mark_read(&g);
    s.update(|a, _, cx| a.debug_select_channel("memes", cx));
    s.until("the photo", |a| a.messages.iter().find(|m| m.sent_at == at).is_some_and(|m| matches!(a.attachments.get(&m.attachments[0].id), Some(Loaded::Image(..)))));
    assert!(s.message_drawn(at).is_none(), "its message is out of sight");
    assert!(s.see(|a| a.is_at_bottom()));
}

/// A super reaction to a message out of sight bursts there and then, and not
/// as it's scrolled to, long after.
#[gpui_kit::test]
fn a_burst_out_of_sight_plays_as_it_comes(cx: &mut TestAppContext) {
    // Whatever this computer is set to.
    std::env::set_var("SIGNAL_GUILDS_REDUCE_MOTION", "0");
    let s = a_chat_of(cx, 200);
    let to = s.see(|a| a.message_ref(&a.messages[20])).unwrap();
    assert!(s.message_drawn(to.sent_at).is_none(), "out of sight");
    let ada = s.demo.bots[0].clone();
    for (n, emoji) in ["🔥", "🎉"].into_iter().enumerate() {
        s.runtime.block_on(ada.super_react(&to, guild_core::ReactionEmoji::Unicode(emoji.into()), true)).unwrap();
        s.until("the reaction", |a| a.messages[20].reactions.len() == n + 1);
        // (Not on the first a message has: nothing says that's new.)
        assert_eq!(s.see(|a| a.debug_bursting()), n == 1);
    }
    assert!(s.message_drawn(to.sent_at).is_none());
}

/// On cards, the one behind a run of messages stays as wide as the widest
/// of them once that's out of sight again.
#[gpui_kit::test]
fn a_card_stays_as_wide_as_one_out_of_sight(cx: &mut TestAppContext) {
    use guild_core::chat_style::{page::SwitchId, Place};
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.front(true);
    let g = s.gid("memes");
    s.runtime.block_on(async {
        let ada = s.demo.bots[0].clone();
        ada.send_text(&g, "the widest of them all by some way", None).await.unwrap();
        for i in 1..=120 {
            ada.send_text(&g, &format!("no {i}"), None).await.unwrap();
        }
    });
    s.heard(&g, "no 120");
    s.demo.you.mark_read(&g);
    let place = Place::Chat(g);
    let paper = s.demo.you.chat_style_page(&place, &t::for_looks(false)).papers[5].pick.clone();
    s.update(|a, _, cx| a.debug_select_channel("memes", cx));
    s.draw();
    // Every row gets higher, and the newest stays in view.
    s.demo.you.set_wallpaper(&place, paper);
    s.demo.you.set_wallpaper_switch(&place, SwitchId::Dim, false);
    data_storage::until_drawn(&s, "message-card", true);
    s.draw();
    assert!(s.see(|a| a.scroll.max_offset().y + a.scroll.offset().y) < px(0.5), "at the newest, on cards");
    let at = |body: &str| s.see(|a| a.messages.iter().find(|m| m.body == body).unwrap().sent_at);
    let (widest, last) = (at("the widest of them all by some way"), at("no 120"));
    // The card's part under the newest message, as it's painted.
    let card = || {
        let row = s.message_drawn(last).expect("the newest, in view");
        let (quads, scale) = s.vcx().update(|window, _| (window.painted_quads(), window.scale_factor()));
        let middle = row.center().y.scale(scale);
        quads.iter().filter(|q| q.bounds.top() <= middle && q.bounds.bottom() > middle && q.bounds.size.height <= (row.size.height + px(1.)).scale(scale) && q.bounds.left() > row.left().scale(scale)).map(|q| f32::from(q.bounds.size.width.0)).fold(0., f32::max) / scale
    };
    assert!(s.message_drawn(widest).is_none(), "out of sight, and never made");
    let before = card();
    while s.see(|a| a.scroll.offset().y) < px(0.) {
        s.wheel(px(600.));
    }
    assert!(s.message_drawn(widest).is_some());
    s.to_newest();
    assert!(s.message_drawn(widest).is_none(), "out of sight again");
    let after = card();
    assert!(before > 0. && after > before + 50., "{before}, then {after}");
    s.draw();
    assert_eq!(card(), after);
}

/// What a walk does next.
struct Dice(u64);

impl Dice {
    fn under(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

/// All of it mixed, at random: the wheel, jumps, the page keys, the window's
/// size, messages coming and edited. After each step what's in view is there,
/// and only what scrolls moved what's read. `SG_WALKS`: so many, for a deep
/// run (30 or so: GPUI's test scheduler runs out of numbers for its sessions
/// after that, and nextest stops a test at three minutes).
fn walk(cx: &mut TestAppContext, cards: bool) {
    use guild_core::chat_style::{page::SwitchId, Place};
    let mut s = a_chat_of(cx, 260);
    if cards {
        let place = Place::Chat(s.gid("memes"));
        let paper = s.demo.you.chat_style_page(&place, &t::for_looks(false)).papers[5].pick.clone();
        s.demo.you.set_wallpaper(&place, paper);
        s.demo.you.set_wallpaper_switch(&place, SwitchId::Dim, false);
        data_storage::until_drawn(&s, "message-card", true);
        s.draw();
    }
    let walks: u64 = std::env::var("SG_WALKS").ok().and_then(|n| n.parse().ok()).unwrap_or(1);
    for seed in 1..=walks {
        let mut dice = Dice(seed * 7919 + u64::from(cards));
        for step in 0..90 {
            stroll(&mut s, &mut dice, seed, step);
        }
    }
    assert_eq!(s.bare(), 0, "draws with an empty place in view");
}

fn stroll(s: &mut Sweep, dice: &mut Dice, seed: u64, step: u64) {
    let y_of = |at: u64| {
        s.see(|a| {
            let ix = a.messages.iter().position(|m| m.sent_at == at)?;
            Some(a.scroll.bounds_for_item(a.item_of(ix))?.top() + a.scroll.offset().y)
        })
        .expect("still held")
    };
    let first = |s: &Sweep| {
        let top = s.see(|a| a.scroll.bounds().top());
        let all: Vec<u64> = s.see(|a| a.messages.iter().map(|m| m.sent_at).collect());
        all.into_iter().find(|at| y_of(*at) > top - px(0.01))
    };
    // Messages whose row begins in view, and where.
    let in_view = || {
        s.see(|a| {
            let (view, moved) = (a.scroll.bounds(), a.scroll.offset().y);
            let row = |ix: usize| a.scroll.bounds_for_item(a.item_of(ix)).map(|b| b.top() + moved);
            a.messages.iter().enumerate().filter_map(|(ix, m)| Some((m.sent_at, row(ix)?))).filter(|(_, y)| *y >= view.top() && *y < view.bottom()).collect::<Vec<_>>()
        })
    };
    // How far from the top, and from the newest.
    let ends = || s.see(|a| (-a.scroll.offset().y, a.scroll.max_offset().y + a.scroll.offset().y));
    let (was, newest, len) = (ends(), s.see(|a| a.is_at_bottom()), s.see(|a| a.messages.len()));
    let read = first(s).map(|at| (at, y_of(at)));
    let (what, stays) = match dice.under(16) {
        0..=5 => {
            let by = px((dice.under(5000) as f32 - 2500.) / [1., 4., 40.][dice.under(3) as usize]);
            let before = in_view();
            s.wheel(by);
            let what = format!("the wheel by {by:?}");
            // Whatever is in view before and after went as far as the wheel
            // (not at an end, where it goes less far).
            let after = in_view();
            for (at, y) in before.iter().filter(|_| was.0 - by > px(0.) && was.1 + by > px(0.)) {
                if let Some((_, now)) = after.iter().find(|a| a.0 == *at) {
                    assert!((*now - *y - by).abs() < px(0.1), "{seed}/{step}, {what}: it went from {y:?} to {now:?}");
                }
            }
            (what, false)
        }
        6 | 7 => {
            // (One near the newest can't be at the top.)
            let ix = dice.under(len as u64 - 60) as usize;
            let to = s.see(|a| a.message_ref(&a.messages[ix])).unwrap();
            s.update(|a, _, cx| {
                assert!(a.reveal(&to));
                cx.notify();
            });
            s.draw();
            let (y, top) = (y_of(to.sent_at), s.see(|a| a.scroll.bounds().top()));
            assert!((y - top).abs() < px(0.1), "{seed}/{step}: a jump to {ix} ended at {y:?}, not {top:?}");
            (format!("a jump to {ix}"), false)
        }
        8 | 9 => {
            let (w, h) = (900. + dice.under(500) as f32, 560. + dice.under(400) as f32);
            s.vcx().simulate_resize(size(px(w), px(h)));
            (format!("the window {w} by {h}"), true)
        }
        10 => {
            let what = format!("came {seed}/{step}");
            s.ada_posts("memes", &what, 1);
            let body = format!("{what} 1");
            s.until("the new one", |a| a.messages.last().is_some_and(|m| m.body == body));
            (what, true)
        }
        11 | 12 => {
            let whose = |a: &GuildApp, ix: usize| s.demo.bots.iter().find(|b| b.me().0 == a.messages[ix].author).cloned();
            let ours: Vec<usize> = s.see(|a| (0..len).filter(|ix| a.messages[*ix].body.split_once(": ").is_some_and(|(n, _)| n.parse::<u32>().is_ok())).collect());
            let ix = ours[dice.under(ours.len() as u64) as usize];
            let (m, who) = s.see(|a| (a.message_ref(&a.messages[ix]).unwrap(), whose(a, ix).unwrap()));
            let to = &format!("{step}: ok{}", " and again".repeat([0, 3, 60][dice.under(3) as usize]));
            s.runtime.block_on(who.edit_message(&m.group, m.sent_at, to)).unwrap();
            s.until("the edit", |a| &a.messages[ix].body == to);
            (format!("{ix} edited to {} long", to.len()), true)
        }
        13 => {
            s.to_newest();
            assert!(ends().1 < px(0.5), "{seed}/{step}: sent to the newest");
            ("to the newest".into(), false)
        }
        14 => {
            s.vcx().simulate_keystrokes(if dice.under(2) == 0 { "pageup" } else { "pagedown" });
            ("a page".into(), false)
        }
        _ => ("nothing".into(), true),
    };
    s.draw();
    let what = format!("{seed}/{step}, {what}");
    s.all_in_view(&what);
    if stays && newest {
        assert!(s.see(|a| a.is_at_bottom()), "{what}: it was at the newest");
    } else if let Some((at, y)) = read.filter(|_| stays) {
        // Rows got lower, and there's no more either way.
        let clamped = ends().0 < px(0.5) || ends().1 < px(0.5);
        assert!(clamped || (y_of(at) - y).abs() < px(0.6), "{what}: what's read went from {y:?} to {:?}", y_of(at));
    }
    // Drawn again, nothing moves.
    if let Some((at, y)) = first(s).map(|at| (at, y_of(at))) {
        s.draw();
        assert!((y_of(at) - y).abs() < px(0.1), "{what}: then it moved by itself, from {y:?} to {:?}", y_of(at));
    }
}

#[gpui_kit::test]
fn a_walk_at_random_leaves_no_hole_and_loses_no_place(cx: &mut TestAppContext) {
    walk(cx, false);
}

#[gpui_kit::test]
fn a_walk_at_random_over_cards(cx: &mut TestAppContext) {
    walk(cx, true);
}
