//! A session's end: what it was doing stops, and its runtime goes on a
//! thread of its own, whoever is the last to hold the session.

use crate::{updates, Session};
use std::sync::Arc;
use tokio::runtime::Runtime;

/// The session's runtime. Tasks on it hold the session, so the last to let
/// go may be one of them, or a thread of the app's that mustn't wait: a
/// runtime dropped inside itself panics, and dropped anywhere it waits for
/// its blocking work.
pub(crate) struct Rt(Option<Runtime>);

impl From<Runtime> for Rt {
    fn from(rt: Runtime) -> Self {
        Rt(Some(rt))
    }
}

impl std::ops::Deref for Rt {
    type Target = Runtime;
    fn deref(&self) -> &Runtime {
        self.0.as_ref().expect("there until it's dropped")
    }
}

impl Drop for Rt {
    fn drop(&mut self) {
        let rt = self.0.take();
        std::thread::spawn(move || drop(rt));
    }
}

pub(crate) fn stop(s: Arc<Session>) {
    updates::forget(&s);
    // First, so it doesn't start a client nobody will stop. A link Signal
    // has registered is kept (guild_core::linking).
    if let Some(l) = s.linking.lock().unwrap().take() {
        l.stop();
    }
    s.pending.lock().unwrap().take();
    if let Some(c) = s.client.lock().unwrap().take() {
        c.shutdown();
    }
    s.demo.lock().unwrap().take();
}

#[cfg(test)]
mod tests {
    use crate::*;

    fn a_session() -> (u64, Arc<Session>) {
        let s = new_session(Config::Demo { live: false, still: false, data_dir: None, linked_as: None, resume: false }).unwrap();
        let h = NEXT.fetch_add(1, Ordering::SeqCst);
        SESSIONS.lock().unwrap().insert(h, s.clone());
        (h, s)
    }

    /// A task on the session's own runtime outlives `stop` and lets go of
    /// the session last: the runtime mustn't be dropped there (tokio panics).
    #[test]
    fn a_task_may_be_the_last_to_let_go() {
        let (h, s) = a_session();
        let panicked = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let p = panicked.clone();
        let old = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |_| p.store(true, Ordering::SeqCst)));
        let (go, wait) = tokio::sync::oneshot::channel::<()>();
        let (done_tx, done) = mpsc::channel::<()>();
        let s2 = s.clone();
        s.rt.spawn(async move {
            let _gone = done_tx;
            let _ = wait.await;
            drop(s2);
        });
        drop(s);
        stop(h);
        go.send(()).unwrap();
        assert_eq!(done.recv_timeout(Duration::from_secs(20)), Err(mpsc::RecvTimeoutError::Disconnected));
        std::panic::set_hook(old);
        assert!(!panicked.load(Ordering::SeqCst), "the runtime was dropped inside itself");
    }

    /// The link screen stops the session as it closes, before its
    /// `link_cancel` is heard: linking ends with the session.
    #[test]
    fn stopping_ends_linking() {
        let (h, s) = a_session();
        let (held, gone) = mpsc::channel::<()>();
        let task = s.rt.spawn(async move {
            let _held = held;
            std::future::pending::<()>().await
        });
        *s.linking.lock().unwrap() = Some(crate::linking::Linking::of(task.abort_handle()));
        stop(h);
        assert_eq!(gone.recv_timeout(Duration::from_secs(5)), Err(mpsc::RecvTimeoutError::Disconnected), "still linking, with nobody to show it to");
    }
}
