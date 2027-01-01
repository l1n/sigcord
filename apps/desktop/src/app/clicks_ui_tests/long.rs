//! Pins and a forum's posts by the hundred, of which only the rows in view
//! and round it are made (app/long.rs), and nobody can tell.

use super::super::long::Long;
use super::super::rows::Scroll;
use super::*;

/// What a view and a screenful either way may take.
const MOST: usize = 70;

type List = fn(&GuildApp) -> &Option<Long>;
const PINS: List = |a| &a.nav.pins;
const POSTS: List = |a| &a.nav.posts;

impl Sweep {
    fn list<T>(&self, of: List, f: impl FnOnce(&Scroll) -> T) -> T {
        self.see(|a| f(of(a).as_ref().expect("it's open").debug_scroll()))
    }

    /// No more rows made than it takes, and never an empty one in view.
    fn few(&self, of: List, why: &str) {
        let (made, bare) = self.list(of, |l| l.debug_made());
        assert!(made <= MOST, "{why}: {made} rows made");
        assert_eq!(bare, 0, "{why}: an empty row in view");
    }

    fn roll(&self, of: List, by: f32) {
        let middle = self.list(of, |l| l.bounds().center());
        self.vcx().simulate_event(ScrollEvent { position: middle, delta: ScrollDelta::Pixels(point(px(0.), px(by))), ..Default::default() });
        // One draw, as the window has: `draw` lets another come first.
        self.vcx().update(|window, cx| window.draw(cx).clear(cx));
    }

    /// How far under the list's top a row is.
    fn row_y(&self, of: List, row: usize) -> f32 {
        self.list(of, |l| f32::from(l.bounds_for_item(row).expect("a row").top() + l.offset().y - l.bounds().top()))
    }

    /// Down by the wheel: each row moves by that and no more, and so on to
    /// the end, where the last row is.
    fn through(&self, of: List, rows: usize) {
        self.few(of, "opened");
        assert_eq!(self.list(of, |l| l.offset().y), px(0.), "at its top");
        for i in 0..30 {
            let on = (0..rows).find(|r| self.row_y(of, *r) >= 0.).unwrap();
            let y = self.row_y(of, on);
            self.roll(of, -150.);
            let now = self.row_y(of, on);
            assert!((y - now - 150.).abs() < 0.1, "row {on}: {y}, then {now}");
            self.few(of, &format!("scrolled down, {i}"));
        }
        while self.list(of, |l| l.max_offset().y + l.offset().y) > px(0.5) {
            self.roll(of, -1500.);
            self.few(of, "down by screenfuls");
        }
        let (end, high) = self.list(of, |l| (l.bounds_for_item(rows - 1).unwrap().bottom() + l.offset().y - l.bounds().bottom(), l.bounds().size.height));
        assert!(end.abs() < px(20.) && high > px(200.), "the last ends {end:?} from the view's end");
    }
}

/// #memes with that many pinned, and the pins open.
fn pins_of(cx: &mut TestAppContext, n: usize) -> Sweep {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.front(true);
    let (g, you, ada) = (s.gid("memes"), s.demo.you.clone(), s.demo.bots[0].clone());
    s.runtime.block_on(async {
        for i in 0..n {
            let body = if i % 5 == 0 { format!("{i}: {}", "one that goes on for long enough to take a few lines of the list ".repeat(3)) } else { format!("{i}: ok") };
            let at = ada.send_text(&g, &body, None).await.unwrap();
            ada.pin(&MessageRef { group: g, author: ada.me(), sent_at: at }, true).await.unwrap();
        }
    });
    s.update(|a, _, cx| a.debug_select_channel("memes", cx));
    s.until("the pins", |_| you.pinned(&g).len() >= n);
    s.update(|a, _, cx| a.debug_open_pins(true, cx));
    s.draw();
    s.draw();
    s
}

#[gpui_kit::test]
fn many_pins_make_only_the_rows_near_the_view(cx: &mut TestAppContext) {
    let s = pins_of(cx, 150);
    let n = s.list(PINS, |l| (0..).take_while(|i| l.bounds_for_item(*i).is_some()).count());
    assert!(n >= 150);
    s.through(PINS, n);
    // Closed and opened again: from the top.
    for open in [false, true] {
        s.update(|a, _, cx| a.debug_open_pins(open, cx));
        s.draw();
    }
    assert_eq!(s.list(PINS, |l| l.offset().y), px(0.));
    s.few(PINS, "opened again");
}

/// Tab goes to the buttons of every pin in turn, each in sight, also those
/// that weren't made as it set out.
#[gpui_kit::test]
fn tab_goes_through_all_of_the_pins(cx: &mut TestAppContext) {
    let s = pins_of(cx, 80);
    // By their key, which takes the keyboard there.
    s.update(|a, w, cx| {
        a.debug_open_pins(false, cx);
        a.debug_focus_composer(w, cx);
    });
    s.vcx().simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-p" } else { "ctrl-p" });
    s.draw();
    s.draw();
    let mut last = -1;
    let mut row = 0;
    for i in 0..100 {
        let at = s.vcx().update(|window, cx| says::focused_at(window, cx)).unwrap_or_else(|| panic!("tab {i}: nothing has the keyboard"));
        let view = s.list(PINS, |l| l.bounds());
        assert!(at.top() >= view.top() && at.bottom() <= view.bottom(), "tab {i}: {at:?} is out of sight in {view:?}");
        row = (0..).find(|r| s.list(PINS, |l| l.bounds_for_item(*r).unwrap().bottom() + l.offset().y) > at.top()).unwrap();
        assert!(row as i32 == last || row as i32 == last + 1, "tab {i}: from pin {last} to {row}");
        last = row as i32;
        s.few(PINS, "by the keyboard");
        s.vcx().simulate_keystrokes("tab");
        s.draw();
        s.draw();
    }
    assert!(row >= 45, "100 tabs went to pin {row}");
}

