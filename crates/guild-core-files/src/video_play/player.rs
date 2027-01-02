//! Our own video player: one thread a video reads, decodes and shrinks its
//! frames a few ahead of when they show, and decodes its sound half a
//! second ahead; the app asks for the picture to draw now, and its sound
//! output for the next samples. The sound is the clock, since a skip in it
//! is heard and a frame a moment late isn't seen; with none (a GIF, a
//! silent video, no output) it's the computer's.
//!
//! It keeps to the rules the Mac's player does ([`super::ended`] and the
//! rest): a looping one starts over at its end, any other stops there on
//! its last frame and plays from the start again; a seek shows the frame at
//! that time, playing or not.

use super::decode::Frames;
use super::mp4;
use super::picture::{Picture, Yuv};
use super::sound::Voice;
use super::{Opts, Probe, Status, Why};
use std::any::Any;
use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Pictures made ahead of when they show.
const AHEAD: usize = 3;
/// Sound decoded ahead, in seconds.
const SOUND_AHEAD: f64 = 0.5;
/// A frame this late isn't made into a picture, unless none has been for
/// [`AT_LEAST`], and the frames after it that no other needs aren't
/// decoded: the time goes to catching up.
const LATE: f64 = 0.1;
const AT_LEAST: Duration = Duration::from_millis(60);
/// This far behind, decoding jumps to the last frame it can start from.
const FAR_BEHIND: f64 = 1.;
/// A sound output that hasn't asked for samples for this long is gone (its
/// device unplugged): the computer's clock takes over.
const OUTPUT_GONE: Duration = Duration::from_secs(1);

/// What gives a player the time: the system's, or a test's own.
type Clock = Arc<dyn Fn() -> Instant + Send + Sync>;

/// Opens the app's sound output for a video that has sound: it asks the
/// [`SoundOut`] for samples until what it returns with is dropped. Its
/// rate, or None if nothing opens. Called on the player's own thread, where
/// what it returns stays.
pub type OpenSound = Box<dyn FnOnce(SoundOut) -> Option<(u32, Box<dyn Any>)> + Send>;

pub struct Player {
    shared: Arc<Shared>,
}

struct Shared {
    state: Mutex<State>,
    wake: Condvar,
    clock: Clock,
}

struct State {
    looping: bool,
    muted: bool,
    stop: bool,
    /// Asked to play, and not at the end.
    playing: bool,
    ready: bool,
    why: Option<Why>,
    /// Seconds; 0 until it's ready.
    duration: f64,

    /// The clock: it read `at` at `since`, or stands there (paused, or
    /// waiting for sound or a picture). It never shows less than `least`.
    at: f64,
    since: Option<Instant>,
    least: f64,
    /// Nothing of where it was sent has been decoded yet, so it waits.
    waiting: bool,

    /// Where to go on from, for the player's thread. `seeks` counts them,
    /// so what was decoded for the last place isn't shown at the next.
    seek: Option<f64>,
    seeks: u64,
    pictures: VecDeque<(f64, Picture)>,
    /// The picture for where it was sent was taken; until then the first
    /// one is it, whatever the clock says.
    shown: bool,

    sound: Option<Sound>,
    /// Why its sound doesn't play, for the mute button.
    silent: Option<String>,
    /// Whether it was playing when the picture was last asked for: what's
    /// on the screen.
    drawn: bool,
}

/// The sound waiting for the output.
struct Sound {
    rate: u32,
    buf: VecDeque<[f32; 2]>,
    /// When the first of them plays, in seconds.
    head: f64,
    /// The file has no more: silence from here.
    done: bool,
    /// The output asked last.
    asked: Option<Instant>,
    gone: bool,
}

impl State {
    fn position(&self, now: Instant) -> f64 {
        let at = match self.since {
            Some(s) if now >= s => self.at + (now - s).as_secs_f64(),
            // The output plays what it was given a moment from now.
            Some(s) => self.at - (s - now).as_secs_f64(),
            None => self.at,
        };
        at.max(self.least)
    }

    /// Whether the sound output keeps the time.
    fn heard(&self) -> bool {
        self.sound.as_ref().is_some_and(|s| !s.gone)
    }

    fn stand(&mut self, at: f64) {
        (self.at, self.least, self.since) = (at, at, None);
    }

    /// Start the clock where it stands, if it's the computer's.
    fn run(&mut self, now: Instant) {
        if self.playing && !self.waiting && !self.heard() && self.since.is_none() {
            self.since = Some(now);
        }
    }

