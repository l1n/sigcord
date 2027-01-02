use super::*;
use crate::voice_m4a::{decode, probe};
use crate::voice_note as vn;

/// A voice-like test sound: syllables three a second over a falling pitch.
fn voice(t: f32) -> f32 {
    use std::f32::consts::TAU;
    let s = (TAU * 3. * t).sin().max(0.);
    let phase = TAU * (180. - 10. * t) * t;
    0.3 * s * s * (phase.sin() + 0.5 * (2. * phase).sin() + 0.25 * (3. * phase).sin())
}

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sg-voice-play-{name}-{}-{}", std::process::id(), crate::ids::now_ms()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Core's M4A of `frames` samples of [`voice`] at 44.1 kHz.
fn m4a(d: &Path, frames: usize) -> PathBuf {
    let p = d.join(vn::FILE_NAME);
    crate::voice_m4a::write(&p, frames, |from, out| out.iter_mut().enumerate().for_each(|(i, s)| *s = voice((from + i) as f32 / 44_100.))).unwrap();
    p
}

/// `samples` as Signal-Android sends them: AAC-LC, 44.1 kHz, mono, one
/// access unit to an ADTS frame (with a CRC field if `crc`).
fn adts(samples: &[f32], crc: bool) -> Vec<u8> {
    let mut enc = ruaac::AacEncoder::new(&ruaac::EncoderOptions::new(44_100, 1).bitrate(32_000)).unwrap();
    let (mut out, mut au) = (Vec::new(), Vec::new());
    let put = |au: &[u8], out: &mut Vec<u8>| {
        let len = au.len() + if crc { 9 } else { 7 };
        // LC (profile 1), 44.1 kHz (index 4), mono (1); the buffer full.
        out.extend_from_slice(&[0xff, if crc { 0xf0 } else { 0xf1 }, 1 << 6 | 4 << 2, 1 << 6 | (len >> 11) as u8, (len >> 3) as u8, ((len & 7) << 5) as u8 | 0x1f, 0xfc]);
        if crc {
            out.extend_from_slice(&[0, 0]);
        }
        out.extend_from_slice(au);
    };
    for frame in samples.chunks(1024) {
        if enc.encode(frame, &mut au).unwrap() {
            put(&au, &mut out);
        }
    }
    while enc.finish(&mut au).unwrap() {
        put(&au, &mut out);
    }
    out
}

fn snr(a: &[f32], b: &[f32]) -> f32 {
    let (s, e) = a.iter().zip(b).fold((0f64, 0f64), |(s, e), (x, y)| (s + f64::from(*x).powi(2), e + f64::from(x - y).powi(2)));
    (10. * (s / e.max(1e-12)).log10()) as f32
}

/// The length comes from the index alone, and it's what decoding gives,
/// sample for sample: for core's file (an edit list and iTunes' tag), and
/// for one with iTunes' tag alone (Apple's encoder's).
#[test]
fn the_length_from_the_index_is_what_decodes() {
    let d = dir("length");
    let frames = 44_100 * 4 + 9_261;
    let p = m4a(&d, frames);
    let bytes = std::fs::read(&p).unwrap();
    assert_eq!(probe(&bytes).unwrap(), Probe { rate: 44_100, samples: frames as u64 });
    assert_eq!(length(&bytes), Some(4_210));
    assert_eq!(decode(&p).unwrap().1.len(), frames);

    let mut tag_only = bytes.clone();
    let at = tag_only.windows(4).position(|w| w == b"edts").unwrap();
    tag_only[at..at + 4].copy_from_slice(b"free");
    assert_eq!(probe(&tag_only).unwrap().samples, frames as u64);
    assert_eq!(length(&tag_only), Some(4_210));
    let _ = std::fs::remove_dir_all(&d);
}

