//! The soundboard: short sounds anyone in a voice channel or group call can
//! play for everyone.
//!
//! Signal has no soundboard, so a sound travels as a group-call reaction
//! (RingRTC's `react`) whose value is the sound's emoji: our apps play the
//! sound when that reaction arrives (`is_sound`), and Signal's apps show the
//! emoji, as any reaction. The emoji are kept apart from the reaction bar's
//! (👍 ❤️ 😂 😮 🎉 👏), so an ordinary reaction never makes a noise.
//!
//! The sounds are made here, from sine waves and noise, so there are no
//! recordings to license or ship: [`pcm`] gives 16-bit mono samples at
//! [`SAMPLE_RATE`], [`wav`] the same as a WAV file for players that want one.

use crate::lang::Word;
use crate::word;

/// One of the soundboard's sounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sound {
    pub emoji: &'static str,
    pub name: Word,
}

/// Every sound, in the order the apps show them.
pub const SOUNDS: &[Sound] = &[
    Sound { emoji: "📯", name: word!("Air horn", in "a sound to play in a call") },
    Sound { emoji: "🥁", name: word!("Ba dum tss", in "a sound to play in a call") },
    Sound { emoji: "🦗", name: word!("Crickets", in "a sound to play in a call") },
    Sound { emoji: "🎺", name: word!("Sad trombone", in "a sound to play in a call") },
    Sound { emoji: "🔔", name: word!("Ding", in "a sound to play in a call") },
    Sound { emoji: "🙌", name: word!("Applause", in "a sound to play in a call") },
    Sound { emoji: "✨", name: word!("Ta-da", in "a sound to play in a call") },
];

pub const SAMPLE_RATE: u32 = 22_050;

/// Whether a call reaction is one of the soundboard's sounds.
pub fn is_sound(value: &str) -> bool {
    SOUNDS.iter().any(|s| s.emoji == value)
}

/// The sound for `emoji`, as 16-bit mono samples at [`SAMPLE_RATE`].
pub fn pcm(emoji: &str) -> Option<Vec<i16>> {
    let samples = match emoji {
        "📯" => air_horn(),
        "🥁" => rimshot(),
        "🦗" => crickets(),
        "🎺" => sad_trombone(),
        "🔔" => ding(),
        "🙌" => applause(),
        "✨" => ta_da(),
        _ => return None,
    };
    Some(samples.into_iter().map(|x| (x.clamp(-1.0, 1.0) * 0.8 * i16::MAX as f32) as i16).collect())
}

/// The sound for `emoji` as a WAV file (PCM, 16-bit, mono).
pub fn wav(emoji: &str) -> Option<Vec<u8>> {
    let pcm = pcm(emoji)?;
    let data_len = (pcm.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    out.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in pcm {
        out.extend_from_slice(&s.to_le_bytes());
    }
    Some(out)
}

// ------------------------------------------------------------------ synths

use std::f32::consts::TAU;

fn len(seconds: f32) -> usize {
    (seconds * SAMPLE_RATE as f32) as usize
}

fn t(i: usize) -> f32 {
    i as f32 / SAMPLE_RATE as f32
}

/// A quick fade in and out, so nothing clicks.
fn envelope(i: usize, n: usize, attack: f32, release: f32) -> f32 {
    let (a, r) = (len(attack).max(1), len(release).max(1));
    let up = (i as f32 / a as f32).min(1.0);
    let down = (n.saturating_sub(i) as f32 / r as f32).min(1.0);
    up.min(down)
}

/// Repeatable noise (no randomness: every app plays the same sound).
struct Noise(u32);

impl Noise {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 8) as f32 / (1u32 << 23) as f32 - 1.0
    }
}

fn saw(phase: f32) -> f32 {
    2.0 * (phase - phase.floor()) - 1.0
}

/// Three blasts of a brassy chord.
fn air_horn() -> Vec<f32> {
    let n = len(1.4);
    (0..n)
        .map(|i| {
            let x = t(i);
            let blast = match x {
                x if x < 0.22 => envelope(i, len(0.22), 0.01, 0.03),
                x if (0.28..0.50).contains(&x) => envelope(i.saturating_sub(len(0.28)), len(0.22), 0.01, 0.03),
                x if x >= 0.56 => envelope(i.saturating_sub(len(0.56)), n - len(0.56), 0.01, 0.15),
                _ => 0.0,
            };
            let wobble = 1.0 + 0.004 * (TAU * 6.0 * x).sin();
            let tone = saw(415.0 * wobble * x) + saw(523.0 * wobble * x) * 0.8 + saw(622.0 * wobble * x) * 0.6;
            tone * 0.35 * blast
        })
        .collect()
}

/// A drum hit, another, then a cymbal.
fn rimshot() -> Vec<f32> {
    let n = len(1.3);
    let mut noise = Noise(7);
    let drum = |x: f32, f0: f32| -> f32 {
        if x < 0.0 {
            return 0.0;
        }
        let pitch = f0 * (1.0 + 1.5 * (-x * 30.0).exp());
        (TAU * pitch * x).sin() * (-x * 14.0).exp()
    };
    (0..n)
        .map(|i| {
            let x = t(i);
            let hits = drum(x, 140.0) + drum(x - 0.18, 110.0);
            let (c, w) = (x - 0.40, noise.next());
            let cymbal = if c >= 0.0 { w * (-c * 4.0).exp() * 0.5 } else { 0.0 };
            (hits * 0.8 + cymbal) * envelope(i, n, 0.001, 0.05)
        })
        .collect()
}

