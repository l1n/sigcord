//! Voice messages from the composers, the app on the demo world in a
//! headless window (GPUI's test platform): record, the timer and meter,
//! stop, review, send; cancel, Esc and delete; too short; the one-hour
//! limit; microphone access off, asked and refused, asked and allowed; a
//! thread, a DM and a reply; files waiting; slowmode; leaving mid-recording.
//!
//! No test opens the microphone: the recorder is the demo's made-up one
//! (`CallSetup::default()`), or a scripted one here. Nothing plays out loud
//! (`sounds: false`).

use super::mic::{MadeUp, StartError};
use super::*;
// gpui's glob exports its own `test`; the `#[test]` its macro writes must be
// Rust's.
use core::prelude::v1::test;
use guild_core::client::ChannelEdit;
use std::sync::atomic::{AtomicUsize, Ordering};

struct World {
    runtime: tokio::runtime::Runtime,
    demo: guild_core::demo::Demo,
    app: Entity<GuildApp>,
}

impl World {
    fn you(&self) -> &Client {
        &self.demo.you
    }

    fn block<T>(&self, f: impl std::future::Future<Output = T>) -> T {
        self.runtime.block_on(f)
    }
}

/// The app on a fresh demo world, in #general, recording with the
/// made-up recorder.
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

/// Until `f` holds, letting the client's changes and the recorder's ticks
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

fn group_of(w: &World, name: &str) -> GroupId {
    let tree = w.you().channels(w.demo.server.as_str());
    let ch = tree.categories.iter().flat_map(|c| c.channels.iter()).find(|c| c.name == name).unwrap();
    group_id(&ch.group).unwrap()
}

fn act(w: &World, cx: &mut VisualTestContext, f: impl FnOnce(&mut GuildApp, &mut Context<GuildApp>)) {
    let app = w.app.clone();
    cx.update(|_, cx| app.update(cx, f));
    draw(cx);
}

fn press_mic(w: &World, cx: &mut VisualTestContext, at: Stage) {
    act(w, cx, |a, cx| a.voice_mic_pressed(at, cx));
}

/// Where that composer's voice message is, if there is one.
fn step(w: &World, cx: &mut VisualTestContext, at: Stage) -> Option<Step> {
    cx.update(|_, cx| {
        let a = w.app.read(cx);
        let p = a.voice_place(at)?;
        a.voice_rec.drafts.get(&p).map(|h| h.draft.step)
    })
}

fn draft(w: &World, cx: &mut VisualTestContext, at: Stage) -> Option<Draft> {
    cx.update(|_, cx| {
        let a = w.app.read(cx);
        let p = a.voice_place(at)?;
        a.voice_rec.drafts.get(&p).map(|h| h.draft.clone())
    })
}

fn notice(w: &World, cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| w.app.read(cx).notice.as_ref().map(|n| n.0.clone()))
}

fn skip(w: &World, cx: &mut VisualTestContext, ms: u64) {
    act(w, cx, |a, cx| a.debug_voice_skip(ms, cx));
}

fn use_mic(w: &World, cx: &mut VisualTestContext, mic: Box<dyn Mic>) {
    act(w, cx, |a, _| a.voice_rec = VoiceRec::with(mic));
}

/// Our voice messages in `g`, sent.
fn sent_voice(w: &World, g: &GroupId) -> Vec<MessageView> {
    w.you().messages(g, 50, None).into_iter().filter(|m| m.is_me && m.sending.is_none() && m.attachments.first().is_some_and(|a| a.voice)).collect()
}

/// A recorder whose permission is scripted, and whose recordings are a few
/// bytes, however long: for what the made-up one can't show.
struct Scripted {
    access: Access,
    /// What asking answers, a moment later on another thread.
    answer: bool,
    asked: Arc<AtomicUsize>,
    /// How starting fails, if it does (the microphone refusing).
    refuse: Option<StartError>,
    path: Option<PathBuf>,
    ms: u64,
}

impl Scripted {
    fn new(access: Access, answer: bool) -> (Self, Arc<AtomicUsize>) {
        let asked = Arc::new(AtomicUsize::new(0));
        (Scripted { access, answer, asked: asked.clone(), refuse: None, path: None, ms: 0 }, asked)
    }
}