    /// What time has done: the end reached, a sound output gone.
    fn settle(&mut self, now: Instant) {
        if self.playing && !self.waiting {
            if let Some(s) = self.sound.as_mut().filter(|s| !s.gone) {
                let asked = *s.asked.get_or_insert(now);
                if now.saturating_duration_since(asked) > OUTPUT_GONE {
                    s.gone = true;
                    self.silent = Some(super::NO_OUTPUT.text().into());
                    let at = self.position(now);
                    self.stand(at);
                }
            }
            self.run(now);
        }
        if self.ready && self.playing && !self.looping && self.position(now) >= self.duration {
            self.playing = false;
            self.stand(self.duration);
        }
    }

    fn go(&mut self, to: f64) {
        self.stand(to);
        self.seek = Some(to);
        self.seeks += 1;
        self.waiting = true;
        self.shown = false;
        self.pictures.clear();
        if let Some(s) = &mut self.sound {
            s.buf.clear();
            s.head = to;
            s.done = false;
            s.asked = None;
        }
    }

    fn status(&self, now: Instant) -> Status {
        let duration = self.ready.then_some(self.duration);
        let mut at = self.position(now).max(0.);
        if self.looping && self.duration > 0. {
            at %= self.duration;
        }
        Status {
            ready: self.ready,
            failed: self.why.is_some(),
            playing: self.playing,
            ended: super::ended(self.looping, at, duration),
            muted: self.muted,
            position: super::shown_position(at, duration),
            duration,
        }
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn now(&self) -> Instant {
        (self.clock)()
    }
}

impl Player {
    /// Play the file at `path`, paused at its start. It returns at once:
    /// the file is read on the player's own thread, and `status` says when
    /// it's ready or can't play. `sound` opens the output for a video that
    /// has any (never a looping one: GIFs are silent).
    pub fn open(path: &Path, opts: Opts, sound: Option<OpenSound>) -> Player {
        Self::with_clock(path, opts, sound, Arc::new(Instant::now))
    }

    pub(super) fn with_clock(path: &Path, opts: Opts, sound: Option<OpenSound>, clock: Clock) -> Player {
        let state = State {
            looping: opts.looping,
            muted: opts.muted,
            stop: false,
            playing: false,
            ready: false,
            why: None,
            duration: 0.,
            at: 0.,
            since: None,
            least: 0.,
            waiting: true,
            seek: None,
            seeks: 0,
            pictures: VecDeque::new(),
            shown: false,
            sound: None,
            silent: None,
            drawn: false,
        };
        let shared = Arc::new(Shared { state: Mutex::new(state), wake: Condvar::new(), clock });
        let (s, path) = (shared.clone(), path.to_path_buf());
        let sound = sound.filter(|_| !opts.looping);
        let run = move || {
            // A fault in a decoder is a video that won't play, not a crash.
            let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| Reel::open(&path).and_then(|r| r.run(&s, opts, sound))));
            let why = match ran {
                Ok(Ok(())) => return,
                Ok(Err(why)) => why,
                Err(_) => Why::Damaged,
            };
            let now = s.now();
            let mut st = s.lock();
            let at = st.position(now);
            st.stand(at);
            (st.why, st.playing) = (Some(why), false);
        };
        if std::thread::Builder::new().name("video".into()).spawn(run).is_err() {
            shared.lock().why = Some(Why::Unreadable);
        }
        Player { shared }
    }

    fn state(&self) -> (MutexGuard<'_, State>, Instant) {
        let now = self.shared.now();
        let mut st = self.shared.lock();
        st.settle(now);
        (st, now)
    }

    /// Play, from the start again if it's at its end.
    pub fn play(&self) {
        let (mut st, now) = self.state();
        if st.why.is_some() {
            return;
        }
        if st.status(now).ended {
            st.go(0.);
        }
        if !st.playing {
            st.playing = true;
            if let Some(s) = &mut st.sound {
                s.asked = None;
            }
        }
        st.run(now);
        self.shared.wake.notify_all();
    }

    pub fn pause(&self) {
        let (mut st, now) = self.state();
        let at = st.position(now);
        st.stand(at);
        st.playing = false;
    }

    /// Go to `secs` in: the picture there shows, playing or not.
    pub fn seek(&self, secs: f64) {
        let (mut st, _) = self.state();
        let end = if st.ready { st.duration } else { f64::MAX };
        st.go(if secs.is_finite() { secs.clamp(0., end) } else { 0. });
        self.shared.wake.notify_all();
    }

    pub fn set_muted(&self, on: bool) {
        self.shared.lock().muted = on;
    }

    pub fn status(&self) -> Status {
        let (st, now) = self.state();
        st.status(now)
    }

    /// Why it can't play, once `status` says it failed.
    pub fn why(&self) -> Option<Why> {
        self.shared.lock().why.clone()
    }

    /// Why a video with sound plays without it.
    pub fn silent(&self) -> Option<String> {
        self.shared.lock().silent.clone()
    }

    /// There's something new to draw since `picture` was last asked: a
    /// picture whose time has come, or it stopped or started.
    pub fn waiting(&self) -> bool {
        let (st, now) = self.state();
        let at = st.position(now);
        st.drawn != st.playing || st.pictures.front().is_some_and(|p| !st.shown || p.0 <= at)
    }

    /// The picture to draw now, if it isn't the one taken last.
    pub fn picture(&self) -> Option<Picture> {
        let (mut st, now) = self.state();
        st.drawn = st.playing;
        let at = st.position(now);
        while st.pictures.len() > 1 && st.pictures[1].0 <= at {
            st.pictures.pop_front();
        }
        if !st.pictures.front().is_some_and(|p| !st.shown || p.0 <= at) {
            return None;
        }
        st.shown = true;
        self.shared.wake.notify_all();
        st.pictures.pop_front().map(|p| p.1)
    }
}

