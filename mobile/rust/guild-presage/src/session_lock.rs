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
/// comment).
pub(crate) struct Serialized<S: Stream> {
    inner: Pin<Box<S>>,
    failed: VecDeque<Seen>,
    tap: tracing::Dispatch,
    lock: Arc<Mutex<()>>,
    guard: Option<OwnedMutexGuard<()>>,
    waiting: Option<Waiting>,
    spawned: LocalSet,
    done: bool,
}

pub(crate) fn serialized<S: Stream>(stream: S) -> Serialized<S> {
    Serialized { inner: Box::pin(stream), failed: VecDeque::new(), tap: tap::dispatch(), lock: lock(), guard: None, waiting: None, spawned: LocalSet::new(), done: false }
}

impl<S: Stream> Serialized<S> {
    /// presage's own tasks, run until they're done or waiting.
    fn run_spawned(&mut self, cx: &mut Context<'_>) -> Poll<()> {
        Pin::new(&mut self.spawned).poll(cx)
    }

    /// An envelope that failed, if there's one to hand on (between envelopes).
    fn next_failed(&mut self) -> Option<Seen> {
        if tap::in_envelope() {
            return None;
        }
        self.failed.extend(tap::take_failed());
        self.failed.pop_front()
    }
}

impl<S: Stream> Stream for Serialized<S> {
    type Item = Got<S::Item>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = &mut *self;
        if let Some(f) = this.next_failed() {
            this.guard = None;
            return Poll::Ready(Some(Got::Failed(f)));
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
        // Between envelopes, presage's receipts and answers go first.
        if !tap::in_envelope() && this.run_spawned(cx).is_pending() {
            return Poll::Pending;
        }
        if this.done {
            this.guard = None;
            return Poll::Ready(None);
        }
        let polled = {
            let _here = this.spawned.enter();
            let inner = &mut this.inner;
            tracing::dispatcher::with_default(&this.tap, || inner.as_mut().poll_next(cx))
        };
        match polled {
            Poll::Ready(Some(item)) => {
                // Let go before handing it on: what the caller does with it
                // may need the lock. presage's new tasks wait for our next poll.
                this.guard = None;
                Poll::Ready(Some(Got::Item(item, tap::take())))
            }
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
                if !tap::in_envelope() {
                    if this.run_spawned(cx).is_pending() {
                        return Poll::Pending;
                    }
                    // Waiting for the network: the sessions are free.
                    this.guard = None;
                    if let Some(f) = this.next_failed() {
                        return Poll::Ready(Some(Got::Failed(f)));
                    }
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
                let stream = serialized(presage_like(us.clone(), friend.clone(), theirs, sent.clone(), trace.clone()));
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
}
