//! The microphone on Linux and Windows for voice messages (see DESIGN.md,
//! Recording voice messages): cpal, which records ALSA's default device on
//! Linux (PipeWire and PulseAudio serve it through their ALSA plugins) and
//! the default device through WASAPI on Windows. What it hears goes to
//! core's encoder on a thread of its own (guild_core::voice_m4a), so the
//! file is the phone's: AAC in an .m4a, 44.1 kHz mono at 64 kbit/s, mixed
//! and resampled from whatever the device gives.
//!
//! Windows keeps the microphone's permission in Settings › Privacy &
//! security › Microphone; a desktop app can't ask for it, only find it off
//! (the switches' registry values, or WASAPI's "access denied") and say
//! where to turn it on, in core's words. Linux has no such switch for an
//! app that isn't sandboxed.

use super::mic::{Access, Mic, StartError};
use crate::windows_privacy;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use guild_core::voice_m4a::Encoder;
use guild_core::voice_note as vn;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

/// What the microphone hears, interleaved; None when it's over.
type Block = Option<Vec<f32>>;

/// The microphone, into an .m4a.
#[derive(Default)]
pub struct Recorder {
    live: Option<Live>,
}

struct Live {
    stream: cpal::Stream,
    path: PathBuf,
    /// For the end: the stream's callback holds a sender too, but may be
    /// dropped later than the stream.
    tx: Sender<Block>,
    heard: Arc<Heard>,
    encoding: JoinHandle<Result<Encoder, String>>,
}

/// What the encoder's thread has heard, for the meter and the timer.
#[derive(Default)]
struct Heard {
    ms: AtomicU64,
    /// Sum of squares and samples since the meter last read.
    level: Mutex<(f64, u64)>,
}

impl Heard {
    fn add(&self, block: &[f32]) {
        let mut level = self.level.lock().unwrap_or_else(|e| e.into_inner());
        level.0 += block.iter().map(|s| f64::from(*s) * f64::from(*s)).sum::<f64>();
        level.1 += block.len() as u64;
    }

    /// How loud it's been since the last reading (dB below full scale, as
    /// the Mac's recorder reports it), and start over.
    fn level(&self) -> f32 {
        let (sum, n) = std::mem::take(&mut *self.level.lock().unwrap_or_else(|e| e.into_inner()));
        if n == 0 || sum <= 0. {
            -160.
        } else {
            (10. * (sum / n as f64).log10()).max(-160.) as f32
        }
    }
}

/// The encoder's thread: what the microphone hears (`channels`
/// interleaved) into core's encoder, until the end (None, or every sender
/// gone). It gives the encoder back, for the file.
fn encoder_thread(mut enc: Encoder, channels: usize, rx: Receiver<Block>, heard: Arc<Heard>) -> std::io::Result<JoinHandle<Result<Encoder, String>>> {
    std::thread::Builder::new().name("voice-message".into()).spawn(move || {
        while let Ok(Some(block)) = rx.recv() {
            heard.add(&block);
            enc.push_interleaved(&block, channels)?;
            heard.ms.store(enc.ms(), Ordering::Relaxed);
        }
        Ok(enc)
    })
}

impl Live {
    /// Stop the microphone and wait for the encoder to take what it heard.
    fn end(self) -> (PathBuf, Result<Encoder, String>) {
        drop(self.stream);
        let _ = self.tx.send(None);
        // Not translated: as the recorder's own reasons, in the system's words.
        let enc = self.encoding.join().unwrap_or_else(|_| Err("the encoder stopped".into()));
        (self.path, enc)
    }
}

impl Mic for Recorder {
    fn access(&self) -> Access {
        if cfg!(windows) && windows_privacy::off("microphone") {
            Access::Denied
        } else {
            Access::Granted
        }
    }

    /// Nothing to ask: Windows has no prompt for desktop apps, Linux no
    /// permission.
    fn ask(&self, done: Box<dyn FnOnce(bool) + Send>) {
        done(!matches!(self.access(), Access::Denied))
    }