#[cfg(test)]
impl Player {
    /// Samples waiting for the output; all there'll ever be, at the end.
    pub(super) fn buffered(&self) -> usize {
        self.shared.lock().sound.as_ref().map_or(0, |s| if s.done { usize::MAX } else { s.buf.len() })
    }
}

impl Drop for Player {
    /// Its sound stops now; its thread and its file go when the thread
    /// next looks, a frame later at most.
    fn drop(&mut self) {
        let mut st = self.shared.lock();
        st.stop = true;
        st.pictures.clear();
        self.shared.wake.notify_all();
    }
}

/// Where the app's sound output gets what it plays.
#[derive(Clone)]
pub struct SoundOut(Arc<Shared>);

impl SoundOut {
    /// The next samples: `out` is filled with frames of `channels`
    /// interleaved, heard `delay` from now. Silence while it's paused,
    /// muted or waiting for the file.
    pub fn fill(&self, out: &mut [f32], channels: usize, delay: Duration) {
        out.fill(0.);
        let now = self.0.now();
        let mut st = self.0.lock();
        let st = &mut *st;
        let Some(s) = st.sound.as_mut() else { return };
        s.asked = Some(now);
        if s.gone || st.stop || !st.playing || st.waiting || channels == 0 {
            return;
        }
        let (start, mut n) = (s.head, 0usize);
        for frame in out.chunks_exact_mut(channels) {
            let Some(two) = s.buf.pop_front().or(s.done.then_some([0., 0.])) else { break };
            n += 1;
            if !st.muted {
                match frame {
                    [one] => *one = (two[0] + two[1]) / 2.,
                    [l, r, ..] => (*l, *r) = (two[0], two[1]),
                    [] => {}
                }
            }
        }
        s.head += n as f64 / f64::from(s.rate.max(1));
        let low = s.buf.len() < s.rate as usize / 4;
        if n == 0 {
            // Decoding fell behind: the clock stands until it catches up.
            let at = st.position(now);
            st.stand(at);
        } else {
            st.least = st.position(now).min(start);
            (st.at, st.since) = (start, Some(now + delay.min(OUTPUT_GONE)));
        }
        if low {
            self.0.wake.notify_all();
        }
    }
}

/// A file open, its frames coming in the order they show, and the frame to
/// show first: the newest at or before where it was sent.
struct Reel {
    frames: Frames,
    /// Where it was sent, in microseconds, until a frame past it comes.
    target: Option<i64>,
    /// Frames decoded and not given out yet: the newest up to the target,
    /// then the one past it.
    held: VecDeque<(i64, Yuv)>,
}

enum Step {
    Frame(i64, Yuv),
    /// None yet: ask again. One frame is decoded a call, so whoever asks
    /// can look up between them.
    More,
    End,
}

impl Reel {
    fn open(path: &Path) -> Result<Self, Why> {
        let mut file = std::fs::File::open(path).map_err(|_| Why::Unreadable)?;
        let movie = mp4::read(&mut file)?;
        Self::new(Box::new(std::io::BufReader::new(file)), movie)
    }

