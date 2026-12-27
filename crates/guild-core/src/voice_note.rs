//! Recording a voice message (see DESIGN.md, Recording voice messages):
//! what the file is, how long it may be, where files may be recorded, what
//! the meter shows, and the words. The apps own only the microphone and
//! the drawing, so a recording made on any of them goes out alike and the
//! person hears the same reasons.
//!
//! What goes to Signal is the phone's: AAC in an MPEG-4 file named
//! `voice-message.m4a` (44.1 kHz, mono, 64 kbit/s), sent as `audio/aac`
//! with the attachment's VOICE_MESSAGE flag. Signal's apps play that as a
//! voice message; Signal-Android sends `audio/aac` too. An attachment
//! carries no length or waveform on the wire: recipients read both from
//! the file.

use crate::paste::{upload_refusal, Chat, Composer};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// What the file is called, which recipients get as its name.
pub const FILE_NAME: &str = "voice-message.m4a";
/// What it's sent as, like any `.m4a` (`file_types::sent_type`), and what
/// Signal-Android sends.
pub const CONTENT_TYPE: &str = "audio/aac";
/// Core Audio's `kAudioFormatMPEG4AAC` ('aac '), as the recorders take it.
pub const FORMAT_AAC: u32 = u32::from_be_bytes(*b"aac ");
pub const SAMPLE_RATE: u32 = 44_100;
pub const CHANNELS: u32 = 1;
/// Bits a second: speech at this rate is about 8 KB a second, an hour
/// 29 MB, well under Signal's 100 MB for an attachment.
pub const BIT_RATE: u32 = 64_000;

/// Shorter than this is a slip, not a message: the phone's rule.
pub const MIN_MS: u64 = 600;
/// Signal Desktop's limit: recording stops at an hour.
pub const MAX_MS: u64 = 60 * 60 * 1000;

/// Said when a recording ends before [`MIN_MS`].
pub const TOO_SHORT: &str = "That was too short to send. Record a little longer.";
/// Said when a recording reaches [`MAX_MS`] and stops by itself.
pub const AT_LIMIT: &str = "Voice messages are limited to one hour, so recording stopped. Send it or delete it.";
/// A voice message goes alone (Signal's apps send it so; Signal Desktop
/// says "A voice message must have only one attachment").
pub const ALONE: &str = "A voice message goes on its own. Send or remove the files waiting first.";

/// Where to turn the microphone back on, as each system puts it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum System {
    Mac,
    /// Settings › Privacy & security › Microphone, whose switch for
    /// desktop apps is the one sigcord's (it isn't a Store app).
    Windows,
    /// No one place: the sound settings, or the desktop's privacy page.
    Linux,
    /// Android and iOS: the app's own page in Settings.
    Phone,
}

/// Microphone access is off: what to do about it.
pub fn mic_off(on: System) -> &'static str {
    match on {
        System::Mac => "Microphone access is off for sigcord. Turn it on in System Settings › Privacy & Security › Microphone, then try again.",
        System::Windows => "Microphone access is off for sigcord. In Settings › Privacy & security › Microphone, turn on Microphone access and Let desktop apps access your microphone, then try again.",
        System::Linux => "Microphone access is off for sigcord. Turn the microphone on in your system's sound or privacy settings, then try again.",
        System::Phone => "Microphone access is off. Turn it on in Settings to record.",
    }
}

/// The computer has no microphone to record from.
pub const NO_MIC: &str = "No microphone was found. Connect one, or choose one in your system's sound settings, then try again.";

/// The microphone is there but busy: another app has it to itself, or on
/// Linux the sound server (PipeWire, PulseAudio) holds it and sigcord,
/// which records through ALSA, can't reach it without the server's ALSA
/// plugin. What to do, with what to install there.
pub fn mic_busy(on: System) -> &'static str {
    match on {
        System::Linux => "The microphone is busy. If your system uses PipeWire or PulseAudio, install its ALSA plugin (pipewire-alsa, or pulseaudio-alsa) so sigcord can reach it, then try again.",
        _ => "The microphone is busy in another app. Close it there, then try again.",
    }
}

/// The recorder failed to start or to finish: `why` is the system's.
pub fn record_failed(why: &str) -> String {
    let why = why.trim().trim_end_matches('.');
    if why.is_empty() {
        "Couldn't record a voice message.".into()
    } else {
        format!("Couldn't record a voice message: {why}.")
    }
}

/// Why a voice message can't be recorded at that composer now; None if it
/// can. Where files can't wait, neither can a recording, in the same words
/// ([`upload_refusal`]); and it goes alone, so not while files wait to go
/// (`waiting` of them). Slowmode isn't a reason, as for files: it holds
/// the send, not the recording.
pub fn refusal(chat: Option<&Chat>, at: Composer, waiting: usize) -> Option<&'static str> {
    if let Some(why) = upload_refusal(chat, at) {
        return Some(why);
    }
    (waiting > 0).then_some(ALONE)
}

