//! Room on Signal's servers. It gives an account so many uploads in hand and
//! one back every so often, and signal-cli's and ours ([`super::Uploader`])
//! come out of the same. When there's none, signal-cli fails the whole
//! message: here it's sent again once there is, the most urgent first (see
//! docs/design/bridges.md, No room on Signal's servers).
//!
//! That can't make two of it: signal-cli uploads all of a message's files
//! before it sends any of it (AttachmentHelper.uploadAttachments: "so callers
//! know that nothing has been sent yet"). Only those errors come here as
//! `RateLimited` and `Unreachable` (`map_error`).

use guild_core_signal::backend::{BResult, BackendError, FilesTurn};
use std::collections::VecDeque;
use std::future::Future;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;
use tokio::sync::Notify;
use tokio::time::Instant;

/// What's taken for the time Signal takes to give one back, to begin with.
/// On 2027-01-01 it was 7.5 s (142 files in 1,072 s, each told to wait).
/// Signal-Server's source has 1.2 s (RateLimiters.java, ATTACHMENT), but its
/// servers can be told otherwise.
pub const EACH: Duration = Duration::from_secs(10);
/// Never thought less than the source has, nor more than this.
const FASTEST: Duration = Duration::from_millis(1200);
const SLOWEST: Duration = Duration::from_secs(60);
/// What old files leave in hand: as many as a Discord message has at most.
const SPARE: u32 = 10;
/// So many files show how fast Signal gives places back.
const ENOUGH: u32 = 5;
/// But one that has waited so long goes before all but live messages: members
/// may ask for history all day.
const OLD: Duration = Duration::from_secs(60);

/// A live message waits no longer than this in all: what its files can't do,
/// its words may.
const LIVE: Duration = Duration::from_secs(45);
/// Nor do live messages together, in any [`LATELY`]: a bridge sends one at a
/// time, and whoever asked it to (Fletcher, for 120 s) waits for those before
/// it too.
const LIVE_TOGETHER: Duration = Duration::from_secs(75);
const LATELY: Duration = Duration::from_secs(120);
/// An app asks for the same history again after ten minutes at the earliest:
/// it isn't to get two.
const HISTORY: Duration = Duration::from_secs(570);
/// A picture is asked for again when its author next posts.
const PICTURE: Duration = Duration::from_secs(100);
/// A card's video: after so long, who read the post has gone on.
const VIDEO: Duration = Duration::from_secs(600);

/// signal-cli gets the places for all of a message's files first, in less
/// than this. After it, they're going up, and the next may ask.
const ASKING: Duration = Duration::from_secs(3);
/// Another trouble with an upload: a history answer goes again after this.
const TROUBLE: Duration = Duration::from_secs(30);

#[derive(Default)]
struct State {
    /// Messages waiting to ask, the most urgent and then the first to come
    /// next.
    line: Vec<(FilesTurn, u64)>,
    tickets: u64,
    /// Messages asking or going up.
    going: usize,
    /// One is asking for its places: if it's refused, so is the next.
    asking: bool,
    /// When there's room for one file, by what Signal last said and what has
    /// gone since. None: it never said to wait.
    one_at: Option<Instant>,
    each: Duration,
    /// A time when there was room for just one, and how many have gone since.
    measured: Option<(Instant, u32)>,
    /// When live messages had waited, and for how long.
    waited: VecDeque<(Instant, Duration)>,
    /// We're about to stop: nothing waits any more.
    closed: bool,
    so_far: SoFar,
}

/// What has gone, for the log.
#[derive(Clone, Debug, Default, PartialEq)]
struct SoFar {
    went: u32,
    /// Those of them that are live posts: no answer with history, no picture
    /// of an author's or a card's, and no card's video.
    live: u32,
    waited: u32,
    longest: Duration,
    given_up: u32,
    old: u32,
    refused: u32,
}

impl State {
    /// When there's room for `files`.
    fn room_at(&self, files: u32) -> Option<Instant> {
        self.one_at.map(|t| t + self.each * files.saturating_sub(1))
    }

