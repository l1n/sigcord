//! Linking this phone (`link`, `link_cancel`, and `link_fresh` for a brand
//! new code). The app hears `link_url` (a code to show, and `until` when it
//! works) or `link_offline` as they change, then `link_registered` once the
//! phone said yes (from then on there's no code to show, and going back
//! doesn't undo it; `history`: their old messages are coming), then
//! `linked`, or `error` with its `trouble`; and `link_name` whenever Signal
//! has told it. guild_core::linking has the rules and the words.

use crate::{PendingStart, Session};
use guild_core::at_rest::Vault;
use guild_core::backend::Backend;
use guild_core::linking::{self, restore, Fresh, Registered, Trouble, Waiting};
use guild_core::{Client, ClientOptions};
use serde_json::json;
use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::task::AbortHandle;

/// Told what to show while nobody has scanned a code.
pub(crate) type Say = Box<dyn Fn(Waiting) + Send>;

pub(crate) struct Linking {
    task: AbortHandle,
    registered: Registered,
    fresh: Fresh,
}

impl Linking {
    #[cfg(test)]
    pub(crate) fn of(task: AbortHandle) -> Self {
        Linking { task, registered: Registered::default(), fresh: Fresh::default() }
    }

    pub(crate) fn stop(self) {
        self.task.abort();
    }
}

fn said_yes(r: &Registered) -> serde_json::Value {
    json!({"type": "link_registered", "text": linking::SETTING_UP, "history": r.history()})
}

