//! Windows' own player for a voice message (sound.rs's `Playback`): a
//! 16-bit PCM WAV (core's `voice_play::to_wav`) streamed to waveOut, the
//! system's sound output, a quarter of a second at a time from a thread of
//! its own, so it pauses and carries on in place and says when it's done.
//! Windows has no player program to start, as the Mac's `afplay` or
//! Linux's `pw-play`, and PlaySound (sound effects) can't pause and plays
//! one sound at a time for the whole app. waveOut is winmm's, which
//! sound.rs already links, and mixes with every other sound.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::Arc;
use std::time::Duration;

type HWaveOut = *mut core::ffi::c_void;

/// WAVEFORMATEX (mmeapi.h).
#[repr(C)]
struct WaveFormat {
    format_tag: u16,
    channels: u16,
    samples_per_sec: u32,
    avg_bytes_per_sec: u32,
    block_align: u16,
    bits_per_sample: u16,
    size: u16,
}

/// WAVEHDR (mmeapi.h).
#[repr(C)]
struct WaveHdr {
    data: *mut u8,
    buffer_length: u32,
    bytes_recorded: u32,
    user: usize,
    flags: u32,
    loops: u32,
    next: *mut WaveHdr,
    reserved: usize,
}

impl WaveHdr {
    fn empty() -> Self {
        WaveHdr { data: std::ptr::null_mut(), buffer_length: 0, bytes_recorded: 0, user: 0, flags: 0, loops: 0, next: std::ptr::null_mut(), reserved: 0 }
    }
}

#[link(name = "winmm")]
extern "system" {
    fn waveOutOpen(out: *mut HWaveOut, device: u32, format: *const WaveFormat, callback: usize, instance: usize, flags: u32) -> u32;
    fn waveOutPrepareHeader(h: HWaveOut, hdr: *mut WaveHdr, size: u32) -> u32;
    fn waveOutUnprepareHeader(h: HWaveOut, hdr: *mut WaveHdr, size: u32) -> u32;
    fn waveOutWrite(h: HWaveOut, hdr: *mut WaveHdr, size: u32) -> u32;
    fn waveOutPause(h: HWaveOut) -> u32;
    fn waveOutRestart(h: HWaveOut) -> u32;
    fn waveOutReset(h: HWaveOut) -> u32;
    fn waveOutClose(h: HWaveOut) -> u32;
}

/// The default output, as the system's settings choose it.
const WAVE_MAPPER: u32 = u32::MAX;
/// No callback: the thread looks at each buffer's flags.
const CALLBACK_NULL: u32 = 0;
const WAVE_FORMAT_PCM: u16 = 1;
const WHDR_DONE: u32 = 1;
const HDR: u32 = std::mem::size_of::<WaveHdr>() as u32;
/// Buffers queued at once, each a quarter of a second: a second ahead.
const BUFFERS: usize = 4;

const PLAYING: u8 = 0;
const DONE: u8 = 1;
const FAILED: u8 = 2;

#[derive(Default)]
struct Shared {
    pause: AtomicBool,
    stop: AtomicBool,
    state: AtomicU8,
}

