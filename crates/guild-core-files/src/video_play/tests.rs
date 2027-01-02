use super::*;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Red, green, blue and white, a second each, a tone in the green and the
/// white (assets/test/make-colours.sh): in H.264, the same in fragments,
/// and HEVC (10 bits, silent).
const COLOURS: &[u8] = include_bytes!("../../../guild-core/assets/test/colours.mp4");
const FRAGMENTS: &[u8] = include_bytes!("../../../guild-core/assets/test/colours-frag.mp4");
/// The demo's (`demo::clips`).
const FLIGHT: &[u8] = include_bytes!("../../../guild-core/assets/demo/owl-flight.mp4");
const BLINK: &[u8] = include_bytes!("../../../guild-core/assets/demo/owl-blink.mp4");
const HEVC: &[u8] = include_bytes!("../../../guild-core/assets/test/colours-hevc.mp4");

const NAMES: [&str; 4] = ["red", "green", "blue", "white"];

fn colour([r, g, b]: [u8; 3]) -> &'static str {
    match (r > 200, g > 200, b > 200) {
        (true, false, false) if g.max(b) < 60 => "red",
        (false, true, false) if r.max(b) < 60 => "green",
        (false, false, true) if r.max(g) < 60 => "blue",
        (true, true, true) => "white",
        _ => "something else",
    }
}

/// Every frame of `file` in the order they show: when, and the colour in its
/// middle.
fn frames(file: Vec<u8>) -> Result<Vec<(f64, [u8; 3])>, Why> {
    let mut out = vec![];
    decode_all(file, (8, 8), |at, p| {
        let i = (4 * 8 + 4) * 4;
        out.push((at, [p.bgra[i + 2], p.bgra[i + 1], p.bgra[i]]));
    })?;
    Ok(out)
}

struct File(PathBuf);

