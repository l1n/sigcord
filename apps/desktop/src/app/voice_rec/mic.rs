//! What records a voice message (see DESIGN.md, Recording voice messages):
//! the microphone (mac.rs on a Mac, device.rs on Linux and Windows), or a
//! made-up one that never opens it, for the demo, the screenshots and the
//! tests, as the demo's calls make their pictures up and never open the
//! camera.

use guild_core::voice_note as vn;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Which recorder the app uses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MicKind {
    /// A hummed tune, never the microphone: the demo, screenshots, tests.
    #[default]
    MadeUp,
    /// The microphone: a real account.
    Real,
}

/// Whether the app may record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Access {
    Granted,
    /// Not asked yet: the system asks the person.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Ask,
    Denied,
}

/// Why recording didn't start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartError {
    /// The system has the microphone off for sigcord: core's words say
    /// where to turn it on.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    Denied,
    /// Core's words, said as they are (no microphone, a busy one).
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    Said(&'static str),
    /// The system's reason.
    Failed(String),
}

impl From<String> for StartError {
    fn from(why: String) -> Self {
        StartError::Failed(why)
    }
}

impl From<&str> for StartError {
    fn from(why: &str) -> Self {
        StartError::Failed(why.into())
    }
}

/// A recorder. One recording at a time; the app keeps it on the main thread.
pub trait Mic {
    fn access(&self) -> Access;
    /// Ask the system for the microphone (it asks the person once);
    /// `done` may hear on another thread.
    fn ask(&self, done: Box<dyn FnOnce(bool) + Send>);
    /// Start recording into `path` (its folder made already).
    fn start(&mut self, path: &Path) -> Result<(), StartError>;
    /// How long it has recorded, and how loud it is now (dB below full
    /// scale).
    fn sample(&mut self) -> (u64, f32);
    /// Stop: the file is whole. How long it is.
    fn stop(&mut self) -> Result<u64, String>;
    /// Stop and delete what it wrote.
    fn cancel(&mut self);
    /// The made-up one only: as if `ms` more had been recorded, so the
    /// screenshots and tests needn't wait (no-op for the real one).
    fn skip(&mut self, _ms: u64) {}
}

pub fn make(kind: MicKind) -> Box<dyn Mic> {
    match kind {
        MicKind::MadeUp => Box::new(MadeUp::default()),
        MicKind::Real => real(),
    }
}

#[cfg(target_os = "macos")]
fn real() -> Box<dyn Mic> {
    Box::new(super::mac::Recorder::default())
}

/// A browser: not yet, in core's words.
#[cfg(target_arch = "wasm32")]
fn real() -> Box<dyn Mic> {
    Box::new(NoMic)
}

#[cfg(target_arch = "wasm32")]
struct NoMic;

#[cfg(target_arch = "wasm32")]
impl Mic for NoMic {
    fn access(&self) -> Access {
        Access::Granted
    }
    fn ask(&self, done: Box<dyn FnOnce(bool) + Send>) {
        done(true)
    }
    fn start(&mut self, _: &Path) -> Result<(), StartError> {
        use guild_core::desktop_os::{DesktopOs, Feature};
        Err(StartError::Failed(DesktopOs::Web.missing(Feature::VoiceRecording).unwrap_or_default()))
    }
    fn sample(&mut self) -> (u64, f32) {
        (0, vn::db_of(&[]))
    }
    fn stop(&mut self) -> Result<u64, String> {
        // Not translated: for us.
        Err("not recording".into())
    }
    fn cancel(&mut self) {}
}

/// Linux and Windows: cpal, into core's encoder (device.rs).
#[cfg(not(any(target_os = "macos", target_arch = "wasm32")))]
fn real() -> Box<dyn Mic> {
    Box::new(super::device::Recorder::default())
}

/// The demo's recorder: a hummed tune, the time from the clock. Its file
/// is AAC in an .m4a, made as the microphone's is (on a Mac by the same
/// encoder settings, mac.rs; elsewhere by core's encoder, voice_m4a), so
/// what the demo sends is what a real one is.
#[derive(Default)]
pub struct MadeUp {
    path: Option<PathBuf>,
    started: Option<Instant>,
    skipped: u64,
}

impl MadeUp {
    fn ms(&self) -> u64 {
        self.started.map_or(0, |s| s.elapsed().as_millis() as u64) + self.skipped
    }
}