/// Signal-Android's ADTS: its length is its frames', it decodes to the
/// sound (after the encoder's priming, which ADTS doesn't record), with or
/// without CRCs, and after an ID3 tag. An ID3v1 tag at the end is no frame.
#[test]
fn reads_signal_androids_adts() {
    let n = 44_100 * 2 + 777;
    let input: Vec<f32> = (0..n).map(|i| voice(i as f32 / 44_100.)).collect();
    for crc in [false, true] {
        let file = adts(&input, crc);
        let units = (n + ruaac::ENCODER_DELAY).div_ceil(1024);
        let p = probe(&file).unwrap();
        assert_eq!(p, Probe { rate: 44_100, samples: units as u64 * 1024 }, "crc {crc}");
        let mut out = Vec::new();
        voice_m4a::decode_with(&file, |s| {
            out.extend_from_slice(s);
            Ok(())
        })
        .unwrap();
        assert_eq!(out.len() as u64, p.samples);
        let heard = &out[ruaac::ENCODER_DELAY..ruaac::ENCODER_DELAY + n];
        let s = snr(&input, heard);
        assert!(s > 10., "crc {crc}: {s} dB");
    }
    let plain = adts(&input, false);
    let mut tagged = b"ID3\x04\0\0\0\0\0\x05hello".to_vec();
    tagged.extend_from_slice(&plain);
    tagged.extend_from_slice(b"TAG");
    tagged.extend_from_slice(&[0; 125]);
    assert_eq!(probe(&tagged).unwrap(), probe(&plain).unwrap());
    assert_eq!(length(&plain), Some(((n + ruaac::ENCODER_DELAY).div_ceil(1024) * 1024 * 1000 / 44_100) as u64));
}

/// What core doesn't read has no length from it, and says why: MP3
/// (Signal Desktop's voice messages, the same sync word but another
/// layer), WAV, nothing, noise, and a damaged ADTS stream.
#[test]
fn what_core_doesnt_read() {
    // An MPEG-1 Layer III frame header (128 kbit/s, 44.1 kHz) and silence.
    let mut mp3 = vec![0xff, 0xfb, 0x90, 0x64];
    mp3.resize(417 * 3, 0);
    for f in [&mp3[..], b"RIFF\0\0\0\0WAVEfmt ", b"", &[0x5a; 4096]] {
        assert!(probe(f).is_err());
        assert_eq!(length(f), None);
    }
    // AAC Main (ADTS profile 0): not AAC-LC.
    let mut main = adts(&[0.; 4096], false);
    main[2] &= 0x3f;
    assert!(probe(&main).unwrap_err().contains("not an AAC voice message"));
    // The format changing mid-stream.
    let mut mixed = adts(&[0.; 4096], false);
    let second = usize::from(mixed[3] & 3) << 11 | usize::from(mixed[4]) << 3 | usize::from(mixed[5] >> 5);
    mixed[second + 2] = 1 << 6 | 3 << 2; // 48 kHz
    assert!(probe(&mixed).unwrap_err().contains("changes"));
    // Cut short mid-frame: the whole frames before it play.
    let whole = adts(&[0.; 10 * 1024], false);
    let cut = probe(&whole[..whole.len() - 3]).unwrap();
    assert_eq!(cut.samples, probe(&whole).unwrap().samples - 1024);
}

/// The caps: no file past Signal's limit is read, and an index claiming
/// more than two hours is turned away before anything is decoded or
/// allocated for it, in MPEG-4 and in ADTS.
#[test]
fn caps_on_size_and_length() {
    let d = dir("caps");
    // A sparse file one byte past the limit: refused without reading it.
    let big = d.join("big.m4a");
    std::fs::File::create(&big).unwrap().set_len(MOST_BYTES + 1).unwrap();
    assert!(to_wav(&big, &d.join("big.wav")).unwrap_err().contains("larger"));
    assert!(!d.join("big.wav").exists());
    assert!(decode(&big).is_err());

    // An index whose sample count says a day.
    let p = m4a(&d, 44_100);
    let mut day = std::fs::read(&p).unwrap();
    let at = day.windows(4).position(|w| w == b"stsz").unwrap() + 4;
    day[at + 8..at + 12].copy_from_slice(&(24 * 3600 * 44_100 / 1024u32).to_be_bytes());
    assert_eq!(probe(&day).unwrap_err(), "longer than any voice message");
    // Its sample sizes all one value, for a count past the cap.
    day[at + 4..at + 8].copy_from_slice(&200u32.to_be_bytes());
    assert_eq!(probe(&day).unwrap_err(), "longer than any voice message");

    // Two hours and a bit of the smallest ADTS frames there are.
    let frame = [0xff, 0xf1, 1 << 6 | 4 << 2, 1 << 6, 1, 0x1f, 0xfc, 0];
    let units = (MOST_MS * 44_100 / 1000 / 1024) as usize + 2;
    let long: Vec<u8> = frame.iter().copied().cycle().take(frame.len() * units).collect();
    assert_eq!(probe(&long).unwrap_err(), "longer than any voice message");
    // Just under: read (and its length is two hours).
    let under: Vec<u8> = frame.iter().copied().cycle().take(frame.len() * (units - 2)).collect();
    assert_eq!(length(&under).map(|ms| ms / 60_000), Some(119));
    let _ = std::fs::remove_dir_all(&d);
}

