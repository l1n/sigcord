//! Playing a voice message on the desktop (see DESIGN.md, Playing voice
//! messages): its length, how it plays on each system, its clock and
//! progress line, and the words when it can't play in the app. The apps own
//! only the player and the drawing, so every desktop shows the same length
//! for the same file and plays the same files itself.
//!
//! A received file is untrusted: core reads one only up to [`MOST_BYTES`],
//! and one longer than [`MOST_MS`] by its index isn't decoded at all. The
//! apps call these off the UI thread.

use crate::lang::Word;
use crate::{tr, word};
use crate::desktop_os::DesktopOs;
use crate::voice_m4a;
use crate::voice_note::System;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub use voice_m4a::{Probe, MOST_BYTES, MOST_MS};

/// Its length in milliseconds from the file's index, without decoding it,
/// where core reads the file: AAC in MPEG-4 (ours, the phones', Signal's
/// iPhone app's) or in ADTS (Signal-Android's). None for anything else,
/// Signal Desktop's MP3 among them.
pub fn length(file: &[u8]) -> Option<u64> {
    voice_m4a::probe(file).ok().map(|p| p.ms())
}

/// How a voice message plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// The player program plays the file as it came: the Mac's `afplay`
    /// reads AAC, MP3 and the rest; on Linux, what core can't read goes to
    /// `pw-play` or `paplay`, which read MP3, FLAC, Ogg and WAV.
    File,
    /// Core decodes it to a WAV ([`to_wav`]), which plays: Linux's player
    /// programs and Windows' own player read no AAC.
    Wav,
    /// The system's player, with [`PLAYS_ELSEWHERE`]: nothing here plays it.
    System,
}

/// How a voice message plays `on` that system, `readable` if core reads
/// it ([`length`] gave one).
pub fn route(on: System, readable: bool) -> Route {
    match (on, readable) {
        (System::Mac | System::Phone, _) => Route::File,
        (System::Linux | System::Windows, true) => Route::Wav,
        (System::Linux, false) => Route::File,
        (System::Windows, false) => Route::System,
    }
}

/// Said when a voice message opens in the system's player instead of
/// playing here: core couldn't decode it, or nothing here could play it.
pub const PLAYS_ELSEWHERE: Word = word!("This voice message can't play in sigcord, so it opened in your system's player.");

/// [`PLAYS_ELSEWHERE`] on that desktop: a browser downloads it.
pub fn plays_elsewhere(os: DesktopOs) -> &'static str {
    match os {
        DesktopOs::Web => tr!("This voice message can't play here, so it was downloaded."),
        _ => PLAYS_ELSEWHERE.text(),
    }
}

/// Its clock while no length is known: still reading it, or one core can't
/// read (and `afinfo` couldn't, on a Mac).
pub const NO_LENGTH: &str = "–:––";
/// Its clock when its file couldn't be fetched.
pub const UNAVAILABLE: Word = word!("unavailable", in "where a voice message's length would be: it couldn't be fetched");

/// The clock beside it: its length ("0:07"), or while it plays how far it
/// has got ("0:03 / 0:07"; "0:03" where no length is known).
pub fn clock(length: Option<u64>, played: Option<u64>) -> String {
    match (played, length) {
        (Some(at), Some(len)) => format!("{} / {}", crate::fmt::clock(at.min(len)), crate::fmt::clock(len)),
        (Some(at), None) => crate::fmt::clock(at),
        (None, Some(len)) => crate::fmt::clock(len),
        (None, None) => NO_LENGTH.into(),
    }
}

/// How full its progress line is, 0 to 1: empty until it plays, and where
/// no length is known.
pub fn progress(length: Option<u64>, played: Option<u64>) -> f32 {
    match (played, length) {
        (Some(at), Some(len)) if len > 0 => (at as f32 / len as f32).clamp(0., 1.),
        _ => 0.,
    }
}

// ------------------------------------------------------------------ WAVs

/// Where the WAVs made to play wait: the temporary folder's, which every
/// copy of the app shares (the demo beside a real account, tests at once).
pub fn wav_dir() -> PathBuf {
    std::env::temp_dir().join("signal-guilds-voice-play")
}

/// A new WAV's path under `dir`: this process's, numbered, so no two
/// plays share one.
pub fn new_wav(dir: &Path) -> PathBuf {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    dir.join(format!("{}-{}.wav", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed)))
}

