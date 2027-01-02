//! Voice messages someone sent, the app on the demo world in a headless
//! window (GPUI's test platform): the length core reads, then play, pause,
//! resume and the end, the way Linux and Windows play one (core's WAV,
//! made off the UI thread) and the Mac's (the file itself); one core can't
//! decode, and one Windows can't play at all, opening in the system's
//! player with core's words; pressing again before it starts; another one
//! starting. Tests stand in each system (`AS_IF`), so every machine runs
//! every way. Nothing plays out loud (`sounds: false`): the clock runs
//! alone.

use super::*;
// gpui's glob exports its own `test`; the `#[test]` its macro writes must be
// Rust's.
use core::prelude::v1::test;

struct World {
    runtime: tokio::runtime::Runtime,
    demo: guild_core::demo::Demo,
    app: Entity<GuildApp>,
    files: PathBuf,
}

impl World {
    fn block<T>(&self, f: impl std::future::Future<Output = T>) -> T {
        self.runtime.block_on(f)
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.files);
        AS_IF.with(|a| a.set(None));
    }
}

/// The app on a fresh demo world, in #general, playing as `system` does.
fn open(cx: &mut TestAppContext, system: System) -> (World, &mut VisualTestContext) {
    AS_IF.with(|a| a.set(Some(system)));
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
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let files = std::env::temp_dir().join(format!("sg-voice-heard-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&files).unwrap();
    let w = World { runtime, demo, app: app.unwrap(), files };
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

/// Until `f` holds, letting the client's changes and the player's ticks
/// reach the window.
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

fn act(w: &World, cx: &mut VisualTestContext, f: impl FnOnce(&mut GuildApp, &mut Context<GuildApp>)) {
    let app = w.app.clone();
    cx.update(|_, cx| app.update(cx, f));
    draw(cx);
}

/// Ada sends `bytes` as a voice message in #general, as the file `name`:
/// its attachment's key, once the app has read it (or failed to).
fn ada_sends(w: &World, cx: &mut VisualTestContext, name: &str, bytes: &[u8]) -> String {
    let dir = w.files.join(format!("{}", w.files.read_dir().unwrap().count()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    let tree = w.demo.you.channels(w.demo.server.as_str());
    let general = tree.categories.iter().flat_map(|c| c.channels.iter()).find(|c| c.name == "general").unwrap();
    let g = group_id(&general.group).unwrap();
    let ada = w.demo.bots[0].clone();
    let at = w.block(async { ada.send_voice(&g, path.to_str().unwrap()).await.unwrap() });
    let mut key = None;
    until(cx, "the app has it", |cx| {
        key = cx.update(|_, cx| w.app.read(cx).messages.iter().find(|m| m.sent_at == at).and_then(|m| m.attachments.first()).map(|a| a.id.clone()));
        key.as_ref().is_some_and(|k| cx.update(|_, cx| matches!(w.app.read(cx).voice_files.get(k), Some(VoiceFile::Ready { .. } | VoiceFile::Failed))))
    });
    key.unwrap()
}

/// Core's M4A of `secs` of a hum, as the phones send.
fn m4a(secs: f32) -> Vec<u8> {
    // Its own file each time: tests that are threads of one process ask for
    // the same length at once.
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let p = std::env::temp_dir().join(format!("sg-voice-heard-m4a-{}-{}.m4a", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let n = (secs * 44_100.) as usize;
    guild_core::voice_m4a::write(&p, n, |from, out| out.iter_mut().enumerate().for_each(|(i, s)| *s = 0.3 * ((from + i) as f32 * 0.05).sin())).unwrap();
    let b = std::fs::read(&p).unwrap();
    let _ = std::fs::remove_file(p);
    b
}

fn face(w: &World, cx: &mut VisualTestContext, key: &str) -> Face {
    cx.update(|_, cx| w.app.read(cx).voice_face(key))
}

fn playing<T>(w: &World, cx: &mut VisualTestContext, f: impl FnOnce(&Playing) -> T) -> Option<T> {
    cx.update(|_, cx| w.app.read(cx).playing.as_ref().map(f))
}

fn notice(w: &World, cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| w.app.read(cx).notice.as_ref().map(|n| n.0.clone()))
}

/// Its play button pressed.
fn press(w: &World, cx: &mut VisualTestContext, key: &str) {
    let key = key.to_string();
    act(w, cx, move |a, cx| {
        let Some(VoiceFile::Ready { path, ms, readable }) = a.voice_files.get(&key) else { panic!("{key} isn't ready") };
        let (path, ms, readable) = (path.clone(), *ms, *readable);
        let of = a.messages.iter().find(|m| m.attachments.iter().any(|x| x.id == key)).and_then(|m| a.message_ref(m)).unwrap();
        a.toggle_voice(key, path, ms, readable, of, cx);
    });
}

/// Linux and Windows: the length shows from core's reading of the index;
/// Play decodes it to a WAV and plays that (here only the clock runs);
/// Pause holds the clock and the line, Play carries on; at its end it
/// stops, its WAV gone, and shows its length again.
#[gpui_kit::test]
fn plays_and_pauses_as_linux(cx: &mut TestAppContext) {
    plays_and_pauses(cx, System::Linux);
}

#[gpui_kit::test]
fn plays_and_pauses_as_windows(cx: &mut TestAppContext) {
    plays_and_pauses(cx, System::Windows);
}

fn plays_and_pauses(cx: &mut TestAppContext, system: System) {
    {
        let (w, cx) = open(cx, system);
        let key = ada_sends(&w, cx, "voice-message.m4a", &m4a(2.4));
        assert_eq!(face(&w, cx, &key), Face { clock: "0:02".into(), progress: 0., playing: false, paused: false }, "{system:?}");
        assert!(cx.debug_bounds("voice-mic").is_some());

        press(&w, cx, &key);
        let wav = playing(&w, cx, |p| p.wav.clone()).flatten().expect("core's WAV of it");
        assert!(wav.exists() && wav.extension().is_some_and(|x| x == "wav"));
        assert!(playing(&w, cx, |p| !p.starting).unwrap());
        assert!(face(&w, cx, &key).playing);
        until(cx, "the clock runs", |cx| face(&w, cx, &key).progress > 0.);
        assert!(face(&w, cx, &key).clock.ends_with(" / 0:02"), "{:?}", face(&w, cx, &key));

        press(&w, cx, &key);
        let held = face(&w, cx, &key);
        assert!(held.playing && held.paused);
        std::thread::sleep(Duration::from_millis(150));
        until(cx, "a tick or two", |_| true);
        assert_eq!(face(&w, cx, &key).progress, held.progress, "paused, the line holds");

        press(&w, cx, &key);
        assert!(!face(&w, cx, &key).paused);
        until(cx, "it carries on", |cx| face(&w, cx, &key).progress > held.progress);
        until(cx, "it ends", |cx| !face(&w, cx, &key).playing);
        assert_eq!(face(&w, cx, &key), Face { clock: "0:02".into(), progress: 0., playing: false, paused: false });
        assert!(!wav.exists(), "its WAV goes when it stops");
        assert_eq!(notice(&w, cx), None);
    }
}

/// A Mac plays the file itself: no WAV, the clock at once; pausing holds it.
#[gpui_kit::test]
fn the_mac_plays_the_file_itself(cx: &mut TestAppContext) {
    let (w, cx) = open(cx, System::Mac);
    let key = ada_sends(&w, cx, "voice-message.m4a", &m4a(1.3));
    assert_eq!(face(&w, cx, &key).clock, "0:01");
    press(&w, cx, &key);
    assert_eq!(playing(&w, cx, |p| (p.starting, p.wav.is_none())), Some((false, true)));
    press(&w, cx, &key);
    assert!(face(&w, cx, &key).paused);
    press(&w, cx, &key);
    until(cx, "it ends", |cx| !face(&w, cx, &key).playing);
}

/// Its index reads (so it has a length), but its audio doesn't decode:
/// on Linux and Windows it opens in the system's player, with core's
/// words, and nothing plays here.
#[gpui_kit::test]
fn one_core_cant_decode_opens_in_the_system_player(cx: &mut TestAppContext) {
    let (w, cx) = open(cx, System::Linux);
    let mut bytes = m4a(1.0);
    let mdat = bytes.windows(4).position(|x| x == b"mdat").unwrap() + 4;
    bytes[mdat..].iter_mut().for_each(|x| *x = 0);
    let key = ada_sends(&w, cx, "voice-message.m4a", &bytes);
    assert_eq!(face(&w, cx, &key).clock, "0:01");
    press(&w, cx, &key);
    assert!(!face(&w, cx, &key).playing);
    let path = cx.update(|_, cx| match w.app.read(cx).voice_files.get(&key) {
        Some(VoiceFile::Ready { path, .. }) => path.clone(),
        _ => panic!("{key} isn't ready"),
    });
    assert_eq!(cx.opened_path(), Some(path));
    assert_eq!(notice(&w, cx).as_deref(), Some(vp::PLAYS_ELSEWHERE.text()));
}

/// What core can't read at all (Ogg here; Signal Desktop's MP3 alike)
/// has no length from core, and Windows has no player for it: it opens in
/// the system's player at once, with core's words.
#[gpui_kit::test]
fn windows_opens_what_core_cant_read_in_the_system_player(cx: &mut TestAppContext) {
    let (w, cx) = open(cx, System::Windows);
    let noise: Vec<u8> = (0..20_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
    let key = ada_sends(&w, cx, "voice-message.ogg", &noise);
    assert_eq!(face(&w, cx, &key).clock, vp::NO_LENGTH);
    assert_eq!(cx.update(|_, cx| matches!(w.app.read(cx).voice_files.get(&key), Some(VoiceFile::Ready { readable: false, .. }))), true);
    press(&w, cx, &key);
    assert!(!face(&w, cx, &key).playing);
    assert!(cx.opened_path().is_some_and(|p| p.extension().is_some_and(|x| x == "ogg")));
    assert_eq!(notice(&w, cx).as_deref(), Some(vp::PLAYS_ELSEWHERE.text()));
}

/// Pressed twice before its WAV is made, it doesn't start, and the WAV
/// made goes; a second message pressed stops the first.
#[gpui_kit::test]
fn pressing_again_and_another_one(cx: &mut TestAppContext) {
    let (w, cx) = open(cx, System::Windows);
    let first = ada_sends(&w, cx, "voice-message.m4a", &m4a(3.0));
    let second = ada_sends(&w, cx, "voice-message.m4a", &m4a(4.0));
    let k = first.clone();
    act(&w, cx, move |a, cx| {
        let Some(VoiceFile::Ready { path, ms, readable }) = a.voice_files.get(&k) else { panic!() };
        let (path, ms, readable) = (path.clone(), *ms, *readable);
        let of = a.messages.iter().find(|m| m.attachments.iter().any(|x| x.id == k)).and_then(|m| a.message_ref(m)).unwrap();
        a.toggle_voice(k.clone(), path.clone(), ms, readable, of.clone(), cx);
        assert!(a.playing.as_ref().is_some_and(|p| p.starting));
        a.toggle_voice(k.clone(), path, ms, readable, of, cx);
        assert!(a.playing.is_none());
    });
    assert!(playing(&w, cx, |_| ()).is_none(), "the WAV made later doesn't start it");

    press(&w, cx, &first);
    assert!(face(&w, cx, &first).playing);
    let wav = playing(&w, cx, |p| p.wav.clone()).flatten().unwrap();
    press(&w, cx, &second);
    assert!(!face(&w, cx, &first).playing && face(&w, cx, &second).playing);
    assert!(!wav.exists(), "the first one's WAV went with it");
    assert!(face(&w, cx, &second).clock.ends_with(" / 0:04"), "{:?}", face(&w, cx, &second));
}
