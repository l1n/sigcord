//! Create sticker pack, the app on the demo world in a headless window
//! (GPUI's test platform): the maker opens from Manage sticker packs, a
//! pack is made from pictures (one cut out by the shipped model), emoji
//! come from the app's own picker, and it's published on the demo's
//! network, into our stickers and the server's.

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

fn open(cx: &mut TestAppContext) -> (World, &mut VisualTestContext) {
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

fn until(cx: &mut VisualTestContext, what: &str, mut f: impl FnMut(&mut VisualTestContext) -> bool) {
    let start = std::time::Instant::now();
    loop {
        cx.executor().advance_clock(Duration::from_millis(50));
        draw(cx);
        if f(cx) {
            return;
        }
        assert!(start.elapsed() < crate::test_wait::WAIT * 3, "timed out waiting for: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn view(w: &World, cx: &mut VisualTestContext) -> Option<DraftView> {
    cx.update(|_, cx| w.app.read(cx).maker.as_ref().and_then(|m| m.open.clone()))
}

fn drawn(cx: &mut VisualTestContext, id: &'static str) -> bool {
    cx.debug_bounds(id).is_some()
}

fn maker_idle(app: &Entity<GuildApp>, cx: &mut VisualTestContext) -> bool {
    cx.update(|_, cx| !app.read(cx).debug_sticker_maker_busy())
}

#[gpui_kit::test]
fn a_pack_is_made_cut_out_and_published(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let app = w.app.clone();
    // From Manage sticker packs.
    cx.update(|window, cx| {
        app.update(cx, |a, cx| {
            a.debug_composer_picker(true, cx);
            a.debug_sticker_view("manage", window, cx);
        })
    });
    draw(cx);
    assert!(drawn(cx, "stk-create"), "Create sticker pack is offered");
    cx.update(|window, cx| app.update(cx, |a, cx| a.open_sticker_maker(window, cx)));
    draw(cx);
    assert!(drawn(cx, "sticker-maker") && drawn(cx, "maker-new"));

    // A new pack, two pictures: the owl on its busy background and a face.
    let owl = include_bytes!("../../../../../crates/guild-core/tests/fixtures/sticker_subject.png").to_vec();
    let face = guild_core::png::draw_emoji(200, 0x3D5AFE, guild_core::png::Face::Star);
    cx.update(|window, cx| {
        app.update(cx, |a, cx| {
            a.debug_sticker_maker("new:Night Birds", &[], window, cx);
            a.debug_sticker_maker("add", &[owl.clone(), face.clone()], window, cx);
            a.debug_sticker_maker("select:1", &[], window, cx);
        })
    });
    draw(cx);
    let v = view(&w, cx).expect("a draft is open");
    assert_eq!((v.heading.as_str(), v.stickers.len(), v.can_publish), ("Night Birds", 2, false));
    assert_eq!(v.problems, ["Sticker 1 needs an emoji.", "Sticker 2 needs an emoji."]);
    assert!(drawn(cx, "maker-cutout"), "Remove background is offered");
    assert!(cx.update(|_, cx| app.read(cx).maker.as_ref().is_some_and(|m| m.model.is_some())), "the model is found beside the build");
    until(cx, "the previews are made", |cx| maker_idle(&app, cx));
    assert!(cx.update(|_, cx| app.read(cx).maker.as_ref().is_some_and(|m| m.pics.len() >= 3 && m.failed.is_empty())));

    // Emoji from the app's own picker: it opens over the maker.
    let (owl_id, face_id) = (v.stickers[0].id.clone(), v.stickers[1].id.clone());
    cx.update(|window, cx| app.update(cx, |a, cx| a.debug_sticker_maker("emoji", &[], window, cx)));
    draw(cx);
    assert_eq!(cx.update(|_, cx| app.read(cx).maker.as_ref().and_then(|m| m.emoji_for.clone())), Some(owl_id.clone()));
    cx.update(|window, cx| {
        app.update(cx, |a, cx| {
            a.picked(&PickTarget::Sticker(owl_id.clone()), ReactionEmoji::Unicode("🦉".into()), window, cx);
            a.picked(&PickTarget::Sticker(face_id.clone()), ReactionEmoji::Unicode("⭐".into()), window, cx);
            // A server's own emoji can't be a sticker's.
            a.picked(&PickTarget::Sticker(face_id.clone()), ReactionEmoji::Custom("party_parrot".into()), window, cx);
        })
    });
    draw(cx);
    let v = view(&w, cx).unwrap();
    assert_eq!((v.stickers[0].emoji.clone(), v.stickers[1].emoji.clone(), v.can_publish), (vec!["🦉".to_string()], vec!["⭐".to_string()], true));
    assert!(cx.update(|_, cx| app.read(cx).maker.as_ref().and_then(|m| m.said.clone())).is_some_and(|(t, err)| err && t.contains("standard emoji")));

    // Remove background: the shipped model finds the owl; then undone and redone.
    cx.update(|_, cx| app.update(cx, |a, cx| a.maker_cutout(cx)));
    until(cx, "the cut-out", |cx| maker_idle(&app, cx));
    let s = view(&w, cx).unwrap().stickers[0].clone();
    assert!(s.cutout.on && s.cutout.kept && s.edit.frame == Frame::Subject, "{:?}", s.cutout);
    let drafts = w.you().sticker_drafts();
    let mask = drafts.mask(&v.id, &owl_id).expect("the mask is kept");
    let (mw, mh) = (mask.width as usize, mask.height as usize);
    assert_eq!((mw, mh), (480, 360));
    assert!(mask.alpha[(mh / 2) * mw + mw / 2] >= 200 && mask.alpha[4 * mw + 4] <= 30, "the owl kept, the corner gone");
    cx.update(|_, cx| app.update(cx, |a, cx| a.maker_cutout(cx)));
    assert!(!view(&w, cx).unwrap().stickers[0].cutout.on, "undone");
    cx.update(|_, cx| app.update(cx, |a, cx| a.maker_cutout(cx)));
    assert!(view(&w, cx).unwrap().stickers[0].cutout.on, "on again, without the model");

    // A square of the face, and an outline.
    cx.update(|window, cx| {
        app.update(cx, |a, cx| {
            a.debug_sticker_maker("select:2", &[], window, cx);
            a.debug_sticker_maker("square", &[], window, cx);
            a.debug_sticker_maker("outline", &[], window, cx);
        })
    });
    draw(cx);
    let s = view(&w, cx).unwrap().stickers[1].clone();
    assert!(matches!(s.edit.frame, Frame::Square { crop: Some(_) }) && s.edit.outline);
    assert!(drawn(cx, "maker-frames"));

    // Published on the demo's network: our stickers, then the server's.
    cx.update(|_, cx| app.update(cx, |a, cx| a.maker_publish(cx)));
    until(cx, "published", |cx| maker_idle(&app, cx) && view(&w, cx).is_some_and(|v| v.published.is_some()));
    let v = view(&w, cx).unwrap();
    let p = v.published.clone().unwrap();
    assert!(v.locked && p.link.starts_with("https://signal.art/addstickers/#pack_id="));
    // It opens in the pack view, over the maker, outside any server: the
    // maker's own list adds it to servers.
    until(cx, "the pack view", |cx| cx.update(|_, cx| app.read(cx).debug_sticker_pack_view().is_some()));
    let pv = cx.update(|_, cx| app.read(cx).debug_sticker_pack_view()).unwrap();
    assert_eq!((&pv.pack, pv.title.as_str(), pv.stickers.len(), pv.installed), (&p.pack, "Night Birds", 2, true));
    assert!(!pv.actions.iter().any(|b| b.action == guild_core::views::sticker_pack::PackAction::AddToServer), "{pv:?}");
    cx.update(|_, cx| app.update(cx, |a, cx| a.debug_close_sticker_pack(cx)));
    draw(cx);
    assert!(drawn(cx, "maker-copy") && drawn(cx, "maker-view-pack"));
    let mine = w.runtime.block_on(w.you().installed_sticker_packs());
    assert!(mine.iter().any(|e| e.pack == p.pack && e.title == "Night Birds"));
    let servers = cx.update(|_, cx| app.read(cx).maker.as_ref().map(|m| m.servers.clone()).unwrap_or_default());
    let night_owls = servers.iter().find(|s| s.id == w.demo.server.0).expect("we own the demo's server");
    assert_eq!(night_owls.label, "Add to Night Owls");
    cx.update(|_, cx| app.update(cx, |a, cx| a.maker_add_to_server(w.demo.server.0.clone(), cx)));
    until(cx, "in the server", |cx| cx.update(|_, cx| app.read(cx).maker.as_ref().is_some_and(|m| m.servers.iter().any(|s| s.has_it))));
    assert!(w.you().manifest(&w.demo.server).unwrap().sticker_packs.iter().any(|e| e.pack == p.pack));

    // Back to the list: the pack, published.
    cx.update(|_, cx| app.update(cx, |a, cx| a.maker_back(cx)));
    draw(cx);
    let list = cx.update(|_, cx| app.read(cx).maker.as_ref().and_then(|m| m.list.clone())).unwrap();
    assert!(list.drafts.iter().any(|d| d.id == v.id && d.line == "2 stickers · published"));
    let _ = drafts.delete(&v.id);
}

impl World {
    fn you(&self) -> &Client {
        &self.demo.you
    }
}
