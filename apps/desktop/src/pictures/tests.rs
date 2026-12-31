//! Pictures in a window of their own: what's decoded, how big, and what's
//! kept of it.

use super::*;
// gpui's glob exports its own `test`; the `#[test]` its macro writes must be
// Rust's.
use core::prelude::v1::test;
use guild_core::png::{bouncing_emoji, Face};

/// A list of pictures, each in a box of its own, in a window 400 by 600.
struct Wall {
    pictures: Vec<Held>,
    each: (f32, f32),
    scroll: ScrollHandle,
    drawn: usize,
}

impl Render for Wall {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        drawing(window, cx);
        self.drawn += 1;
        let (w, h) = self.each;
        div().id("wall").size_full().overflow_y_scroll().track_scroll(&self.scroll).children(self.pictures.iter().map(|p| div().w(px(w)).h(px(h)).flex_none().child(img(p.clone()).size_full())))
    }
}

fn wall(cx: &mut TestAppContext, pictures: Vec<Held>, each: (f32, f32)) -> (Entity<Wall>, &mut VisualTestContext) {
    // Once the window has its size: it opens a bigger one.
    let (v, cx) = cx.add_window_view(|_, _| Wall { pictures: vec![], each, scroll: ScrollHandle::new(), drawn: 0 });
    cx.simulate_resize(size(px(400.), px(600.)));
    v.update(cx, |w, _| w.pictures = pictures);
    settle(cx);
    (v, cx)
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    cx.run_until_parked();
}

/// Until everything asked for is in, and drawn.
fn settle(cx: &mut VisualTestContext) {
    for _ in 0..50 {
        draw(cx);
        if cx.update(|_, cx| store(cx).borrow().asked.is_empty()) {
            return draw(cx);
        }
    }
    panic!("still decoding");
}

fn to(v: &Entity<Wall>, y: f32, cx: &mut VisualTestContext) {
    v.read_with(cx, |w, _| w.scroll.set_offset(point(px(0.), px(-y))));
    draw(cx);
}

/// The sizes of it that are kept.
fn sizes(h: &Held, cx: &mut VisualTestContext) -> Vec<(u32, u32)> {
    cx.update(|_, cx| store(cx).borrow().known.get(&h.id).map(|k| k.sizes.clone()).unwrap_or_default())
}

fn photo(w: u32, h: u32, n: u8) -> Held {
    let p = image::RgbImage::from_fn(w, h, |x, y| image::Rgb([n.wrapping_mul(31), (x * 255 / w) as u8, (y * 255 / h) as u8]));
    let mut out = std::io::Cursor::new(vec![]);
    p.write_to(&mut out, image::ImageFormat::Jpeg).unwrap();
    Held::of(Arc::new(out.into_inner()))
}

/// Whatever this computer's own settings.
fn moving() {
    std::env::set_var("SIGNAL_GUILDS_REDUCE_MOTION", "0");
    crate::app::ANIMATE_UNFOCUSED.store(true, std::sync::atomic::Ordering::Relaxed);
}

fn mb(n: usize) -> f64 {
    n as f64 / (1 << 20) as f64
}

#[gpui_kit::test]
fn decoded_at_the_size_its_drawn_and_only_near_the_screen(cx: &mut TestAppContext) {
    let all: Vec<Held> = (0..20).map(|n| photo(1600, 1200, n)).collect();
    // Two to a screen, at two pixels to the point.
    let (v, cx) = wall(cx, all.clone(), (400., 300.));
    let here = |cx: &mut VisualTestContext| -> Vec<usize> { (0..20).filter(|i| !sizes(&all[*i], cx).is_empty()).collect() };
    assert_eq!(sizes(&all[0], cx), [(800, 600)]);
    assert_eq!(here(cx), [0, 1, 2, 3], "those on the screen, and the next screenful");
    to(&v, 3000., cx);
    settle(cx);
    assert_eq!(here(cx), [0, 1, 2, 3, 8, 9, 10, 11, 12, 13]);
    // A display with bigger dots, or the window's zoom: a bigger one, with
    // the one before drawn until it's in.
    cx.simulate_scale_factor_change(3.);
    settle(cx);
    let now = sizes(&all[10], cx);
    assert!(now.iter().any(|s| s.0 >= 1200 && s.0 <= 1310), "{now:?}");
}