impl Mic for Scripted {
    fn access(&self) -> Access {
        self.access.clone()
    }
    fn ask(&self, done: Box<dyn FnOnce(bool) + Send>) {
        self.asked.fetch_add(1, Ordering::SeqCst);
        let answer = self.answer;
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            done(answer)
        });
    }
    fn start(&mut self, path: &std::path::Path) -> Result<(), StartError> {
        if let Some(e) = self.refuse.clone() {
            return Err(e);
        }
        std::fs::write(path, b"").map_err(|e| e.to_string())?;
        (self.path, self.ms) = (Some(path.to_path_buf()), 0);
        Ok(())
    }
    fn sample(&mut self) -> (u64, f32) {
        (self.ms, -20.)
    }
    fn stop(&mut self) -> Result<u64, String> {
        let p = self.path.take().ok_or("not recording")?;
        std::fs::write(p, b"\0\0\0\x10ftypM4A \0\0\0\0\0\0\0\x08moov\0\0\0\x10mdatscripted").map_err(|e| e.to_string())?;
        Ok(self.ms)
    }
    fn cancel(&mut self) {
        if let Some(p) = self.path.take() {
            let _ = std::fs::remove_file(p);
        }
    }
    fn skip(&mut self, ms: u64) {
        self.ms += ms;
    }
}

/// The microphone button records in #general: the bar takes the row's
/// place with its timer and meter; Stop gives the review; Send goes, with
/// the reply open, as the phone's: voice, `voice-message.m4a`, Signal's
/// type, real AAC (the made-up recorder's tune through the Mac's encoder,
/// or core's elsewhere).
#[gpui_kit::test]
fn records_reviews_and_sends_in_a_channel(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let g = group_of(&w, "general");
    let you = w.you().clone();
    let question = w.block(async { you.send_text(&g, "who's bringing the map?", None).await.unwrap() });
    let target = MessageRef { group: g, author: you.me(), sent_at: question };
    assert!(cx.debug_bounds("voice-mic").is_some(), "the button is in the composer");

    press_mic(&w, cx, Stage::Channel);
    assert_eq!(step(&w, cx, Stage::Channel), Some(Step::Recording));
    assert!(cx.debug_bounds("voice-recording-0").is_some());
    // The row is hidden: GPUI still records its own bounds, but not its
    // children's, the microphone button among them.
    assert!(cx.debug_bounds("voice-mic").is_none(), "the bar takes the row's place");
    skip(&w, cx, 3_200);
    let d = draft(&w, cx, Stage::Channel).unwrap();
    assert_eq!(d.clock(None), "0:03");
    assert!(d.bars(20).iter().any(|b| *b > 0.3), "the meter moves: {:?}", d.bars(20));
    // Its ticks carry on by themselves.
    until(cx, "the recorder ticks", |cx| draft(&w, cx, Stage::Channel).is_some_and(|d| d.ms > 3_200));

    act(&w, cx, |a, cx| a.debug_voice_stop(false, cx));
    assert_eq!(step(&w, cx, Stage::Channel), Some(Step::Review), "{:?}", notice(&w, cx));
    assert!(cx.debug_bounds("voice-review-0").is_some() && cx.debug_bounds("voice-recording-0").is_none());
    let path = draft(&w, cx, Stage::Channel).unwrap().path;
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(path.file_name().unwrap(), vn::FILE_NAME);
    assert_eq!(&bytes[4..8], b"ftyp", "an MPEG-4 file");
    // AAC, as long as the recording (core reads it back).
    let (rate, samples) = guild_core::voice_m4a::decode(&path).unwrap();
    let ms = draft(&w, cx, Stage::Channel).unwrap().ms;
    assert_eq!(rate, 44_100);
    assert!((samples.len() as u64 * 1000 / 44_100).abs_diff(ms) <= 1, "{} samples for {ms} ms", samples.len());

    // Play in review: the clock runs (silently here), then stops at its end.
    act(&w, cx, |a, cx| {
        let p = a.voice_place(Stage::Channel).unwrap();
        a.voice_play(&p, cx)
    });
    assert!(cx.update(|_, cx| w.app.read(cx).voice_rec.drafts.values().any(|h| h.play.is_some())));

    act(&w, cx, |a, _| a.reply = Some(Reply { target: target.clone(), author_name: "You".into(), text: "who's bringing the map?".into() }));
    act(&w, cx, |a, cx| a.debug_voice_send(false, cx));
    assert_eq!(step(&w, cx, Stage::Channel), None);
    assert!(cx.debug_bounds("voice-mic").is_some(), "the composer is back");
    assert!(cx.update(|_, cx| w.app.read(cx).reply.is_none()), "the reply went with it");
    until(cx, "sent, in reply", |_| sent_voice(&w, &g).iter().any(|m| m.quote.as_ref().is_some_and(|q| q.sent_at == question)));
    let m = sent_voice(&w, &g).pop().unwrap();
    assert_eq!(m.attachments[0].file_name.as_deref(), Some(path.file_name().unwrap().to_str().unwrap()));
    assert!(m.body.is_empty());
    // Ada gets a voice message, in Signal's type, its bytes ours.
    let ada = w.demo.bots[0].clone();
    until(cx, "Ada has it", |_| ada.messages(&g, 50, None).iter().any(|x| x.sent_at == m.sent_at));
    let theirs = ada.messages(&g, 50, None).into_iter().find(|x| x.sent_at == m.sent_at).unwrap();
    assert!(theirs.attachments[0].voice);
    assert_eq!(theirs.attachments[0].content_type, vn::CONTENT_TYPE);
    // Only when it was made is taken out of them.
    assert_eq!(w.block(ada.attachment(&theirs.attachments[0].id)).unwrap(), guild_core::clean_media::clean(bytes).unwrap());
    // Core took the recording: nothing of ours is left where it was.
    until(cx, "the recording is the outbox's", |_| !path.exists());
}