/// How each desktop plays one: the Mac's player reads everything; Linux's
/// and Windows' read a WAV core makes; what core can't read goes to
/// Linux's player programs as it is, and to Windows' system player.
#[test]
fn routes() {
    assert_eq!(route(System::Mac, true), Route::File);
    assert_eq!(route(System::Mac, false), Route::File);
    assert_eq!(route(System::Linux, true), Route::Wav);
    assert_eq!(route(System::Windows, true), Route::Wav);
    assert_eq!(route(System::Linux, false), Route::File);
    assert_eq!(route(System::Windows, false), Route::System);
}

#[test]
fn clock_and_progress() {
    assert_eq!(clock(None, None), "–:––");
    assert_eq!(clock(Some(4_210), None), "0:04");
    assert_eq!(clock(Some(4_210), Some(1_600)), "0:02 / 0:04");
    assert_eq!(clock(Some(4_210), Some(9_000)), "0:04 / 0:04", "never past its end");
    assert_eq!(clock(None, Some(61_000)), "1:01");
    assert_eq!(clock(Some(3_700_000), None), "1:01:40");
    assert_eq!(progress(Some(4_000), None), 0.);
    assert_eq!(progress(Some(4_000), Some(1_000)), 0.25);
    assert_eq!(progress(Some(4_000), Some(5_000)), 1.);
    assert_eq!(progress(None, Some(5_000)), 0.);
    assert_eq!(progress(Some(0), Some(5_000)), 0.);
}

/// The WAV holds what decoding gives, as 16-bit PCM at its own rate, and
/// its layout reads back for Windows' player.
#[test]
fn makes_a_wav_to_play() {
    let d = dir("wav");
    let frames = 44_100 + 4_321;
    let p = m4a(&d, frames);
    let wav = new_wav(&d.join("play"));
    assert_ne!(wav, new_wav(&d.join("play")));
    assert_eq!(to_wav(&p, &wav).unwrap(), Probe { rate: 44_100, samples: frames as u64 });
    let b = std::fs::read(&wav).unwrap();
    let layout = wav_layout(&b).unwrap();
    assert_eq!(layout, Wav { rate: 44_100, channels: 1, data_at: 44, data_len: frames as u64 * 2 });
    assert_eq!(b.len(), 44 + frames * 2);
    let (_, want) = decode(&p).unwrap();
    let got: Vec<f32> = b[44..].chunks_exact(2).map(|c| f32::from(i16::from_le_bytes([c[0], c[1]])) / f32::from(i16::MAX)).collect();
    assert!(snr(&want, &got) > 60., "{}", snr(&want, &got));

    // Signal-Android's ADTS too.
    let a = d.join("android.aac");
    std::fs::write(&a, adts(&vec![0.1; 30_000], false)).unwrap();
    let wav2 = new_wav(&d);
    let made = to_wav(&a, &wav2).unwrap();
    assert_eq!(wav_layout(&std::fs::read(&wav2).unwrap()).unwrap().data_len, made.samples * 2);
    let _ = std::fs::remove_dir_all(&d);
}

