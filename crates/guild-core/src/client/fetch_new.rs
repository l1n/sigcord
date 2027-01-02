//! New files fetched as they arrive, on a computer
//! (docs/design/files-again.md, Computers fetch new files as they arrive):
//! Signal deletes them after 45 days, and a file nobody has by then can't be
//! had again. One at a time, the newest first, after whatever's on screen,
//! while the disk has room. What's left when the app closes goes on at its
//! next start.

use super::*;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Messages whose files are waited for; the oldest go.
const MOST_WAITING: usize = 20_000;
/// A file that doesn't come is tried again after the others, this often.
const TRIES: u32 = 3;

#[derive(Default)]
pub(super) struct Ahead {
    /// Downloads someone is looking at.
    on_screen: AtomicUsize,
    idle: tokio::sync::Notify,
    /// Something came, or the setting changed.
    wake: tokio::sync::Notify,
    /// The file being fetched now.
    now: Mutex<Option<String>>,
    done: tokio::sync::Notify,
}

/// Counts a download someone is looking at, until it's over or given up.
pub(super) struct OnScreen<'a>(&'a Ahead);

impl Drop for OnScreen<'_> {
    fn drop(&mut self) {
        self.0.on_screen.fetch_sub(1, Ordering::SeqCst);
        self.0.idle.notify_one();
    }
}

/// How a message's files went.
enum Went {
    Done,
    /// One didn't come: again later.
    Later,
    /// The disk is full, or the network's gone: this message again, then.
    Wait,
    Stopped,
}

impl Client {
    /// Whether this device gets new files ahead of being looked at: the
    /// person's word, where the app can (a computer's).
    pub fn set_fetch_new(&self, on: bool) {
        if self.inner.engine.lock().unwrap().set_fetch_new(on) {
            self.inner.ahead.wake.notify_one();
        }
    }

    /// [`Client::attachment`] is under way: what's fetched ahead waits. If
    /// it's fetching this very file, that's waited for instead.
    pub(super) async fn on_screen(&self, id: &str) -> OnScreen<'_> {
        let a = &self.inner.ahead;
        a.on_screen.fetch_add(1, Ordering::SeqCst);
        let here = OnScreen(a);
        loop {
            let done = a.done.notified();
            tokio::pin!(done);
            done.as_mut().enable();
            if a.now.lock().unwrap().as_deref() != Some(id) {
                return here;
            }
            done.await;
        }
    }

    /// Messages were taken in: some may have files.
    pub(super) fn look_for_new_files(&self) {
        if self.inner.engine.lock().unwrap().has_arrived() {
            self.inner.ahead.wake.notify_one();
        }
    }

    pub(super) async fn fetch_new_loop(&self) {
        let Some(free) = self.inner.opts.fetch_new else { return };
        let lim = self.inner.opts.files_again.clone();
        let rest = Duration::from_millis(lim.ahead_rest);
        let mut waiting: BTreeSet<(u64, MessageRef)> = BTreeSet::new();
        let mut later: BTreeMap<MessageRef, u32> = BTreeMap::new();
        let (mut walked, mut told) = (false, false);
        while !self.stopped() {
            if !self.data_settings().fetch_new {
                walked = false;
                waiting.clear();
                later.clear();
                self.look_again(None).await;
                continue;
            }
            if !std::mem::replace(&mut walked, true) {
                // What the last run hadn't got to.
                let since = self.inner.engine.lock().unwrap().fetched_to();
                if let Some(store) = self.store() {
                    let found = tokio::task::spawn_blocking(move || store.with_files_since(since, MOST_WAITING)).await;
                    waiting.extend(found.unwrap_or_default().into_iter().map(|r| (r.sent_at, r)));
                }
            }
            let came = self.inner.engine.lock().unwrap().take_arrived();
            waiting.extend(came.into_iter().map(|r| (r.sent_at, r)));
            while waiting.len() > MOST_WAITING {
                waiting.pop_first();
            }
            let Some((at, r)) = waiting.pop_last() else {
                if later.is_empty() {
                    self.inner.engine.lock().unwrap().fetched_all();
                    self.look_again(None).await;
                } else if self.look_again(Some(rest)).await {
                    waiting.extend(later.keys().map(|r| (r.sent_at, r.clone())));
                }
                continue;
            };
            match self.fetch_files_of(&r, free, &lim).await {
                Went::Done => {
                    later.remove(&r);
                    told = false;
                }
                Went::Later => {
                    let tries = later.entry(r.clone()).or_default();
                    *tries += 1;
                    if *tries >= TRIES {
                        later.remove(&r);
                    }
                }
                Went::Wait => {
                    if !std::mem::replace(&mut told, true) {
                        tracing::info!("new files wait for room on the disk, or for the file servers");
                    }
                    waiting.insert((at, r));
                    self.look_again(Some(rest)).await;
                }
                Went::Stopped => return,
            }
        }
    }

    /// Wait for news, or for `at_most`: true if that's over.
    async fn look_again(&self, at_most: Option<Duration>) -> bool {
        let long = async {
            match at_most {
                Some(d) => tokio::time::sleep(d).await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            _ = long => true,
            // The network's back.
            _ = self.inner.cdn.again.notified(), if at_most.is_some() => true,
            _ = self.inner.ahead.wake.notified() => false,
            _ = self.inner.shutdown.notified() => false,
        }
    }

    async fn fetch_files_of(&self, r: &MessageRef, free: crate::backup_import::FreeSpace, lim: &crate::files_again::Limits) -> Went {
        let files = self.inner.engine.lock().unwrap().files_to_fetch(r);
        let mut went = Went::Done;
        for a in files {
            let (c, b, group) = (self.clone(), a.clone(), r.group);
            // (The store's read off the event loop.)
            let wanted = tokio::task::spawn_blocking(move || !c.is_here(&b.id) && c.comes_by_itself(&b, Some(&group))).await;
            if !wanted.unwrap_or(false) {
                continue;
            }
            // What someone's looking at goes first, and what they send.
            while !self.stopped() && (self.inner.ahead.on_screen.load(Ordering::SeqCst) > 0 || self.sends_files()) {
                tokio::select! {
                    _ = self.inner.ahead.idle.notified() => {}
                    _ = tokio::time::sleep(Duration::from_millis(500)) => {}
                    _ = self.inner.shutdown.notified() => return Went::Stopped,
                }
            }
            if self.stopped() {
                return Went::Stopped;
            }
            let full = self.inner.opts.data_dir.as_deref().and_then(free).is_some_and(|left| left < lim.floor.saturating_add(a.size));
            if full || self.inner.cdn.paused() {
                return Went::Wait;
            }
            *self.inner.ahead.now.lock().unwrap() = Some(a.id.clone());
            let got = tokio::select! {
                got = self.file_or_gone(&a.id) => Some(got),
                _ = self.inner.shutdown.notified() => None,
            };
            *self.inner.ahead.now.lock().unwrap() = None;
            self.inner.ahead.done.notify_waiters();
            match got {
                None => return Went::Stopped,
                // Here; or Signal has deleted it, and it's asked for when
                // it's looked at, not before.
                Some(Ok(_) | Err(ClientError::Gone | ClientError::Backend(BackendError::WrongFile | BackendError::NotFound(_)))) => {}
                Some(Err(_)) => went = Went::Later,
            }
            if self.pause_or_stop(Duration::from_millis(lim.ahead)).await {
                return Went::Stopped;
            }
        }
        went
    }
}
