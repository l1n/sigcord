//! Linking this phone (`link`, `link_cancel`). The app hears `link_url`
//! (a code to show), then `link_registered` once the phone said yes (from
//! then on there's no code to show, and going back doesn't undo it), then
//! `linked`, or `error`. guild_core::linking has the rules and the words.

use crate::{fresh_data_dir, PendingStart, Session};
use guild_core::at_rest::Vault;
use guild_core::backend::Backend;
use guild_core::linking::{self, Registered};
use guild_core::{Client, ClientOptions};
use serde_json::json;
use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::task::AbortHandle;

pub(crate) type OnUrl = Box<dyn FnOnce(String) + Send>;

pub(crate) struct Linking {
    task: AbortHandle,
    registered: Registered,
}

impl Linking {
    #[cfg(test)]
    pub(crate) fn of(task: AbortHandle) -> Self {
        Linking { task, registered: Registered::default() }
    }

    pub(crate) fn stop(self) {
        self.task.abort();
    }
}

fn said_yes() -> serde_json::Value {
    json!({"type": "link_registered", "text": linking::SETTING_UP})
}

/// Going back. Whether it was too late: Signal has this phone linked, and
/// `linked` (or `error`) is still to come.
pub(crate) fn cancel(s: &Session) -> bool {
    let mut l = s.linking.lock().unwrap();
    if l.as_ref().is_some_and(|l| l.registered.get()) {
        return true;
    }
    if let Some(l) = l.take() {
        l.stop();
    }
    false
}

/// Link with `attempt`, then start the account in `data_dir` (or first ask
/// about a backup, if there's nothing of ours in it).
#[cfg_attr(not(any(test, feature = "presage")), allow(dead_code))]
pub(crate) fn begin<F>(s: &Arc<Session>, data_dir: PathBuf, vault: Vault, mut attempt: impl FnMut(Registered, OnUrl) -> F + Send + 'static)
where
    F: Future<Output = anyhow::Result<Arc<dyn Backend>>> + Send + 'static,
{
    let mut now = s.linking.lock().unwrap();
    if now.as_ref().is_some_and(|l| l.registered.get() && !l.task.is_finished()) {
        // The phone said yes to the last code: that link is being set up.
        s.push(said_yes());
        return;
    }
    let registered = Registered::default();
    let (r, s2) = (registered.clone(), s.clone());
    let task = s.rt.spawn(async move {
        let linked = linking::with_fresh_codes(&r, || {
            let tx = s2.tx.clone();
            attempt(r.clone(), Box::new(move |url| {
                let _ = tx.send(json!({"type": "link_url", "url": url, "text": linking::SCAN}).to_string());
            }))
        })
        .await;
        let backend = match linked {
            Ok(b) => b,
            // guild-presage's error already starts "linking failed".
            Err(e) => return s2.push(json!({"type": "error", "text": format!("{e:#}")})),
        };
        r.set();
        s2.push(said_yes());
        if fresh_data_dir(&data_dir) {
            // Nothing of ours here yet: a backup may be restored before the
            // client starts on this folder.
            *s2.pending.lock().unwrap() = Some(PendingStart { backend, data_dir, vault });
            s2.push(json!({"type": "linked", "restore": true}));
        } else {
            let client = Client::start(backend, ClientOptions { data_dir: Some(data_dir), vault, ..Default::default() }).await;
            s2.push(json!({"type": "linked"}));
            s2.attach(client);
        }
    });
    if let Some(old) = now.replace(Linking { task: task.abort_handle(), registered }) {
        old.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::*;

    fn session() -> (u64, Arc<Session>, PathBuf) {
        let s = new_session(Config::Demo { live: false, data_dir: None, linked_as: None }).unwrap();
        let h = NEXT.fetch_add(1, Ordering::SeqCst);
        SESSIONS.lock().unwrap().insert(h, s.clone());
        let dir = std::env::temp_dir().join(format!("sg-linking-{}-{h}", std::process::id()));
        (h, s, dir)
    }

    fn next(h: u64) -> Value {
        serde_json::from_str(&next_change(h, crate::test_wait::WAIT).expect("something to say")).unwrap()
    }

    fn cancelled(h: u64) -> Value {
        serde_json::from_str::<Value>(&call(h, r#"{"method":"link_cancel"}"#)).unwrap()["ok"]["linked"].clone()
    }

    /// A code, then the phone's yes when `yes` says so.
    fn link(s: &Arc<Session>, dir: &std::path::Path, yes: tokio::sync::oneshot::Receiver<()>, then: tokio::sync::oneshot::Receiver<()>) {
        let both = Mutex::new(Some((yes, then)));
        begin(s, dir.to_owned(), Default::default(), move |registered, on_url| {
            let (yes, then) = both.lock().unwrap().take().expect("one code");
            async move {
                on_url("sgnl://made-up".into());
                let _ = yes.await;
                registered.set();
                let _ = then.await;
                Ok(Arc::new(guild_core::mock::MockNetwork::new().account("You")) as Arc<dyn Backend>)
            }
        });
    }

    #[test]
    fn going_back_stops_a_code_but_not_a_link() {
        // Nobody has scanned it: it stops.
        let (h, s, dir) = session();
        let (_yes, y) = tokio::sync::oneshot::channel();
        let (_then, t) = tokio::sync::oneshot::channel();
        link(&s, &dir, y, t);
        assert_eq!(next(h)["type"], "link_url");
        assert_eq!(cancelled(h), false);
        stop(h);

        // The phone said yes: it's kept, and told of.
        let (h, s, dir) = session();
        let (yes, y) = tokio::sync::oneshot::channel();
        let (then, t) = tokio::sync::oneshot::channel();
        link(&s, &dir, y, t);
        assert_eq!(next(h)["type"], "link_url");
        yes.send(()).unwrap();
        let started = std::time::Instant::now();
        while !s.linking.lock().unwrap().as_ref().unwrap().registered.get() {
            assert!(started.elapsed() < crate::test_wait::WAIT);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(cancelled(h), true);
        // Tapping Link again shows no new code either.
        begin(&s, dir.clone(), Default::default(), |_, _| async { anyhow::bail!("a second link") });
        assert_eq!(next(h)["type"], "link_registered");
        then.send(()).unwrap();
        assert_eq!(next(h)["type"], "link_registered");
        assert_eq!(next(h), json!({"type": "linked", "restore": true}));
        stop(h);
    }
}