    fn waited_lately(&mut self, now: Instant) -> Duration {
        while self.waited.front().is_some_and(|(t, _)| now.duration_since(*t) > LATELY) {
            self.waited.pop_front();
        }
        self.waited.iter().map(|(_, d)| *d).sum()
    }
}

pub struct Room {
    state: Mutex<State>,
    changed: Notify,
}

/// A message in line or on its way; it leaves when dropped.
struct Spot<'a> {
    room: &'a Room,
    me: (FilesTurn, u64),
    going: bool,
    asking: bool,
}

impl Room {
    pub fn new(each: Duration) -> Room {
        Room { state: Mutex::new(State { each, ..Default::default() }), changed: Notify::new() }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    /// The time Signal is thought to take to give one file's place back.
    pub fn each(&self) -> Duration {
        self.state().each
    }

    /// Whether no message of signal-cli's with files is waiting or going.
    pub fn quiet(&self) -> bool {
        let s = self.state();
        s.line.is_empty() && s.going == 0
    }

    /// How long until there's room for a file, as far as is known.
    pub fn full_for(&self) -> Duration {
        self.state().one_at.map_or(Duration::ZERO, |t| t.saturating_duration_since(Instant::now()))
    }

    /// Nothing waits from now on: who can go without its files does, and the
    /// rest gives up. For before we stop.
    pub fn close(&self) {
        self.state().closed = true;
        self.changed.notify_waiters();
    }

    /// What has gone so far, if anything has.
    pub fn so_far(&self) -> Option<String> {
        let s = self.state();
        let f = s.so_far.clone();
        (f != SoFar::default()).then(|| {
            let (longest, each) = (f.longest.as_secs(), s.each.as_secs_f64());
            format!(
                "Signal took {} messages with files ({} of them live posts; {} after a wait, {longest} s at most; {} given up) and {} old files; refused {} times; one each {each:.1} s",
                f.went, f.live, f.waited, f.given_up, f.old, f.refused
            )
        })
    }

    /// Signal said to wait so long. It leaves out the fractions.
    pub(super) fn refused(&self, d: Duration) {
        let (now, mut s) = (Instant::now(), self.state());
        s.so_far.refused += 1;
        let at = now + d.min(Duration::from_secs(24 * 3600)) + Duration::from_secs(1).min(s.each);
        s.one_at = Some(at);
        // From one time with room for just one to the next, Signal gave back
        // as many as went.
        match s.measured {
            Some((_, n)) if n < ENOUGH => {}
            Some((t, n)) => {
                s.each = (at.saturating_duration_since(t) / n).clamp(FASTEST.min(s.each), SLOWEST);
                s.measured = Some((at, 0));
            }
            None => s.measured = Some((at, 0)),
        }
        drop(s);
        self.changed.notify_waiters();
    }

    /// So many files went.
    fn used(&self, files: u32) {
        let now = Instant::now();
        let mut s = self.state();
        let each = s.each;
        // After a quiet time it had as many in hand as it gives at most, and
        // gave back no more: that's no measure.
        let quiet = s.one_at.is_some_and(|t| now.saturating_duration_since(t) > each * (2 * SPARE));
        s.measured = s.measured.filter(|_| !quiet).map(|(t, n)| (t, n + files));
        s.one_at = s.one_at.map(|t| (t + each * files).min(now + each));
    }

    /// An old file went: each time, we dare a little more, until we're
    /// refused and know again. Less of a little, once we have been.
    pub(super) fn used_by_old(&self) {
        self.used(1);
        let mut s = self.state();
        s.so_far.old += 1;
        s.each = (s.each * if s.one_at.is_some() { 997 } else { 990 } / 1000).max(FASTEST.min(s.each));
    }

    /// Until an old file may go: nothing else waits or is going, and there's
    /// enough in hand without it. After a while, before all but live messages.
    pub(super) async fn for_old(&self) {
        // Its rest after a refusal is no waiting for others.
        let rest = self.state().room_at(SPARE + 1).map_or(Duration::ZERO, |t| t.saturating_duration_since(Instant::now()));
        if tokio::time::timeout(OLD.max(rest + Duration::from_secs(1)), self.for_old_alone()).await.is_err() {
            let spot = self.join_as((FilesTurn::Live, u64::MAX));
            spot.wait(1, None).await;
        }
    }

    async fn for_old_alone(&self) {
        loop {
            let changed = self.changed.notified();
            let at = {
                let s = self.state();
                match s.room_at(SPARE + 1) {
                    _ if !s.line.is_empty() || s.going > 0 => None,
                    Some(t) if t > Instant::now() => Some(t),
                    _ => return,
                }
            };
            wait(changed, at).await;
        }
    }

    /// Send a message with so many `files` (`go`), again for as long as
    /// Signal has no room for them and it's worth waiting.
    pub(crate) async fn send<T, F: Future<Output = BResult<T>>>(&self, turn: FilesTurn, files: u32, go: impl Fn() -> F) -> BResult<T> {
        let mut spot = self.join(turn);
        let mut left = match turn {
            FilesTurn::Live => LIVE.min(LIVE_TOGETHER.saturating_sub(self.state().waited_lately(Instant::now()))),
            FilesTurn::History => HISTORY,
            FilesTurn::Picture => PICTURE,
            FilesTurn::Video => VIDEO,
        };
        let mut last = None;
        let begun = Instant::now();
        loop {
            let start = Instant::now();
            let room = spot.wait(files, Some(start + left)).await;
            let waited = start.elapsed();
            left = left.saturating_sub(waited);
            if turn == FilesTurn::Live && !waited.is_zero() {
                self.state().waited.push_back((Instant::now(), waited));
            }
            // A single file costs nothing to ask for. Of several, signal-cli
            // gets what there is before it's refused, and starts over.
            if !room && (last.is_some() || files > 1 || self.state().closed) {
                self.state().so_far.given_up += 1;
                return Err(last.unwrap_or(BackendError::RateLimited { retry_after: None }));
            }
            match spot.go(go()).await {
                Ok(v) => {
                    self.used(files);
                    let mut s = self.state();
                    s.so_far.went += 1;
                    s.so_far.live += u32::from(turn == FilesTurn::Live);
                    if last.is_some() {
                        let all = begun.elapsed();
                        tracing::info!("A message's files went after {} s ({turn:?})", all.as_secs());
                        s.so_far.waited += 1;
                        s.so_far.longest = s.so_far.longest.max(all);
                    }
                    return Ok(v);
                }
                Err(BackendError::RateLimited { retry_after: Some(d) }) => {
                    self.refused(d);
                    tracing::info!("Signal has no room for a message's files ({turn:?}): wait {} s", d.as_secs());
                    last = Some(BackendError::RateLimited { retry_after: Some(d) });
                    spot.back();
                }
                Err(BackendError::Unreachable) if turn == FilesTurn::History && !left.is_zero() => {
                    spot.back();
                    let d = TROUBLE.min(left);
                    tokio::time::sleep(d).await;
                    left -= d;
                    last = Some(BackendError::Unreachable);
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// Send words with a picture they can do without (a link's card's): with
    /// it (`go(true)`) if there's room for it right now, else without. The
    /// words wait for nothing.
    pub(crate) async fn send_if_room<T, F: Future<Output = BResult<T>>>(&self, go: impl Fn(bool) -> F) -> BResult<T> {
        {
            let mut spot = self.join(FilesTurn::Live);
            if spot.wait(1, Some(Instant::now())).await {
                match spot.go(go(true)).await {
                    Ok(v) => {
                        self.used(1);
                        self.state().so_far.went += 1;
                        return Ok(v);
                    }
                    Err(BackendError::RateLimited { retry_after: Some(d) }) => self.refused(d),
                    Err(BackendError::RateLimited { .. } | BackendError::Unreachable) => {}
                    Err(e) => return Err(e),
                }
            }
        }
        tracing::info!("A card goes without its picture: Signal has no room for it");
        go(false).await
    }

    fn join(&self, turn: FilesTurn) -> Spot<'_> {
        let ticket = {
            let mut s = self.state();
            s.tickets += 1;
            s.tickets
        };
        self.join_as((turn, ticket))
    }

    fn join_as(&self, me: (FilesTurn, u64)) -> Spot<'_> {
        self.state().line.push(me);
        Spot { room: self, me, going: false, asking: false }
    }
}

async fn wait(changed: impl Future<Output = ()>, at: Option<Instant>) {
    match at {
        Some(t) => drop(tokio::time::timeout_at(t, changed).await),
        None => changed.await,
    }
}

impl Spot<'_> {
    /// Until it's ours to ask, and there's room. False if that's not before
    /// `until`, or we're about to stop.
    async fn wait(&self, files: u32, until: Option<Instant>) -> bool {
        loop {
            let changed = self.room.changed.notified();
            let at = {
                let s = self.room.state();
                let now = Instant::now();
                let room = s.room_at(files).filter(|t| *t > now);
                if s.closed || until.is_some_and(|u| room.is_some_and(|t| t > u)) {
                    return false;
                }
                let behind = s.asking || s.line.iter().any(|o| *o < self.me);
                if !behind && room.is_none() {
                    return true;
                }
                if until.is_some_and(|u| now >= u) {
                    return false;
                }
                if behind { until } else { room }
            };
            wait(changed, at).await;
        }
    }

    /// Send: signal-cli asks for its places, and then the next may.
    async fn go<T>(&mut self, sent: impl Future<Output = BResult<T>>) -> BResult<T> {
        self.ask();
        tokio::pin!(sent);
        match tokio::time::timeout(ASKING, &mut sent).await {
            Ok(r) => r,
            Err(_) => {
                self.asked();
                sent.await
            }
        }
    }

    fn set(&mut self, in_line: bool, asking: bool) {
        let mut s = self.room.state();
        if in_line && self.going {
            s.line.push(self.me);
            s.going -= 1;
        } else if !in_line && !self.going {
            s.line.retain(|o| *o != self.me);
            s.going += 1;
        }
        if asking || self.asking {
            s.asking = asking;
        }
        (self.going, self.asking) = (!in_line, asking);
        drop(s);
        self.room.changed.notify_waiters();
    }

    fn ask(&mut self) {
        self.set(false, true);
    }

    fn asked(&mut self) {
        self.set(false, false);
    }

    fn back(&mut self) {
        self.set(true, false);
    }
}

impl Drop for Spot<'_> {
    fn drop(&mut self) {
        self.set(true, false);
        self.room.state().line.retain(|o| *o != self.me);
        self.room.changed.notify_waiters();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use FilesTurn::*;

    /// Signal, as far as this goes: some in hand, and one back every `each`.
    struct Signal {
        hand: Mutex<(f64, Instant)>,
        each: f64,
        /// What went, and when, in seconds since the start.
        went: Mutex<Vec<(&'static str, f64)>>,
        refused: Mutex<u32>,
        start: Instant,
    }

    impl Signal {
        fn new(hand: f64, each: f64) -> Arc<Signal> {
            let start = Instant::now();
            Arc::new(Signal { hand: Mutex::new((hand, start)), each, went: Default::default(), refused: Default::default(), start })
        }

        /// As signal-cli asks it: for each file in turn, and what it got
        /// before a refusal is gone.
        fn take(&self, files: u32) -> Result<(), Duration> {
            let mut h = self.hand.lock().unwrap();
            for _ in 0..files {
                let now = Instant::now();
                *h = ((h.0 + (now - h.1).as_secs_f64() / self.each).min(60.0), now);
                if h.0 < 1.0 - 1e-6 {
                    *self.refused.lock().unwrap() += 1;
                    return Err(Duration::from_secs(((1.0 - h.0) * self.each) as u64));
                }
                h.0 -= 1.0;
            }
            Ok(())
        }

        async fn send(&self, room: &Room, what: &'static str, turn: FilesTurn, files: u32) -> BResult<()> {
            room.send(turn, files, || async {
                self.take(files).map_err(|d| BackendError::RateLimited { retry_after: Some(d) })?;
                self.went.lock().unwrap().push((what, self.start.elapsed().as_secs_f64()));
                Ok(())
            })
            .await
        }

        async fn old(&self, room: &Room) {
            loop {
                tokio::time::sleep(room.each()).await;
                room.for_old().await;
                match self.take(1) {
                    Ok(()) => break room.used_by_old(),
                    Err(d) => room.refused(d),
                }
            }
            self.went.lock().unwrap().push(("old", self.start.elapsed().as_secs_f64()));
        }

        fn order(&self) -> Vec<&'static str> {
            self.went.lock().unwrap().iter().map(|(w, _)| *w).collect()
        }
    }

    /// The most urgent first, those alike in the order they came, and old
    /// files when nothing else waits.
    #[tokio::test(start_paused = true)]
    async fn the_most_urgent_goes_first() {
        let (signal, room) = (Signal::new(0.0, 7.5), Room::new(EACH));
        let after = |ms: u64| tokio::time::sleep(Duration::from_millis(ms));
        let r = tokio::join!(
            async { signal.old(&room).await },
            async { (after(1).await, signal.send(&room, "picture", Picture, 1).await).1 },
            async { (after(2).await, signal.send(&room, "history", History, 1).await).1 },
            async { (after(3).await, signal.send(&room, "history 2", History, 1).await).1 },
            async { (after(4).await, signal.send(&room, "post", Live, 1).await).1 },
            async { (after(5).await, signal.send(&room, "post 2", Live, 1).await).1 },
            async { signal.send(&room, "video", Video, 1).await },
        );
        assert!(r.1.is_ok() && r.2.is_ok() && r.3.is_ok() && r.4.is_ok() && r.5.is_ok() && r.6.is_ok());
        assert_eq!(signal.order(), ["post", "post 2", "history", "history 2", "picture", "video", "old"]);
        assert!(room.quiet());
    }

    /// Several files wait until there's room for them all: asked for sooner,
    /// they'd use up each place that comes back.
    #[tokio::test(start_paused = true)]
    async fn several_files_wait_for_room_for_all() {
        let (signal, room) = (Signal::new(0.0, 7.5), Room::new(EACH));
        signal.send(&room, "one", Live, 1).await.unwrap();
        signal.send(&room, "three", Live, 3).await.unwrap();
        assert_eq!(*signal.refused.lock().unwrap(), 1, "only the first had to ask to know");
        // More than it may wait for: it says so at once.
        let start = Instant::now();
        assert!(matches!(signal.send(&room, "ten", Live, 10).await, Err(BackendError::RateLimited { .. })));
        assert!(start.elapsed() < Duration::from_secs(1));
    }

    /// A card's picture never holds up its words: they go at once, with it
    /// or without.
    #[tokio::test(start_paused = true)]
    async fn words_dont_wait_for_their_cards_picture() {
        let (signal, room) = (Signal::new(1.0, 7.5), Room::new(EACH));
        let (signal, room) = (&signal, &room);
        let send = || async move {
            let start = Instant::now();
            let went = room
                .send_if_room(|with| async move {
                    if with {
                        signal.take(1).map_err(|d| BackendError::RateLimited { retry_after: Some(d) })?;
                    }
                    Ok(with)
                })
                .await;
            assert_eq!(start.elapsed(), Duration::ZERO);
            went.unwrap()
        };
        assert!(send().await, "there's room for one");
        assert!(!send().await, "Signal says there's none");
        assert!(!send().await, "and we know");
        assert_eq!(*signal.refused.lock().unwrap(), 1);
        tokio::time::sleep(Duration::from_secs(20)).await;
        // Someone's own photo is first.
        let (photo, with) = tokio::join!(signal.send(room, "photos", Live, 2), send());
        assert!(photo.is_ok() && !with);
        assert!(room.quiet());
        // Something else wrong is told, and nothing is sent twice.
        let times = Mutex::new(0);
        let r: BResult<()> = room.send_if_room(|_| async { *times.lock().unwrap() += 1; Err(BackendError::Conflict) }).await;
        assert!(r.is_err() && *times.lock().unwrap() == 1);
    }

    /// What waits holds a bridge up, and whoever waits for that: one live
    /// message for only so long, and so are they all together.
    #[tokio::test(start_paused = true)]
    async fn live_messages_dont_wait_for_long() {
        let (signal, room) = (Signal::new(0.0, 1e6), Room::new(EACH));
        let start = Instant::now();
        assert!(signal.send(&room, "never", Live, 1).await.is_err());
        assert!(start.elapsed() < LIVE + ASKING);
        let (signal, room) = (Signal::new(0.0, 40.0), Room::new(EACH));
        let mut waits = vec![];
        for _ in 0..4 {
            let start = Instant::now();
            let went = signal.send(&room, "post", Live, 1).await.is_ok();
            waits.push((went, start.elapsed().as_secs()));
        }
        let all: u64 = waits.iter().map(|(_, s)| s).sum();
        assert!(waits[0].0 && !waits[2].0 && all <= LIVE_TOGETHER.as_secs(), "{waits:?}");
        tokio::time::sleep(LATELY).await;
        signal.send(&room, "post", Live, 1).await.unwrap();
    }

    /// A history answer is patient, with every kind of trouble.
    #[tokio::test(start_paused = true)]
    async fn history_is_patient() {
        let (signal, room) = (Signal::new(0.0, 400.0), Room::new(EACH));
        signal.send(&room, "history", History, 1).await.unwrap();
        let tries = Mutex::new(0);
        let broken = |times| {
            let tries = &tries;
            move || async move {
                *tries.lock().unwrap() += 1;
                if *tries.lock().unwrap() > times { Ok(()) } else { Err(BackendError::Unreachable) }
            }
        };
        let room = Room::new(EACH);
        room.send(History, 1, broken(5)).await.unwrap();
        // Told to wait for hours, it says so at once.
        let (hours, start) = (Signal::new(0.0, 30_000.0), Instant::now());
        assert!(hours.send(&room, "history", History, 1).await.is_err() && start.elapsed() < ASKING);
        assert!(room.full_for() > Duration::from_secs(20_000));
        let room = Room::new(EACH);
        *tries.lock().unwrap() = 0;
        let start = Instant::now();
        assert!(room.send(History, 1, broken(999)).await.is_err() && start.elapsed() <= HISTORY + ASKING);
        // What may have arrived isn't sent again, by anyone.
        let unsure = Mutex::new(0);
        let r: BResult<()> = room.send(History, 1, || async { *unsure.lock().unwrap() += 1; Err(BackendError::Other("signal-cli timed out on send".into())) }).await;
        assert!(r.is_err() && *unsure.lock().unwrap() == 1);
    }

    /// The log says how many of what went were live posts.
    #[tokio::test(start_paused = true)]
    async fn live_posts_are_counted_by_themselves() {
        let (signal, room) = (Signal::new(9.0, 7.5), Room::new(EACH));
        for turn in [Live, History, Live, Picture, Video] {
            signal.send(&room, "it", turn, 1).await.unwrap();
        }
        let said = room.so_far().unwrap();
        assert!(said.starts_with("Signal took 5 messages with files (2 of them live posts; "), "{said}");
    }

    /// An old file doesn't go beside a message that's on its way: signal-cli
    /// asks for room for its files one by one, and would find less.
    #[tokio::test(start_paused = true)]
    async fn old_files_wait_for_a_message_on_its_way() {
        let (room, start) = (Room::new(EACH), Instant::now());
        room.for_old().await;
        assert!(start.elapsed().is_zero(), "there's nothing to wait for yet");
        let sent = room.send(Live, 3, || async {
            tokio::time::sleep(Duration::from_secs(20)).await;
            Ok(())
        });
        let old = async {
            tokio::time::sleep(Duration::from_secs(1)).await;
            room.for_old().await;
            start.elapsed().as_secs()
        };
        let (sent, old) = tokio::join!(sent, old);
        sent.unwrap();
        assert_eq!(old, 20);
    }

    /// Members who ask for history all the time leave an old file its turn
    /// now and then; and none of theirs is given up for it.
    #[tokio::test(start_paused = true)]
    async fn old_files_get_a_turn() {
        let (signal, room) = (Signal::new(0.0, 7.5), Room::new(EACH));
        let asks = || async {
            loop {
                signal.send(&room, "history", History, 1).await.unwrap();
            }
        };
        let all = async { tokio::join!(asks(), asks(), async { loop { signal.old(&room).await } }) };
        let _ = tokio::time::timeout(Duration::from_secs(3600), all).await;
        let old = signal.order().iter().filter(|w| **w == "old").count();
        assert!((30..120).contains(&old), "{old} of {}", signal.order().len());
    }

    /// Before we stop, what waits is told at once; what's on its way goes on.
    #[tokio::test(start_paused = true)]
    async fn nothing_waits_when_we_stop() {
        let (signal, room) = (Signal::new(0.0, 30.0), Room::new(EACH));
        let (post, history, going, ()) = tokio::join!(
            signal.send(&room, "post", Live, 1),
            signal.send(&room, "history", History, 1),
            async {
                tokio::time::sleep(Duration::from_secs(1)).await;
                // As one that went up for long when the others were refused.
                let _spot = { let mut s = room.join(Live); s.ask(); s.asked(); s };
                tokio::time::sleep(Duration::from_secs(9)).await;
                true
            },
            async {
                tokio::time::sleep(Duration::from_secs(5)).await;
                room.close();
            },
        );
        assert!(post.is_err() && history.is_err() && going && signal.start.elapsed() < Duration::from_secs(11));
        assert!(signal.send(&room, "later", Live, 1).await.is_err() && signal.order().is_empty());
        assert!(room.so_far().unwrap().contains("3 given up"), "{:?}", room.so_far());
    }

    /// A long copy beside now and then a post with two photos: once it has
    /// found out how fast Signal gives back, nearly every post goes at once,
    /// and the copy is hardly slower than it could be. Whatever Signal's
    /// speed is.
    #[tokio::test(start_paused = true)]
    async fn a_copy_leaves_room_for_posts() {
        for each in [7.5, 3.0, 15.0] {
            let (signal, room) = (Signal::new(60.0, each), Room::new(EACH));
            let waits = Mutex::new(vec![]);
            let hours = Duration::from_secs_f64(each * 1000.0);
            let _ = tokio::time::timeout(hours, async {
                tokio::join!(
                    async { loop { signal.old(&room).await } },
                    async {
                        loop {
                            tokio::time::sleep(Duration::from_secs_f64(each * 20.0)).await;
                            let start = Instant::now();
                            let went = signal.send(&room, "post", Live, 2).await.is_ok();
                            waits.lock().unwrap().push((went, start.elapsed().as_secs_f64()));
                        }
                    }
                )
            })
            .await;
            let waits = waits.lock().unwrap();
            let at_once = waits.iter().filter(|(went, s)| *went && *s < 1.0).count();
            let old = signal.order().iter().filter(|w| **w == "old").count();
            let how = format!("one each {each} s: {at_once} of {} at once, {old} old, {} refusals, thought {:?}", waits.len(), signal.refused.lock().unwrap(), room.each());
            println!("{how}");
            assert!(at_once * 10 >= waits.len() * 9 && waits.iter().all(|(went, _)| *went), "{how}: {waits:?}");
            assert!(old + waits.len() * 2 > 850 && (room.each().as_secs_f64() / each - 1.0).abs() < 0.25, "{how}");
        }
    }
}