/// A file whose index reads but whose audio doesn't decode makes no WAV
/// (the app opens it in the system player), and leaves nothing behind.
#[test]
fn a_damaged_file_makes_no_wav() {
    let d = dir("damaged");
    let p = m4a(&d, 44_100);
    let mut b = std::fs::read(&p).unwrap();
    let mdat = b.windows(4).position(|w| w == b"mdat").unwrap() + 4;
    // ruaac takes 0xff bytes for a frame of something, but not zeros.
    b[mdat..].iter_mut().for_each(|x| *x = 0);
    std::fs::write(&p, &b).unwrap();
    assert!(length(&b).is_some(), "its index still reads");
    let wav = d.join("x.wav");
    assert!(to_wav(&p, &wav).is_err());
    assert!(!wav.exists());
    assert!(to_wav(&d.join("missing.m4a"), &wav).is_err());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn reads_a_wavs_layout() {
    let mut h = wav_header(16_000, 10).to_vec();
    h.extend_from_slice(&[0; 20]);
    assert_eq!(wav_layout(&h), Some(Wav { rate: 16_000, channels: 1, data_at: 44, data_len: 20 }));
    // Another chunk first (odd-sized, so padded), and two channels.
    let mut w = b"RIFF\0\0\0\0WAVE".to_vec();
    w.extend_from_slice(b"LIST\x03\0\0\0abc\0");
    w.extend_from_slice(&h[12..36]);
    w[12 + 12 + 10] = 2;
    w.extend_from_slice(b"data\x08\0\0\0");
    assert_eq!(wav_layout(&w), Some(Wav { rate: 16_000, channels: 2, data_at: w.len() as u64, data_len: 8 }));
    // 8-bit, float, cut short, or not a WAV: none.
    let mut eight = h.clone();
    eight[34] = 8;
    let mut float = h.clone();
    float[20] = 3;
    for bad in [&eight[..], &float[..], &h[..30], b"RIFX\0\0\0\0WAVE", b""] {
        assert_eq!(wav_layout(bad), None);
    }
}

/// Left by a crash: the old ones go, a new one (maybe playing) stays.
#[test]
fn sweeps_only_old_wavs() {
    let d = dir("sweep");
    let (old, new, other) = (d.join("1-0.wav"), d.join("2-0.wav"), d.join("note.txt"));
    for p in [&old, &new, &other] {
        std::fs::write(p, b"x").unwrap();
    }
    let long_ago = std::time::SystemTime::now() - std::time::Duration::from_millis(2 * MOST_MS + 60_000);
    for p in [&old, &other] {
        std::fs::File::options().write(true).open(p).unwrap().set_modified(long_ago).unwrap();
    }
    sweep(&d);
    assert!(!old.exists() && new.exists() && other.exists());
    sweep(&d.join("nowhere"));
    let _ = std::fs::remove_dir_all(&d);
}

/// Apple's reader (`afinfo`, what the Mac read every length with) and
/// core agree on MPEG-4, core's own and Apple's encoder's (`afconvert`),
/// to the millisecond. On ADTS (Signal-Android's) `afinfo` only guesses,
/// from the bit rate of what it sampled: seconds out on a 3 s message.
/// Core counts its frames, which is the length and the encoder's priming
/// and padding (ADTS records neither), so within a tenth of a second.
#[cfg(target_os = "macos")]
#[test]
fn afinfo_and_core_agree_where_afinfo_reads_lengths() {
    let d = dir("afinfo");
    let frames = 44_100 * 3 + 1_234;
    let secs = frames as f64 / 44_100.;
    let ours = m4a(&d, frames);
    let wav = d.join("in.wav");
    to_wav(&ours, &wav).unwrap();
    let afinfo = |p: &Path| -> f64 {
        let out = std::process::Command::new("afinfo").arg(p).output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        text.lines().find_map(|l| l.trim().strip_prefix("estimated duration:")).unwrap_or_else(|| panic!("{text}")).trim().trim_end_matches("sec").trim().parse().unwrap()
    };
    let core = |p: &Path| length(&std::fs::read(p).unwrap()).unwrap() as f64 / 1000.;
    let apple = d.join("apple.m4a");
    assert!(std::process::Command::new("afconvert").args(["-f", "m4af", "-d", "aac"]).arg(&wav).arg(&apple).status().unwrap().success());
    for p in [&ours, &apple] {
        assert!((afinfo(p) - core(p)).abs() < 0.001, "{}: afinfo {}, core {}", p.display(), afinfo(p), core(p));
        assert!((core(p) - secs).abs() < 0.001, "{}: {}", p.display(), core(p));
    }
    let adts = d.join("apple.aac");
    assert!(std::process::Command::new("afconvert").args(["-f", "adts", "-d", "aac"]).arg(&wav).arg(&adts).status().unwrap().success());
    assert!((core(&adts) - secs).abs() < 0.1, "core {} for {secs}", core(&adts));
    eprintln!("ADTS of {secs:.3} s: afinfo {} s, core {} s", afinfo(&adts), core(&adts));
    let _ = std::fs::remove_dir_all(&d);
}

/// A browser has no other player: what won't play is downloaded.
#[test]
fn where_else_it_plays() {
    use crate::desktop_os::DesktopOs;
    assert!(plays_elsewhere(DesktopOs::Web).contains("downloaded"));
    assert_eq!(plays_elsewhere(DesktopOs::Linux), PLAYS_ELSEWHERE.text());
}