/// Chirp, chirp: the sound of silence.
fn crickets() -> Vec<f32> {
    let n = len(1.8);
    (0..n)
        .map(|i| {
            let x = t(i);
            // Chirps of three pulses, twice a second, the second cricket a beat behind.
            let chirp = |x: f32| -> f32 {
                let c = x % 0.5;
                if c < 0.12 {
                    let pulse = (c * 25.0) % 1.0;
                    if pulse < 0.6 { (pulse / 0.6 * std::f32::consts::PI).sin() } else { 0.0 }
                } else {
                    0.0
                }
            };
            let a = chirp(x) * (TAU * 4400.0 * x).sin();
            let b = chirp(x + 0.21) * (TAU * 4700.0 * x).sin() * 0.6;
            (a + b) * 0.35 * envelope(i, n, 0.01, 0.1)
        })
        .collect()
}

/// Wah, wah, wah, waaah.
fn sad_trombone() -> Vec<f32> {
    let notes = [(311.1, 0.0, 0.42), (293.7, 0.45, 0.42), (277.2, 0.90, 0.42), (261.6, 1.35, 1.10)];
    let n = len(2.5);
    (0..n)
        .map(|i| {
            let x = t(i);
            let mut v = 0.0;
            for (f, start, dur) in notes {
                let d = x - start;
                if (0.0..dur).contains(&d) {
                    let vibrato = if dur > 1.0 { 1.0 + 0.012 * (TAU * 5.5 * d).sin() * (d / dur) } else { 1.0 };
                    let env = envelope(i.saturating_sub(len(start)), len(dur), 0.03, 0.08);
                    // A brassy tone: odd and even partials, softened.
                    let p = f * vibrato * d;
                    v += ((TAU * p).sin() + 0.5 * (TAU * 2.0 * p).sin() + 0.3 * (TAU * 3.0 * p).sin()) * env;
                }
            }
            v * 0.4
        })
        .collect()
}

/// A bell.
fn ding() -> Vec<f32> {
    let n = len(1.4);
    (0..n)
        .map(|i| {
            let x = t(i);
            let partials = [(1.0, 1.0, 3.0), (2.76, 0.5, 4.5), (5.4, 0.25, 7.0), (8.93, 0.12, 9.0)];
            let v: f32 = partials.iter().map(|(m, a, d)| (TAU * 880.0 * m * x).sin() * a * (-x * d).exp()).sum();
            v * 0.45 * envelope(i, n, 0.002, 0.05)
        })
        .collect()
}

/// A crowd clapping.
fn applause() -> Vec<f32> {
    let n = len(1.8);
    let mut noise = Noise(42);
    // Each clap's start, spread at random (repeatably).
    let mut picks = Noise(99);
    let claps: Vec<f32> = (0..90).map(|_| (picks.next() + 1.0) / 2.0 * 1.6).collect();
    let mut prev = 0.0f32;
    (0..n)
        .map(|i| {
            let x = t(i);
            let level: f32 = claps.iter().map(|c| if x >= *c { (-(x - c) * 60.0).exp() } else { 0.0 }).sum();
            // Noise, a little high-passed, shaped by the claps.
            let w = noise.next();
            let hp = w - prev * 0.6;
            prev = w;
            hp * level.min(1.5) * 0.45 * envelope(i, n, 0.05, 0.3)
        })
        .collect()
}

/// A bright rising chord.
fn ta_da() -> Vec<f32> {
    let n = len(1.3);
    let notes = [(523.3, 0.0), (659.3, 0.08), (784.0, 0.16), (1046.5, 0.24)];
    (0..n)
        .map(|i| {
            let x = t(i);
            let v: f32 = notes
                .iter()
                .map(|(f, s)| {
                    let d = x - s;
                    if d < 0.0 {
                        0.0
                    } else {
                        ((TAU * f * d).sin() + 0.3 * (TAU * 2.0 * f * d).sin()) * (-d * 2.2).exp()
                    }
                })
                .sum();
            v * 0.3 * envelope(i, n, 0.005, 0.1)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sound_is_short_audible_and_unclipped() {
        for s in SOUNDS {
            let p = pcm(s.emoji).unwrap_or_else(|| panic!("{} has a sound", s.name));
            let secs = p.len() as f32 / SAMPLE_RATE as f32;
            assert!((0.5..=3.0).contains(&secs), "{} lasts {secs}s", s.name);
            let peak = p.iter().map(|x| x.unsigned_abs()).max().unwrap();
            assert!(peak > 3000, "{} is audible ({peak})", s.name);
            assert!(peak < i16::MAX as u16, "{} doesn't clip", s.name);
            // Starts and ends quietly (no clicks).
            assert!(p[0].unsigned_abs() < 2000 && p[p.len() - 1].unsigned_abs() < 2000, "{}", s.name);
            assert_eq!(p, pcm(s.emoji).unwrap(), "{} is the same every time", s.name);
        }
    }

    #[test]
    fn wav_is_well_formed() {
        let w = wav("🔔").unwrap();
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(&w[8..16], b"WAVEfmt ");
        assert_eq!(u32::from_le_bytes(w[24..28].try_into().unwrap()), SAMPLE_RATE);
        let data = u32::from_le_bytes(w[40..44].try_into().unwrap()) as usize;
        assert_eq!(w.len(), 44 + data);
    }

    #[test]
    fn only_sounds_are_sounds() {
        assert!(is_sound("📯"));
        // The reaction bar's emoji never make a noise.
        for r in ["👍", "❤️", "😂", "😮", "🎉", "👏"] {
            assert!(!is_sound(r) && pcm(r).is_none());
        }
    }
}
