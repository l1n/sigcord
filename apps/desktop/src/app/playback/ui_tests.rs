//! Videos someone sent, played by core's player (Linux and Windows) in the
//! app on the demo world, in a headless window (GPUI's test platform): the
//! first frame and length in the chat; the viewer's play, pause, seek, mute
//! and end; a GIF looping, and holding still under Reduce Motion; the
//! window losing the front; and one that can't play, with core's words and
//! the button for the system's player. What's drawn is told by its colour:
//! the test video has one a second. Nothing plays out loud
//! (sound/stream.rs opens no output in tests).

use super::*;
// gpui's glob exports its own `test`; the `#[test]` its macro writes must be
// Rust's.
use core::prelude::v1::test;
use gpui_kit::{TestAppContext, VisualTestContext};
use guild_core::backend::{Backend as _, OutgoingMessage};

/// Red, green, blue and white, a second each.
const COLOURS: &[u8] = include_bytes!("../../../../../crates/guild-core/assets/test/colours.mp4");

struct World {
    runtime: tokio::runtime::Runtime,
    demo: guild_core::demo::Demo,
    app: Entity<GuildApp>,
    files: PathBuf,
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.files);
    }
}

fn open(cx: &mut TestAppContext) -> (World, &mut VisualTestContext) {
    cx.executor().allow_parking();
    cx.update(gpui_kit::init);
    notify::disable_system_notifications();
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().worker_threads(2).build().unwrap();
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let files = std::env::temp_dir().join(format!("sg-played-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&files).unwrap();
    let demo = runtime.block_on(guild_core::demo::start(Some(files.join("data")), false)).unwrap();
    let (client, rt) = (demo.you.clone(), crate::bridge::Rt::new(runtime.handle().clone()));
    let mut app = None;
    let window = cx.open_window(size(px(1320.), px(840.)), |window, cx| {
        let view = cx.new(|cx| GuildApp::new(client, rt, CallSetup::default(), window, cx));
        app = Some(view.clone());
        gpui_kit::base::Root::new(view, window, cx)
    });
    let cx = VisualTestContext::from_window(window.into(), cx).into_mut();
    let w = World { runtime, demo, app: app.unwrap(), files };
    cx.update(|window, _| window.activate_window());
    act(&w, cx, |a, cx| {
        a.playback.motion_override = Some(false);
        a.debug_select_channel("general", cx)
    });
    (w, cx)
}

fn draw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
}

fn act(w: &World, cx: &mut VisualTestContext, f: impl FnOnce(&mut GuildApp, &mut Context<GuildApp>)) {
    let app = w.app.clone();
    cx.update(|_, cx| app.update(cx, f));
    draw(cx);
}

fn until(cx: &mut VisualTestContext, what: &str, mut f: impl FnMut(&mut VisualTestContext) -> bool) {
    let start = std::time::Instant::now();
    loop {
        cx.executor().advance_clock(Duration::from_millis(50));
        draw(cx);
        if f(cx) {
            return;
        }
        assert!(start.elapsed() < crate::test_wait::WAIT, "timed out waiting for: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Ada sends `bytes` to #general: its attachment, once the app has read it.
fn ada_sends(w: &World, cx: &mut VisualTestContext, bytes: &[u8], gif: bool) -> Attachment {
    let path = w.files.join("sent.mp4");
    std::fs::write(&path, bytes).unwrap();
    let tree = w.demo.you.channels(w.demo.server.as_str());
    let general = tree.categories.iter().flat_map(|c| c.channels.iter()).find(|c| c.name == "general").unwrap();
    let g = group_id(&general.group).unwrap();
    let ada = w.demo.bots[0].clone();
    let path = path.to_str().unwrap();
    let at = w.runtime.block_on(async { if gif { ada.send_gif_file(&g, path).await } else { ada.send_attachment(&g, path, "").await } }).unwrap();
    arrived(w, cx, at)
}

/// Linus, on official Signal, sends `bytes` as they are: our own apps
/// refuse a file they can't take the location out of, so a damaged one
/// only comes from another.
fn linus_sends(w: &World, cx: &mut VisualTestContext, bytes: &[u8], gif: bool) -> Attachment {
    let path = w.files.join("sent.mp4");
    std::fs::write(&path, bytes).unwrap();
    let tree = w.demo.you.channels(w.demo.server.as_str());
    let general = tree.categories.iter().flat_map(|c| c.channels.iter()).find(|c| c.name == "general").unwrap();
    let g = group_id(&general.group).unwrap();
    let linus = w.demo.vanilla.clone().sending_as_is();
    let msg = OutgoingMessage { attachments: vec![path.to_str().unwrap().into()], gif, ..Default::default() };
    let at = w.runtime.block_on(linus.send(&g, msg)).unwrap();
    arrived(w, cx, at)
}

/// The attachment of the message sent at `at`, once the app has read it.
fn arrived(w: &World, cx: &mut VisualTestContext, at: u64) -> Attachment {
    let mut sent = None;
    until(cx, "the app has read it", |cx| {
        sent = cx.update(|_, cx| w.app.read(cx).messages.iter().find(|m| m.sent_at == at).and_then(|m| m.attachments.first()).cloned());
        sent.as_ref().is_some_and(|a| cx.update(|_, cx| matches!(w.app.read(cx).playback.infos.get(&a.id), Some(Info::Ready(_) | Info::Failed(_)))))
    });
    sent.unwrap()
}

fn colour(image: &RenderImage) -> &'static str {
    let (size, px) = (image.size(0), image.as_bytes(0).unwrap());
    let at = ((size.height.0 / 2 * size.width.0 + size.width.0 / 2) * 4) as usize;
    match (px[at + 2] > 190, px[at + 1] > 190, px[at] > 190) {
        (true, false, false) => "red",
        (false, true, false) => "green",
        (false, false, true) => "blue",
        (true, true, true) => "white",
        _ => "something else",
    }
}

fn status(w: &World, cx: &mut VisualTestContext) -> Option<player::Status> {
    cx.update(|_, cx| w.app.read(cx).viewer_video_status())
}

fn shown(w: &World, cx: &mut VisualTestContext) -> &'static str {
    cx.update(|_, cx| w.app.read(cx).playback.showing.as_ref().and_then(|s| s.player.frame()).map_or("nothing", |f| colour(&f)))
}

fn view(w: &World, cx: &mut VisualTestContext, a: &Attachment) {
    let (app, a) = (w.app.clone(), a.clone());
    cx.update(|window, cx| app.update(cx, |app, cx| app.view_attachment(AttSrc::Remote(a), window, cx)));
    draw(cx);
}

/// [`COLOURS`] thirty times slower: half a minute a colour, so however slow
/// the machine, it's where a test left it. (Its track counts fewer units to
/// the second; its edit list, all of it.)
fn slow() -> Vec<u8> {
    let mut f = COLOURS.to_vec();
    let at = |f: &[u8], name: &[u8]| f.windows(4).position(|w| w == name).unwrap() + 4;
    let scale = at(&f, b"mdhd") + 12;
    let units = u32::from_be_bytes(f[scale..scale + 4].try_into().unwrap());
    f[scale..scale + 4].copy_from_slice(&(units / 30).to_be_bytes());
    let length = at(&f, b"elst") + 8;
    f[length..length + 4].fill(0);
    f
}

/// The bar pressed `along` it, and let go.
fn seek(w: &World, cx: &mut VisualTestContext, along: f32) {
    let bar = cx.update(|_, cx| w.app.read(cx).debug_viewer_seek_point(along)).expect("the seek bar is drawn");
    cx.simulate_mouse_down(bar, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(bar, MouseButton::Left, Modifiers::default());
}

#[gpui_kit::test]
fn a_video_in_the_chat_then_the_viewer(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let a = ada_sends(&w, cx, &slow(), false);
    cx.update(|_, cx| {
        let Some(Info::Ready(i)) = w.app.read(cx).playback.infos.get(&a.id) else { panic!("it couldn't be read") };
        assert_eq!((i.dims, i.duration.map(|d| d.round())), ((320, 180), Some(120.)));
        let poster = w.runtime.block_on(i.poster.as_ref().unwrap().bytes(cx)).unwrap();
        let poster = guild_core::pictures::decode(&poster, |own| own, true, 0).unwrap().frames.remove(0);
        let poster = RenderImage::new(vec![image::Frame::new(image::RgbaImage::from_raw(poster.width, poster.height, poster.pixels).unwrap())]);
        assert_eq!(colour(&poster), "red");
    });
    assert!(status(&w, cx).is_none(), "in the chat it doesn't play");

    // It plays at once in the viewer.
    view(&w, cx, &a);
    until(cx, "it plays", |cx| shown(&w, cx) == "red" && status(&w, cx).is_some_and(|s| s.playing && s.position > 0.));

    // Space holds it.
    act(&w, cx, |a, cx| a.viewer_video_toggle(cx));
    let held = status(&w, cx).unwrap();
    assert!(!held.playing && !held.ended);
    std::thread::sleep(Duration::from_millis(100));
    until(cx, "a tick or two", |_| true);
    assert_eq!(status(&w, cx).unwrap(), held);

    // A press on the bar at five eighths is in the blue, still paused.
    seek(&w, cx, 0.625);
    until(cx, "the frame there", |cx| shown(&w, cx) == "blue");
    let s = status(&w, cx).unwrap();
    assert!(!s.playing && (s.position - 75.).abs() < 1., "{s:?}");

    act(&w, cx, |a, cx| a.viewer_video_mute(cx));
    assert!(status(&w, cx).unwrap().muted);

    // Another window in front: it pauses.
    act(&w, cx, |a, cx| a.viewer_video_toggle(cx));
    assert!(status(&w, cx).unwrap().playing);
    cx.deactivate_window();
    draw(cx);
    let s = status(&w, cx).unwrap();
    assert!(!s.playing && !s.ended, "{s:?}");

    // Played to its end, it stops on its last frame; Space then plays it
    // from the start.
    seek(&w, cx, 0.999);
    act(&w, cx, |a, cx| a.viewer_video_toggle(cx));
    until(cx, "it ends, on its last frame", |cx| shown(&w, cx) == "white" && status(&w, cx).is_some_and(|s| s.ended && !s.playing));
    let s = status(&w, cx).unwrap();
    assert_eq!(Some(s.position), s.duration);
    act(&w, cx, |a, cx| a.viewer_video_toggle(cx));
    until(cx, "it plays from the start", |cx| shown(&w, cx) == "red" && status(&w, cx).is_some_and(|s| s.playing && s.position < 60.));

    // Closed, its player goes.
    act(&w, cx, |a, cx| a.close_viewer(cx));
    assert!(status(&w, cx).is_none());
}

/// The window made bigger, or the app zoomed in, the video isn't left at the
/// size it was opened at: opened again, it's where it was, as it was.
#[gpui_kit::test]
fn a_video_drawn_bigger_is_opened_again_where_it_was(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let a = ada_sends(&w, cx, &slow(), false);
    cx.simulate_resize(size(px(1320.), px(200.)));
    view(&w, cx, &a);
    until(cx, "it plays", |cx| shown(&w, cx) == "red" && status(&w, cx).is_some_and(|s| s.playing));
    act(&w, cx, |a, cx| a.viewer_video_toggle(cx));
    act(&w, cx, |a, cx| a.viewer_video_mute(cx));
    seek(&w, cx, 0.625);
    until(cx, "the frame there", |cx| shown(&w, cx) == "blue");
    let wide = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| w.app.read(cx).playback.showing.as_ref().and_then(|s| s.player.frame()).map_or(0, |f| f.size(0).width.0))
    };
    let (small, was) = (wide(cx), status(&w, cx).unwrap());
    assert!(small < 300, "made for the small window: {small}");

    cx.simulate_resize(size(px(1320.), px(840.)));
    draw(cx);
    assert_eq!(wide(cx), small, "not at each step of the edge being dragged");
    until(cx, "all of it", |cx| wide(cx) == 320);
    assert_eq!(shown(&w, cx), "blue");
    let s = status(&w, cx).unwrap();
    assert!(!s.playing && s.muted && (s.position - was.position).abs() < 0.1, "{s:?}, it was {was:?}");
    act(&w, cx, |a, cx| a.viewer_video_toggle(cx));
    until(cx, "it plays on from there", |cx| status(&w, cx).is_some_and(|s| s.playing && s.position > was.position));
}

#[gpui_kit::test]
fn a_gif_loops_in_the_chat(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let a = ada_sends(&w, cx, COLOURS, true);
    let frame = |cx: &mut VisualTestContext| cx.update(|_, cx| w.app.read(cx).playback.gifs.get(&a.id).and_then(|l| l.player.as_ref()?.frame()).map(|f| colour(&f)));
    until(cx, "it plays to its last colour", |cx| frame(cx) == Some("white"));
    until(cx, "it comes round again", |cx| frame(cx) == Some("green"));

    // The viewer covers the chat: the one there plays, this one's gone.
    view(&w, cx, &a);
    until(cx, "only the viewer's plays", |cx| frame(cx).is_none() && status(&w, cx).is_some_and(|s| s.playing));
    act(&w, cx, |a, cx| a.close_viewer(cx));
    until(cx, "it plays again", |cx| frame(cx).is_some());

    // Reduce Motion: its first frame, still, until it's clicked.
    act(&w, cx, |a, _| a.playback.motion_override = Some(true));
    until(cx, "it stops", |cx| frame(cx).is_none());
    let k = a.id.clone();
    act(&w, cx, move |a, _| {
        a.playback.started.insert(k);
    });
    until(cx, "clicked, it plays", |cx| frame(cx).is_some());
}

/// One it doesn't decode, and one that's damaged: a card that says why, with
/// a button for the system's player; the same words in the viewer.
#[gpui_kit::test]
fn one_that_cant_play_says_why(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let mut vp9 = COLOURS.to_vec();
    let entry = vp9.windows(4).enumerate().filter(|(_, x)| *x == b"avc1").nth(1).unwrap().0;
    vp9[entry..entry + 4].copy_from_slice(b"vp09");
    for (bytes, why) in [(vp9, "This video is VP9, which doesn't play here."), (COLOURS[..1000].to_vec(), "This video is damaged, so it can't play here.")] {
        let a = linus_sends(&w, cx, &bytes, false);
        let got = {
            let a = a.clone();
            cx.update(|_, cx| w.app.update(cx, |app, cx| app.unplayable(0, &a, cx).map(|(why, open)| (why.to_string(), open.is_some()))))
        };
        assert_eq!(got, Some((why.to_string(), true)));
        let button = cx.debug_bounds("video-elsewhere").expect("the card has the button");
        cx.simulate_click(button.center(), Modifiers::default());
        until(cx, "it opens in the system's player", |cx| cx.opened_path().is_some_and(|p| p.extension().is_some_and(|x| x == "mp4")));
        cx.update(|_, cx| assert_eq!(cant_play(w.app.read(cx).why_not(&a.id), true), format!("{why} Open it in your video player instead.")));
        view(&w, cx, &a);
        assert!(status(&w, cx).is_none(), "nothing plays");
        act(&w, cx, |a, cx| a.close_viewer(cx));
    }
}

/// A GIF that can't play has no button: only ordinary videos leave the app.
#[gpui_kit::test]
fn a_gif_that_cant_play_stays_here(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let a = linus_sends(&w, cx, &COLOURS[..1000], true);
    let got = cx.update(|_, cx| w.app.update(cx, |app, cx| app.unplayable(0, &a, cx).map(|(_, open)| open.is_some())));
    assert_eq!(got, Some(false));
    draw(cx);
    assert!(cx.debug_bounds("video-elsewhere").is_none());
}