/// Cancel and Esc stop a recording unsent, Delete drops a review; each
/// leaves no file behind.
#[gpui_kit::test]
fn cancel_esc_and_delete_send_nothing(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let g = group_of(&w, "general");
    let path = |w: &World, cx: &mut VisualTestContext| draft(w, cx, Stage::Channel).unwrap().path;

    press_mic(&w, cx, Stage::Channel);
    skip(&w, cx, 2_000);
    let p = path(&w, cx);
    act(&w, cx, |a, cx| {
        let pl = a.voice_place(Stage::Channel).unwrap();
        a.voice_discard(&pl, cx)
    });
    assert_eq!(step(&w, cx, Stage::Channel), None);
    assert!(!p.exists() && !p.parent().unwrap().exists());

    press_mic(&w, cx, Stage::Channel);
    skip(&w, cx, 2_000);
    let p = path(&w, cx);
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert_eq!(step(&w, cx, Stage::Channel), None, "Esc cancels it");
    assert!(!p.parent().unwrap().exists());

    press_mic(&w, cx, Stage::Channel);
    skip(&w, cx, 2_000);
    act(&w, cx, |a, cx| a.debug_voice_stop(false, cx));
    assert_eq!(step(&w, cx, Stage::Channel), Some(Step::Review), "{:?}", notice(&w, cx));
    let p = path(&w, cx);
    assert!(p.exists());
    act(&w, cx, |a, cx| {
        let pl = a.voice_place(Stage::Channel).unwrap();
        a.voice_discard(&pl, cx)
    });
    assert!(!p.exists() && !p.parent().unwrap().exists());
    cx.executor().advance_clock(Duration::from_millis(500));
    draw(cx);
    assert!(sent_voice(&w, &g).is_empty());
    assert!(w.you().messages(&g, 50, None).iter().all(|m| !(m.is_me && m.attachments.first().is_some_and(|a| a.voice))), "nothing queued either");
}

/// A slip of the mouse isn't a message: core's words, and nothing waits.
#[gpui_kit::test]
fn too_short_says_so(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let (mic, _) = Scripted::new(Access::Granted, true);
    use_mic(&w, cx, Box::new(mic));
    press_mic(&w, cx, Stage::Channel);
    skip(&w, cx, vn::MIN_MS - 100);
    let p = draft(&w, cx, Stage::Channel).unwrap().path;
    act(&w, cx, |a, cx| a.debug_voice_stop(false, cx));
    assert_eq!(step(&w, cx, Stage::Channel), None);
    assert_eq!(notice(&w, cx).as_deref(), Some(vn::TOO_SHORT.text()));
    assert!(!p.exists());
}

/// At an hour it stops by itself, says so, and waits in review.
#[gpui_kit::test]
fn the_limit_stops_it(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let (mic, _) = Scripted::new(Access::Granted, true);
    use_mic(&w, cx, Box::new(mic));
    press_mic(&w, cx, Stage::Channel);
    act(&w, cx, |a, _| a.voice_rec.mic.skip(vn::MAX_MS));
    until(cx, "it stops at the limit", |cx| step(&w, cx, Stage::Channel) == Some(Step::Review));
    assert_eq!(notice(&w, cx).as_deref(), Some(vn::AT_LIMIT.text()));
    assert_eq!(draft(&w, cx, Stage::Channel).unwrap().clock(None), "1:00:00");
}