/// A new recording's file under `dir`, in a folder of its own so it keeps
/// the name recipients see (`name`: [`FILE_NAME`], unless the recorder
/// writes another kind of file, as the demo's does off a Mac). Each call
/// names a new folder, even within one millisecond, and even in another
/// copy of the app: `dir` is shared (see [`sweep`]), so the folder names
/// the process too. Without it two copies recording in the same
/// millisecond shared a folder, and one's Delete took the other's file
/// (the desktop's voice tests, run at once, failed so now and then).
pub fn new_path(dir: &Path, name: &str) -> PathBuf {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    dir.join(format!("voice-{}-{}-{n}", crate::ids::now_ms(), std::process::id())).join(name)
}

/// How full the meter is for a level in decibels below full scale (what
/// Apple's recorders report: 0 loudest, -160 silence), 0 to 1. Speech
/// sits between about -35 and -10 dB, so the meter spans -50 to 0.
pub fn level(db: f32) -> f32 {
    if !db.is_finite() {
        return 0.;
    }
    ((db + 50.) / 50.).clamp(0., 1.)
}

/// Decibels below full scale for samples between -1 and 1 (their RMS),
/// for a recorder that hands over samples rather than a level.
pub fn db_of(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return -160.;
    }
    let mean = samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32;
    if mean <= 0. {
        -160.
    } else {
        (10. * mean.log10()).max(-160.)
    }
}

/// How often the apps read the recorder's level, so the meter moves at
/// the same speed everywhere.
pub const TICK_MS: u64 = 100;
/// Levels kept: the meter's width at most, newest last.
const KEPT: usize = 64;

/// The recording's meter: its recent levels, one a tick, as bars.
#[derive(Clone, Debug, Default)]
pub struct Meter {
    levels: VecDeque<f32>,
}

impl Meter {
    pub fn push(&mut self, level: f32) {
        if self.levels.len() == KEPT {
            self.levels.pop_front();
        }
        self.levels.push_back(level.clamp(0., 1.));
    }

    /// `n` bars, 0 to 1, newest at the right; quiet bars fill the left
    /// until there are enough levels.
    pub fn bars(&self, n: usize) -> Vec<f32> {
        let have = self.levels.len().min(n);
        let mut out = vec![0.; n - have];
        out.extend(self.levels.iter().skip(self.levels.len() - have));
        out
    }
}

/// Where a recording is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Recording,
    /// Stopped: to play, delete or send.
    Review,
}

/// A voice message being recorded, then reviewed. The app's recorder
/// reports to it; it says when to stop and what the person sees.
#[derive(Clone, Debug)]
pub struct Draft {
    pub path: PathBuf,
    pub step: Step,
    /// How long it is so far (recording) or in all (review).
    pub ms: u64,
    meter: Meter,
}

/// How a recording ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stopped {
    /// To review.
    Kept,
    /// Too short to send ([`TOO_SHORT`]): its file is to be deleted.
    TooShort,
}

impl Draft {
    pub fn new(path: PathBuf) -> Self {
        Draft { path, step: Step::Recording, ms: 0, meter: Meter::default() }
    }

    /// A tick while recording: the recorder's time and level (dB). True
    /// once it must stop: it has reached [`MAX_MS`].
    pub fn tick(&mut self, ms: u64, db: f32) -> bool {
        if self.step != Step::Recording {
            return false;
        }
        self.ms = ms.min(MAX_MS);
        self.meter.push(level(db));
        ms >= MAX_MS
    }

    /// The recorder stopped after `ms`, its file whole.
    pub fn stopped(&mut self, ms: u64) -> Stopped {
        self.ms = ms.min(MAX_MS);
        if ms < MIN_MS {
            return Stopped::TooShort;
        }
        self.step = Step::Review;
        Stopped::Kept
    }

    /// The timer: whole seconds counted up while recording ("0:07"), the
    /// length in review, or how far it's played ("0:03 / 0:07").
    pub fn clock(&self, played: Option<u64>) -> String {
        match (self.step, played) {
            (Step::Recording, _) => crate::fmt::clock(self.ms / 1000 * 1000),
            (Step::Review, None) => crate::fmt::clock(self.ms),
            (Step::Review, Some(at)) => format!("{} / {}", crate::fmt::clock(at.min(self.ms)), crate::fmt::clock(self.ms)),
        }
    }

    /// The meter's bars ([`Meter::bars`]).
    pub fn bars(&self, n: usize) -> Vec<f32> {
        self.meter.bars(n)
    }
}

