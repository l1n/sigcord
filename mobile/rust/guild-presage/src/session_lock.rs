//! One session operation at a time (see DESIGN.md, Broken sessions and
//! retry receipts).
//!
//! libsignal encrypts and decrypts by loading a session, working on it and
//! storing it back, waiting on the database in between. presage takes no
//! lock, and its receive stream, the delivery receipts it sends from tasks
//! of its own, and our sends (each in a task) all ran at once. Two of them
//! on one session and the last write wins: a receipt encrypted from the
//! state before an incoming message's ratchet step writes that step away,
//! and from then on neither side can decrypt the other ("MAC verification
//! failed"), seen 2026-12-19 between the Mac and a friend while the
//! database was slow. Signal-Android does every protocol operation under
//! one lock; Signal-Desktop queues them per address.
//!
//! So every send takes [`hold`] around presage's call (encrypt and post are
//! one call there), and presage's receive stream goes through
//! [`Serialized`]: it takes the lock to poll, keeps it while presage is
//! opening an envelope (tap.rs sees libsignal-service's `open_envelope`
//! span), and lets go between envelopes, so a long wait for the next
//! message doesn't hold up sends. The tasks presage spawns while receiving
//! (delivery receipts, answers to sync requests) are kept in a `LocalSet`
//! of ours, run only between envelopes and under the lock.
//!
//! Who holds this lock mustn't wait for someone who needs it to go on. The
//! stream writes between envelopes too (new pre-keys, just after linking; a
//! contact list), and while a send has the lock nobody polls the stream: a
//! transaction it had begun would stay open, and the send would wait for the
//! database until SQLite gave up ("database is locked", 30 s later; seen
//! 2026-12-24, in a browser, but nothing about it is a browser's). presage's
//! spawned tasks, run under the lock instead of the stream, waited the same
//! way: receipts failed so on the user's Mac. So the stream keeps the lock,
//! and is polled, until it isn't writing. What it has to hand on doesn't wait
//! for that, as it's already told Signal it has it: the caller works on it
//! while [`Serialized::settle`] ends the write.
//!
//! The lock is the database's (claim.rs), not the thread's: the presage
//! thread is handed it when it claims its database.

use crate::tap::{self, Seen};
use crate::Mgr;
use futures::Stream;
use presage::libsignal_service::content::{Content, ContentBody};
use presage::libsignal_service::protocol::ServiceId;
use presage::store::Store;
use presage_store_sqlite::SqliteStore;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::task::{Context, Poll};
use tokio::sync::{Mutex, OwnedMutexGuard};
use tokio::task::LocalSet;

thread_local! {
    /// The lock of the database this thread works on, from its claim
    /// (one of its own until then: tests).
    static LOCK: RefCell<Arc<Mutex<()>>> = RefCell::new(Arc::new(Mutex::new(())));
}

/// From now on this thread works on the database whose lock this is.
pub(crate) fn use_lock(lock: Arc<Mutex<()>>) {
    LOCK.with(|l| *l.borrow_mut() = lock);
}

fn lock() -> Arc<Mutex<()>> {
    LOCK.with(|l| l.borrow().clone())
}

/// The account's session lock: hold it across anything that loads and
/// stores a session (an encrypt, a decrypt, an archive).
pub(crate) async fn hold() -> OwnedMutexGuard<()> {
    lock().lock_owned().await
}

/// How long one send may keep the lock (encrypt and post are one call in
/// presage). Past it the send fails and the sessions are free again:
/// otherwise one stuck post would stop every other send and the receive
/// stream with it.
pub(crate) const SEND_LIMIT: std::time::Duration = std::time::Duration::from_secs(45);
/// The same for a send to a whole group (presage posts once per member).
const GROUP_LIMIT: std::time::Duration = std::time::Duration::from_secs(120);

// Not translated: group_send.rs says it to people.
fn too_long() -> presage::Error<<SqliteStore as Store>::Error> {
    presage::Error::IoError(std::io::Error::new(std::io::ErrorKind::TimedOut, "the send took too long"))
}

/// What presage's sends answer.
pub(crate) type Sent = Result<Content, presage::Error<<SqliteStore as Store>::Error>>;

