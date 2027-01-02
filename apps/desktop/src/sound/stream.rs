//! A video's sound out loud on Linux and Windows (player/soft.rs): core
//! decodes it and this asks for it as the output plays it, through cpal, as
//! voice messages are recorded: ALSA's default device on Linux (PipeWire
//! and PulseAudio serve it through their ALSA plugins) and WASAPI's on
//! Windows. The player programs sound.rs starts can't do it: a video needs
//! to know what's being heard now, to keep the picture with it, and to
//! seek, mute and stop at once.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use guild_core::video_play::SoundOut;
use std::any::Any;
use std::time::Duration;

/// Asked for this much at a time, about, where the device lets us say: a
/// short wait for Pause and Mute.
const PER_SECOND: u32 = 25;

/// Open the default output for `out`: its rate, and the stream, which plays
/// until it's dropped. None where there's no output, and in tests, which
/// play nothing out loud.
pub fn open(out: SoundOut) -> Option<(u32, Box<dyn Any>)> {
    if cfg!(test) {
        return None;
    }
    start(out).map_err(|e| tracing::warn!("no sound output for a video: {e}")).ok()
}

fn start(out: SoundOut) -> Result<(u32, Box<dyn Any>), cpal::Error> {
    let device = cpal::default_host().default_output_device().ok_or(cpal::ErrorKind::DeviceNotAvailable)?;
    let config = device.default_output_config()?;
    let rate = config.sample_rate();
    let mut wanted = config.config();
    if let cpal::SupportedBufferSize::Range { min, max } = *config.buffer_size() {
        wanted.buffer_size = cpal::BufferSize::Fixed((rate / PER_SECOND).clamp(min, max.max(min)));
    }
    let stream = match build(&device, wanted, config.sample_format(), out.clone()) {
        Ok(s) => s,
        // A size it won't have after all: its own.
        Err(_) => build(&device, config.config(), config.sample_format(), out)?,
    };
    stream.play()?;
    Ok((rate, Box::new(stream)))
}

fn build(device: &cpal::Device, config: cpal::StreamConfig, format: cpal::SampleFormat, out: SoundOut) -> Result<cpal::Stream, cpal::Error> {
    use cpal::SampleFormat as F;
    match format {
        F::F32 => stream::<f32>(device, config, out),
        F::I16 => stream::<i16>(device, config, out),
        F::I32 => stream::<i32>(device, config, out),
        F::I24 => stream::<cpal::I24>(device, config, out),
        F::U16 => stream::<u16>(device, config, out),
        F::U8 => stream::<u8>(device, config, out),
        F::F64 => stream::<f64>(device, config, out),
        // Not translated: for the log.
        other => Err(cpal::Error::with_message(cpal::ErrorKind::UnsupportedConfig, format!("the output takes {other:?}, which sigcord doesn't make"))),
    }
}

fn stream<T>(device: &cpal::Device, config: cpal::StreamConfig, out: SoundOut) -> Result<cpal::Stream, cpal::Error>
where
    T: cpal::SizedSample + cpal::FromSample<f32>,
{
    let channels = usize::from(config.channels);
    let mut floats = vec![];
    let data = move |samples: &mut [T], info: &cpal::OutputCallbackInfo| {
        let t = info.timestamp();
        let heard_in = t.playback.saturating_duration_since(t.callback).min(Duration::from_secs(1));
        floats.resize(samples.len(), 0f32);
        out.fill(&mut floats, channels, heard_in);
        samples.iter_mut().zip(&floats).for_each(|(s, f)| *s = T::from_sample_(*f));
    };
    let error = |e: cpal::Error| tracing::warn!("a video's sound output: {e}");
    device.build_output_stream::<T, _, _>(config, data, error, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use guild_core::video_play::{Opts, Player};
    use std::sync::{Arc, Mutex};

    /// The demo's silent video and nothing else opens no output; and the
    /// real output, where the machine has one, runs a paused video's clock
    /// for a moment (it's given only silence) and closes.
    #[test]
    fn the_output_opens_and_closes_in_silence() {
        let path = std::env::temp_dir().join(format!("sg-stream-{}.mp4", std::process::id()));
        std::fs::write(&path, include_bytes!("../../../../crates/guild-core/assets/test/colours.mp4")).unwrap();
        let opened = Arc::new(Mutex::new(None));
        let o = opened.clone();
        let p = Player::open(
            &path,
            Opts { muted: true, size: Some((32, 18)), ..Default::default() },
            Some(Box::new(move |out| {
                let got = start(out);
                *o.lock().unwrap() = Some(got.as_ref().map(|g| g.0).map_err(|e| e.to_string()));
                got.ok()
            })),
        );
        let start = std::time::Instant::now();
        while !p.status().ready {
            assert!(start.elapsed() < Duration::from_secs(60) && !p.status().failed, "never ready: {:?}", p.why());
            std::thread::sleep(Duration::from_millis(5));
        }
        let got = opened.lock().unwrap().clone().expect("it asked for an output");
        match &got {
            Ok(rate) => assert!((8_000..=384_000).contains(rate) && p.silent().is_none(), "{rate}"),
            Err(e) => {
                eprintln!("no sound output here: {e}");
                assert!(p.silent().is_some());
            }
        }
        // Muted, it plays to its end by the output's clock, or the
        // computer's where there's none. (Not how long that takes: ALSA's
        // null device, which stands in for a sound card on the build
        // server, takes sound faster than one plays it.)
        p.play();
        let start = std::time::Instant::now();
        while !p.status().ended {
            assert!(start.elapsed() < Duration::from_secs(60), "it never ended: {:?}, {got:?}", p.status());
            std::thread::sleep(Duration::from_millis(20));
        }
        drop(p);
        let _ = std::fs::remove_file(&path);
    }
}