/// A screen reader has every one of them.
#[gpui_kit::test]
fn a_screen_reader_has_all_the_pins(cx: &mut TestAppContext) {
    let s = pins_of(cx, 150);
    s.stops();
    let jumps = s.stops().into_iter().filter(|x| x.says == "Jump").count();
    assert!(jumps >= 150, "{jumps}");
}

/// #memes made a forum, or one for pictures, with that many posts.
fn posts_of(cx: &mut TestAppContext, n: usize, kind: &str) -> (Sweep, GroupId) {
    let mut s = Sweep::new(cx);
    s.open(Scene::General);
    s.front(true);
    let (g, you) = (s.gid("memes"), s.demo.you.clone());
    s.update(|a, _, cx| a.debug_select_channel("memes", cx));
    let (sid, cid) = s.see(|a| (guild_core::ServerId(a.selected_server.clone()), guild_core::ChannelId(a.current_channel().unwrap().id.clone())));
    let picture = std::env::temp_dir().join(format!("sigcord-long-{}.png", std::process::id()));
    std::fs::write(&picture, guild_core::png::encode_rgba(30, 12, &vec![200u8; 30 * 12 * 4])).unwrap();
    s.runtime.block_on(async {
        you.edit_channel(&sid, &cid, guild_core::client::ChannelEdit { forum: Some(true), media: Some(kind == "media"), ..Default::default() }).await.unwrap();
        for i in 0..n {
            if kind == "media" {
                you.create_media_post(&g, &format!("Post {i}"), "", &[], &picture.to_string_lossy()).await.unwrap();
                continue;
            }
            you.create_post(&g, &format!("Post {i}"), if i % 3 == 0 { "words" } else { "words enough for the two lines that a post in the list has room for, and then some more of them, and more again" }, &[]).await.unwrap();
        }
    });
    let _ = std::fs::remove_file(&picture);
    s.until("the forum", |a| a.current_channel().is_some_and(|c| c.kind == kind));
    s.until("the posts", |a| you.threads(&g).len() >= n && a.nav.posts.is_some());
    s.draw();
    (s, g)
}

#[gpui_kit::test]
fn many_posts_make_only_the_rows_near_the_view(cx: &mut TestAppContext) {
    let (s, g) = posts_of(cx, 150, "forum");
    let you = s.demo.you.clone();
    let n = you.threads(&g).len();
    s.through(POSTS, n);
    // One that comes while another is read moves nothing.
    while s.list(POSTS, |l| l.offset().y) < px(-1000.) {
        s.roll(POSTS, 1500.);
    }
    s.roll(POSTS, -700.);
    s.draw();
    let on = (0..n).find(|r| s.row_y(POSTS, *r) >= 0.).unwrap();
    let y = s.row_y(POSTS, on);
    s.runtime.block_on(you.create_post(&g, "Newest", "of them", &[])).unwrap();
    s.until("the new post", |_| you.threads(&g).len() == n + 1);
    s.draw();
    assert!((s.row_y(POSTS, on + 1) - y).abs() < 0.1, "{y}, then {}", s.row_y(POSTS, on + 1));
    s.few(POSTS, "one came");
    // And it's a press that opens the one it's on.
    let post = you.threads(&g)[on + 1].id.clone();
    let at = s.list(POSTS, |l| l.bounds_for_item(on + 1).unwrap().origin + point(px(60.), l.offset().y + px(20.)));
    s.vcx().simulate_click(at, Modifiers::default());
    s.until("its thread", |a| a.thread.as_ref().is_some_and(|t| t.id == post));
    // At the top the newest comes in sight.
    s.update(|a, _, cx| a.close_thread(cx));
    while s.list(POSTS, |l| l.offset().y) < px(0.) {
        s.roll(POSTS, 3000.);
    }
    s.runtime.block_on(you.create_post(&g, "Newer yet", "of them", &[])).unwrap();
    s.until("the newer post", |_| you.threads(&g).len() == n + 2);
    s.draw();
    assert_eq!(s.list(POSTS, |l| l.offset().y), px(0.));
}

/// Tiles, as many to a row as fit: also in a window made narrower.
#[gpui_kit::test]
fn many_media_posts_make_only_the_rows_near_the_view(cx: &mut TestAppContext) {
    let (s, g) = posts_of(cx, 300, "media");
    let n = s.demo.you.threads(&g).len();
    let rows = || s.list(POSTS, |l| (0..).take_while(|i| l.bounds_for_item(*i).is_some()).count());
    let wide = s.list(POSTS, |l| f32::from(l.bounds().size.width));
    let per = ((wide - 32. + 8.) / 228.).floor() as usize;
    assert!(per >= 2, "{wide}");
    assert_eq!(rows(), n.div_ceil(per));
    s.through(POSTS, rows());
}