/// Microphone access off: core's words, nothing recorded. Not asked yet:
/// the system asks; refused, the same words; allowed, it records at once,
/// as the press asked.
#[gpui_kit::test]
fn microphone_access(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let off = vn::mic_off(system());

    let (mic, asked) = Scripted::new(Access::Denied, true);
    use_mic(&w, cx, Box::new(mic));
    press_mic(&w, cx, Stage::Channel);
    assert_eq!(notice(&w, cx).as_deref(), Some(off));
    assert_eq!((step(&w, cx, Stage::Channel), asked.load(Ordering::SeqCst)), (None, 0), "never asks again once refused");

    act(&w, cx, |a, cx| a.debug_clear_notice(cx));
    let (mic, asked) = Scripted::new(Access::Ask, false);
    use_mic(&w, cx, Box::new(mic));
    press_mic(&w, cx, Stage::Channel);
    assert_eq!(asked.load(Ordering::SeqCst), 1);
    // A second press while the system asks does nothing.
    press_mic(&w, cx, Stage::Channel);
    assert_eq!(asked.load(Ordering::SeqCst), 1);
    until(cx, "refused", |cx| notice(&w, cx).as_deref() == Some(off));
    assert_eq!(step(&w, cx, Stage::Channel), None);

    let (mic, asked) = Scripted::new(Access::Ask, true);
    use_mic(&w, cx, Box::new(mic));
    press_mic(&w, cx, Stage::Channel);
    until(cx, "allowed: recording", |cx| step(&w, cx, Stage::Channel) == Some(Step::Recording));
    assert_eq!(asked.load(Ordering::SeqCst), 1);

    // The microphone refusing as it starts (Windows' switch found off
    // only then; no microphone; a busy one; anything else): core's words,
    // nothing left behind.
    act(&w, cx, |a, cx| {
        let p = a.voice_place(Stage::Channel).unwrap();
        a.voice_discard(&p, cx)
    });
    for (refuse, says) in [
        (StartError::Denied, off.to_string()),
        (StartError::Said(vn::NO_MIC.text()), vn::NO_MIC.text().to_string()),
        (StartError::Said(vn::mic_busy(vn::System::Linux)), vn::mic_busy(vn::System::Linux).to_string()),
        (StartError::Failed("the device went away".into()), vn::record_failed("the device went away")),
    ] {
        act(&w, cx, |a, cx| a.debug_clear_notice(cx));
        let (mut mic, _) = Scripted::new(Access::Granted, true);
        mic.refuse = Some(refuse);
        use_mic(&w, cx, Box::new(mic));
        press_mic(&w, cx, Stage::Channel);
        assert_eq!(notice(&w, cx), Some(says));
        assert_eq!(step(&w, cx, Stage::Channel), None);
    }
}

/// A thread's composer records too, and it goes in the thread; a DM's is
/// the channel's composer, and it goes there.
#[gpui_kit::test]
fn in_a_thread_and_a_dm(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let (g, sid) = (group_of(&w, "general"), w.demo.server.clone());
    let you = w.you().clone();
    let id = w.block(async {
        let root = you.send_text(&g, "picnic on the hill saturday?", None).await.unwrap();
        you.create_thread(&MessageRef { group: g, author: you.me(), sent_at: root }, "Picnic").await.unwrap()
    });
    let app = w.app.clone();
    until(cx, "the app has the thread", |cx| cx.update(|_, cx| app.update(cx, |a, _| a.client.threads(&g).iter().any(|t| t.id == id))));
    let tid = id.clone();
    cx.update(|window, cx| app.update(cx, |a, cx| a.open_thread(tid, window, cx)));
    draw(cx);
    assert!(cx.debug_bounds("thread-voice-mic").is_some());

    press_mic(&w, cx, Stage::Thread);
    assert_eq!(step(&w, cx, Stage::Thread), Some(Step::Recording));
    assert_eq!(step(&w, cx, Stage::Channel), None, "the channel's composer is left alone");
    assert!(cx.debug_bounds("voice-recording-1").is_some());
    assert!(cx.debug_bounds("thread-voice-mic").is_none() && cx.debug_bounds("voice-mic").is_some(), "only the thread's row gives way");
    skip(&w, cx, 1_500);
    // Send stops it and sends it in one press.
    act(&w, cx, |a, cx| a.debug_voice_send(true, cx));
    assert_eq!(step(&w, cx, Stage::Thread), None);
    until(cx, "in the thread", |_| you.thread_messages(&sid, &id).iter().any(|m| m.is_me && m.sending.is_none() && m.attachments.first().is_some_and(|a| a.voice)));
    assert!(sent_voice(&w, &g).is_empty(), "never in the channel");

    act(&w, cx, |a, cx| a.close_thread(cx));
    act(&w, cx, |a, cx| a.select_server(HOME.into(), cx));
    let dm = cx.update(|_, cx| app.read(cx).tree.categories.iter().flat_map(|c| c.channels.iter()).find(|c| c.kind == "dm" && c.can_send && !c.request).map(|c| c.group.clone()));
    let dm = dm.expect("the demo has a DM");
    act(&w, cx, |a, cx| a.debug_select_channel_group(&dm, cx));
    press_mic(&w, cx, Stage::Channel);
    skip(&w, cx, 1_500);
    act(&w, cx, |a, cx| a.debug_voice_send(false, cx));
    let dg = group_id(&dm).unwrap();
    until(cx, "in the DM", |_| !sent_voice(&w, &dg).is_empty());
}