    fn start(&mut self, path: &Path) -> Result<(), StartError> {
        self.cancel();
        let device = cpal::default_host().default_input_device().ok_or(StartError::Said(vn::NO_MIC.text()))?;
        let config = pick(&device).map_err(refused)?;
        let channels = usize::from(config.channels()).max(1);
        let enc = Encoder::new(config.sample_rate())?;
        // Its file from the start, as the Mac's recorder makes it: an empty
        // folder is a sent one's, for the sweep (voice_note::sweep).
        std::fs::write(path, b"").map_err(|e| e.to_string())?;
        let (tx, rx) = mpsc::channel::<Block>();
        let stream = match open(&device, &config, tx.clone()) {
            Ok(s) => s,
            Err(e) => {
                let _ = std::fs::remove_file(path);
                return Err(refused(e));
            }
        };
        let heard = Arc::new(Heard::default());
        let encoding = match encoder_thread(enc, channels, rx, heard.clone()) {
            Ok(t) => t,
            Err(e) => {
                let _ = std::fs::remove_file(path);
                return Err(StartError::Failed(e.to_string()));
            }
        };
        let live = Live { stream, path: path.to_path_buf(), tx, heard, encoding };
        if let Err(e) = live.stream.play() {
            let (path, _) = live.end();
            let _ = std::fs::remove_file(path);
            return Err(refused(e));
        }
        self.live = Some(live);
        Ok(())
    }

    fn sample(&mut self) -> (u64, f32) {
        let Some(live) = &self.live else { return (0, -160.) };
        (live.heard.ms.load(Ordering::Relaxed), live.heard.level())
    }

    fn stop(&mut self) -> Result<u64, String> {
        // Not translated: for us: nobody can stop what isn't there.
        let live = self.live.take().ok_or("not recording")?;
        let (path, enc) = live.end();
        enc?.finish(&path)
    }

