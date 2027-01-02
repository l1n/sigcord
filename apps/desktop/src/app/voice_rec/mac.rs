//! The Mac's microphone for voice messages (AVFoundation): AVAudioRecorder
//! with the iPhone's settings (mobile/app/ios/Runner/AppDelegate.swift),
//! core's numbers, so a recording from the Mac is the phone's: AAC in an
//! .m4a. The permission is the one calls use (the bundle's
//! NSMicrophoneUsageDescription, apps/desktop/bundle.sh). The made-up
//! recorder's file goes through the same encoder settings (AVAudioFile), so
//! the demo's voice messages are real AAC too.

use super::mic::{Access, Mic, StartError};
use guild_core::tr;
use guild_core::voice_note as vn;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2::AllocAnyThread;
use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};
use objc2_avf_audio::{AVAudioFile, AVAudioPCMBuffer, AVAudioRecorder, AVEncoderBitRateKey, AVFormatIDKey, AVNumberOfChannelsKey, AVSampleRateKey};
use objc2_foundation::{NSDictionary, NSNumber, NSString, NSURL};
use std::path::Path;
use std::sync::Mutex;

fn url(path: &Path) -> Retained<NSURL> {
    NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()))
}

/// Core's format as AVFoundation takes it: AAC, 44.1 kHz, mono, 64 kbit/s
/// (the file type, MPEG-4, comes from the `.m4a`).
fn settings() -> Result<Retained<NSDictionary<NSString, AnyObject>>, String> {
    // SAFETY: framework constants, read only.
    let keys = unsafe { [AVFormatIDKey, AVSampleRateKey, AVNumberOfChannelsKey, AVEncoderBitRateKey] };
    // Not translated: for us.
    let keys: Vec<&NSString> = keys.into_iter().collect::<Option<_>>().ok_or("AVFoundation has no recorder settings")?;
    let values = [NSNumber::new_u32(vn::FORMAT_AAC), NSNumber::new_f64(f64::from(vn::SAMPLE_RATE)), NSNumber::new_u32(vn::CHANNELS), NSNumber::new_u32(vn::BIT_RATE)];
    let values: Vec<&AnyObject> = values.iter().map(|v| &**v as &AnyObject).collect();
    Ok(NSDictionary::from_slices(&keys, &values))
}

fn microphone_access() -> Access {
    // SAFETY: a framework constant, and a class method that only reads.
    let status = unsafe {
        let Some(audio) = AVMediaTypeAudio else { return Access::Denied };
        AVCaptureDevice::authorizationStatusForMediaType(audio)
    };
    if status == AVAuthorizationStatus::Authorized {
        Access::Granted
    } else if status == AVAuthorizationStatus::NotDetermined {
        Access::Ask
    } else {
        Access::Denied
    }
}

fn ask_microphone(done: Box<dyn FnOnce(bool) + Send>) {
    // SAFETY: a framework constant.
    let Some(audio) = (unsafe { AVMediaTypeAudio }) else { return done(false) };
    let done = Mutex::new(Some(done));
    let block = block2::RcBlock::new(move |ok: Bool| {
        if let Some(d) = done.lock().unwrap().take() {
            d(ok.as_bool())
        }
    });
    // SAFETY: the block lives as long as AVFoundation keeps it (it copies it).
    unsafe { AVCaptureDevice::requestAccessForMediaType_completionHandler(audio, &block) };
}

/// The microphone, into an .m4a.
#[derive(Default)]
pub struct Recorder {
    rec: Option<Retained<AVAudioRecorder>>,
}

impl Mic for Recorder {
    fn access(&self) -> Access {
        microphone_access()
    }

    fn ask(&self, done: Box<dyn FnOnce(bool) + Send>) {
        ask_microphone(done)
    }

    fn start(&mut self, path: &Path) -> Result<(), StartError> {
        self.cancel();
        let settings = settings()?;
        // SAFETY: a file URL and a settings dictionary of the types
        // AVAudioRecorder documents; it's used from this thread only.
        unsafe {
            let rec = AVAudioRecorder::initWithURL_settings_error(AVAudioRecorder::alloc(), &url(path), &settings).map_err(|e| e.localizedDescription().to_string())?;
            rec.setMeteringEnabled(true);
            if !rec.prepareToRecord() || !rec.record() {
                let _ = std::fs::remove_file(path);
                return Err(tr!("the microphone didn't start", in "why, after: Couldn't record a voice message").into());
            }
            self.rec = Some(rec);
        }
        Ok(())
    }

