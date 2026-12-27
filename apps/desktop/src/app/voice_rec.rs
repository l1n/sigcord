//! Recording voice messages on the computer (see DESIGN.md, Recording
//! voice messages): the composer's microphone button, then a bar in place
//! of the text box while it records (Cancel, the timer, the level meter,
//! Stop, Send), then a review (Delete, Play, its length, Send). In a
//! channel's composer and a thread's, DMs and groups included.
//!
//! Core decides where one may be recorded (where files may wait, and alone),
//! how long it may be, what its file is, how the meter reads and the words
//! (`guild_core::voice_note`), and sends it as the phone's are
//! (`start_recorded_voice`). The recorder is mic.rs: the microphone (the
//! Mac's AVFoundation, or cpal into core's encoder on Linux and Windows),
//! or a made-up one for the demo, screenshots and tests, which never opens
//! it. A recording belongs to its chat or thread: leaving stops it, and its
//! review waits there. Slowmode holds the send, not the recording.

use super::*;
use guild_core::voice_note::{self as vn, Draft, Step, Stopped};
use guild_core::voice_play::{self as vp, Route};
use paste::Stage;

#[cfg(not(any(target_os = "macos", target_arch = "wasm32")))]
mod device;
#[cfg(target_os = "macos")]
mod mac;
mod mic;
#[cfg(test)]
mod ui_tests;

pub use mic::MicKind;
use mic::{Access, Mic, StartError};

/// A composer's chat, and its thread for a thread's.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct Place {
    group: String,
    thread: Option<String>,
}

struct Held {
    draft: Draft,
    /// Playing it back in review.
    play: Option<Play>,
}

struct Play {
    since: Instant,
    /// The OS's player (sound.rs); none where nothing plays out loud
    /// (screenshots, tests), where only the clock runs.
    out: Option<crate::sound::Playback>,
    /// What it plays where that's not the recording itself: core's WAV of
    /// it on Linux and Windows, whose players read no AAC (see DESIGN.md,
    /// Playing voice messages). Removed when it stops.
    copy: Option<PathBuf>,
}

impl Play {
    fn ms(&self) -> u64 {
        self.since.elapsed().as_millis() as u64
    }
}

impl Drop for Play {
    fn drop(&mut self) {
        // The player lets go of the copy before it goes.
        self.out = None;
        if let Some(p) = self.copy.take() {
            let _ = std::fs::remove_file(p);
        }
    }
}

pub(super) struct VoiceRec {
    mic: Box<dyn Mic>,
    drafts: HashMap<Place, Held>,
    /// Where the one recording now is.
    recording: Option<Place>,
    /// Waiting for the system's answer about the microphone, for there.
    asking: Option<Place>,
    /// Ends the ticks of a recording that's over.
    seq: u64,
    /// The same for playing back a review, which may be in another chat
    /// while one records.
    play_seq: u64,
}

impl VoiceRec {
    pub fn new(kind: MicKind) -> Self {
        Self::with(mic::make(kind))
    }

    fn with(mic: Box<dyn Mic>) -> Self {
        VoiceRec { mic, drafts: HashMap::new(), recording: None, asking: None, seq: 0, play_seq: 0 }
    }

    /// A voice message is being recorded (Esc cancels it: keys.rs).
    pub fn is_recording(&self) -> bool {
        self.recording.is_some()
    }
}

/// Where recordings wait until they're sent: then each is the outbox's
/// (moved into the data folder, or removed once sent).
fn drafts_dir() -> PathBuf {
    std::env::temp_dir().join("signal-guilds-voice")
}

/// Where this system turns the microphone back on (core's words).
fn system() -> vn::System {
    if cfg!(target_os = "macos") {
        vn::System::Mac
    } else if cfg!(windows) {
        vn::System::Windows
    } else {
        vn::System::Linux
    }
}

/// Element ids for the channel's composer and the thread's, which can be
/// on screen together.
fn n(at: Stage) -> usize {
    match at {
        Stage::Channel => 0,
        Stage::Thread => 1,
    }
}

impl GuildApp {
    /// That composer's chat or thread, if it's open.
    fn voice_place(&self, at: Stage) -> Option<Place> {
        match at {
            Stage::Channel => self.selected_group.clone().map(|group| Place { group, thread: None }),
            Stage::Thread => self.thread.as_ref().map(|t| Place { group: t.group.clone(), thread: Some(t.id.clone()) }),
        }
    }