/// It goes alone: not while files wait above the composer. Where files
/// can't wait (no permission, a forum's own composer) the mic isn't there
/// at all, and core's words say why if asked.
#[gpui_kit::test]
fn alone_and_where_files_cant_go(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let dir = std::env::temp_dir().join(format!("sg-voice-ui-{}-{}", std::process::id(), notify::now_ms()));
    std::fs::create_dir_all(&dir).unwrap();
    let notes = dir.join("notes.txt");
    std::fs::write(&notes, "bring a blanket").unwrap();
    act(&w, cx, |a, cx| a.stage_files(Stage::Channel, vec![notes.clone()], cx));
    press_mic(&w, cx, Stage::Channel);
    assert_eq!(notice(&w, cx).as_deref(), Some(vn::ALONE.text()));
    assert_eq!(step(&w, cx, Stage::Channel), None);
    act(&w, cx, |a, cx| a.debug_unstage(false, cx));
    press_mic(&w, cx, Stage::Channel);
    assert_eq!(step(&w, cx, Stage::Channel), Some(Step::Recording));
    act(&w, cx, |a, cx| a.voice_escape(cx));

    // A thread's composer with no thread open.
    act(&w, cx, |a, cx| a.debug_clear_notice(cx));
    press_mic(&w, cx, Stage::Thread);
    assert_eq!(step(&w, cx, Stage::Thread), None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Slowmode holds the send, not the recording: during the wait it records
/// and waits in review; Send says how long and keeps it.
#[gpui_kit::test]
fn slowmode_holds_the_send_not_the_recording(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let (g, sid) = (group_of(&w, "general"), w.demo.server.clone());
    let (you, ada) = (w.you().clone(), w.demo.bots[0].clone());
    // As in paste's test: slowmode on #general, the server handed to Ada
    // (its owner is exempt), our post just before starting the wait.
    w.block(async {
        you.send_text(&g, "first", None).await.unwrap();
        let cid = you.manifest(&sid).unwrap().channels.iter().find(|c| c.group.id == g).unwrap().id.clone();
        you.edit_channel(&sid, &cid, ChannelEdit { slowmode: Some(30), ..Default::default() }).await.unwrap();
        you.transfer_ownership(&sid, &ada.me()).await.unwrap();
    });
    let app = w.app.clone();
    until(cx, "slowmode holds us", |cx| {
        cx.update(|_, cx| {
            let a = app.read(cx);
            a.current_channel().is_some_and(|c| !c.slowmode_exempt && c.can_send && a.slowmode_left(c) > 0)
        })
    });
    press_mic(&w, cx, Stage::Channel);
    assert_eq!(step(&w, cx, Stage::Channel), Some(Step::Recording), "it records during the wait");
    skip(&w, cx, 2_000);
    act(&w, cx, |a, cx| a.debug_voice_send(false, cx));
    assert!(notice(&w, cx).is_some_and(|n| n.starts_with("Slowmode is on")), "{:?}", notice(&w, cx));
    assert_eq!(step(&w, cx, Stage::Channel), Some(Step::Review), "it waits for the countdown");
    assert!(draft(&w, cx, Stage::Channel).unwrap().path.exists());
}

/// Core refuses it (a timeout this app hasn't heard of yet): it's back in
/// review, playable, the reply back too, and core's words say why.
#[gpui_kit::test]
fn refused_it_waits_in_review_again(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    let (g, sid) = (group_of(&w, "general"), w.demo.server.clone());
    let (you, ada) = (w.you().clone(), w.demo.bots[0].clone());
    let question = w.block(async { you.send_text(&g, "who's bringing the map?", None).await.unwrap() });
    let target = MessageRef { group: g, author: you.me(), sent_at: question };
    press_mic(&w, cx, Stage::Channel);
    skip(&w, cx, 2_000);
    act(&w, cx, |a, _| a.reply = Some(Reply { target: target.clone(), author_name: "You".into(), text: "who's bringing the map?".into() }));
    w.block(async { you.transfer_ownership(&sid, &ada.me()).await.unwrap() });
    until(cx, "Ada owns the server", |_| ada.manifest(&sid).is_some_and(|m| m.owner == ada.me()));
    // (Not `until`, which lets the app hear of it.)
    let told = async {
        ada.timeout_member(&sid, &you.me(), Some(notify::now_ms() + 3_600_000)).await.unwrap();
        while you.channels(sid.as_str()).timed_out_until.is_none() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    w.block(async { tokio::time::timeout(crate::test_wait::WAIT, told).await.expect("we're timed out") });
    let place = cx.update(|_, cx| w.app.read(cx).voice_place(Stage::Channel)).unwrap();
    act(&w, cx, |a, cx| a.debug_voice_send(false, cx));
    let app = w.app.clone();
    until(cx, "refused", |cx| cx.update(|_, cx| app.read(cx).voice_rec.drafts.contains_key(&place)));
    let d = cx.update(|_, cx| app.read(cx).voice_rec.drafts[&place].draft.clone());
    assert_eq!(d.step, Step::Review);
    assert!(d.path.exists(), "the recording is still ours");
    assert!(notice(&w, cx).is_some_and(|n| n.contains("timed out")), "{:?}", notice(&w, cx));
    assert_eq!(cx.update(|_, cx| app.read(cx).reply.as_ref().map(|r| r.target.sent_at)), Some(question));
    assert!(sent_voice(&w, &g).is_empty());
}

/// Leaving the chat stops the recording; its review waits there, and the
/// chat left for has its own composer.
#[gpui_kit::test]
fn leaving_stops_it_and_the_review_waits(cx: &mut TestAppContext) {
    let (w, cx) = open(cx);
    press_mic(&w, cx, Stage::Channel);
    skip(&w, cx, 2_000);
    act(&w, cx, |a, cx| a.debug_select_channel("memes", cx));
    until(cx, "it stopped", |cx| cx.update(|_, cx| !w.app.read(cx).voice_rec.is_recording()));
    assert_eq!(step(&w, cx, Stage::Channel), None, "#memes has nothing waiting");
    assert!(cx.debug_bounds("voice-mic").is_some());
    act(&w, cx, |a, cx| a.debug_select_channel("general", cx));
    assert_eq!(step(&w, cx, Stage::Channel), Some(Step::Review), "{:?}", notice(&w, cx));
    assert!(cx.debug_bounds("voice-review-0").is_some());
    let general = cx.update(|_, cx| w.app.read(cx).voice_place(Stage::Channel)).unwrap();
    // Another one starts while that waits: each chat keeps its own.
    act(&w, cx, |a, cx| a.debug_select_channel("memes", cx));
    press_mic(&w, cx, Stage::Channel);
    assert_eq!(step(&w, cx, Stage::Channel), Some(Step::Recording));
    assert_eq!(cx.update(|_, cx| w.app.read(cx).voice_rec.drafts.len()), 2);
    // Playing #general's back doesn't stop #memes's recording ticking.
    act(&w, cx, |a, cx| a.voice_play(&general, cx));
    let before = draft(&w, cx, Stage::Channel).unwrap().ms;
    until(cx, "still recording", |cx| draft(&w, cx, Stage::Channel).is_some_and(|d| d.ms > before));
}

#[test]
fn the_demo_recorder_is_the_default() {
    // CallSetup::default() is what tests build: never the microphone.
    assert_eq!(CallSetup::default().mic, MicKind::MadeUp);
    let _ = MadeUp::default();
}