impl Mic for MadeUp {
    fn access(&self) -> Access {
        Access::Granted
    }
    fn ask(&self, done: Box<dyn FnOnce(bool) + Send>) {
        done(true)
    }
    fn start(&mut self, path: &Path) -> Result<(), StartError> {
        // Its file from the start, as AVAudioRecorder's: an empty folder
        // is a sent one's, for the sweep (voice_note::sweep).
        std::fs::write(path, b"").map_err(|e| e.to_string())?;
        (self.path, self.started, self.skipped) = (Some(path.to_path_buf()), Some(Instant::now()), 0);
        Ok(())
    }
    fn sample(&mut self) -> (u64, f32) {
        let ms = self.ms();
        // A tick's worth of the tune, a sample in every 4.
        let t0 = ms.saturating_sub(vn::TICK_MS) as f32 / 1000.;
        let n = (vn::SAMPLE_RATE as u64 * vn::TICK_MS / 1000 / 4) as usize;
        let window: Vec<f32> = (0..n).map(|i| hum(t0 + (i * 4) as f32 / vn::SAMPLE_RATE as f32)).collect();
        (ms, vn::db_of(&window))
    }
    fn stop(&mut self) -> Result<u64, String> {
        let ms = self.ms().min(vn::MAX_MS);
        self.started = None;
        // Not translated: for us.
        let path = self.path.take().ok_or("not recording")?;
        let frames = (ms * vn::SAMPLE_RATE as u64 / 1000) as usize;
        let fill = |from: usize, out: &mut [f32]| {
            for (i, s) in out.iter_mut().enumerate() {
                *s = hum((from + i) as f32 / vn::SAMPLE_RATE as f32);
            }
        };
        #[cfg(target_os = "macos")]
        super::mac::write_m4a(&path, frames, fill)?;
        #[cfg(not(target_os = "macos"))]
        guild_core::voice_m4a::write(&path, frames, fill)?;
        Ok(ms)
    }
    fn cancel(&mut self) {
        if let Some(p) = self.path.take() {
            let _ = std::fs::remove_file(p);
        }
        self.started = None;
    }
    fn skip(&mut self, ms: u64) {
        self.skipped += ms;
    }
}

/// The made-up voice at `t` seconds, -1 to 1: a hummed line in syllables,
/// three a second with short gaps, and a breath every few seconds, so the
/// meter moves as it would for speech.
pub fn hum(t: f32) -> f32 {
    use std::f32::consts::TAU;
    let s = (TAU * 3. * t).sin().max(0.);
    let syllable = s * s;
    let breath = if t % 2.6 > 2.2 { 0.08 } else { 1. };
    let fade_in = (t * 8.).min(1.);
    let phase = TAU * 165. * t + 2. * (TAU * 0.6 * t).sin();
    let voice = phase.sin() + 0.5 * (2. * phase).sin() + 0.25 * (3. * phase).sin();
    0.32 * syllable * breath * fade_in * voice
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hum_sounds_like_speech_to_the_meter() {
        assert!((0..44_100 * 5).map(|i| hum(i as f32 / 44_100.)).all(|s| (-1. ..=1.).contains(&s)));
        // Loud in a syllable, quiet between phrases.
        let at = |t: f32| vn::db_of(&(0..400).map(|i| hum(t + i as f32 / 44_100.)).collect::<Vec<_>>());
        assert!(at(0.08) > -25., "{}", at(0.08));
        assert!(at(2.4) < at(0.08) - 15., "{} {}", at(2.4), at(0.08));
        // Its meter moves.
        let dir = std::env::temp_dir().join(format!("sg-voice-hum-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut m = MadeUp::default();
        m.start(&dir.join("voice-message.m4a")).unwrap();
        let levels: Vec<f32> = (0..10)
            .map(|_| {
                m.skip(vn::TICK_MS);
                vn::level(m.sample().1)
            })
            .collect();
        assert!(levels.iter().any(|l| *l > 0.5) && levels.iter().any(|l| *l < 0.4), "{levels:?}");
        m.cancel();
        assert!(!dir.join("voice-message.m4a").exists(), "cancel leaves nothing");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_demo_never_asks_for_the_microphone() {
        let m = make(MicKind::MadeUp);
        assert_eq!(m.access(), Access::Granted);
        let (tx, rx) = std::sync::mpsc::channel();
        m.ask(Box::new(move |ok| tx.send(ok).unwrap()));
        assert!(rx.recv().unwrap());
    }
}
