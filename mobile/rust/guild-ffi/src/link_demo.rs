//! Linking without Signal, for the phone's device tests and pictures
//! (mobile/app/integration_test/link_test.dart): `{"mode": "link_demo",
//! "data_dir": …}` starts a session with nothing linked, as a new install
//! is. `link` then shows made-up codes by the real rules
//! (guild_core::linking::codes), and `link_demo` plays the phone's part. The
//! account it links to is a mock's, called Robin.
//!
//! Not translated: the demo's own.

use crate::linking::{self, Say};
use crate::Session;
use guild_core::linking::codes::{self, OnUrl};
use guild_core::linking::{Fresh, Registered, Trouble};
use guild_core::mock::MockNetwork;
use serde::Deserialize;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use tokio::sync::Notify;

/// What the made-up phone, or its network, does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Play {
    /// Scans the code, and sends no history.
    Scan,
    ScanAndTransfer,
    Offline,
    Online,
    /// Scans it, with as many devices linked as there can be.
    NoRoom,
    Fail,
}

#[derive(Default)]
struct Phone {
    down: AtomicBool,
    codes: AtomicU32,
    played: Mutex<Option<Play>>,
    scans: Notify,
}

static PHONE: LazyLock<Phone> = LazyLock::new(Phone::default);

pub(crate) fn play(p: Play) {
    match p {
        Play::Offline | Play::Online => PHONE.down.store(p == Play::Offline, Ordering::SeqCst),
        _ => {
            *PHONE.played.lock().unwrap() = Some(p);
            PHONE.scans.notify_waiters();
        }
    }
}

async fn code(on_url: OnUrl) -> Result<Play, &'static str> {
    if PHONE.down.load(Ordering::SeqCst) {
        return Err("the demo is offline");
    }
    let n = PHONE.codes.fetch_add(1, Ordering::SeqCst);
    on_url(format!("sgnl://linkdevice?uuid=demo-only-{n:08}-not-a-real-code&pub_key=BnotARealKeyBnotARealKeyBnotARealKeyBnotARe&capabilities=backup5"));
    let up = tokio::time::timeout(codes::LIFETIME, async {
        loop {
            let scanned = PHONE.scans.notified();
            if PHONE.down.load(Ordering::SeqCst) {
                return Err("the demo went offline");
            }
            tokio::select! {
                _ = scanned => {}
                _ = tokio::time::sleep(std::time::Duration::from_millis(200)) => continue,
            }
            if let Some(p) = PHONE.played.lock().unwrap().take() {
                return Ok(p);
            }
        }
    });
    up.await.unwrap_or(Err("Timeout"))
}

pub(crate) fn link(s: &Arc<Session>, data_dir: &str) -> anyhow::Result<()> {
    let dir = std::path::Path::new(data_dir);
    anyhow::ensure!(guild_core::files::is_absolute(dir), "the demo's data_dir must be absolute");
    let dir = dir.join("sg-demo-linked");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    linking::begin(s, dir, Default::default(), |registered: Registered, fresh: Fresh, say: Say| async move {
        match codes::scanned(&fresh, say, code).await? {
            Play::NoRoom => return Err(Trouble::NoRoom.into()),
            Play::Fail => anyhow::bail!("linking failed: the demo said so"),
            Play::ScanAndTransfer => registered.with_history(),
            _ => {}
        }
        registered.set();
        Ok(Arc::new(MockNetwork::new().account("Robin")) as Arc<dyn guild_core::backend::Backend>)
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::{call, next_change, start_session, stop};
    use serde_json::{json, Value};

    fn next(h: u64) -> Value {
        serde_json::from_str(&next_change(h, crate::test_wait::WAIT).expect("something to say")).unwrap()
    }

    fn until(h: u64, kind: &str) -> Value {
        loop {
            let c = next(h);
            if c["type"] == kind {
                return c;
            }
        }
    }

    /// One at a time: they share the made-up phone.
    #[test]
    fn a_whole_linking_without_signal() {
        let dir = std::env::temp_dir().join(format!("sg-link-demo-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let h = start_session(&json!({"mode": "link_demo", "data_dir": dir}).to_string()).unwrap();
        let ask = |r: Value| serde_json::from_str::<Value>(&call(h, &r.to_string())).unwrap();
        assert_eq!(ask(json!({"method": "status"}))["ok"]["ready"], false);
        let play = |p: &str| assert!(ask(json!({"method": "link_demo", "play": p})).get("err").is_none(), "{p}");

        // No connection, then one.
        play("offline");
        ask(json!({"method": "link"}));
        until(h, "link_offline");
        play("online");
        ask(json!({"method": "link_fresh"}));
        let c = until(h, "link_url");
        assert!(guild_core::link_code::find(c["url"].as_str().unwrap()).is_some());
        // No room: linking stops, and says why.
        play("no_room");
        assert_eq!(until(h, "error")["trouble"], "no_room");
        // Again, and this time it works.
        ask(json!({"method": "link"}));
        until(h, "link_url");
        play("scan_and_transfer");
        assert_eq!(until(h, "link_registered")["history"], true);
        let (a, b) = (next(h), next(h));
        let name = [&a, &b].into_iter().find(|c| c["type"] == "link_name").expect("a name");
        assert_eq!(name["name"], "Robin");
        assert!([&a, &b].iter().any(|c| c["type"] == "linked"));
        stop(h);
        let _ = std::fs::remove_dir_all(dir);
    }
}