/// presage's `send_message`, under the lock, noted in the send log.
#[allow(clippy::result_large_err)] // presage's own error, as callers expect it
pub(crate) async fn send(m: &mut Mgr, to: impl Into<ServiceId>, body: impl Into<ContentBody>, ts: u64) -> Sent {
    let to = to.into();
    let turn = hold().await;
    let c = tokio::time::timeout(SEND_LIMIT, m.send_message(to, body, ts)).await.map_err(|_| too_long())??;
    drop(turn);
    crate::send_log::sent(m, &to, &c, ts).await;
    Ok(c)
}

/// presage's `send_message_to_group`, under the lock, noted in the send log.
#[allow(clippy::result_large_err)]
pub(crate) async fn send_to_group(m: &mut Mgr, mk: &[u8; 32], body: impl Into<ContentBody>, ts: u64) -> Sent {
    let turn = hold().await;
    let c = tokio::time::timeout(GROUP_LIMIT, m.send_message_to_group(mk, body, ts)).await.map_err(|_| too_long())??;
    drop(turn);
    crate::send_log::sent_to_group(m, mk, &c, ts).await;
    Ok(c)
}

type Waiting = Pin<Box<dyn Future<Output = OwnedMutexGuard<()>>>>;

/// What the receive stream gives.
pub(crate) enum Got<T> {
    /// presage's item, with what tap.rs noted about its envelope.
    Item(T, Seen),
    /// An envelope presage couldn't open (it may yield nothing for it).
    Failed(Seen),
}

/// presage's receive stream, taking turns with sends (see the module's
/// comment). While its caller works on what it was handed, it must also run
/// [`Serialized::settle`].
pub(crate) struct Serialized<S: Stream> {
    inner: Pin<Box<S>>,
    failed: VecDeque<Seen>,
    /// What came while it settled. presage's gives nothing then (`held`).
    ready: VecDeque<(S::Item, Seen)>,
    /// Set while presage is to take in nothing new: what it has taken in, it
    /// has told Signal it has, and nobody could get it again.
    held: Arc<AtomicBool>,
    tap: tracing::Dispatch,
    lock: Arc<Mutex<()>>,
    guard: Option<OwnedMutexGuard<()>>,
    waiting: Option<Waiting>,
    spawned: LocalSet,
    done: bool,
}

/// `held`: presage's `hold_messages`.
pub(crate) fn serialized<S: Stream>(stream: S, held: Arc<AtomicBool>) -> Serialized<S> {
    held.store(false, Relaxed);
    Serialized { inner: Box::pin(stream), failed: VecDeque::new(), ready: VecDeque::new(), held, tap: tap::dispatch(), lock: lock(), guard: None, waiting: None, spawned: LocalSet::new(), done: false }
}

/// What came of waiting for the stream's next.
pub(crate) enum Next<T> {
    Got(Got<T>),
    Ended,
    Asked,
}

/// The next of `stream`, unless we're `asked` to stop first. Then presage
/// finishes the envelope it's on: it may have told Signal it has it.
pub(crate) async fn next_until<S: Stream>(stream: &mut Serialized<S>, asked: &tokio::sync::Notify) -> Next<S::Item> {
    let mut ask = std::pin::pin!(asked.notified());
    let mut due = false;
    std::future::poll_fn(move |cx| {
        due = due || ask.as_mut().poll(cx).is_ready();
        match Pin::new(&mut *stream).poll_next(cx) {
            Poll::Ready(Some(got)) => {
                if due {
                    // Still to be done, once the caller is back for more.
                    asked.notify_one();
                }
                Poll::Ready(Next::Got(got))
            }
            Poll::Ready(None) => Poll::Ready(Next::Ended),
            Poll::Pending if due && !busy() => Poll::Ready(Next::Asked),
            Poll::Pending => Poll::Pending,
        }
    })
    .await
}

/// presage has begun something that only polling its stream ends, and that
/// others wait for.
fn busy() -> bool {
    tap::in_envelope() || tap::writing()
}

// Its stream is pinned where it is, and its items never are.
impl<S: Stream> Unpin for Serialized<S> {}

impl<S: Stream> Serialized<S> {
    /// presage's own tasks, run until they're done or waiting.
    fn run_spawned(&mut self, cx: &mut Context<'_>) -> Poll<()> {
        Pin::new(&mut self.spawned).poll(cx)
    }