pub struct Player {
    shared: Arc<Shared>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Player {
    /// Play the WAV at `path`. An error if it isn't a 16-bit PCM WAV or the
    /// system has no sound output for it.
    pub fn start(path: &Path) -> std::io::Result<Self> {
        let mut file = std::fs::File::open(path)?;
        let mut head = vec![0u8; 4096];
        let mut n = 0;
        while n < head.len() {
            match file.read(&mut head[n..])? {
                0 => break,
                k => n += k,
            }
        }
        // Not translated: the caller opens it in another program.
        let wav = guild_core::voice_play::wav_layout(&head[..n]).ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, "not a 16-bit PCM WAV"))?;
        file.seek(SeekFrom::Start(wav.data_at))?;
        let shared = Arc::new(Shared::default());
        let (tx, rx) = std::sync::mpsc::channel();
        let s = shared.clone();
        let thread = std::thread::Builder::new().name("voice-out".into()).spawn(move || run(file, wav, &s, tx))?;
        match rx.recv() {
            Ok(Ok(())) => Ok(Player { shared, thread: Some(thread) }),
            Ok(Err(e)) => {
                let _ = thread.join();
                Err(e)
            }
            Err(_) => {
                let _ = thread.join();
                // Not translated: as above.
                Err(std::io::Error::other("the player stopped"))
            }
        }
    }

    pub fn pause(&self, on: bool) {
        self.shared.pause.store(on, Ordering::Relaxed);
    }

    /// Once it's over, whether it played to its end; None while it plays.
    pub fn ended(&self) -> Option<bool> {
        match self.shared.state.load(Ordering::Acquire) {
            PLAYING => None,
            DONE => Some(true),
            _ => Some(false),
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// The player's thread: it owns the output and the buffers, tops them up
/// as each is played, and pauses, resumes or stops when asked. `started`
/// hears whether the output opened.
fn run(mut file: std::fs::File, wav: guild_core::voice_play::Wav, shared: &Shared, started: std::sync::mpsc::Sender<std::io::Result<()>>) {
    let block = usize::from(wav.channels) * 2;
    let format = WaveFormat {
        format_tag: WAVE_FORMAT_PCM,
        channels: wav.channels,
        samples_per_sec: wav.rate,
        avg_bytes_per_sec: wav.rate * block as u32,
        block_align: block as u16,
        bits_per_sample: 16,
        size: 0,
    };
    let mut h: HWaveOut = std::ptr::null_mut();
    // SAFETY: `h` and `format` outlive the call; no callback is given.
    let r = unsafe { waveOutOpen(&mut h, WAVE_MAPPER, &format, 0, 0, CALLBACK_NULL) };
    if r != 0 {
        // Not translated: as above.
        let _ = started.send(Err(std::io::Error::other(format!("no sound output for it (waveOutOpen: {r})"))));
        return;
    }
    let _ = started.send(Ok(()));
    let per = (wav.rate as usize / 4).max(1) * block;
    // Neither vector grows after this, so the addresses waveOut holds stay put.
    let mut bufs: Vec<Vec<u8>> = (0..BUFFERS).map(|_| vec![0u8; per]).collect();
    let mut hdrs: Vec<WaveHdr> = (0..BUFFERS).map(|_| WaveHdr::empty()).collect();
    let mut feed = Feed { file: &mut file, left: wav.data_len, block, failed: false };
    let mut queued = [false; BUFFERS];
    for i in 0..BUFFERS {
        queued[i] = feed.queue(h, &mut bufs[i], &mut hdrs[i]);
    }
    let mut paused = false;
    while !shared.stop.load(Ordering::Relaxed) {
        let want = shared.pause.load(Ordering::Relaxed);
        if want != paused {
            // SAFETY: `h` is open.
            unsafe {
                if want {
                    waveOutPause(h);
                } else {
                    waveOutRestart(h);
                }
            }
            paused = want;
        }
        for i in 0..BUFFERS {
            // SAFETY: waveOut sets WHDR_DONE from its own thread once it has
            // played the buffer; until then it's read, never written, here.
            if queued[i] && unsafe { std::ptr::read_volatile(&hdrs[i].flags) } & WHDR_DONE != 0 {
                // SAFETY: done, so no longer waveOut's.
                unsafe { waveOutUnprepareHeader(h, &mut hdrs[i], HDR) };
                queued[i] = feed.queue(h, &mut bufs[i], &mut hdrs[i]);
            }
        }
        if !queued.iter().any(|q| *q) {
            shared.state.store(if feed.failed { FAILED } else { DONE }, Ordering::Release);
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    // SAFETY: reset hands every queued buffer back (marked done), so each
    // can be unprepared before the output closes; the buffers outlive it.
    unsafe {
        waveOutReset(h);
        for i in 0..BUFFERS {
            if queued[i] {
                waveOutUnprepareHeader(h, &mut hdrs[i], HDR);
            }
        }
        waveOutClose(h);
    }
}

/// The samples still to queue, read from the file a buffer at a time.
struct Feed<'a> {
    file: &'a mut std::fs::File,
    left: u64,
    block: usize,
    failed: bool,
}

impl Feed<'_> {
    /// The next buffer's worth into `buf`, queued: false when there's no
    /// more (or the file or the output failed).
    fn queue(&mut self, h: HWaveOut, buf: &mut [u8], hdr: &mut WaveHdr) -> bool {
        let n = (self.left.min(buf.len() as u64) as usize) / self.block * self.block;
        if n == 0 {
            return false;
        }
        if self.file.read_exact(&mut buf[..n]).is_err() {
            self.failed = true;
            self.left = 0;
            return false;
        }
        self.left -= n as u64;
        *hdr = WaveHdr { data: buf.as_mut_ptr(), buffer_length: n as u32, ..WaveHdr::empty() };
        // SAFETY: `buf` and `hdr` stay where they are until the buffer is
        // done and unprepared (run's loop, or its reset at the end).
        unsafe {
            if waveOutPrepareHeader(h, hdr, HDR) != 0 {
                self.failed = true;
                self.left = 0;
                return false;
            }
            if waveOutWrite(h, hdr, HDR) != 0 {
                waveOutUnprepareHeader(h, hdr, HDR);
                self.failed = true;
                self.left = 0;
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What it turns away, and a short WAV, which either plays to its end
    /// or (where the machine has no sound output, as Wine on a server)
    /// says so at once; pausing, resuming and stopping never hang.
    #[test]
    fn plays_a_wav_or_says_it_cant() {
        let dir = std::env::temp_dir().join(format!("sg-wave-out-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(Player::start(&dir.join("missing.wav")).is_err());
        let not = dir.join("not.wav");
        std::fs::write(&not, b"RIFF\0\0\0\0WAVEfmt ").unwrap();
        assert_eq!(Player::start(&not).err().map(|e| e.kind()), Some(std::io::ErrorKind::InvalidData));

        // A third of a second of silence, made as voice messages' WAVs are.
        let m4a = dir.join("quiet.m4a");
        guild_core::voice_m4a::write(&m4a, 14_700, |_, out| out.fill(0.)).unwrap();
        let wav = dir.join("quiet.wav");
        guild_core::voice_play::to_wav(&m4a, &wav).unwrap();
        match Player::start(&wav) {
            Err(e) => eprintln!("no sound output here: {e}"),
            Ok(p) => {
                p.pause(true);
                std::thread::sleep(Duration::from_millis(100));
                assert_eq!(p.ended(), None, "paused, it waits");
                p.pause(false);
                let t = std::time::Instant::now();
                while p.ended().is_none() {
                    assert!(t.elapsed() < Duration::from_secs(10), "it never ended");
                    std::thread::sleep(Duration::from_millis(20));
                }
                assert_eq!(p.ended(), Some(true));
            }
        }
        // Stopped mid-way: dropping it returns at once.
        if let Ok(p) = Player::start(&wav) {
            let t = std::time::Instant::now();
            drop(p);
            assert!(t.elapsed() < Duration::from_secs(2));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
