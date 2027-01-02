//! A click on a sticker in the chat opens its pack (see DESIGN.md,
//! Stickers, The pack view), on the demo in a headless window: the sticker
//! clicked is marked, pointing at another shows it big in the head, the
//! buttons are the ones core gives and each does what it says, and Esc or
//! a click beside the view closes it.

use super::*;
// gpui's glob exports its own `test`; the `#[test]` its macro writes must be
// Rust's.
use core::prelude::v1::test;
use std::time::Duration;

struct World {
    runtime: tokio::runtime::Runtime,
    demo: guild_core::demo::Demo,
    app: Entity<GuildApp>,
}

/// The app on a fresh demo world, in #general.
fn open(cx: &mut TestAppContext) -> (World, &mut VisualTestContext) {
    // The client runs on tokio, whose threads wake the window's tasks:
    // not GPUI's deterministic schedule.
    cx.executor().allow_parking();
    cx.update(gpui_kit::init);
    notify::disable_system_notifications();
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().worker_threads(2).build().unwrap();
    let demo = runtime.block_on(guild_core::demo::start(None, false)).unwrap();
    let (client, rt) = (demo.you.clone(), crate::bridge::Rt::new(runtime.handle().clone()));
    let mut app = None;
    let window = cx.open_window(size(px(1320.), px(840.)), |window, cx| {
        let view = cx.new(|cx| GuildApp::new(client, rt, CallSetup::default(), window, cx));
        app = Some(view.clone());
        gpui_kit::base::Root::new(view, window, cx)
    });
    let cx = VisualTestContext::from_window(window.into(), cx).into_mut();
    let w = World { runtime, demo, app: app.unwrap() };
    let app = w.app.clone();
    cx.update(|_, cx| app.update(cx, |a, cx| a.debug_select_channel("general", cx)));
    draw(cx);
    (w, cx)
}

fn draw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
}