    fn poll_presage(&mut self, cx: &mut Context<'_>) -> Poll<Option<S::Item>> {
        let _here = self.spawned.enter();
        let inner = &mut self.inner;
        tracing::dispatcher::with_default(&self.tap, || inner.as_mut().poll_next(cx))
    }

    /// An envelope that failed, if there's one to hand on (between envelopes).
    fn next_failed(&mut self) -> Option<Seen> {
        if tap::in_envelope() {
            return None;
        }
        self.failed.extend(tap::take_failed());
        self.failed.pop_front()
    }

    /// Handed on at once, whatever else presage is doing: it's nowhere else
    /// any more. The lock is let go first, as what the caller does with it
    /// may need it, unless presage is writing: then `settle` lets go.
    fn hand_on(&mut self, got: Got<S::Item>) -> Poll<Option<Got<S::Item>>> {
        if tap::writing() {
            self.held.store(true, Relaxed);
        } else {
            self.guard = None;
        }
        Poll::Ready(Some(got))
    }

    /// Lets presage finish what it was writing when it handed the last one
    /// on: beside whatever the caller does with that, which may write too.
    pub(crate) async fn settle(&mut self) {
        std::future::poll_fn(|cx| {
            while tap::writing() && !self.done {
                match self.poll_presage(cx) {
                    Poll::Ready(Some(item)) => self.ready.push_back((item, tap::take())),
                    Poll::Ready(None) => self.done = true,
                    Poll::Pending if tap::writing() => return Poll::Pending,
                    Poll::Pending => {}
                }
            }
            self.held.store(false, Relaxed);
            if !tap::in_envelope() {
                self.guard = None;
            }
            Poll::Ready(())
        })
        .await
    }
}