    /// Whether `p`'s composer is still on screen.
    fn voice_place_shown(&self, p: &Place) -> bool {
        match &p.thread {
            None => self.selected_group.as_ref() == Some(&p.group) && self.nav.composer_live,
            Some(id) => self.thread.as_ref().is_some_and(|t| &t.id == id && t.group == p.group),
        }
    }

    /// The microphone button: record here, if core allows it.
    fn voice_mic_pressed(&mut self, at: Stage, cx: &mut Context<Self>) {
        let Some(place) = self.voice_place(at) else { return };
        if self.voice_rec.drafts.contains_key(&place) || self.voice_rec.asking.is_some() {
            return;
        }
        let (chat, composer) = self.files_place(at);
        if let Some(why) = vn::refusal(chat.as_ref(), composer, self.staged(at).len()) {
            self.notify_error(why, cx);
            return;
        }
        // One recording at a time: one elsewhere stops, its review waiting there.
        if let Some(other) = self.voice_rec.recording.clone() {
            self.voice_stop(&other, cx);
        }
        match self.voice_rec.mic.access() {
            Access::Granted => self.voice_begin(place, cx),
            Access::Ask => {
                // macOS asks the person; recording starts once they allow it,
                // as the press asked.
                self.voice_rec.asking = Some(place.clone());
                let (tx, rx) = tokio::sync::oneshot::channel();
                self.voice_rec.mic.ask(Box::new(move |ok| {
                    let _ = tx.send(ok);
                }));
                cx.spawn(async move |this, cx| {
                    let ok = rx.await.unwrap_or(false);
                    let _ = this.update(cx, |app, cx| {
                        app.voice_rec.asking = None;
                        if !ok {
                            app.notify_error(vn::mic_off(system()), cx);
                        } else if app.voice_place_shown(&place) && app.voice_rec.recording.is_none() && !app.voice_rec.drafts.contains_key(&place) {
                            app.voice_begin(place, cx);
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            Access::Denied => self.notify_error(vn::mic_off(system()), cx),
        }
    }

    fn voice_begin(&mut self, place: Place, cx: &mut Context<Self>) {
        let dir = drafts_dir();
        vn::sweep(&dir);
        let path = vn::new_path(&dir, vn::FILE_NAME);
        let started = std::fs::create_dir_all(path.parent().unwrap_or(&dir)).map_err(|e| StartError::Failed(e.to_string())).and_then(|_| self.voice_rec.mic.start(&path));
        match started {
            Ok(()) => {
                self.voice_rec.drafts.insert(place.clone(), Held { draft: Draft::new(path), play: None });
                self.voice_rec.recording = Some(place);
                self.voice_rec.seq += 1;
                let seq = self.voice_rec.seq;
                cx.spawn(async move |this, cx| loop {
                    cx.background_executor().timer(Duration::from_millis(vn::TICK_MS)).await;
                    if !this.update(cx, |app, cx| app.voice_tick(seq, cx)).unwrap_or(false) {
                        break;
                    }
                })
                .detach();
            }
            Err(e) => {
                vn::remove(&path);
                let why = match e {
                    StartError::Denied => vn::mic_off(system()).to_string(),
                    StartError::Said(words) => words.to_string(),
                    StartError::Failed(e) => vn::record_failed(&e),
                };
                self.notify_error(why, cx);
            }
        }
        cx.notify();
    }

    /// The recorder's time and level into the draft; false once it's over.
    fn voice_tick(&mut self, seq: u64, cx: &mut Context<Self>) -> bool {
        let Some(place) = self.voice_rec.recording.clone().filter(|_| self.voice_rec.seq == seq) else { return false };
        // Gone from the screen (another chat, the thread closed): it stops,
        // and its review waits there for when they're back.
        if !self.voice_place_shown(&place) {
            self.voice_stop(&place, cx);
            return false;
        }
        let (ms, db) = self.voice_rec.mic.sample();
        if self.voice_rec.drafts.get_mut(&place).is_some_and(|h| h.draft.tick(ms, db)) {
            if self.voice_stop(&place, cx) {
                self.notify_error(vn::AT_LIMIT, cx);
            }
            return false;
        }
        cx.notify();
        true
    }

    /// Stop recording at `place`: true if a review waits there now (not
    /// too short, nothing failed).
    fn voice_stop(&mut self, place: &Place, cx: &mut Context<Self>) -> bool {
        if self.voice_rec.recording.as_ref() != Some(place) {
            return self.voice_rec.drafts.get(place).is_some_and(|h| h.draft.step == Step::Review);
        }
        self.voice_rec.recording = None;
        self.voice_rec.seq += 1;
        let stopped = self.voice_rec.mic.stop();
        cx.notify();
        let Some(held) = self.voice_rec.drafts.get_mut(place) else { return false };
        let why = match stopped {
            Ok(ms) => match held.draft.stopped(ms) {
                Stopped::Kept => return true,
                Stopped::TooShort => vn::TOO_SHORT.to_string(),
            },
            Err(e) => vn::record_failed(&e),
        };
        if let Some(h) = self.voice_rec.drafts.remove(place) {
            vn::remove(&h.draft.path);
        }
        self.notify_error(why, cx);
        false
    }

    /// sigcord locks: what's being recorded stops, and its review waits, as
    /// when its chat is left.
    pub(super) fn voice_left(&mut self, cx: &mut Context<Self>) {
        if let Some(place) = self.voice_rec.recording.clone() {
            self.voice_stop(&place, cx);
        }
    }

    /// Cancel a recording, or delete a review: nothing is sent.
    fn voice_discard(&mut self, place: &Place, cx: &mut Context<Self>) {
        if self.voice_rec.recording.as_ref() == Some(place) {
            self.voice_rec.recording = None;
            self.voice_rec.seq += 1;
            self.voice_rec.mic.cancel();
        }
        if let Some(h) = self.voice_rec.drafts.remove(place) {
            vn::remove(&h.draft.path);
        }
        cx.notify();
    }

    /// Send it (stopping it first, if it's recording), with that
    /// composer's reply. Refused (a timeout, no permission), it waits
    /// again in review, the reply with it; slowmode keeps it there.
    fn voice_send(&mut self, place: &Place, cx: &mut Context<Self>) {
        if !self.voice_stop(place, cx) {
            return;
        }
        // Slowmode holds the send, not the recording.
        if self.slowmode_holds(&place.group, cx) {
            return;
        }
        let Ok(g) = group_id(&place.group) else { return };
        let Some(held) = self.voice_rec.drafts.remove(place) else { return };
        let Held { draft, play } = held;
        drop(play);
        let path = draft.path.to_string_lossy().into_owned();
        let c = self.client.clone();
        let (task, channel_reply, thread_reply) = match &place.thread {
            None => {
                let back = self.reply.take();
                let reply = back.as_ref().map(|r| r.target.clone());
                self.scroll.scroll_to_bottom();
                (self.rt.spawn(async move { c.start_recorded_voice(&g, &path, reply.as_ref()).await }), back, None)
            }
            Some(id) => {
                let Some(t) = self.thread.as_mut().filter(|t| &t.id == id) else {
                    self.voice_rec.drafts.insert(place.clone(), Held { draft, play: None });
                    return;
                };
                let back = t.reply.take();
                let (server, id, reply) = (t.server.clone(), id.clone(), back.as_ref().map(|r| r.0.clone()));
                t.scroll.scroll_to_bottom();
                (self.rt.spawn(async move { c.start_recorded_voice_in_thread(&server, &id, &path, reply.as_ref()).await }), None, back)
            }
        };
        let place = place.clone();
        cx.spawn(async move |this, cx| {
            let why = match task.await {
                Ok(Ok(_)) => return,
                Ok(Err(e)) => moderation::error_text(&e),
                Err(e) => e.to_string(),
            };
            let _ = this.update(cx, |app, cx| {
                app.voice_rec.drafts.entry(place.clone()).or_insert(Held { draft, play: None });
                match &place.thread {
                    None if app.reply.is_none() => app.reply = channel_reply,
                    Some(id) => {
                        if let Some(t) = app.thread.as_mut().filter(|t| &t.id == id && t.reply.is_none()) {
                            t.reply = thread_reply;
                        }
                    }
                    None => {}
                }
                app.notify_error(why, cx);
            });
        })
        .detach();
        cx.notify();
    }

    /// Play the review, or stop it playing.
    fn voice_play(&mut self, place: &Place, cx: &mut Context<Self>) {
        let sounds = self.call.sounds;
        let Some(held) = self.voice_rec.drafts.get_mut(place).filter(|h| h.draft.step == Step::Review) else { return };
        self.voice_rec.play_seq += 1;
        if held.play.take().is_some() {
            cx.notify();
            return;
        }
        let (seq, path) = (self.voice_rec.play_seq, held.draft.path.clone());
        if !sounds {
            self.voice_playing(place, seq, None, None, cx);
            return;
        }
        match vp::route(voice::here(), true) {
            // Linux's and Windows' players read no AAC: core's WAV of it
            // plays, made off the UI thread. Only the latest press plays;
            // an earlier one's copy goes.
            Route::Wav => {
                let place = place.clone();
                cx.spawn(async move |this, cx| {
                    let p = path.clone();
                    let copy = cx
                        .background_executor()
                        .spawn(async move {
                            let wav = vp::new_wav(&vp::wav_dir());
                            vp::to_wav(&p, &wav).map(|_| wav)
                        })
                        .await;
                    let _ = this.update(cx, |app, cx| {
                        let copy = match copy {
                            Ok(c) if app.voice_rec.play_seq == seq => c,
                            Ok(c) => {
                                let _ = std::fs::remove_file(c);
                                return;
                            }
                            Err(e) => {
                                tracing::warn!("voice message review: {e}");
                                app.voice_elsewhere(&path, cx);
                                return;
                            }
                        };
                        match crate::sound::Playback::start(&copy) {
                            Ok(out) => app.voice_playing(&place, seq, Some(out), Some(copy), cx),
                            Err(_) => {
                                let _ = std::fs::remove_file(copy);
                                app.voice_elsewhere(&path, cx);
                            }
                        }
                    });
                })
                .detach();
            }
            Route::File => match crate::sound::Playback::start(&path) {
                Ok(out) => self.voice_playing(place, seq, Some(out), None, cx),
                Err(_) => self.voice_elsewhere(&path, cx),
            },
            Route::System => self.voice_elsewhere(&path, cx),
        }
    }

    /// The review at `place` plays (`out`, with the `copy` it plays), its
    /// clock running until it ends.
    fn voice_playing(&mut self, place: &Place, seq: u64, out: Option<crate::sound::Playback>, copy: Option<PathBuf>, cx: &mut Context<Self>) {
        let play = Play { since: Instant::now(), out, copy };
        let Some(held) = self.voice_rec.drafts.get_mut(place).filter(|h| h.draft.step == Step::Review && h.play.is_none()) else { return };
        held.play = Some(play);
        let place = place.clone();
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(vn::TICK_MS)).await;
            let more = this
                .update(cx, |app, cx| {
                    let live = app.voice_rec.play_seq == seq;
                    let Some(h) = app.voice_rec.drafts.get_mut(&place).filter(|_| live) else { return false };
                    let Some(p) = h.play.as_mut() else { return false };
                    let past_end = p.ms() >= h.draft.ms;
                    let ended = p.out.as_mut().map_or(past_end, |o| o.ended().is_some());
                    if ended {
                        h.play = None;
                    }
                    cx.notify();
                    !ended
                })
                .unwrap_or(false);
            if !more {
                break;
            }
        })
        .detach();
        cx.notify();
    }

    /// The microphone button in that composer's row.
    pub(super) fn render_mic_tool(&mut self, at: Stage, cx: &mut Context<Self>) -> AnyElement {
        let (id, size, icon) = match at {
            Stage::Channel => ("voice-mic", 32., 22.),
            Stage::Thread => ("thread-voice-mic", 28., 18.),
        };
        div()
            .id(id)
            .group(id)
            .debug_selector(move || id.into())
            .size(px(size))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .cursor_pointer()
            .tooltip_text("Record a Voice Message")
            .child(tw::icon("mic", px(icon)).text_color(t::muted()).group_hover(id, |s| s.text_color(t::text_strong())))
            .on_click(cx.listener(move |this, _, _, cx| this.voice_mic_pressed(at, cx)))
            .into_any_element()
    }

    /// In place of that composer's row while a voice message is recorded
    /// or reviewed there; None otherwise.
    pub(super) fn render_voice_bar(&mut self, at: Stage, cx: &mut Context<Self>) -> Option<AnyElement> {
        let place = self.voice_place(at)?;
        let held = self.voice_rec.drafts.get(&place)?;
        let i = n(at);
        let button = |id: &'static str, icon: &'static str, tip: &'static str| {
            div()
                .id((id, i))
                .group(id)
                .size(px(32.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .cursor_pointer()
                .hover(|s| s.bg(t::hover_strong()))
                .tooltip_text(tip)
                .child(tw::icon(icon, px(20.)).text_color(t::muted()).group_hover(id, |s| s.text_color(t::text_strong())))
        };
        let round = |id: &'static str, icon: &'static str, tip: &'static str| {
            div()
                .id((id, i))
                .size(px(32.))
                .flex_none()
                .rounded_full()
                .bg(t::accent())
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(t::accent_hover()))
                .tooltip_text(tip)
                .child(tw::icon(icon, px(16.)).text_color(t::on_accent()))
        };
        let (p1, p2, p3) = (place.clone(), place.clone(), place.clone());
        let send = round("voice-send", "send-horizontal", "Send").on_click(cx.listener(move |this, _, _, cx| this.voice_send(&p3, cx)));
        let row = div().flex().items_center().gap_2().px_2().py_1().min_h(px(40.));
        let row = match held.draft.step {
            Step::Recording => {
                let bars = held.draft.bars(64);
                let meter = div()
                    .flex_1()
                    .min_w(px(0.))
                    .h(px(24.))
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(2.))
                    .children(bars.into_iter().map(|b| div().flex_none().w(px(3.)).h(px(3. + 21. * b)).rounded_full().bg(t::text_strong()).opacity(0.35 + 0.65 * b)));
                row.debug_selector(move || format!("voice-recording-{i}"))
                    .child(button("voice-cancel", "trash", "Cancel").on_click(cx.listener(move |this, _, _, cx| this.voice_discard(&p1, cx))))
                    .child(div().size(px(10.)).flex_none().rounded_full().bg(t::danger()))
                    .child(div().flex_none().min_w(px(40.)).text_sm().text_color(t::text_strong()).child(SharedString::from(held.draft.clock(None))))
                    .child(meter)
                    .child(button("voice-stop", "square", "Stop Recording").on_click(cx.listener(move |this, _, _, cx| {
                        this.voice_stop(&p2, cx);
                    })))
                    .child(send)
            }
            Step::Review => {
                let played = held.play.as_ref().map(|p| p.ms().min(held.draft.ms));
                let frac = match (played, held.draft.ms) {
                    (Some(at), len) if len > 0 => (at as f32 / len as f32).clamp(0., 1.),
                    _ => 0.,
                };
                let playing = played.is_some();
                row.debug_selector(move || format!("voice-review-{i}"))
                    .child(button("voice-delete", "trash", "Delete").on_click(cx.listener(move |this, _, _, cx| this.voice_discard(&p1, cx))))
                    .child(round("voice-play", if playing { "square" } else { "play" }, if playing { "Stop" } else { "Play" }).on_click(cx.listener(move |this, _, _, cx| this.voice_play(&p2, cx))))
                    .child(div().flex_none().flex().items_center().gap_1().text_xs().text_color(t::muted()).child(tw::icon("mic", px(12.)).text_color(t::muted())).child("Voice message"))
                    .child(div().flex_1().min_w(px(0.)).h(px(4.)).rounded_full().bg(t::muted().opacity(0.35)).child(div().h_full().w(relative(frac)).rounded_full().bg(t::text_strong())))
                    .child(div().flex_none().text_xs().text_color(t::muted()).child(SharedString::from(held.draft.clock(played))))
                    .child(send)
            }
        };
        Some(row.into_any_element())
    }

    // ----------------------------------------------------- for the screenshots

    /// The microphone button in the channel's composer (or the thread's).
    #[allow(dead_code)]
    pub fn debug_voice_record(&mut self, thread: bool, cx: &mut Context<Self>) {
        self.voice_mic_pressed(if thread { Stage::Thread } else { Stage::Channel }, cx);
    }

    /// The made-up recorder runs `ms` on at once, the meter with it.
    #[allow(dead_code)]
    pub fn debug_voice_skip(&mut self, ms: u64, cx: &mut Context<Self>) {
        let Some(place) = self.voice_rec.recording.clone() else { return };
        for _ in 0..ms.div_ceil(vn::TICK_MS) {
            self.voice_rec.mic.skip(vn::TICK_MS);
            let (at, db) = self.voice_rec.mic.sample();
            if let Some(h) = self.voice_rec.drafts.get_mut(&place) {
                h.draft.tick(at, db);
            }
        }
        cx.notify();
    }

    /// Stop the recording there: its review.
    #[allow(dead_code)]
    pub fn debug_voice_stop(&mut self, thread: bool, cx: &mut Context<Self>) {
        if let Some(p) = self.voice_place(if thread { Stage::Thread } else { Stage::Channel }) {
            self.voice_stop(&p, cx);
        }
    }

    /// Press Send there.
    #[allow(dead_code)]
    pub fn debug_voice_send(&mut self, thread: bool, cx: &mut Context<Self>) {
        if let Some(p) = self.voice_place(if thread { Stage::Thread } else { Stage::Channel }) {
            self.voice_send(&p, cx);
        }
    }

    /// Esc while recording (keys.rs): it stops, unsent.
    pub(super) fn voice_escape(&mut self, cx: &mut Context<Self>) {
        if let Some(p) = self.voice_rec.recording.clone() {
            self.voice_discard(&p, cx);
        }
    }
}