#[gpui_kit::test]
fn the_ones_scrolled_past_first_are_let_go(cx: &mut TestAppContext) {
    let all: Vec<Held> = (0..80).map(|n| photo(1600, 1200, n)).collect();
    let (v, cx) = wall(cx, all.clone(), (400., 300.));
    for y in (0..23_400).step_by(300) {
        to(&v, y as f32, cx);
        settle(cx);
        let (whole, off) = cx.update(|_, cx| held(cx));
        assert!(mb(off) <= 64. && mb(whole) <= 80., "{:.0} MB, {:.0} off the screen", mb(whole), mb(off));
    }
    assert!(sizes(&all[0], cx).is_empty() && !sizes(&all[79], cx).is_empty());
    // Back at the top there's something of it at once, until it's decoded.
    let stand_in = |cx: &mut VisualTestContext| cx.update(|_, cx| store(cx).borrow().tiny.peek(&all[0].id).map(|t| t.size(0).width.0));
    assert_eq!(stand_in(cx), Some(32));
    to(&v, 0., cx);
    settle(cx);
    assert_eq!(sizes(&all[0], cx), [(800, 600)]);
}

#[gpui_kit::test]
fn whats_on_the_screen_stays_when_memory_is_short(cx: &mut TestAppContext) {
    let all: Vec<Held> = (0..12).map(|n| photo(1600, 1200, n)).collect();
    let (v, cx) = wall(cx, all.clone(), (400., 300.));
    to(&v, 2400., cx);
    settle(cx);
    cx.update(|_, cx| let_go(cx));
    assert!(sizes(&all[0], cx).is_empty(), "scrolled past");
    assert_eq!(sizes(&all[8], cx), [(800, 600)], "on the screen");
    let asked = |cx: &mut VisualTestContext| cx.update(|_, cx| store(cx).borrow().asked.len());
    draw(cx);
    assert_eq!(asked(cx), 0, "nothing shown is decoded again");
}

#[gpui_kit::test]
fn a_photo_shown_whole_is_let_go_when_its_closed(cx: &mut TestAppContext) {
    let p = photo(2400, 1800, 1);
    let (v, cx) = wall(cx, vec![p.clone()], (1200., 900.));
    assert_eq!(sizes(&p, cx), [(2400, 1800)]);
    assert!(cx.update(|_, cx| held(cx)).0 >= 2400 * 1800 * 4);
    v.update(cx, |w, _| w.each = (200., 150.));
    settle(cx);
    assert_eq!(sizes(&p, cx), [(400, 300)], "the small one stays");
    v.update(cx, |w, _| w.pictures.clear());
    draw(cx);
    cx.update(|_, cx| forget(&p, cx));
    assert_eq!(cx.update(|_, cx| held(cx)), (0, 0));
    assert!(cx.update(|_, cx| store(cx).borrow().tiny.is_empty() && store(cx).borrow().read.is_empty()), "nothing of it");
}

#[gpui_kit::test]
fn one_forgotten_on_its_way_in_leaves_nothing(cx: &mut TestAppContext) {
    let (_v, cx) = wall(cx, vec![], (400., 300.));
    let p = photo(800, 600, 1);
    let File::Here(bytes) = &p.file else { panic!("it's here") };
    // A view-once photo closed before it was read, and before it was decoded.
    let made = rules::decode(bytes, |n| n, true, rules::MOVING).map(|p| (p, None));
    cx.update(|_, cx| {
        let s = store(cx);
        s.borrow_mut().decoding += 1;
        read_in(&mut s.borrow_mut(), p.id.clone(), bytes.to_vec());
        decoded(p.id.clone(), made, cx);
        let s = s.borrow();
        assert!(s.read.is_empty() && s.kept.is_empty() && s.tiny.is_empty() && s.known.is_empty());
        assert_eq!(s.decoding, 0);
    });
}