/// Remove WAVs under `dir` that a copy of the app left (it crashed): those
/// older than twice the longest anything plays, so none still playing.
pub fn sweep(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let old = std::time::Duration::from_millis(2 * MOST_MS);
    for e in entries.flatten() {
        let p = e.path();
        let stale = e.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).is_some_and(|age| age > old);
        if stale && p.extension().is_some_and(|x| x == "wav") {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// The voice message at `src` decoded into a WAV at `dst` (16-bit PCM,
/// mono, at its own rate), for a player that reads no AAC: its rate and
/// length. Nothing is left at `dst` if it fails. An hour takes about a
/// second, so never on the UI thread.
pub fn to_wav(src: &Path, dst: &Path) -> Result<Probe, String> {
    let made = voice_m4a::read(src).and_then(|file| write_wav(&file, dst));
    if made.is_err() {
        let _ = std::fs::remove_file(dst);
    }
    made
}

fn write_wav(file: &[u8], dst: &Path) -> Result<Probe, String> {
    use std::io::{Seek, Write};
    let io = |e: std::io::Error| e.to_string();
    let p = voice_m4a::probe(file)?;
    if let Some(dir) = dst.parent() {
        std::fs::create_dir_all(dir).map_err(io)?;
    }
    let mut out = std::io::BufWriter::new(std::fs::File::create(dst).map_err(io)?);
    out.write_all(&wav_header(p.rate, p.samples)).map_err(io)?;
    let (mut n, mut bytes) = (0u64, Vec::new());
    voice_m4a::decode_with(file, |s| {
        bytes.clear();
        bytes.extend(s.iter().flat_map(|x| ((x.clamp(-1., 1.) * f32::from(i16::MAX)) as i16).to_le_bytes()));
        n += s.len() as u64;
        out.write_all(&bytes).map_err(io)
    })?;
    // The index said one length and the decoder gave another: the header
    // says what's there.
    if n != p.samples {
        out.seek(std::io::SeekFrom::Start(0)).map_err(io)?;
        out.write_all(&wav_header(p.rate, n)).map_err(io)?;
    }
    out.flush().map_err(io)?;
    Ok(Probe { rate: p.rate, samples: n })
}

/// A 16-bit mono PCM WAV's header for `samples` at `rate`.
fn wav_header(rate: u32, samples: u64) -> [u8; 44] {
    let data = (samples * 2).min(u64::from(u32::MAX - 36)) as u32;
    let mut h = [0u8; 44];
    let mut at = 0;
    for part in [&b"RIFF"[..], &(36 + data).to_le_bytes(), b"WAVEfmt ", &16u32.to_le_bytes(), &1u16.to_le_bytes(), &1u16.to_le_bytes(), &rate.to_le_bytes(), &(rate * 2).to_le_bytes(), &2u16.to_le_bytes(), &16u16.to_le_bytes(), b"data", &data.to_le_bytes()] {
        h[at..at + part.len()].copy_from_slice(part);
        at += part.len();
    }
    h
}

/// A 16-bit PCM WAV's format and where its samples are, for a player that
/// reads one itself (Windows').
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wav {
    pub rate: u32,
    pub channels: u16,
    /// Where the samples start in the file, and how many bytes they take.
    pub data_at: u64,
    pub data_len: u64,
}

/// The layout of a 16-bit PCM WAV from its first bytes (its chunks up to
/// the samples); None for anything else.
pub fn wav_layout(head: &[u8]) -> Option<Wav> {
    let u16_at = |at: usize| Some(u16::from_le_bytes(head.get(at..at + 2)?.try_into().ok()?));
    let u32_at = |at: usize| Some(u32::from_le_bytes(head.get(at..at + 4)?.try_into().ok()?));
    if head.get(..4)? != b"RIFF" || head.get(8..12)? != b"WAVE" {
        return None;
    }
    let (mut at, mut format) = (12usize, None);
    loop {
        let (kind, len) = (head.get(at..at + 4)?, u32_at(at + 4)? as usize);
        let body = at + 8;
        match kind {
            b"fmt " => {
                let (tag, channels, rate, bits) = (u16_at(body)?, u16_at(body + 2)?, u32_at(body + 4)?, u16_at(body + 14)?);
                if tag != 1 || bits != 16 || channels == 0 || rate == 0 {
                    return None;
                }
                format = Some((rate, channels));
            }
            b"data" => {
                let (rate, channels) = format?;
                return Some(Wav { rate, channels, data_at: body as u64, data_len: len as u64 });
            }
            _ => {}
        }
        at = body.checked_add(len)?.checked_add(len & 1)?;
    }
}

#[cfg(test)]
mod tests;