/// Delete a recording's file and the folder [`new_path`] made for it.
pub fn remove(path: &Path) {
    let _ = std::fs::remove_file(path);
    if let Some(dir) = path.parent().filter(|d| d.file_name().is_some_and(|n| n.to_string_lossy().starts_with("voice-"))) {
        let _ = std::fs::remove_dir(dir);
    }
}

/// Remove the empty folders sent recordings leave under `dir`: once a
/// voice message is queued, its file is the outbox's (moved into the data
/// folder, or removed once sent). Only those a minute old: `dir` is the
/// temporary folder's, which another copy of the app (the demo beside a
/// real account, tests at once) shares, and its recording's folder is
/// empty the moment before the recorder makes its file.
pub fn sweep(dir: &Path) {
    sweep_older(dir, SWEEP_AFTER);
}

/// How old an empty recording's folder is before [`sweep`] takes it.
pub const SWEEP_AFTER: std::time::Duration = std::time::Duration::from_secs(60);

/// [`sweep`], for folders at least `age` old.
pub fn sweep_older(dir: &Path, age: std::time::Duration) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let old = e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|d| d >= age));
        if old && e.file_name().to_string_lossy().starts_with("voice-") {
            // Fails unless it's empty: a recording still waiting stays.
            let _ = std::fs::remove_dir(e.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paste::Thread;

    fn chat(kind: &str) -> Chat {
        Chat { kind: kind.into(), can_send: true, age_gate: false }
    }

    #[test]
    fn the_format_is_the_phones() {
        // mobile/app: Voice.kt and AppDelegate.swift record this, and
        // guild-presage sends `.m4a` as audio/aac with the voice flag.
        assert_eq!(FILE_NAME, "voice-message.m4a");
        assert_eq!(CONTENT_TYPE, "audio/aac");
        assert_eq!((SAMPLE_RATE, CHANNELS, BIT_RATE), (44_100, 1, 64_000));
        assert_eq!(FORMAT_AAC, 0x6161_6320, "kAudioFormatMPEG4AAC");
        // An hour fits in one attachment.
        assert!(MAX_MS / 1000 * u64::from(BIT_RATE) / 8 < 100 * 1024 * 1024);
    }

    #[test]
    fn records_where_files_may_wait_and_alone() {
        assert_eq!(refusal(None, Composer::Chat, 0), Some("Open a chat to send files."));
        assert_eq!(refusal(Some(&chat("text")), Composer::Chat, 0), None);
        assert_eq!(refusal(Some(&chat("dm")), Composer::Chat, 0), None);
        assert_eq!(refusal(Some(&chat("text")), Composer::Chat, 1), Some(ALONE));
        let no = Chat { can_send: false, ..chat("text") };
        assert_eq!(refusal(Some(&no), Composer::Chat, 0), Some("You don't have permission to send files here."));
        assert_eq!(refusal(Some(&chat("forum")), Composer::Chat, 0), Some("Files go in a post here: start one with New Post."));
        let open = Thread { archived: false, sending: false };
        assert_eq!(refusal(Some(&chat("forum")), Composer::Thread(Some(open)), 0), None);
        assert_eq!(refusal(Some(&chat("text")), Composer::Thread(Some(Thread { archived: true, ..open })), 0), Some("This thread is archived."));
        // Where files can't wait at all, that's the reason, not the files.
        assert_eq!(refusal(Some(&no), Composer::Chat, 2), Some("You don't have permission to send files here."));
    }

    #[test]
    fn each_recording_gets_its_own_folder_and_the_name() {
        let dir = Path::new("/tmp/x");
        let (a, b) = (new_path(dir, FILE_NAME), new_path(dir, FILE_NAME));
        assert_ne!(a, b);
        for p in [&a, &b] {
            assert_eq!(p.file_name().unwrap(), FILE_NAME);
            assert!(p.parent().unwrap().file_name().unwrap().to_string_lossy().starts_with("voice-"));
            assert_eq!(p.parent().unwrap().parent().unwrap(), dir);
        }
        // Another process's first recording, in the same millisecond, is
        // not ours: the folder names the process.
        let folder = a.parent().unwrap().file_name().unwrap().to_string_lossy().into_owned();
        assert!(folder.contains(&format!("-{}-", std::process::id())), "{folder}");
    }

    #[test]
    fn remove_and_sweep_leave_only_whats_waiting() {
        let dir = std::env::temp_dir().join(format!("sg-voice-note-{}-{}", std::process::id(), crate::ids::now_ms()));
        let (kept, gone, sent) = (new_path(&dir, FILE_NAME), new_path(&dir, FILE_NAME), new_path(&dir, FILE_NAME));
        for p in [&kept, &gone, &sent] {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, b"aac").unwrap();
        }
        remove(&gone);
        assert!(!gone.parent().unwrap().exists());
        // The outbox took this one's file.
        std::fs::remove_file(&sent).unwrap();
        // Just emptied: another copy of the app may be about to record there.
        sweep(&dir);
        assert!(sent.parent().unwrap().exists());
        sweep_older(&dir, std::time::Duration::ZERO);
        assert!(!sent.parent().unwrap().exists());
        assert!(kept.exists());
        // Never anything but its own folder.
        remove(Path::new("/nonexistent/elsewhere/voice-message.m4a"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_meter() {
        assert_eq!(level(0.), 1.);
        assert_eq!(level(-50.), 0.);
        assert_eq!(level(-160.), 0.);
        assert_eq!(level(-25.), 0.5);
        assert_eq!(level(f32::NEG_INFINITY), 0.);
        assert_eq!(level(f32::NAN), 0.);
        assert_eq!(level(6.), 1.);
        assert_eq!(db_of(&[]), -160.);
        assert_eq!(db_of(&[0.; 8]), -160.);
        assert!((db_of(&[1., -1., 1., -1.]) - 0.).abs() < 1e-4);
        assert!((db_of(&[0.1; 4]) + 20.).abs() < 1e-3);
        let mut m = Meter::default();
        assert_eq!(m.bars(3), [0., 0., 0.]);
        m.push(0.5);
        m.push(2.);
        assert_eq!(m.bars(3), [0., 0.5, 1.], "newest at the right, clamped");
        for _ in 0..100 {
            m.push(0.25);
        }
        assert_eq!(m.bars(2), [0.25, 0.25]);
        assert_eq!(m.bars(200).len(), 200);
    }

    #[test]
    fn a_draft_from_recording_to_review() {
        let mut d = Draft::new(PathBuf::from("/tmp/voice-1-0/voice-message.m4a"));
        assert_eq!((d.step, d.clock(None)), (Step::Recording, "0:00".to_string()));
        assert!(!d.tick(7_900, -20.));
        // Recording counts whole seconds up, as a stopwatch does.
        assert_eq!(d.clock(None), "0:07");
        assert_eq!(d.bars(2), [0., 0.6]);
        assert_eq!(d.stopped(7_900), Stopped::Kept);
        assert_eq!((d.step, d.clock(None)), (Step::Review, "0:08".to_string()));
        assert_eq!(d.clock(Some(3_000)), "0:03 / 0:08");
        assert_eq!(d.clock(Some(99_000)), "0:08 / 0:08");
        // Ticks after it stopped change nothing.
        assert!(!d.tick(9_000, 0.));
        assert_eq!(d.ms, 7_900);
    }

    #[test]
    fn too_short_and_the_limit() {
        let mut d = Draft::new(PathBuf::from("v.m4a"));
        assert_eq!(d.stopped(MIN_MS - 1), Stopped::TooShort);
        assert_eq!(d.step, Step::Recording);
        let mut d = Draft::new(PathBuf::from("v.m4a"));
        assert_eq!(d.stopped(MIN_MS), Stopped::Kept);
        let mut d = Draft::new(PathBuf::from("v.m4a"));
        assert!(!d.tick(MAX_MS - 1, -30.));
        assert!(d.tick(MAX_MS, -30.));
        assert_eq!(d.clock(None), "1:00:00");
        assert_eq!(d.stopped(MAX_MS + 250), Stopped::Kept);
        assert_eq!(d.ms, MAX_MS, "never longer than the limit says");
    }

    #[test]
    fn words() {
        assert!(mic_off(System::Mac).contains("System Settings › Privacy & Security › Microphone"));
        assert_eq!(mic_off(System::Phone), "Microphone access is off. Turn it on in Settings to record.");
        assert!(mic_off(System::Windows).contains("Settings › Privacy & security › Microphone"));
        assert!(mic_off(System::Windows).contains("Let desktop apps access your microphone"));
        assert!(mic_off(System::Linux).ends_with("then try again."));
        assert!(mic_busy(System::Linux).contains("pipewire-alsa"));
        for s in [mic_off(System::Mac), mic_off(System::Windows), mic_off(System::Linux), NO_MIC, mic_busy(System::Linux), mic_busy(System::Windows)] {
            assert!(s.ends_with("then try again."), "{s}");
        }
        assert_eq!(record_failed("The device is busy."), "Couldn't record a voice message: The device is busy.");
        assert_eq!(record_failed(" "), "Couldn't record a voice message.");
        for s in [TOO_SHORT, AT_LIMIT, ALONE] {
            assert!(s.ends_with('.'), "{s}");
        }
    }
}
