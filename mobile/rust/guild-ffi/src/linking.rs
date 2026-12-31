//! Linking this phone (`link`, `link_cancel`). The app hears `link_url`
//! (a code to show, and `until` when it works), then `link_registered` once the phone said yes (from
//! then on there's no code to show, and going back doesn't undo it), then
//! `linked`, or `error`. guild_core::linking has the rules and the words.

use crate::{PendingStart, Session};
use guild_core::at_rest::Vault;
use guild_core::backend::Backend;
use guild_core::linking::{self, restore, Registered};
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

/// A linked account starts in `data_dir`; or, with the question whether to
/// restore a backup still to be answered (the app ended before it was, or
/// it's just linked), waits for `restore_backup` or `skip_restore`, and
/// takes nothing from Signal till then. Whether it waits.
pub(crate) async fn open(s: &Arc<Session>, backend: Arc<dyn Backend>, data_dir: PathBuf, vault: Vault) -> anyhow::Result<bool> {
    let asks = restore::still_asked(&data_dir)?;
    if asks {
        *s.pending.lock().unwrap() = Some(PendingStart { backend, data_dir, vault });
    } else {
        let client = Client::start(backend, ClientOptions { data_dir: Some(data_dir), vault, ..Default::default() }).await;
        s.attach(client);
    }
    Ok(asks)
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
        // On disk before there's an account, or the app could end between
        // the two.
        if !restore::has_data(&data_dir) {
            if let Err(e) = restore::will_ask(&data_dir) {
                return s2.push(json!({"type": "error", "text": format!("linking failed: {e}")}));
            }
        }
        let linked = linking::with_fresh_codes(&r, || {
            let tx = s2.tx.clone();
            attempt(r.clone(), Box::new(move |url| {
                let _ = tx.send(json!({"type": "link_url", "url": url, "until": linking::until(), "text": linking::SCAN}).to_string());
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
        match open(&s2, backend, data_dir, vault).await {
            Ok(true) => s2.push(json!({"type": "linked", "restore": true})),
            Ok(false) => s2.push(json!({"type": "linked"})),
            Err(e) => s2.push(json!({"type": "error", "text": format!("{e:#}")})),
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

    fn ok(h: u64, req: Value) -> Value {
        let v: Value = serde_json::from_str(&call(h, &req.to_string())).unwrap();
        assert!(v.get("err").is_none(), "{req}: {v}");
        v["ok"].clone()
    }

    fn session() -> (u64, Arc<Session>, PathBuf) {
        let s = new_session(Config::Demo { live: false, data_dir: None, linked_as: None, resume: false }).unwrap();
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
        let code = next(h);
        assert_eq!(code["type"], "link_url");
        // When it stops working, for an app that slept meanwhile.
        assert!((60_000..90_000).contains(&(code["until"].as_i64().unwrap() - guild_core::now_ms() as i64)));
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
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The app ends before the question about a backup is answered: it's
    /// asked again, and what others send meanwhile stays with Signal until
    /// it is, then is there once.
    #[test]
    fn the_question_outlives_the_app() {
        let net = guild_core::mock::MockNetwork::new();
        let (you, ada) = (net.account("You"), net.account("Ada"));
        let me = guild_core::Backend::me(&you).0;
        let device = net.link_device(&you);
        let (h, s, dir) = session();
        let b = device.clone();
        begin(&s, dir.clone(), Default::default(), move |_, on_url| {
            on_url("sgnl://made-up".into());
            let b = b.clone();
            async move { Ok(Arc::new(b) as Arc<dyn Backend>) }
        });
        assert_eq!(next(h)["type"], "link_url");
        assert_eq!(next(h)["type"], "link_registered");
        assert_eq!(next(h), json!({"type": "linked", "restore": true}));
        let chat = guild_core::ids::dm_group(&guild_core::Backend::me(&you)).unwrap();
        let says = |body: &str| {
            let m = guild_core::backend::OutgoingMessage { body: body.into(), ..Default::default() };
            s.rt.block_on(guild_core::Backend::send(&ada, &chat, m)).unwrap();
        };
        says("before it ended");
        stop(h);
        says("while it was closed");

        // Started twice more, by hand or by Android: still asked.
        let mut last = None;
        for _ in 0..2 {
            let (h, s, _) = session();
            assert!(s.rt.block_on(open(&s, Arc::new(device.clone()), dir.clone(), Default::default())).unwrap());
            let st: Value = serde_json::from_str(&call(h, r#"{"method":"status"}"#)).unwrap();
            assert_eq!((&st["ok"]["ready"], &st["ok"]["restore"], st["ok"]["me"].as_str()), (&json!(false), &json!(true), Some(me.as_str())));
            assert!(serde_json::from_str::<Value>(&call(h, r#"{"method":"servers"}"#)).unwrap()["err"].as_str().unwrap().contains("not ready"));
            if let Some((h, _)) = last.replace((h, s)) {
                stop(h);
            }
        }
        let (h, _s) = last.unwrap();
        ok(h, json!({"method": "skip_restore"}));
        let adas = guild_core::ids::dm_group(&guild_core::Backend::me(&ada)).unwrap().to_base64();
        let bodies = |h| -> Vec<String> {
            ok(h, json!({"method": "messages", "group": adas, "limit": 9})).as_array().unwrap().iter().map(|m| m["body"].as_str().unwrap().into()).collect()
        };
        let started = std::time::Instant::now();
        while bodies(h).len() < 2 {
            assert!(started.elapsed() < crate::test_wait::WAIT, "{:?}", bodies(h));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(bodies(h), ["before it ended", "while it was closed"]);
        stop(h);

        // Answered: from now on it just opens.
        let (h, s, _) = session();
        assert!(!s.rt.block_on(open(&s, Arc::new(device), dir.clone(), Default::default())).unwrap());
        assert_eq!(bodies(h).len(), 2);
        stop(h);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