    fn sample(&mut self) -> (u64, f32) {
        let Some(rec) = &self.rec else { return (0, -160.) };
        // SAFETY: a recorder we made, on the thread that made it.
        unsafe {
            rec.updateMeters();
            ((rec.currentTime() * 1000.) as u64, rec.averagePowerForChannel(0))
        }
    }

    fn stop(&mut self) -> Result<u64, String> {
        // Not translated: for us: nobody can stop what isn't there.
        let rec = self.rec.take().ok_or("not recording")?;
        // SAFETY: as above. Its time reads 0 once stopped, so before.
        let (ms, path) = unsafe {
            let ms = (rec.currentTime() * 1000.) as u64;
            rec.stop();
            (ms, rec.url().path().map(|p| p.to_string()))
        };
        match path.and_then(|p| std::fs::metadata(p).ok()) {
            Some(m) if m.len() > 0 => Ok(ms),
            _ => Err(tr!("nothing was recorded", in "why, after: Couldn't record a voice message").into()),
        }
    }

    fn cancel(&mut self) {
        if let Some(rec) = self.rec.take() {
            // SAFETY: as above.
            unsafe {
                rec.stop();
                rec.deleteRecording();
            }
        }
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// Encode `frames` samples into an .m4a at `path` with core's settings,
/// `fill` giving them (-1 to 1) a second at a time.
pub fn write_m4a(path: &Path, frames: usize, mut fill: impl FnMut(usize, &mut [f32])) -> Result<(), String> {
    let settings = settings()?;
    let chunk = vn::SAMPLE_RATE as usize;
    // SAFETY: AVAudioFile and AVAudioPCMBuffer as documented: the buffer
    // is in the file's processing format (mono float), each write fills at
    // most its capacity, and its one channel's memory is `capacity` floats.
    unsafe {
        let file = AVAudioFile::initForWriting_settings_error(AVAudioFile::alloc(), &url(path), &settings).map_err(|e| e.localizedDescription().to_string())?;
        let format = file.processingFormat();
        // Not translated: for the tests' sound.
        let buf = AVAudioPCMBuffer::initWithPCMFormat_frameCapacity(AVAudioPCMBuffer::alloc(), &format, chunk as u32).ok_or("no audio buffer")?;
        let channels = buf.floatChannelData();
        if channels.is_null() {
            // Not translated: for the tests' sound.
            return Err("not a float buffer".into());
        }
        let samples = std::slice::from_raw_parts_mut((*channels).as_ptr(), chunk);
        let mut at = 0;
        while at < frames {
            let n = (frames - at).min(chunk);
            fill(at, &mut samples[..n]);
            buf.setFrameLength(n as u32);
            file.writeFromBuffer_error(&buf).map_err(|e| e.localizedDescription().to_string())?;
            at += n;
        }
        // Dropping the file closes it (`close` is macOS 15's).
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The encoder's file is what the phone sends, by `afinfo` (no
    /// microphone: the samples are made up).
    #[test]
    fn writes_the_phones_aac() {
        let dir = std::env::temp_dir().join(format!("sg-voice-m4a-{}-{}", std::process::id(), guild_core::ids::now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join(vn::FILE_NAME);
        write_m4a(&p, 44_100 * 2 + 500, |from, out| out.iter_mut().enumerate().for_each(|(i, s)| *s = super::super::mic::hum((from + i) as f32 / 44_100.))).unwrap();
        let info = std::process::Command::new("afinfo").arg(&p).output().unwrap();
        let info = String::from_utf8_lossy(&info.stdout);
        assert!(info.contains("File type ID:   m4af"), "{info}");
        let flat = info.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(flat.contains("1 ch, 44100 Hz, aac"), "{info}");
        let secs: f32 = info.lines().find_map(|l| l.trim().strip_prefix("estimated duration:")).unwrap().trim().trim_end_matches("sec").trim().parse().unwrap();
        assert!((secs - 2.01).abs() < 0.1, "{secs}");
        // Compressed at most at 64 kbit/s (the encoder spends less on a
        // hum): 2 s is at most 16 KB of audio, not PCM's 176.
        let bytes: u64 = info.lines().find_map(|l| l.trim().strip_prefix("audio bytes:")).unwrap().trim().parse().unwrap();
        assert!((1_000..=16_500).contains(&bytes), "{info}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