/// Until `f` holds, letting the client's changes reach the window.
fn until(cx: &mut VisualTestContext, what: &str, mut f: impl FnMut(&mut VisualTestContext) -> bool) {
    let start = std::time::Instant::now();
    loop {
        cx.executor().advance_clock(Duration::from_millis(50));
        draw(cx);
        if f(cx) {
            return;
        }
        assert!(start.elapsed() < crate::test_wait::WAIT, "timed out waiting for: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn mouse(cx: &mut VisualTestContext, at: Point<Pixels>, click: bool) {
    cx.simulate_event(MouseMoveEvent { position: at, modifiers: Modifiers::default(), pressed_button: None });
    if click {
        cx.simulate_event(MouseDownEvent { position: at, modifiers: Modifiers::default(), button: MouseButton::Left, click_count: 1, first_mouse: false });
        cx.simulate_event(MouseUpEvent { position: at, modifiers: Modifiers::default(), button: MouseButton::Left, click_count: 1 });
    }
    draw(cx);
}

/// Click the element drawn with this debug selector.
fn click(cx: &mut VisualTestContext, selector: String) {
    let b = cx.debug_bounds(Box::leak(selector.clone().into_boxed_str())).unwrap_or_else(|| panic!("{selector} is drawn"));
    mouse(cx, b.center(), true);
}

fn view(w: &World, cx: &mut VisualTestContext) -> Option<StickerPackView> {
    cx.update(|_, cx| w.app.read(cx).debug_sticker_pack_view())
}

fn is_open(w: &World, cx: &mut VisualTestContext) -> bool {
    cx.update(|_, cx| w.app.read(cx).debug_sticker_pack_hovered().is_some())
}

fn labels(v: &StickerPackView) -> Vec<&str> {
    v.actions.iter().map(|a| a.label.as_str()).collect()
}

#[gpui_kit::test]
fn a_click_on_a_sticker_opens_its_pack(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    // Grace sends a sticker from her own pack, which we don't have.
    let grace = w.demo.bots[1].clone();
    let general = w.demo.you.manifest(&w.demo.server).unwrap().channels.iter().find(|c| c.name == "general").unwrap().group.id;
    let pack = w.runtime.block_on(async {
        use guild_core::png::{draw_emoji, Face};
        let stickers = vec![(draw_emoji(64, 0x8E6E53, Face::Eyes), "🦉".into()), (draw_emoji(64, 0x3D5AFE, Face::Star), "⭐".into()), (draw_emoji(64, 0xB57EDC, Face::Heart), "💜".into())];
        let pack = grace.backend().upload_sticker_pack(guild_core::StickerUpload { title: "Night Birds".into(), author: "Grace".into(), stickers, cover: None }).await.unwrap();
        grace.send_sticker(&general, Sticker { pack: pack.clone(), sticker_id: 2, emoji: "💜".into() }).await.unwrap();
        pack
    });
    let sticker = format!("chat-sticker-{}-2", pack.pack_id);
    until(cx, "Grace's sticker drawn", |cx| {
        let app = w.app.clone();
        cx.update(|_, cx| app.update(cx, |a, cx| a.debug_select_channel("general", cx)));
        cx.debug_bounds(Box::leak(sticker.clone().into_boxed_str())).is_some()
    });

    // A click: its pack, that sticker marked, Add and Add to Night Owls.
    click(cx, sticker.clone());
    until(cx, "the pack view", |cx| view(&w, cx).is_some());
    let v = view(&w, cx).unwrap();
    assert_eq!((v.title.as_str(), v.summary.as_str(), v.marked, v.stickers.len()), ("Night Birds", "3 stickers · by Grace", Some(2), 3));
    assert_eq!(labels(&v), ["Add to my stickers", "Add to Night Owls"]);
    assert!(cx.debug_bounds("sticker-pack").is_some() && cx.debug_bounds("stk-pack-cell-2").is_some());

    // Pointing at another shows it in the head, as the picker's preview.
    let first = cx.debug_bounds("stk-pack-cell-0").unwrap();
    mouse(cx, first.center(), false);
    assert_eq!(cx.update(|_, cx| w.app.read(cx).debug_sticker_pack_hovered()), Some(Some(0)));

    // Add: it closes, core installs it, and says so.
    click(cx, "stk-pack-act-0".into());
    assert!(!is_open(&w, cx));
    until(cx, "installed", |_| w.runtime.block_on(w.demo.you.installed_sticker_packs()).iter().any(|p| p.pack == pack));
    until(cx, "the notice", |cx| cx.update(|_, cx| w.app.read(cx).notice.as_ref().is_some_and(|(t, _)| t == "Added Night Birds to your stickers.")));

    // Again: now Remove. Esc closes it, and so does a click beside it.
    click(cx, sticker.clone());
    until(cx, "the pack view again", |cx| view(&w, cx).is_some_and(|v| v.installed));
    assert_eq!(labels(&view(&w, cx).unwrap()), ["Remove from my stickers", "Add to Night Owls"]);
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert!(!is_open(&w, cx), "Esc closes it");
    click(cx, sticker.clone());
    until(cx, "the pack view once more", |cx| view(&w, cx).is_some());
    mouse(cx, point(px(20.), px(title_bar::HIGH + 20.)), true);
    assert!(!is_open(&w, cx), "a click beside it closes it");

    // Add to Night Owls: in the server's picker, under its own title.
    click(cx, sticker);
    until(cx, "the pack view for the server", |cx| view(&w, cx).is_some());
    click(cx, "stk-pack-act-1".into());
    until(cx, "in Night Owls", |_| w.demo.you.manifest(&w.demo.server).is_some_and(|m| m.sticker_packs.iter().any(|p| p.pack == pack && p.title == "Night Birds")));
    until(cx, "its notice", |cx| cx.update(|_, cx| w.app.read(cx).notice.as_ref().is_some_and(|(t, _)| t == "Added Night Birds to Night Owls.")));
}

#[gpui_kit::test]
fn a_pack_link_in_manage_opens_the_pack(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let grace = w.demo.bots[1].clone();
    let pack = w.runtime.block_on(async {
        let stickers = vec![(guild_core::png::draw_emoji(64, 0x263238, guild_core::png::Face::Rocket), "🚀".into())];
        grace.backend().upload_sticker_pack(guild_core::StickerUpload { title: "Rockets".into(), author: String::new(), stickers, cover: None }).await.unwrap()
    });
    let app = w.app.clone();
    cx.update(|window, cx| {
        app.update(cx, |a, cx| {
            a.debug_composer_picker(true, cx);
            a.debug_sticker_view("manage", window, cx);
            a.stickers.link.update(cx, |s, cx| s.set_value(pack.signal_art_url(), window, cx));
        })
    });
    draw(cx);
    // Open sits under the shelf's packs, which core gives a moment after
    // the picker opens: under load they can land mid-click and push Open
    // down, so the press misses it. Click once they're drawn.
    let shelf = w.runtime.block_on(w.demo.you.sticker_shelf(Some(&w.demo.server)));
    until(cx, "the shelf", |cx| cx.update(|_, cx| app.read(cx).stickers.shelf.iter().map(|p| &p.pack).eq(shelf.iter().map(|p| &p.pack))));
    click(cx, "stk-add-link".into());
    until(cx, "the linked pack", |cx| view(&w, cx).is_some());
    let v = view(&w, cx).unwrap();
    assert_eq!((v.title.as_str(), v.marked, v.installed), ("Rockets", None, false), "nothing marked, not yet added");
    assert_eq!(labels(&v)[0], "Add to my stickers");
    assert!(w.runtime.block_on(w.demo.you.installed_sticker_packs()).iter().all(|p| p.pack != pack), "opening it adds nothing");

    // Again by Enter in the box, as on the phone.
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert!(!is_open(&w, cx));
    cx.update(|window, cx| {
        app.update(cx, |a, cx| {
            a.debug_composer_picker(true, cx);
            a.debug_sticker_view("manage", window, cx);
            a.stickers.link.update(cx, |s, cx| {
                s.set_value(pack.signal_art_url(), window, cx);
                s.focus(window, cx);
            });
        })
    });
    draw(cx);
    cx.simulate_keystrokes("enter");
    until(cx, "the linked pack, by Enter", |cx| view(&w, cx).is_some());
}

/// The picker is one scroll: the strip jumps in it, the wheel goes on from
/// there, a search shows its results, and a click sends.
#[gpui_kit::test]
fn the_picker_is_one_scroll(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let app = w.app.clone();
    let you = w.demo.you.clone();
    // Two packs of ours, a screen each, one never read here.
    let grace = w.demo.bots[1].clone();
    let packs: Vec<PackRef> = w.runtime.block_on(async {
        use guild_core::png::{draw_emoji, Face};
        let mut out = vec![];
        for title in ["Night Birds", "Day Birds"] {
            let stickers = (0..30).map(|i| (draw_emoji(32, 0x8E6E53 + i, Face::Eyes), "🦉".into())).collect();
            let pack = grace.backend().upload_sticker_pack(guild_core::StickerUpload { title: title.into(), author: "Grace".into(), stickers, cover: None }).await.unwrap();
            you.install_sticker_pack(&pack, true).await.unwrap();
            out.push(pack);
        }
        out
    });
    cx.update(|_, cx| {
        app.update(cx, |a, cx| {
            a.toggle_composer_picker(ComposerPicker::Stickers(paste::Stage::Channel));
            cx.notify();
        })
    });
    let shown = |cx: &mut VisualTestContext, key: String| {
        draw(cx);
        let grid = cx.debug_bounds("sticker-grid").expect("the scroll");
        cx.debug_bounds(Box::leak(format!("stk-cell-{key}").into_boxed_str())).is_some_and(|b| grid.intersects(&b))
    };
    until(cx, "both packs, read", |cx| {
        cx.update(|_, cx| packs.iter().all(|p| app.read(cx).stickers.sections.list.iter().flatten().any(|s| s.key == p.pack_id && s.stickers.as_ref().is_some_and(|l| l.len() == 30))))
    });
    for p in packs.iter().rev() {
        click(cx, format!("stk-strip-{}", p.pack_id));
        assert!(shown(cx, format!("{}-0", p.pack_id)), "the strip jumps to it");
        assert!(!shown(cx, format!("{}-29", p.pack_id)), "only what's on screen is drawn");
    }
    // The wheel goes on into the next pack, whichever is under this one.
    let grid = cx.debug_bounds("sticker-grid").unwrap();
    let all = |cx: &mut VisualTestContext| cx.update(|_, cx| app.read(cx).stickers.sections.at.offset().y);
    let was = all(cx);
    cx.simulate_event(ScrollEvent { position: grid.center(), delta: ScrollDelta::Pixels(point(px(0.), px(-300.))), ..Default::default() });
    draw(cx);
    assert!(all(cx) < was);
    assert!(!shown(cx, format!("{}-0", packs[0].pack_id)));

    // A search, then a pack in the strip, which ends it.
    cx.update(|window, cx| app.update(cx, |a, cx| a.debug_sticker_view("owl", window, cx)));
    until(cx, "what it found", |cx| shown(cx, "results-0".into()));
    click(cx, format!("stk-strip-{}", packs[1].pack_id));
    assert!(!shown(cx, "results-0".into()));
    click(cx, format!("stk-cell-{}-1", packs[1].pack_id));
    until(cx, "it's sent", |cx| cx.update(|_, cx| app.read(cx).messages.last().and_then(|m| m.sticker.clone()).is_some_and(|s| s.pack == packs[1] && s.sticker_id == 1)));
}

/// Chosen from, the stickers move and the chat's hold still, where they were.
#[gpui_kit::test]
fn the_chats_stickers_hold_still_under_the_picker(cx: &mut TestAppContext) {
    // Whoever's Mac this runs on.
    std::env::set_var("SIGNAL_GUILDS_REDUCE_MOTION", "0");
    let (w, cx) = open(cx);
    let app = w.app.clone();
    let stop = |cx: &mut VisualTestContext| {
        draw(cx);
        cx.update(|_, cx| app.read(cx).chat_stop())
    };
    assert_eq!(stop(cx), None);
    let pick = |cx: &mut VisualTestContext, p: Option<ComposerPicker>| cx.update(|_, cx| app.update(cx, |a, _| a.composer_picker = p));
    pick(cx, Some(ComposerPicker::Emoji(paste::Stage::Channel)));
    assert_eq!(stop(cx), None);
    pick(cx, Some(ComposerPicker::Stickers(paste::Stage::Channel)));
    let at = stop(cx).expect("held");
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(stop(cx), Some(at), "where they were");
    // Two frames of 10 ms: held, it shows one and asks for no other.
    let frame = || Arc::new(RenderImage::new(vec![image::Frame::new(image::RgbaImage::new(2, 2))]));
    let art = Arc::new(StickerArt { frames: vec![frame(), frame()], delays: vec![10, 10], total: 20, bytes: 32 });
    let shown = |cx: &mut VisualTestContext, stop| {
        crate::app::stickers::ANIMATE_UNFOCUSED.store(true, std::sync::atomic::Ordering::Relaxed);
        let before = cx.update(|_, cx| app.read(cx).stickers.clock.shown.get());
        let (drawn, art) = (app.clone(), art.clone());
        cx.draw(point(px(0.), px(0.)), size(px(160.), px(160.)), move |_, cx| drawn.read(cx).art_el(art, px(160.), stop));
        cx.update(|_, cx| app.read(cx).stickers.clock.shown.get()) - before
    };
    assert_eq!((shown(cx, None), shown(cx, Some(at))), (1, 0));
    pick(cx, None);
    assert_eq!(stop(cx), None);
}