    fn cancel(&mut self) {
        if let Some(live) = self.live.take() {
            let (path, _) = live.end();
            let _ = std::fs::remove_file(path);
        }
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// Core's rate in one channel if the device takes it (ALSA's default
/// device converts), else the device's own format (WASAPI's shared one,
/// often 48 kHz stereo), which core's encoder mixes and resamples.
fn pick(device: &cpal::Device) -> Result<cpal::SupportedStreamConfig, cpal::Error> {
    use cpal::SampleFormat::{F32, I16};
    let exact = device.supported_input_configs().ok().and_then(|ranges| {
        ranges
            .filter(|r| r.channels() == 1 && matches!(r.sample_format(), F32 | I16))
            .filter(|r| (r.min_sample_rate()..=r.max_sample_rate()).contains(&vn::SAMPLE_RATE))
            .max_by_key(|r| r.sample_format() == F32)
    });
    match exact {
        Some(r) => Ok(r.with_sample_rate(vn::SAMPLE_RATE)),
        None => device.default_input_config(),
    }
}

/// The input stream, its samples as floats to the encoder's thread.
fn open(device: &cpal::Device, config: &cpal::SupportedStreamConfig, tx: Sender<Block>) -> Result<cpal::Stream, cpal::Error> {
    use cpal::SampleFormat as F;
    let c = config.config();
    match config.sample_format() {
        F::F32 => stream::<f32>(device, c, tx),
        F::I16 => stream::<i16>(device, c, tx),
        F::I32 => stream::<i32>(device, c, tx),
        F::I24 => stream::<cpal::I24>(device, c, tx),
        F::U16 => stream::<u16>(device, c, tx),
        F::U8 => stream::<u8>(device, c, tx),
        F::I8 => stream::<i8>(device, c, tx),
        F::F64 => stream::<f64>(device, c, tx),
        // Not translated: as cpal's own reasons.
        other => Err(cpal::Error::with_message(cpal::ErrorKind::UnsupportedConfig, format!("the microphone's samples ({other:?}) aren't a kind sigcord reads"))),
    }
}

fn stream<T>(device: &cpal::Device, config: cpal::StreamConfig, tx: Sender<Block>) -> Result<cpal::Stream, cpal::Error>
where
    T: cpal::SizedSample,
    f32: cpal::FromSample<T>,
{
    // The audio thread only converts and hands over; encoding waits for
    // the encoder's thread, so a slow moment there never drops sound.
    let data = move |samples: &[T], _: &cpal::InputCallbackInfo| {
        let _ = tx.send(Some(samples.iter().map(|s| <f32 as cpal::FromSample<T>>::from_sample_(*s)).collect()));
    };
    let error = |e: cpal::Error| tracing::warn!("microphone: {e}");
    device.build_input_stream::<T, _, _>(config, data, error, None)
}

/// What the person is told when the microphone won't open: core's words
/// for access off, no microphone and a busy one; the system's otherwise.
fn refused(e: cpal::Error) -> StartError {
    let text = e.to_string();
    match e.kind() {
        cpal::ErrorKind::PermissionDenied => StartError::Denied,
        // WASAPI's E_ACCESSDENIED (0x80070005), which cpal passes on
        // unclassified: the privacy switch is off.
        _ if text.contains("0x80070005") || text.contains("-2147024891") => StartError::Denied,
        cpal::ErrorKind::DeviceNotAvailable => StartError::Said(vn::NO_MIC.text()),
        cpal::ErrorKind::DeviceBusy => StartError::Said(vn::mic_busy(super::system())),
        _ => StartError::Failed(text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the person is told for each way the microphone refuses.
    #[test]
    fn refusals_in_cores_words() {
        let e = |k: cpal::ErrorKind, m: &str| cpal::Error::with_message(k, m.to_string());
        assert_eq!(refused(cpal::ErrorKind::PermissionDenied.into()), StartError::Denied);
        assert_eq!(refused(e(cpal::ErrorKind::BackendError, "Access is denied. (0x80070005)")), StartError::Denied);
        assert_eq!(refused(e(cpal::ErrorKind::BackendError, "Access is denied. (os error -2147024891)")), StartError::Denied);
        assert_eq!(refused(cpal::ErrorKind::DeviceNotAvailable.into()), StartError::Said(vn::NO_MIC.text()));
        assert_eq!(refused(cpal::ErrorKind::DeviceBusy.into()), StartError::Said(vn::mic_busy(super::super::system())));
        assert_eq!(refused(e(cpal::ErrorKind::BackendError, "snd_pcm_open failed")), StartError::Failed("snd_pcm_open failed".into()));
        if cfg!(windows) {
            assert!(vn::mic_busy(super::super::system()).contains("another app"));
        } else {
            assert!(vn::mic_busy(super::super::system()).contains("pipewire-alsa"));
        }
    }

    /// What the microphone hands over (here made up: 48 kHz stereo, 10 ms
    /// at a time, as WASAPI's shared devices do) becomes the phone's file:
    /// the timer counts what was heard, the meter its level, and the file
    /// is as long. No test opens the microphone.
    #[test]
    fn what_it_hears_becomes_the_phones_file() {
        let dir = std::env::temp_dir().join(format!("sg-voice-device-{}-{}", std::process::id(), guild_core::ids::now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(vn::FILE_NAME);
        let heard = Arc::new(Heard::default());
        let (tx, rx) = mpsc::channel::<Block>();
        let t = encoder_thread(Encoder::new(48_000).unwrap(), 2, rx, heard.clone()).unwrap();
        assert_eq!(heard.level(), -160., "silent before anything's heard");
        let tone = |i: usize| (std::f32::consts::TAU * 440. * i as f32 / 48_000.).sin() * 0.5;
        for b in 0..120 {
            tx.send(Some((0..480).flat_map(|i| [tone(b * 480 + i); 2]).collect())).unwrap();
        }
        let start = std::time::Instant::now();
        while heard.ms.load(Ordering::Relaxed) < 1_200 {
            assert!(start.elapsed() < std::time::Duration::from_secs(20), "the encoder keeps up");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        // A sine at half scale: its level is -9 dB.
        let db = heard.level();
        assert!((db + 9.).abs() < 0.5, "{db}");
        tx.send(None).unwrap();
        let enc = t.join().unwrap().unwrap();
        assert_eq!(enc.finish(&path).unwrap(), 1_200);
        let (rate, samples) = guild_core::voice_m4a::decode(&path).unwrap();
        assert_eq!((rate, samples.len()), (44_100, 52_920));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Idle, the recorder has nothing to say and nothing to stop.
    #[test]
    fn idle_it_does_nothing() {
        let mut r = Recorder::default();
        assert_eq!(r.sample(), (0, -160.));
        assert!(r.stop().is_err());
        r.cancel();
    }

    /// A machine without Windows' switches set reads as allowed; no test
    /// opens the microphone.
    #[test]
    fn privacy_switches_read_without_the_microphone() {
        let off = windows_privacy::off("microphone");
        if !cfg!(windows) {
            assert!(!off);
        }
        let r = Recorder::default();
        assert_eq!(r.access(), if off { Access::Denied } else { Access::Granted });
    }
}