impl<S: Stream> Stream for Serialized<S> {
    type Item = Got<S::Item>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = &mut *self;
        if let Some(f) = this.next_failed() {
            return this.hand_on(Got::Failed(f));
        }
        if let Some((item, seen)) = this.ready.pop_front() {
            return this.hand_on(Got::Item(item, seen));
        }
        if this.guard.is_none() {
            let w = this.waiting.get_or_insert_with(|| Box::pin(this.lock.clone().lock_owned()));
            match w.as_mut().poll(cx) {
                Poll::Ready(g) => {
                    this.waiting = None;
                    this.guard = Some(g);
                }
                Poll::Pending => return Poll::Pending,
            }
        }
        // Between envelopes, presage's receipts and answers go first. Not
        // while it writes: they'd wait for that, and it for them.
        if !busy() && this.run_spawned(cx).is_pending() {
            return Poll::Pending;
        }
        if this.done {
            this.guard = None;
            return Poll::Ready(None);
        }
        // The caller is back for more.
        this.held.store(false, Relaxed);
        match this.poll_presage(cx) {
            // presage's new tasks wait for our next poll.
            Poll::Ready(Some(item)) => this.hand_on(Got::Item(item, tap::take())),
            Poll::Ready(None) => {
                this.done = true;
                if this.run_spawned(cx).is_pending() {
                    return Poll::Pending;
                }
                this.guard = None;
                match this.next_failed() {
                    Some(f) => Poll::Ready(Some(Got::Failed(f))),
                    None => Poll::Ready(None),
                }
            }
            Poll::Pending => {
                if !busy() {
                    if this.run_spawned(cx).is_pending() {
                        return Poll::Pending;
                    }
                    // Waiting for the network: the sessions are free.
                    this.guard = None;
                }
                if let Some(f) = this.next_failed() {
                    return this.hand_on(Got::Failed(f));
                }
                Poll::Pending
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::Device;
    use futures::StreamExt as _;
    use presage::libsignal_service::protocol::CiphertextMessage;
    use std::cell::RefCell;
    use std::rc::Rc;
    use tokio::task::{spawn_local, yield_now};
    use tracing::Instrument as _;

    const US: &str = "a0000000-0000-4000-8000-0000000000a1";
    const FRIEND: &str = "a0000000-0000-4000-8000-0000000000b2";

    /// Us and a friend with a session both ways; ours is slow, as
    /// presage's database is (every read and write waits a turn).
    async fn talking() -> (Device, Device) {
        let (us, friend) = (Device::new(US, 3), Device::new(FRIEND, 1));
        us.store.slow();
        us.start_session(&friend).await;
        for (from, to, text) in [(&us, &friend, "hello"), (&friend, &us, "hi"), (&us, &friend, "how are you")] {
            let m = from.encrypt(&to.addr, text.as_bytes()).await.unwrap();
            to.decrypt(&from.addr, &m).await.unwrap();
        }
        (us, friend)
    }

    /// Asked to start over in the middle of an envelope, the stream ends
    /// only after it: presage may have told Signal it has it.
    #[tokio::test]
    async fn asked_to_stop_it_finishes_the_envelope() {
        tokio::task::LocalSet::new()
            .run_until(async {
                let (asked, go) = (Rc::new(tokio::sync::Notify::new()), Rc::new(tokio::sync::Notify::new()));
                let g = go.clone();
                let opens = futures::stream::unfold(0, move |n| {
                    let g = g.clone();
                    async move {
                        if n == 1 {
                            // Only the first ever comes.
                            std::future::pending::<()>().await;
                        }
                        let open = async { g.notified().await };
                        open.instrument(tracing::info_span!(target: "libsignal_service::cipher", "open_envelope", envelope = "Envelope { source_address: None, source_device: 0, server_guid: None, client_timestamp: 1, content: 1 bytes, }")).await;
                        Some(("a message", n + 1))
                    }
                });
                let mut s = serialized(opens, Default::default());
                let a = asked.clone();
                let next = spawn_local(async move {
                    let first = next_until(&mut s, &a).await;
                    let first = matches!(first, Next::Got(Got::Item("a message", _)));
                    (first, matches!(next_until(&mut s, &a).await, Next::Asked))
                });
                for _ in 0..20 {
                    yield_now().await;
                }
                asked.notify_one();
                for _ in 0..20 {
                    yield_now().await;
                }
                assert!(!next.is_finished(), "it's in the middle of one");
                go.notify_one();
                assert_eq!(tokio::time::timeout(std::time::Duration::from_secs(5), next).await.unwrap().unwrap(), (true, true));
            })
            .await;
    }

    async fn maybe_locked<T>(locked: bool, f: impl Future<Output = T>) -> T {
        let _g = if locked { Some(hold().await) } else { None };
        f.await
    }

    /// What broke on 2026-12-19: a receipt (11 bytes) whose session write
    /// waited on the database, while the friend's next message (a new
    /// ratchet step) was decrypted and a reply encrypted. The receipt's late
    /// write takes the step away: the friend can't decrypt the receipt, and
    /// we can't decrypt the friend's next message ("decryption failed" both
    /// ways, as in the Mac's log). Under the lock they take turns.
    async fn receipt_decrypt_and_reply(locked: bool) -> Result<(), String> {
        let (us, friend) = talking().await;
        let incoming = friend.encrypt(&us.addr, b"new ratchet step").await.unwrap();
        let release = us.store.hold_next_write();
        let receipt = spawn_local(maybe_locked(locked, {
            let (us, to) = (us.clone(), friend.addr.clone());
            async move { us.encrypt(&to, b"receipt").await }
        }));
        while !us.store.holding() {
            yield_now().await;
        }
        let decrypted = spawn_local(maybe_locked(locked, {
            let (us, from) = (us.clone(), friend.addr.clone());
            async move { us.decrypt(&from, &incoming).await }
        }));
        for _ in 0..100 {
            yield_now().await;
        }
        assert_eq!(decrypted.is_finished(), !locked, "under the lock the decrypt waits for the receipt");
        let reply = spawn_local(maybe_locked(locked, {
            let (us, to) = (us.clone(), friend.addr.clone());
            async move { us.encrypt(&to, b"reply").await }
        }));
        for _ in 0..100 {
            yield_now().await;
        }
        release.send(()).unwrap();
        let (receipt, decrypted, reply) = (receipt.await.unwrap(), decrypted.await.unwrap(), reply.await.unwrap());
        assert_eq!(decrypted.map_err(|e| e.to_string())?, b"new ratchet step");
        // They go out as they're done: the reply first, then the receipt.
        let mut errors = vec![];
        for m in [reply, receipt] {
            if let Err(e) = friend.decrypt(&us.addr, &m.unwrap()).await {
                errors.push(format!("friend: {e}"));
            }
        }
        let next = friend.encrypt(&us.addr, b"next").await.unwrap();
        if let Err(e) = us.decrypt(&friend.addr, &next).await {
            errors.push(format!("us: {e}"));
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join("; "))
        }
    }

    /// The lock is the database's: a thread working on a database another
    /// thread has the lock of waits its turn, whichever threads they are.
    #[test]
    fn the_lock_is_the_databases_not_the_threads() {
        use std::time::Duration;
        let runtime = || tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let dir = std::env::temp_dir().join(format!("sg-lock-{}", rand::random::<u64>()));
        let claim = crate::claim::try_claim(&dir.join("presage.db")).unwrap();
        let (held, holding) = std::sync::mpsc::channel();
        let (let_go, letting_go) = tokio::sync::oneshot::channel::<()>();
        let first = claim.lock();
        let a = std::thread::spawn(move || {
            use_lock(first);
            runtime().block_on(async {
                let _turn = hold().await;
                held.send(()).unwrap();
                let _ = letting_go.await;
            });
        });
        holding.recv().unwrap();
        let tries = |lock: Option<Arc<Mutex<()>>>| {
            std::thread::spawn(move || {
                if let Some(l) = lock {
                    use_lock(l);
                }
                runtime().block_on(async { tokio::time::timeout(Duration::from_millis(200), hold()).await.is_ok() })
            })
        };
        assert!(!tries(Some(claim.lock())).join().unwrap(), "another thread on the same database took the lock");
        // A thread on no database has a lock of its own.
        assert!(tries(None).join().unwrap());
        let_go.send(()).unwrap();
        a.join().unwrap();
        assert!(tries(Some(claim.lock())).join().unwrap(), "free once let go");
        drop(claim);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn without_the_lock_a_late_write_breaks_the_session() {
        LocalSet::new()
            .run_until(async {
                let broken = receipt_decrypt_and_reply(false).await.expect_err("the race should break the session");
                // Both ways, as on the Mac.
                assert!(broken.contains("friend: ") && broken.contains("us: "), "{broken}");
                let fine = receipt_decrypt_and_reply(true).await;
                assert_eq!(fine, Ok(()));
            })
            .await;
    }

    /// Who was working on the session when (start and end of each piece of work).
    type Trace = Rc<RefCell<Vec<String>>>;

    /// presage's stream as it is: each envelope opened inside libsignal-
    /// service's span, then a delivery receipt for it sent from a task of
    /// its own, whose session write waits on the database a while.
    fn presage_like(us: Device, friend: Device, envelopes: Vec<CiphertextMessage>, sent: Rc<RefCell<Vec<CiphertextMessage>>>, trace: Trace) -> impl Stream<Item = Vec<u8>> {
        futures::stream::unfold(envelopes.into_iter(), move |mut rest| {
            let (us, friend, sent, trace) = (us.clone(), friend.clone(), sent.clone(), trace.clone());
            async move {
                let env = rest.next()?;
                let span = tracing::info_span!(target: "libsignal_service::cipher", "open_envelope", envelope = "Envelope { source_address: None, source_device: 0, server_guid: None, client_timestamp: 1, content: 1 bytes, }");
                let text = async {
                    trace.borrow_mut().push("decrypt+".into());
                    let t = us.decrypt(&friend.addr, &env).await.unwrap();
                    trace.borrow_mut().push("decrypt-".into());
                    t
                }
                .instrument(span)
                .await;
                tokio::task::spawn_local(async move {
                    trace.borrow_mut().push("receipt+".into());
                    let release = us.store.hold_next_write();
                    tokio::task::spawn_local(async move {
                        for _ in 0..50 {
                            yield_now().await;
                        }
                        let _ = release.send(());
                    });
                    let r = us.encrypt(&friend.addr, b"receipt").await.unwrap();
                    sent.borrow_mut().push(r);
                    trace.borrow_mut().push("receipt-".into());
                });
                Some((text, rest))
            }
        })
    }

    /// Through [`Serialized`], with our sends under [`hold`]: presage's
    /// decrypts, its receipts and our sends never overlap, and every
    /// message either way still decrypts.
    #[tokio::test]
    async fn the_receive_stream_takes_turns_with_sends() {
        LocalSet::new()
            .run_until(async {
                let (us, friend) = talking().await;
                let trace: Trace = Rc::default();
                let mut theirs = vec![];
                for text in ["two", "three"] {
                    theirs.push(friend.encrypt(&us.addr, text.as_bytes()).await.unwrap());
                }
                let sent = Rc::new(RefCell::new(vec![]));
                let stream = serialized(presage_like(us.clone(), friend.clone(), theirs, sent.clone(), trace.clone()), Arc::default());
                let ours: Vec<_> = (0..3)
                    .map(|i| {
                        let (us, to, trace) = (us.clone(), friend.addr.clone(), trace.clone());
                        spawn_local(async move {
                            for _ in 0..i * 3 {
                                yield_now().await;
                            }
                            let _g = hold().await;
                            trace.borrow_mut().push(format!("send{i}+"));
                            let m = us.encrypt(&to, b"ours").await.unwrap();
                            trace.borrow_mut().push(format!("send{i}-"));
                            m
                        })
                    })
                    .collect();
                let got: Vec<Vec<u8>> = stream
                    .filter_map(|g| async move {
                        match g {
                            Got::Item(t, _) => Some(t),
                            Got::Failed(_) => None,
                        }
                    })
                    .collect()
                    .await;
                assert_eq!(got, vec![b"two".to_vec(), b"three".to_vec()]);
                let mut out = vec![];
                for t in ours {
                    out.push(t.await.unwrap());
                }
                let trace = trace.borrow().clone();
                assert_eq!(trace.len(), 2 * 7, "{trace:?}");
                for pair in trace.chunks(2) {
                    assert_eq!(pair[0].trim_end_matches('+'), pair[1].trim_end_matches('-'), "work overlapped: {trace:?}");
                }
                let receipts = sent.borrow().clone();
                for m in receipts.iter().chain(out.iter()) {
                    friend.decrypt(&us.addr, m).await.unwrap();
                }
                let last = friend.encrypt(&us.addr, b"four").await.unwrap();
                assert_eq!(us.decrypt(&friend.addr, &last).await.unwrap(), b"four");
            })
            .await;
    }

    async fn a_store(name: &str) -> (std::path::PathBuf, SqliteStore) {
        let dir = std::env::temp_dir().join(format!("sg-{name}-{}", rand::random::<u64>()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = SqliteStore::open(&format!("sqlite://{}", dir.join("store.db").display()), presage_store_sqlite::OnNewIdentity::Trust).await.unwrap();
        (dir, store)
    }

    /// So many transactions that write, one after the other.
    fn writes(store: &SqliteStore, times: usize) -> impl Future<Output = ()> + 'static {
        use presage::store::ContentsStore as _;
        let mut store = store.clone();
        async move {
            for _ in 0..times {
                store.clear_profiles().await.unwrap();
            }
        }
    }

    /// Well under the 30 s SQLite waits before it says "locked".
    async fn soon<T>(f: impl Future<Output = T>) -> T {
        let set = LocalSet::new();
        tokio::time::timeout(std::time::Duration::from_secs(20), set.run_until(f)).await.expect("a writer waited for one nobody polled")
    }

    async fn end(dir: std::path::PathBuf, store: SqliteStore) {
        Store::close(&store).await.unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// presage's stream writes to the database between envelopes too (each
    /// message it hands on, new pre-keys). While a send has the lock nobody
    /// polls the stream: were it left with a transaction open, the send
    /// would wait for that, and it for the send. So would its own caller,
    /// who writes as well for each item.
    #[tokio::test]
    async fn the_stream_is_never_left_in_the_middle_of_a_write() {
        let (dir, store) = a_store("midwrite").await;
        let got = soon(async {
            // Two parts of one stream, as presage's: messages, and its own
            // work beside them.
            let messages = futures::stream::iter(0..20).then(|n| {
                let w = writes(&store, 1);
                async move {
                    w.await;
                    n
                }
            });
            let work = futures::stream::once(writes(&store, 60)).filter_map(|()| async { None });
            let sends = spawn_local({
                let w: Vec<_> = (0..60).map(|_| writes(&store, 1)).collect();
                async move {
                    for w in w {
                        let _turn = hold().await;
                        w.await;
                    }
                }
            });
            let mut stream = serialized(futures::stream::select(messages, work), Arc::default());
            let mut got = vec![];
            while let Some(g) = stream.next().await {
                if let Got::Item(n, _) = g {
                    got.push(n);
                }
                futures::join!(writes(&store, 1), stream.settle());
            }
            sends.await.unwrap();
            got
        })
        .await;
        assert_eq!(got, (0..20).collect::<Vec<_>>());
        end(dir, store).await;
    }

    /// The same between presage and its own tasks, with no send about: a
    /// delivery receipt writes its session, and it's run under the lock in
    /// the stream's place. On the user's Mac receipts failed with "database
    /// is locked", 30 s on.
    #[tokio::test]
    async fn a_receipt_doesnt_wait_for_a_write_the_stream_has_open() {
        use sqlx::Connection as _;
        let (dir, store) = a_store("receipt").await;
        let sent = Rc::new(std::cell::Cell::new(false));
        let url = format!("sqlite://{}", dir.join("store.db").display());
        soon(async {
            let begun = Rc::new(tokio::sync::Notify::new());
            // A write the stream is in the middle of, for as long as it takes.
            let work = futures::stream::once({
                let begun = begun.clone();
                async move {
                    let _span = tracing::info_span!(target: "presage_store_sqlite", "write_transaction");
                    let mut c = sqlx::SqliteConnection::connect(&url).await.unwrap();
                    sqlx::raw_sql("BEGIN IMMEDIATE").execute(&mut c).await.unwrap();
                    begun.notify_one();
                    for _ in 0..50 {
                        yield_now().await;
                    }
                    sqlx::raw_sql("COMMIT").execute(&mut c).await.unwrap();
                    c.close().await.unwrap();
                }
            })
            .filter_map(|()| async { None });
            let messages = futures::stream::once({
                let (receipt, sent) = (writes(&store, 1), sent.clone());
                async move {
                    begun.notified().await;
                    spawn_local(async move {
                        receipt.await;
                        sent.set(true);
                    });
                }
            });
            let mut stream = serialized(futures::stream::select(messages, work), Arc::default());
            assert!(matches!(stream.next().await, Some(Got::Item(..))));
            assert!(tap::writing() && !sent.get(), "handed on after the write");
            // Nothing else runs beside it: `settle` isn't what saves this.
            assert!(stream.next().await.is_none());
        })
        .await;
        assert!(sent.get());
        end(dir, store).await;
    }

    /// presage tells Signal it has a message before it hands it on, so one
    /// that waited here would be lost if the app closed just then. While
    /// presage writes something else, the message is handed on at once, and
    /// no other is taken in until the caller is back for it.
    #[tokio::test]
    async fn nothing_taken_in_waits_for_a_write() {
        let (dir, store) = a_store("held").await;
        soon(async {
            let held = Arc::new(AtomicBool::new(false));
            let taken = Rc::new(RefCell::new(0));
            let (gate, count) = (held.clone(), taken.clone());
            // As presage's: held, it takes in nothing.
            let messages = futures::stream::poll_fn(move |_| {
                if gate.load(Relaxed) {
                    return Poll::Pending;
                }
                *count.borrow_mut() += 1;
                Poll::Ready((*count.borrow() <= 10).then_some(()))
            });
            let work = futures::stream::once(writes(&store, 40)).filter_map(|()| async { None });
            let mut stream = serialized(futures::stream::select(messages, work), held.clone());
            let (mut got, mut mid_write) = (0, 0);
            while let Some(g) = stream.next().await {
                assert!(matches!(g, Got::Item(..)));
                got += 1;
                mid_write += usize::from(tap::writing());
                assert_eq!(*taken.borrow(), got, "taken in, and not handed on");
                futures::join!(writes(&store, 1), stream.settle());
                assert!(!tap::writing() && !held.load(Relaxed));
                assert_eq!((*taken.borrow(), stream.ready.len()), (got, 0), "took one in while it settled");
            }
            assert_eq!(got, 10);
            assert!(mid_write > 0, "never handed one on in the middle of a write");
        })
        .await;
        end(dir, store).await;
    }
}