    fn new(src: Box<dyn mp4::Bytes>, movie: mp4::Movie) -> Result<Self, Why> {
        Ok(Reel { frames: Frames::new(src, movie)?, target: Some(0), held: VecDeque::new() })
    }

    fn go(&mut self, to: i64) -> Result<(), Why> {
        let i = self.frames.sync_before(to);
        self.frames.restart(i)?;
        self.target = Some(to);
        self.held.clear();
        Ok(())
    }

    /// The next frame to show; an error if nothing can be decoded.
    fn step(&mut self) -> Result<Step, Why> {
        if self.target.is_none() {
            if let Some((pts, f)) = self.held.pop_front() {
                return Ok(Step::Frame(pts, f));
            }
        }
        let next = self.frames.next()?;
        let Some(target) = self.target else { return Ok(next.map_or(Step::End, |(pts, f)| Step::Frame(pts, f))) };
        match next {
            Some(f) if f.0 <= target => {
                self.held.clear();
                self.held.push_back(f);
                return Ok(Step::More);
            }
            past => self.held.extend(past),
        }
        self.target = None;
        Ok(self.held.pop_front().map_or(Step::End, |(pts, f)| Step::Frame(pts, f)))
    }

    /// The first frame to show.
    fn first(&mut self) -> Result<(i64, Yuv), Why> {
        loop {
            match self.step()? {
                Step::Frame(pts, f) => return Ok((pts, f)),
                Step::More => {}
                Step::End => return Err(Why::Damaged),
            }
        }
    }

    /// The frame's size as it's shown.
    fn size(&self, f: &Yuv) -> (u32, u32) {
        f.upright(self.frames.movie.pixel, self.frames.movie.turn)
    }

    fn picture(&self, f: &Yuv, size: (u32, u32)) -> Picture {
        f.picture(size, self.frames.movie.turn, self.frames.colour())
    }

    /// The player's thread, until the player goes.
    fn run(mut self, shared: &Arc<Shared>, opts: Opts, open: Option<OpenSound>) -> Result<(), Why> {
        let duration = self.frames.movie.length() as f64 / 1e6;
        let sound = self.frames.movie.sound.take();
        // The first picture says whether it plays at all, before it's
        // called ready.
        let first = self.first()?;
        let size = opts.size.unwrap_or_else(|| self.size(&first.1));
        self.held.push_front(first);

        // The output stays here as long as this thread does.
        let mut _output: Option<Box<dyn Any>> = None;
        let (mut voice, mut silent) = (None, None);
        match (sound, open) {
            (Some(Ok(index)), Some(open)) => match open(SoundOut(shared.clone())) {
                Some((rate, output)) => {
                    _output = Some(output);
                    match Voice::new(index, rate) {
                        Ok(v) => voice = Some((v, rate)),
                        Err(name) => silent = Some(super::no_sound(&name)),
                    }
                }
                None => silent = Some(super::NO_OUTPUT.text().into()),
            },
            (Some(Err(name)), _) if !opts.looping => silent = Some(super::no_sound(&name)),
            _ => {}
        }
        {
            let mut st = shared.lock();
            st.duration = duration;
            st.ready = true;
            st.silent = silent;
            let to = st.seek.map_or(0., |s| s.min(duration));
            st.sound = voice.as_ref().map(|(_, rate)| Sound { rate: *rate, buf: VecDeque::new(), head: to, done: false, asked: None, gone: false });
            if st.seek.is_some() {
                st.go(to);
            }
        }
        // Each time round a loop is `duration` later on the clock.
        let (mut lap, mut ended, mut seeks) = (0f64, false, shared.lock().seeks);
        let mut made = Instant::now();
        let mut late = false;
        loop {
            let (now, st) = (shared.now(), shared.lock());
            if st.stop {
                return Ok(());
            }
            if let Some(to) = st.seek {
                seeks = st.seeks;
                drop(st);
                let to = (to * 1e6) as i64;
                self.go(to)?;
                if let Some((v, _)) = &mut voice {
                    v.seek(to);
                }
                (lap, ended, late) = (0., false, false);
                let mut st = shared.lock();
                // Unless it was sent somewhere else meanwhile.
                if st.seeks == seeks {
                    st.seek = None;
                }
                continue;
            }
            let more_sound = st.sound.as_ref().is_some_and(|s| !s.done && !s.gone && (s.buf.len() as f64) < SOUND_AHEAD * f64::from(s.rate));
            let more_pictures = !ended && st.pictures.len() < AHEAD;
            let (at, playing, waiting) = (st.position(now), st.playing, st.waiting);
            if !more_sound && !more_pictures {
                drop(shared.wake.wait_timeout(st, Duration::from_millis(100)).unwrap_or_else(|e| e.into_inner()));
                continue;
            }
            drop(st);

            if let (true, Some((v, _))) = (more_sound, &mut voice) {
                let bit = v.next(self.frames.source());
                let mut st = shared.lock();
                if let (true, Some(s)) = (st.seeks == seeks, st.sound.as_mut()) {
                    match bit {
                        Some(b) => s.buf.extend(b),
                        None => s.done = true,
                    }
                }
                continue;
            }

            // Too far behind to catch up frame by frame.
            if playing && !waiting && self.target.is_none() {
                let next = self.held.front().map(|f| f.0).or_else(|| self.frames.movie.frames.get(self.frames.at()).map(|s| s.pts));
                let now = ((at - lap) * 1e6) as i64;
                if next.is_some_and(|n| now - n > (FAR_BEHIND * 1e6) as i64) && self.frames.sync_before(now) > self.frames.at() {
                    self.go(now)?;
                }
            }
            self.frames.hurry = late;
            match self.step() {
                Ok(Step::Frame(pts, f)) => {
                    let shows = lap + pts as f64 / 1e6;
                    late = playing && !waiting && at - shows > LATE;
                    if late && made.elapsed() < AT_LEAST {
                        continue;
                    }
                    let picture = self.picture(&f, size);
                    made = Instant::now();
                    let now = shared.now();
                    let mut st = shared.lock();
                    if st.seeks == seeks {
                        st.pictures.push_back((shows, picture));
                        st.waiting = false;
                        st.run(now);
                    }
                }
                Ok(Step::More) => {}
                Ok(Step::End) if opts.looping && duration > 0. => {
                    // More than one round if it stood still for a while (the
                    // computer slept).
                    lap += duration * ((at - lap) / duration).floor().max(1.);
                    self.go(0)?;
                }
                Ok(Step::End) => {
                    ended = true;
                    let now = shared.now();
                    let mut st = shared.lock();
                    // Sent past the last picture there is: the clock still runs.
                    if st.seeks == seeks {
                        st.waiting = false;
                        st.run(now);
                    }
                }
                // The rest can't be read: what was shown stays, and the
                // clock runs out.
                Err(why) => {
                    tracing::warn!("a video stopped decoding: {why}");
                    ended = true;
                    shared.lock().waiting = false;
                }
            }
        }
    }
}