async fn tell_name(s: Arc<Session>, b: Arc<dyn Backend>) {
    if let Some(name) = linking::name(&*b).await {
        s.push(json!({"type": "link_name", "name": name}));
    }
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

/// A brand new code: to send somewhere, or after the phone slept.
pub(crate) fn fresh(s: &Session) {
    if let Some(l) = s.linking.lock().unwrap().as_ref() {
        l.fresh.ask();
    }
}

fn waiting(w: Waiting) -> serde_json::Value {
    match w {
        Waiting::Code(c) => json!({"type": "link_url", "url": c.url, "until": c.until, "text": linking::SCAN}),
        Waiting::Offline => json!({"type": "link_offline"}),
    }
}

fn stopped(e: &anyhow::Error) -> serde_json::Value {
    json!({"type": "error", "trouble": Trouble::of(e)})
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
pub(crate) fn begin<F>(s: &Arc<Session>, data_dir: PathBuf, vault: Vault, attempt: impl FnOnce(Registered, Fresh, Say) -> F + Send + 'static)
where
    F: Future<Output = anyhow::Result<Arc<dyn Backend>>> + Send + 'static,
{
    let mut now = s.linking.lock().unwrap();
    if let Some(l) = now.as_ref().filter(|l| l.registered.get() && !l.task.is_finished()) {
        // The phone said yes to the last code: that link is being set up.
        s.push(said_yes(&l.registered));
        return;
    }
    let registered = Registered::default();
    let fresh = Fresh::default();
    let (r, f, s2) = (registered.clone(), fresh.clone(), s.clone());
    let task = s.rt.spawn(async move {
        // On disk before there's an account, or the app could end between
        // the two.
        if !restore::has_data(&data_dir) {
            if let Err(e) = restore::will_ask(&data_dir) {
                return s2.push(stopped(&e.into()));
            }
        }
        let tx = s2.tx.clone();
        let say: Say = Box::new(move |w| drop(tx.send(waiting(w).to_string())));
        let backend = match attempt(r.clone(), f, say).await {
            Ok(b) => b,
            Err(e) => {
                // The phone's yes came to nothing: going back is free again.
                r.clear();
                return s2.push(stopped(&e));
            }
        };
        r.set();
        s2.push(said_yes(&r));
        s2.rt.spawn(tell_name(s2.clone(), backend.clone()));
        match open(&s2, backend, data_dir, vault).await {
            Ok(true) => s2.push(json!({"type": "linked", "restore": true})),
            Ok(false) => s2.push(json!({"type": "linked"})),
            Err(e) => {
                tracing::error!("linked, but the account didn't open: {e:#}");
                s2.push(json!({"type": "error", "trouble": Trouble::NotOpen}));
            }
        }
    });
    if let Some(old) = now.replace(Linking { task: task.abort_handle(), registered, fresh }) {
        old.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::*;
    use guild_core::linking;
    use std::time::Duration;

    fn ok(h: u64, req: Value) -> Value {
        let v: Value = serde_json::from_str(&call(h, &req.to_string())).unwrap();
        assert!(v.get("err").is_none(), "{req}: {v}");
        v["ok"].clone()
    }

    fn session() -> (u64, Arc<Session>, PathBuf) {
        let s = new_session(Config::Demo { live: false, still: false, data_dir: None, linked_as: None, resume: false }).unwrap();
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
        begin(s, dir.to_owned(), Default::default(), move |registered, _, say| async move {
            say(Waiting::Code(linking::Code { url: "sgnl://made-up".into(), until: guild_core::now_ms() + 85_000 }));
            let _ = yes.await;
            registered.set();
            let _ = then.await;
            Ok(Arc::new(guild_core::mock::MockNetwork::new().account("You")) as Arc<dyn Backend>)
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
        begin(&s, dir.clone(), Default::default(), |_, _, _| async { anyhow::bail!("a second link") });
        assert_eq!(next(h)["type"], "link_registered");
        then.send(()).unwrap();
        assert_eq!(next(h)["type"], "link_registered");
        // Their name comes when it comes: nothing waits for it.
        let (mut linked, mut name) = (None, None);
        while linked.is_none() || name.is_none() {
            let c = next(h);
            match c["type"].as_str() {
                Some("linked") => linked = Some(c),
                Some("link_name") => name = Some(c["name"].clone()),
                _ => panic!("{c}"),
            }
        }
        assert_eq!((linked, name), (Some(json!({"type": "linked", "restore": true})), Some(json!("You"))));
        stop(h);
    }

    /// What the app is told while it waits, a code it asked for, and why it
    /// stopped.
    #[test]
    fn the_app_hears_until_when_and_why() {
        let (h, s, dir) = session();
        begin(&s, dir, Default::default(), |_, fresh, say| async move {
            say(Waiting::Offline);
            linking::codes::scanned(&fresh, say, |on_url| async move {
                on_url("sgnl://1".into());
                std::future::pending::<Result<(), String>>().await
            })
            .await?;
            anyhow::bail!("nobody scanned it")
        });
        assert_eq!(next(h), json!({"type": "link_offline"}));
        let one = next(h);
        assert_eq!((one["type"].as_str(), one["url"].as_str()), (Some("link_url"), Some("sgnl://1")));
        assert!(one["until"].as_u64().unwrap() > guild_core::now_ms() + 80_000);
        // It's new, so it's the one again.
        call(h, r#"{"method":"link_fresh"}"#);
        assert_eq!(next(h)["url"], "sgnl://1");
        stop(h);

        let (h, s, dir) = session();
        begin(&s, dir, Default::default(), |_, _, _| async { Err(Trouble::NoRoom.into()) });
        assert_eq!(next(h), json!({"type": "error", "trouble": "no_room"}));
        stop(h);

        // A library's own words are for the debug log alone. After the
        // phone's yes, too, there's nothing to wait for any more.
        let (h, s, dir) = session();
        begin(&s, dir, Default::default(), |registered, _, _| async move {
            registered.set();
            anyhow::bail!("failed to provision device: reqwest error")
        });
        assert_eq!(next(h), json!({"type": "error", "trouble": "other"}));
        assert_eq!(cancelled(h), false);
        stop(h);
    }

    /// Nothing can be written where the account goes: no code is shown, as
    /// the question about a backup couldn't be kept. And once linked, it's
    /// said that this phone is on the list already.
    #[test]
    fn a_folder_it_cant_use_is_trouble_too() {
        let (h, s, dir) = session();
        std::fs::write(&dir, "in the way").unwrap();
        begin(&s, dir.clone(), Default::default(), |_, _, _| async { panic!("linked with nowhere to go") });
        assert_eq!(next(h), json!({"type": "error", "trouble": "other"}));
        stop(h);
        std::fs::remove_file(&dir).unwrap();

        let (h, s, dir) = session();
        let there = dir.clone();
        begin(&s, dir.clone(), Default::default(), move |_, _, _| async move {
            std::fs::remove_dir_all(&there).unwrap();
            std::fs::write(&there, "in the way").unwrap();
            Ok(Arc::new(guild_core::mock::MockNetwork::new().account("You")) as Arc<dyn Backend>)
        });
        assert_eq!(next(h)["type"], "link_registered");
        let end = [next(h), next(h)].into_iter().find(|c| c["type"] != "link_name");
        assert_eq!(end, Some(json!({"type": "error", "trouble": "not_open"})));
        stop(h);
        std::fs::remove_file(&dir).unwrap();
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
        begin(&s, dir.clone(), Default::default(), move |_, _, _| async move { Ok(Arc::new(b) as Arc<dyn Backend>) });
        assert_eq!(next(h)["type"], "link_registered");
        let linked = [next(h), next(h)].into_iter().find(|c| c["type"] != "link_name");
        assert_eq!(linked, Some(json!({"type": "linked", "restore": true})));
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