#[gpui_kit::test]
fn an_animated_emoji_plays_while_its_on_the_screen(cx: &mut TestAppContext) {
    moving();
    let e = Held::of(Arc::new(bouncing_emoji(64, 0xFF6B6B, Face::Smile, 5)));
    let mut all = vec![e.clone()];
    all.extend((0..10).map(|n| photo(320, 240, n)));
    let (v, cx) = wall(cx, all, (300., 300.));
    let drawn = |cx: &mut VisualTestContext| v.read_with(cx, |w, _| w.drawn);
    let frames = cx.update(|_, cx| store(cx).borrow().kept.peek(&(e.id.clone(), (64, 64))).map(|p| p.frame_count()));
    assert_eq!(frames, Some(5));
    let before = drawn(cx);
    // Its frames are 80 ms each.
    for _ in 0..10 {
        cx.executor().advance_clock(Duration::from_millis(81));
        cx.run_until_parked();
    }
    assert!(drawn(cx) >= before + 9, "drawn {} times more", drawn(cx) - before);
    // Scrolled away, it wakes nobody.
    to(&v, 1800., cx);
    settle(cx);
    cx.executor().advance_clock(Duration::from_millis(100));
    cx.run_until_parked();
    let before = drawn(cx);
    cx.executor().advance_clock(Duration::from_secs(5));
    cx.run_until_parked();
    assert_eq!(drawn(cx), before);
}

#[gpui_kit::test]
fn a_big_animation_is_played_not_kept(cx: &mut TestAppContext) {
    moving();
    // Forty frames of 1 MB.
    let e = Held::of(Arc::new(bouncing_emoji(512, 0xFF6B6B, Face::Smile, 40)));
    let (v, cx) = wall(cx, vec![e.clone(), photo(320, 240, 1), photo(320, 240, 2), photo(320, 240, 3), photo(320, 240, 4), photo(320, 240, 5)], (256., 600.));
    assert_eq!(cx.update(|_, cx| held(cx)).0, 512 * 512 * 4 + 320 * 240 * 4, "its first frame, and the next picture");
    let now = |cx: &mut VisualTestContext| cx.update(|_, cx| store(cx).borrow().playing.get(&e.id).and_then(|p| p.now.as_ref().map(|n| n.id)));
    let mut seen = HashSet::new();
    let start = Instant::now();
    while seen.len() < 60 {
        assert!(start.elapsed() < crate::test_wait::WAIT, "{} frames", seen.len());
        // Its thread is a real one.
        std::thread::sleep(Duration::from_millis(1));
        cx.executor().advance_clock(Duration::from_millis(20));
        draw(cx);
        seen.extend(now(cx));
    }
    // Off the screen it stops.
    to(&v, 1800., cx);
    draw(cx);
    assert!(cx.update(|_, cx| store(cx).borrow().playing.is_empty()));
}

#[gpui_kit::test]
fn one_that_cant_be_read_is_tried_again_a_minute_later(cx: &mut TestAppContext) {
    let (asked, works) = (Rc::new(std::cell::Cell::new(0)), Rc::new(std::cell::Cell::new(false)));
    let good = guild_core::png::draw_emoji(64, 0x8E6E53, Face::Eyes);
    let p = Held::named("flaky", {
        let (asked, works) = (asked.clone(), works.clone());
        move || {
            asked.set(asked.get() + 1);
            let r = if works.get() { Ok(good.clone()) } else { Err("gone".into()) };
            Box::pin(async move { r })
        }
    });
    let (_v, cx) = wall(cx, vec![p.clone()], (64., 64.));
    for _ in 0..5 {
        draw(cx);
    }
    assert_eq!(asked.get(), 1);
    works.set(true);
    cx.executor().advance_clock(AGAIN + Duration::from_secs(1));
    settle(cx);
    assert_eq!((asked.get(), sizes(&p, cx)), (2, vec![(64, 64)]));
}

/// GPUI's `img` keeps what it decodes until the app quits: nothing in the
/// app may draw a picture with it.
#[test]
fn only_this_module_draws_pictures() {
    fn look(dir: &Path, bad: &mut Vec<String>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                look(&p, bad);
                continue;
            }
            if p.extension().is_none_or(|x| x != "rs") || p.ends_with("pictures.rs") || p.ends_with("pictures/tests.rs") {
                continue;
            }
            let text = std::fs::read_to_string(&p).unwrap();
            let uses = |what: &str| text.lines().any(|l| !l.trim_start().starts_with("//") && l.contains(what));
            // One that globs GPUI's names has its `img`, unless ours is
            // brought in by name; a glob of its parent has the parent's.
            let globs = text.lines().any(|l| l.starts_with("use gpui_kit::*;"));
            if uses("gpui_kit::img") || uses("gpui::img") || uses(".use_asset") || (globs && uses(" img(") | uses("(img(") && !text.contains("use crate::pictures::")) {
                bad.push(p.display().to_string());
            }
        }
    }
    let mut bad = vec![];
    look(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut bad);
    assert!(bad.is_empty(), "these draw with GPUI's img, not crate::pictures': {bad:#?}");
}