/// Read a video file: its upright size, length and first frame, the frame
/// fitted inside `max` pixels. It decodes, so not on the UI thread.
pub fn probe(path: &Path, max: (u32, u32)) -> Result<Probe, Why> {
    std::panic::catch_unwind(|| {
        let mut reel = Reel::open(path)?;
        let (_, f) = reel.first()?;
        let (width, height) = reel.size(&f);
        let shrink = (f64::from(max.0) / f64::from(width)).min(f64::from(max.1) / f64::from(height)).min(1.);
        let fit = |v: u32| ((f64::from(v) * shrink).round() as u32).max(1);
        let p = reel.picture(&f, (fit(width), fit(height)));
        Ok(Probe { width, height, duration: Some(reel.frames.movie.length() as f64 / 1e6), turned: false, poster: Some((p.w, p.h, p.bgra)) })
    })
    .unwrap_or(Err(Why::Damaged))
}

/// All of a file held in memory: each frame as it's shown (its time, its
/// picture `size` big) goes to `each`, then its sound is decoded. What the
/// tests and the fuzzer (fuzz/fuzz_targets/video_play.rs) put files through.
#[doc(hidden)]
pub fn decode_all(file: Vec<u8>, size: (u32, u32), mut each: impl FnMut(f64, Picture)) -> Result<(), Why> {
    let mut src = std::io::Cursor::new(file);
    let mut movie = mp4::read(&mut src)?;
    let voice = movie.sound.take().and_then(Result::ok).and_then(|s| Voice::new(s, 48_000).ok());
    let mut reel = Reel::new(Box::new(src), movie)?;
    loop {
        match reel.step()? {
            Step::Frame(pts, f) => each(pts as f64 / 1e6, reel.picture(&f, size)),
            Step::More => {}
            Step::End => break,
        }
    }
    if let Some(mut v) = voice {
        while v.next(reel.frames.source()).is_some() {}
    }
    Ok(())
}