impl File {
    fn new(bytes: &[u8]) -> File {
        static N: AtomicU64 = AtomicU64::new(0);
        let p = std::env::temp_dir().join(format!("sg-video-{}-{}.mp4", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::write(&p, bytes).unwrap();
        File(p)
    }
}

impl Drop for File {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Where `what` is in `file`, the `nth` time (from 0).
fn find(file: &[u8], what: &[u8], nth: usize) -> usize {
    file.windows(what.len()).enumerate().filter(|(_, w)| *w == what).nth(nth).expect("it's in the file").0
}

/// `file` with the bytes `off` past a box's name replaced.
fn patched(file: &[u8], name: &[u8; 4], nth: usize, off: usize, with: &[u8]) -> Vec<u8> {
    let mut f = file.to_vec();
    let at = find(file, name, nth) + 4 + off;
    f[at..at + with.len()].copy_from_slice(with);
    f
}

// --------------------------------------------------------------- the rules

#[test]
fn the_rules_every_player_keeps() {
    assert!(ended(false, 3.96, Some(4.)) && !ended(false, 3.9, Some(4.)));
    assert!(!ended(true, 4., Some(4.)), "a GIF has no end");
    assert!(!ended(false, 4., None));
    assert!(starts_over(true, true, false, 4., Some(4.)));
    assert!(!starts_over(true, false, false, 4., Some(4.)), "paused");
    assert!(!starts_over(true, true, true, 4., Some(4.)) && !starts_over(false, true, false, 4., Some(4.)));
    assert_eq!(shown_position(4.2, Some(4.)), 4.);
    assert_eq!(shown_position(4.2, None), 4.2);
}

#[test]
fn decodes_at_the_size_drawn_never_bigger_than_the_video() {
    // 240×135 points on a 2× screen: 480×270.
    assert_eq!(decode_size((240., 135.), 2., Some((1920, 1080))), (480, 270));
    // Bigger than the video: the video's own.
    assert_eq!(decode_size((400., 300.), 2., Some((480, 270))), (480, 270));
    // Odd sizes round down to even, for NV12's half-size colour.
    assert_eq!(decode_size((100.5, 50.5), 1., None), (100, 50));
    assert_eq!(decode_size((0., 0.), 2., None), (2, 2));
}

#[test]
fn what_people_are_told() {
    for (why, say) in [
        (Why::TooBig, "This video is over 100 MB, too big to play here."),
        (Why::TooLong, "This video is over 2 hours long, too long to play here."),
        (Why::TooLarge(7680, 4320), "This video's picture is 7680×4320, too large to play here."),
        (Why::Format(Format::Named("VP9")), "This video is VP9, which doesn't play here."),
        (Why::Damaged, "This video is damaged, so it can't play here."),
    ] {
        assert_eq!(why.say(), say);
    }
    assert_eq!(no_sound(&Format::Named("Opus")), "This video's sound is Opus, which doesn't play here");
}

#[test]
fn the_largest_picture() {
    assert!(picture_fits(3840, 2160, 4, 1) && picture_fits(2160, 3840, 4, 2) && picture_fits(1920, 1088, 16, 1));
    assert!(!picture_fits(7680, 4320, 1, 1), "8K");
    assert!(!picture_fits(16384, 16, 1, 1) && !picture_fits(0, 16, 1, 1));
    assert!(!picture_fits(4096, 2304, 16, 2), "too much kept");
}

// ------------------------------------------------------------- the pictures

/// Every frame, in order, 30 a second, each second its own colour.
#[test]
fn every_frame_is_the_colour_of_its_second() {
    for (name, file) in [("h264", COLOURS), ("fragments", FRAGMENTS), ("hevc", HEVC)] {
        let f = frames(file.to_vec()).unwrap();
        assert_eq!(f.len(), 120, "{name}");
        // Written in fragments, a file has no edit list to take off the
        // delay its B-frames need.
        let start = f[0].0;
        assert!(start.abs() < 0.001 || (name == "fragments" && start < 0.07), "{name} starts at {start}");
        for (i, (at, rgb)) in f.iter().enumerate() {
            assert!((at - start - i as f64 / 30.).abs() < 0.002, "{name}: frame {i} at {at}");
            assert_eq!(colour(*rgb), NAMES[i / 30], "{name}: frame {i} is {rgb:?}");
        }
    }
}

/// The demo's clips, which a Mac's encoder made.
#[test]
fn a_macs_videos_decode() {
    let flight = File::new(FLIGHT);
    let p = probe(&flight.0, (240, 240)).unwrap();
    assert_eq!((p.width, p.height), (480, 270));
    assert!((p.duration.unwrap() - 4.).abs() < 0.1, "{:?}", p.duration);
    let (w, h, px) = p.poster.unwrap();
    assert_eq!((w, h, px.len()), (240, 135, 240 * 135 * 4), "fitted, its shape kept");
    // The first frame: the moon low on the left, a dark sky round it.
    let sky = &px[((10 * w + 200) * 4) as usize..][..4];
    assert!(sky[2] < 60 && sky[0] > 60, "a night sky (BGRA): {sky:?}");
    let blink = frames(BLINK.to_vec()).unwrap();
    assert!(blink.len() > 20 && blink.windows(2).all(|w| w[0].0 < w[1].0), "{} frames", blink.len());
}

/// Without its place and camera, as we send it (`crate::clean_media`), each
/// has the same frames at the same times.
#[test]
fn what_we_send_plays_the_same() {
    for b in [COLOURS, FRAGMENTS, HEVC, FLIGHT, BLINK] {
        let out = crate::clean_media::clean(b.to_vec()).unwrap();
        assert!(out != b, "there was something to take out");
        assert!(frames(out).unwrap() == frames(b.to_vec()).unwrap());
    }
}

#[test]
fn what_a_file_is_before_it_plays() {
    let f = File::new(HEVC);
    let p = probe(&f.0, (4000, 4000)).unwrap();
    assert_eq!((p.width, p.height, p.turned), (320, 180, false));
    let (w, h, px) = p.poster.unwrap();
    assert_eq!((w, h), (320, 180), "never drawn bigger than it is");
    assert_eq!(colour([px[2], px[1], px[0]]), "red");
    assert_eq!(probe(&f.0.with_extension("none"), (10, 10)), Err(Why::Unreadable));
}

/// A phone held upright records on its side, with a quarter turn to undo.
#[test]
fn sideways_videos_are_turned_upright() {
    let one = 0x0001_0000u32;
    let matrix: Vec<u8> = [0, one, 0, one.wrapping_neg(), 0].iter().flat_map(|v| v.to_be_bytes()).collect();
    let f = File::new(&patched(COLOURS, b"tkhd", 0, 40, &matrix));
    let p = probe(&f.0, (90, 90)).unwrap();
    assert_eq!((p.width, p.height), (180, 320));
    assert_eq!(p.poster.map(|p| (p.0, p.1)), Some((51, 90)));
}

/// A trimmed video (its edit list starts mid-way) starts where it was cut.
#[test]
fn a_trimmed_video_starts_at_its_cut() {
    // The first edit: 1.5 s from 1.25 s into the media.
    let elst = find(COLOURS, b"elst", 0);
    let mdhd = find(COLOURS, b"mdhd", 0);
    let scale = u32::from_be_bytes(COLOURS[mdhd + 16..mdhd + 20].try_into().unwrap());
    let mvhd = find(COLOURS, b"mvhd", 0);
    let movie = u32::from_be_bytes(COLOURS[mvhd + 16..mvhd + 20].try_into().unwrap());
    let start = u32::from_be_bytes(COLOURS[elst + 16..elst + 20].try_into().unwrap());
    let mut f = COLOURS.to_vec();
    f[elst + 12..elst + 16].copy_from_slice(&(movie * 3 / 2).to_be_bytes());
    f[elst + 16..elst + 20].copy_from_slice(&(start + scale * 5 / 4).to_be_bytes());
    let got = frames(f).unwrap();
    assert!(got[0].0 <= 0. && got[0].0 > -0.04, "{:?}", got[0]);
    assert_eq!(colour(got[0].1), "green");
    let (at, rgb) = got.last().unwrap();
    assert!((at - 1.48).abs() < 0.03, "{at}");
    assert_eq!(colour(*rgb), "blue");
}

// ------------------------------------------------------- hostile and broken

/// A file that didn't all arrive plays as far as it goes; one without its
/// index, or a frame, says it's damaged. None hangs or panics.
#[test]
fn a_file_cut_short_plays_as_far_as_it_goes() {
    for file in [COLOURS, FRAGMENTS, HEVC] {
        let whole = frames(file.to_vec()).unwrap().len();
        for tenths in 0..10 {
            let cut = file[..file.len() * tenths / 10].to_vec();
            match frames(cut) {
                Ok(f) => {
                    // (The end of a file may be all sound.)
                    assert!(!f.is_empty() && f.len() < whole + tenths / 6, "{tenths}/10: {} frames", f.len());
                    assert!(f.iter().all(|(at, rgb)| colour(*rgb) == NAMES[(at - f[0].0 + 0.001) as usize]), "{tenths}/10");
                }
                Err(why) => assert_eq!(why, Why::Damaged, "{tenths}/10"),
            }
        }
    }
    let half = File::new(&COLOURS[..COLOURS.len() * 6 / 10]);
    let p = probe(&half.0, (100, 100)).unwrap();
    assert!(p.duration.is_some_and(|d| d > 0.5 && d < 4.), "{:?}", p.duration);
}

#[test]
fn over_a_limit_it_isnt_decoded() {
    // An empty file 101 MB long (it takes no room on the disk).
    let big = File::new(b"");
    std::fs::OpenOptions::new().write(true).open(&big.0).unwrap().set_len(MOST_BYTES + 1).unwrap();
    assert_eq!(probe(&big.0, (10, 10)), Err(Why::TooBig));
    // An index that says 8K.
    let wide = patched(COLOURS, b"avc1", 1, 24, &[0x1e, 0x00, 0x10, 0xe0]);
    assert_eq!(frames(wide).unwrap_err(), Why::TooLarge(7680, 4320));
    // One that says each frame lasts an hour.
    let long = patched(COLOURS, b"stts", 0, 12, &(15_360u32 * 3600).to_be_bytes());
    let long = patched(&long, b"elst", 0, 8, &[0; 4]);
    assert_eq!(frames(long).unwrap_err(), Why::TooLong);
    // One that claims four billion frames, in a table and out of one.
    for same in [0u8, 1] {
        let many = patched(COLOURS, b"stsz", 0, 4, &[0, 0, 0, same, 0xff, 0xff, 0xff, 0xff]);
        assert_eq!(frames(many).unwrap_err(), Why::TooLong);
    }
    let many = patched(FRAGMENTS, b"trun", 0, 4, &[0xff; 4]);
    assert!(frames(many).is_err());
}

/// The stream's own parameter sets are held to the limits, whatever the
/// index says: in `avcC`, and in `hvcC`.
#[test]
fn a_stream_that_asks_for_a_huge_picture_isnt_decoded() {
    // Baseline, 16384×16384, one reference: an SPS made by hand.
    let mut bits = String::from("01000010") + "00000000" + "00110011";
    let ue = |v: u32| {
        let b = format!("{:b}", v + 1);
        "0".repeat(b.len() - 1) + &b
    };
    for part in [ue(0), ue(0), ue(2), ue(1), "0".into(), ue(1023), ue(1023), "1".into(), "1".into(), "0".into(), "0".into(), "1".into()] {
        bits += &part;
    }
    while bits.len() % 8 != 0 {
        bits.push('0');
    }
    let sps: Vec<u8> = std::iter::once(0x67).chain(bits.as_bytes().chunks(8).map(|c| u8::from_str_radix(std::str::from_utf8(c).unwrap(), 2).unwrap())).collect();
    // It takes the place of the file's own, whose length it's padded to.
    let avcc = find(COLOURS, b"avcC", 0);
    let len = usize::from(u16::from_be_bytes([COLOURS[avcc + 10], COLOURS[avcc + 11]]));
    assert!(sps.len() <= len, "{} into {len}", sps.len());
    let mut padded = sps;
    padded.resize(len, 0);
    let f = patched(COLOURS, b"avcC", 0, 8, &padded);
    assert_eq!(frames(f).unwrap_err(), Why::TooLarge(16384, 16384));
}

#[test]
fn formats_it_doesnt_decode_are_named() {
    // stsd's entry (the first `avc1` is ftyp's brand).
    let named = |kind: &[u8; 4]| {
        let mut f = COLOURS.to_vec();
        let at = find(&f, b"avc1", 1);
        f[at..at + 4].copy_from_slice(kind);
        frames(f).unwrap_err()
    };
    assert_eq!(named(b"vp09"), Why::Format(Format::Named("VP9")));
    assert_eq!(named(b"av01"), Why::Format(Format::Named("AV1")));
    assert_eq!(named(b"apcn"), Why::Format(Format::Named("ProRes")));
    assert_eq!(frames(b"\x1a\x45\xdf\xa3\x01\x00\x00\x00\x00\x00\x00\x23\x42\x86".to_vec()).unwrap_err(), Why::Format(Format::Named("WebM")));
    assert_eq!(frames(b"not a video at all, whatever it's called".to_vec()).unwrap_err(), Why::Damaged);
    assert_eq!(frames(vec![]).unwrap_err(), Why::Damaged);
}

/// Bytes changed at random, in the index and in the pictures: each file
/// plays, plays in part or says why not, and never panics or runs on.
#[test]
fn damage_never_gets_out() {
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut random = move |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let start = Instant::now();
    let (mut played, mut refused) = (0, 0);
    for round in 0..120 {
        let file = [COLOURS, FRAGMENTS, HEVC][round % 3];
        let mut f = file.to_vec();
        // Half the rounds touch only the pictures.
        let from = if round % 2 == 0 { 0 } else { f.len() / 3 };
        for _ in 0..1 + random(12) {
            let at = from + random(f.len() - from);
            f[at] = random(256) as u8;
        }
        match std::panic::catch_unwind(|| frames(f)) {
            Ok(Ok(_)) => played += 1,
            Ok(Err(_)) => refused += 1,
            Err(_) => panic!("round {round} panicked"),
        }
    }
    assert!(played > 30 && refused > 5, "{played} played, {refused} refused");
    assert!(start.elapsed() < Duration::from_secs(120), "{:?}", start.elapsed());
}

// --------------------------------------------------------------- the player

/// A clock the test moves.
#[derive(Clone)]
struct Hands(Instant, Arc<AtomicU64>);

impl Hands {
    fn new() -> Self {
        Hands(Instant::now(), Arc::default())
    }
    fn on(&self, ms: u64) {
        self.1.fetch_add(ms, Ordering::SeqCst);
    }
    fn open(&self, file: &File, opts: Opts, sound: Option<OpenSound>) -> Player {
        let h = self.clone();
        Player::with_clock(&file.0, opts, sound, Arc::new(move || h.0 + Duration::from_millis(h.1.load(Ordering::SeqCst))))
    }
}

/// Wait for the player's thread to get there (it's another thread, so not
/// at once; never, and the test fails).
fn until<T>(what: &str, mut get: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(t) = get() {
            return t;
        }
        assert!(start.elapsed() < Duration::from_secs(60), "never: {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// The picture there is now is `name`: earlier ones may come first.
fn shows(p: &Player, name: &str) {
    let mut last = "nothing";
    until(&format!("{name}, but {last}"), || {
        let pic = p.picture()?;
        let i = ((pic.h / 2 * pic.w + pic.w / 2) * 4) as usize;
        last = colour([pic.bgra[i + 2], pic.bgra[i + 1], pic.bgra[i]]);
        (last == name).then_some(())
    });
}

const SMALL: Opts = Opts { looping: false, muted: false, size: Some((32, 18)), turned: false };

#[test]
fn plays_pauses_seeks_and_ends() {
    let (file, hands) = (File::new(COLOURS), Hands::new());
    // Its sound has nowhere to play: the computer's clock keeps time.
    let p = hands.open(&file, SMALL, None);
    until("ready", || p.status().ready.then_some(()));
    let s = p.status();
    assert!((s.duration.unwrap() - 4.).abs() < 0.05 && !s.playing && !s.ended && !s.failed, "{s:?}");
    shows(&p, "red");
    // Paused, time changes nothing.
    hands.on(1500);
    assert_eq!(p.status().position, 0.);
    assert!(p.picture().is_none());

    p.play();
    assert!(p.waiting(), "the button changes with it");
    hands.on(1500);
    shows(&p, "green");
    assert!((p.status().position - 1.5).abs() < 0.001);
    p.pause();
    hands.on(5000);
    let s = p.status();
    assert!(!s.playing && (s.position - 1.5).abs() < 0.001, "{s:?}");

    // A seek shows its picture while paused, back as well as on.
    p.seek(2.5);
    assert_eq!(p.status().position, 2.5);
    shows(&p, "blue");
    p.seek(0.5);
    shows(&p, "red");
    assert!(!p.status().playing);
    // Dragged about, it's the last place that counts.
    for at in [3.5, 1.5, 0.2, 2.7] {
        p.seek(at);
    }
    shows(&p, "blue");
    assert_eq!(p.status().position, 2.7);

    // To the end, where it stops on its last frame.
    p.play();
    until("playing again", || {
        hands.on(1);
        (p.status().position > 2.71).then_some(())
    });
    hands.on(700);
    shows(&p, "white");
    hands.on(60_000);
    let s = p.status();
    assert!(s.ended && !s.playing && s.position == s.duration.unwrap(), "{s:?}");
    // Played again, it's from the start.
    p.play();
    shows(&p, "red");
    assert!(p.status().playing && p.status().position < 1.);
    // Past the end is the end.
    p.pause();
    p.seek(99.);
    shows(&p, "white");
    assert!(p.status().ended);
}

/// A computer too slow for a video, or busy: it goes on from where the
/// clock is, not through every frame it missed.
#[test]
fn far_behind_it_goes_on_from_now() {
    let (file, hands) = (File::new(COLOURS), Hands::new());
    let p = hands.open(&file, SMALL, None);
    p.play();
    shows(&p, "red");
    hands.on(3500);
    // From the sync frame at 3 s: at most what was decoded ahead comes
    // before it.
    let mut others = 0;
    until("the white", || {
        let pic = p.picture()?;
        let i = ((pic.h / 2 * pic.w + pic.w / 2) * 4) as usize;
        let c = colour([pic.bgra[i + 2], pic.bgra[i + 1], pic.bgra[i]]);
        others += u32::from(c != "white");
        (c == "white").then_some(())
    });
    assert!(others <= 4, "{others} old pictures first");
    assert!(p.status().playing);
}

#[test]
fn a_gif_loops_without_a_sound() {
    let (file, hands) = (File::new(COLOURS), Hands::new());
    let opened = Arc::new(AtomicU64::new(0));
    let o = opened.clone();
    let out: OpenSound = Box::new(move |_| {
        o.fetch_add(1, Ordering::SeqCst);
        None
    });
    let p = hands.open(&file, Opts { looping: true, muted: true, ..SMALL }, Some(out));
    p.play();
    shows(&p, "red");
    let d = p.status().duration.unwrap();
    for round in 0..3 {
        for (i, name) in NAMES.iter().enumerate() {
            let to = d * f64::from(round) + i as f64 + 0.5;
            let at = hands.1.load(Ordering::SeqCst);
            hands.on((to * 1000.) as u64 - at);
            shows(&p, name);
            let s = p.status();
            assert!(s.playing && !s.ended && s.position < d, "{s:?}");
        }
    }
    // The computer slept through a thousand rounds: it goes on from now.
    hands.on((d * 1_000_000.) as u64);
    shows(&p, "white");
    assert_eq!(opened.load(Ordering::SeqCst), 0, "GIFs open no sound output");
    assert_eq!(p.silent(), None);
}

/// The sound is the clock, and its tone is heard with the green and the
/// white: what the output was given is measured where it was given it.
#[test]
fn sound_and_picture_keep_together() {
    const RATE: u32 = 44_100; // not the file's 48,000
    let (file, hands) = (File::new(COLOURS), Hands::new());
    let out = Arc::new(Mutex::new(None::<SoundOut>));
    let o = out.clone();
    let p = hands.open(
        &file,
        SMALL,
        Some(Box::new(move |s| {
            *o.lock().unwrap() = Some(s);
            Some((RATE, Box::new(())))
        })),
    );
    until("ready", || p.status().ready.then_some(()));
    assert_eq!(p.silent(), None);
    let out = out.lock().unwrap().clone().expect("the output opened");
    // Ten milliseconds of sound a turn, as a device asks for them, once
    // they're decoded (this clock runs faster than any device's).
    let turn = |loud: &mut Vec<f32>| {
        until("sound decoded", || (p.buffered() >= 441).then_some(()));
        let mut buf = [0f32; 882];
        out.fill(&mut buf, 2, Duration::ZERO);
        hands.on(10);
        loud.push(buf.iter().map(|s| s * s).sum::<f32>() / 882.);
        assert!(buf.chunks(2).all(|f| (f[0] - f[1]).abs() < 0.01), "the same on both sides");
    };
    let mut heard = vec![];
    turn(&mut heard);
    assert_eq!((heard[0], p.status().position), (0., 0.), "paused");

    p.play();
    heard.clear();
    while p.status().playing {
        // The clock waits for the first picture.
        let before = p.status().position;
        turn(&mut heard);
        let at = p.status().position;
        if at <= before {
            assert_eq!((before, heard.pop()), (0., Some(0.)), "it never stands once it's going");
            continue;
        }
        if let Some(pic) = p.picture() {
            let i = ((pic.h / 2 * pic.w + pic.w / 2) * 4) as usize;
            let c = colour([pic.bgra[i + 2], pic.bgra[i + 1], pic.bgra[i]]);
            assert!(NAMES[..=(at as usize).min(3)].contains(&c), "{c}, early, at {at}");
        }
        if heard.len() % 100 == 50 {
            shows(&p, NAMES[heard.len() / 100]);
        }
    }
    assert!((heard.len() as i32 - 400).abs() <= 1, "4 s of 10 ms turns: {}", heard.len());
    for (i, loud) in heard.iter().enumerate() {
        let at = i as f64 / 100.;
        // Clear of the changes, which the encoder smears.
        if at % 1. > 0.1 && at % 1. < 0.9 {
            assert_eq!(*loud > 1e-4, at as usize % 2 == 1, "at {at}: {loud}");
        }
    }

    // Muted, it plays on in silence; a seek starts the sound where it went.
    p.set_muted(true);
    p.seek(1.4);
    p.play();
    let mut muted = vec![];
    until("the clock runs from 1.4", || {
        turn(&mut muted);
        (p.status().position > 1.45).then_some(())
    });
    assert!(muted.iter().all(|l| *l == 0.) && p.status().muted);
    p.set_muted(false);
    let mut back = vec![];
    until("heard again", || {
        turn(&mut back);
        (*back.last().unwrap() > 1e-4).then_some(())
    });
    assert!(p.status().position < 1.9, "in the green: {}", p.status().position);

    // The output goes (its device was unplugged): the picture plays on.
    let at = p.status().position;
    hands.on(1100);
    until("the computer's clock", || {
        hands.on(10);
        (p.status().position > at + 0.3).then_some(())
    });
    assert_eq!(p.silent().as_deref(), Some(NO_OUTPUT.text()));
}

/// A video whose sound is in another format plays, and says so; so does
/// one with nowhere to play it.
#[test]
fn a_video_plays_without_its_sound() {
    let mut opus = COLOURS.to_vec();
    let at = find(&opus, b"mp4a", 0);
    opus[at..at + 4].copy_from_slice(b"Opus");
    for (bytes, says) in [(opus.as_slice(), "This video's sound is Opus, which doesn't play here"), (COLOURS, NO_OUTPUT.text())] {
        let (file, hands) = (File::new(bytes), Hands::new());
        let p = hands.open(&file, SMALL, Some(Box::new(|_| None)));
        until("ready", || p.status().ready.then_some(()));
        assert_eq!(p.silent().as_deref(), Some(says));
        p.play();
        shows(&p, "red");
        hands.on(1500);
        shows(&p, "green");
    }
}

#[test]
fn a_video_that_cant_play_says_why() {
    let file = File::new(&COLOURS[..COLOURS.len() / 20]);
    let p = Player::open(&file.0, SMALL, None);
    p.play();
    until("it fails", || p.status().failed.then_some(()));
    assert_eq!(p.why(), Some(Why::Damaged));
    assert!(!p.status().playing && p.picture().is_none());
    // And nothing it's asked to do then does any harm.
    p.play();
    p.seek(2.);
    p.pause();
    assert!(p.status().failed && !p.status().playing);
}

/// A browser has no other player: what won't play is downloaded.
#[test]
fn where_else_it_plays() {
    assert!(elsewhere(DesktopOs::Web).starts_with("Download"));
    assert_eq!(elsewhere(DesktopOs::Mac), ELSEWHERE.text());
}
