//! The update watcher for the phone (guild_core::updates; see DESIGN.md,
//! One watcher, in core): core joins and watches the update group, chooses the offer
//! and downloads it into the folder the app names; the app checks and
//! installs it (Updater.kt), and says when its checks refuse one.
//!
//! ```text
//! update_watch {config, platform, installed, dir?, fetch, timing?} → {enabled, ...UpdateView}
//!     (config: update.json's text; platform "android" | "ios"; installed:
//!     the versionCode; dir: the updater's own folder, none on iOS; fetch:
//!     download offers as they come; timing: {join_retry_ms, settle_ms,
//!     look_every_ms, download_limit_ms}, tests only). Starts watching,
//!     again from the start if it was; enabled false: update.json is empty
//!     or wrong, and nothing is watched (as update_off). Then each change
//!     of its state comes as {"type":"update", phase, group, offer, path,
//!     error}.
//! update_off                 → null (updates are off: an update group a
//!     build before hid is listed again)
//! update_fetch {key}         → the download's path (waits for it: callApart)
//! update_refuse {key, why}   → null (the app's checks refused it)
//! update_later {key, why}    → null (couldn't check it now: try again later)
//! update_auto {on}           → null (download offers as they come, or not)
//! update_look                → null (look at the group now)
//! update_state               → UpdateView, or null when not watching
//! ```

use crate::Session;
use crate::refusal::{bad_request, err_json, panicked};
use guild_core::updates::{Build, Config, Platform, Timing, UpdateView, Watch, Watcher};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

/// Each session's watcher, by the session's address (not the session
/// itself: `stop` must be able to drop it), and the task passing its
/// changes on.
static WATCHERS: LazyLock<Mutex<HashMap<usize, (Watcher, tokio::task::AbortHandle)>>> = LazyLock::new(Default::default);

fn key(s: &Arc<Session>) -> usize {
    Arc::as_ptr(s) as usize
}

/// The session is going: stop watching.
pub(crate) fn forget(s: &Arc<Session>) {
    if let Some((_, task)) = WATCHERS.lock().unwrap().remove(&key(s)) {
        task.abort();
    }
}

// Not translated: the app's own mistake.
fn watcher(s: &Arc<Session>) -> anyhow::Result<Watcher> {
    WATCHERS.lock().unwrap().get(&key(s)).map(|(w, _)| w.clone()).ok_or_else(|| anyhow::anyhow!("updates aren't being watched"))
}

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum UpdateReq {
    UpdateWatch {
        config: String,
        platform: Platform,
        installed: Build,
        #[serde(default)]
        dir: Option<String>,
        #[serde(default)]
        fetch: bool,
        #[serde(default)]
        timing: Option<TimingMs>,
    },
    UpdateFetch { key: String },
    UpdateRefuse { key: String, #[serde(default)] why: String },
    UpdateLater { key: String, #[serde(default)] why: String },
    UpdateAuto { on: bool },
    UpdateLook,
    UpdateState,
    UpdateOff,
}

#[derive(Deserialize)]
struct TimingMs {
    join_retry_ms: Option<u64>,
    settle_ms: Option<u64>,
    look_every_ms: Option<u64>,
    download_limit_ms: Option<u64>,
}

impl TimingMs {
    fn timing(&self) -> Timing {
        let d = Timing::default();
        let ms = |v: Option<u64>, or: Duration| v.map(Duration::from_millis).unwrap_or(or);
        Timing {
            join_retry: ms(self.join_retry_ms, d.join_retry),
            settle: ms(self.settle_ms, d.settle),
            look_every: ms(self.look_every_ms, d.look_every),
            download_limit: ms(self.download_limit_ms, d.download_limit),
        }
    }
}

const METHODS: &[&str] = &["update_watch", "update_fetch", "update_refuse", "update_later", "update_auto", "update_look", "update_state", "update_off"];

/// The update methods; None for every other method.
pub(crate) fn route(s: &Arc<Session>, request: &str) -> Option<String> {
    let head: Value = serde_json::from_str(request).ok()?;
    if !METHODS.contains(&head.get("method")?.as_str()?) {
        return None;
    }
    let out = catch_unwind(AssertUnwindSafe(|| -> anyhow::Result<Value> {
        let req: UpdateReq = serde_json::from_value(head).map_err(bad_request)?;
        Ok(match req {
            UpdateReq::UpdateWatch { config, platform, installed, dir, fetch, timing } => {
                let watch = Watch { config: Config::parse(&config), platform, installed, dir: dir.filter(|d| !d.is_empty()).map(Into::into), fetch };
                let enabled = watch.config.enabled();
                let mut v = json!(watch_start(s, watch, timing.map(|t| t.timing()).unwrap_or_default())?);
                v["enabled"] = json!(enabled);
                v
            }
            UpdateReq::UpdateFetch { key } => {
                let w = watcher(s)?;
                let path = s.rt.block_on(w.fetch(&key)).map_err(anyhow::Error::msg)?;
                json!(path.to_string_lossy())
            }
            UpdateReq::UpdateRefuse { key, why } => {
                watcher(s)?.refuse(&key, &why);
                Value::Null
            }
            UpdateReq::UpdateLater { key, why } => {
                watcher(s)?.later(&key, &why);
                Value::Null
            }
            UpdateReq::UpdateAuto { on } => {
                watcher(s)?.set_fetch(on);
                Value::Null
            }
            UpdateReq::UpdateLook => {
                watcher(s)?.look_now();
                Value::Null
            }
            UpdateReq::UpdateState => watcher(s).ok().map(|w| json!(w.state())).unwrap_or(Value::Null),
            UpdateReq::UpdateOff => {
                forget(s);
                guild_core::updates::off(&s.client()?);
                Value::Null
            }
        })
    }))
    .unwrap_or_else(|_| Err(panicked()));
    Some(match out {
        Ok(v) => json!({"ok": v}).to_string(),
        Err(e) => err_json(&e),
    })
}

/// Watch with the session's client, replacing any watcher before, and pass
/// each change on as `{"type":"update", ...}`. An empty config watches
/// nothing (updates are off).
fn watch_start(s: &Arc<Session>, watch: Watch, timing: Timing) -> anyhow::Result<UpdateView> {
    forget(s);
    if !watch.config.enabled() {
        if let Ok(c) = s.client() {
            guild_core::updates::off(&c);
        }
        return Ok(UpdateView::default());
    }
    let client = s.client()?;
    let _rt = s.rt.enter();
    let w = Watcher::start(&client, watch, timing);
    let mut rx = w.subscribe();
    let tx = s.tx.clone();
    let task = s.rt.spawn(async move {
        loop {
            let v = rx.borrow_and_update().clone();
            let mut j = json!(v);
            j["type"] = json!("update");
            if tx.send(j.to_string()).is_err() || rx.changed().await.is_err() {
                break;
            }
        }
    });
    let view = w.state();
    WATCHERS.lock().unwrap().insert(key(s), (w, task.abort_handle()));
    Ok(view)
}

#[cfg(test)]
mod tests {
    use crate::{call, next_change, start_session, stop};
    use serde_json::{json, Value};
    use std::time::{Duration, Instant};

    fn ok(h: u64, req: Value) -> Value {
        let out: Value = serde_json::from_str(&call(h, &req.to_string())).unwrap();
        assert!(out.get("err").is_none(), "{req} -> {out}");
        out["ok"].clone()
    }

    /// The demo, started.
    fn demo() -> u64 {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        let start = Instant::now();
        while start.elapsed() < crate::test_wait::WAIT {
            if next_change(h, Duration::from_millis(100)).is_some_and(|s| s.contains(r#""type":"ready""#)) {
                break;
            }
        }
        h
    }

    /// The next `{"type":"update"}` change that `f` accepts.
    fn update(h: u64, what: &str, f: impl Fn(&Value) -> bool) -> Value {
        let start = Instant::now();
        loop {
            assert!(start.elapsed() < crate::test_wait::WAIT, "timed out waiting for: {what}");
            let Some(c) = next_change(h, Duration::from_millis(200)) else { continue };
            let v: Value = serde_json::from_str(&c).unwrap();
            if v["type"] == "update" && f(&v) {
                return v;
            }
        }
    }

    /// The demo's update group, as update_demo.dart uses it: the watcher
    /// joins it (already in), hides it, and an APK posted there is offered,
    /// downloaded when asked, refused, and fetched again when asked again.
    #[test]
    fn watches_the_demos_update_group() {
        let h = demo();
        let g = ok(h, json!({"method": "demo_update_group"}));
        let config = json!({"invite_link": g["link"], "publishers": [g["publisher"]]}).to_string();
        let dir = std::env::temp_dir().join(format!("sg-ffi-updates-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let src = dir.join("src");
        std::fs::create_dir_all(&src).unwrap();
        let apk = src.join("app-arm64-v8a-release.apk");
        std::fs::write(&apk, b"PK not an apk").unwrap();
        let down = dir.join("update");

        // Off: nothing watched, no error.
        let off = ok(h, json!({"method": "update_watch", "config": "{}", "platform": "android", "installed": 2001, "fetch": true}));
        assert_eq!((off["enabled"].as_bool(), off["phase"].as_str()), (Some(false), Some("idle")));
        assert_eq!(ok(h, json!({"method": "update_state"})), Value::Null);

        let v = ok(h, json!({"method": "update_watch", "config": config, "platform": "android", "installed": 2001, "dir": down, "fetch": false}));
        assert_eq!((v["enabled"].as_bool(), v["phase"].as_str()), (Some(true), Some("idle")));
        update(h, "the group joined", |v| v["group"] == g["group"]);
        let home = ok(h, json!({"method": "channels", "server": "home"}));
        let listed: Vec<Value> = home["categories"].as_array().unwrap().iter().flat_map(|c| c["channels"].as_array().unwrap().clone()).map(|c| c["group"].clone()).collect();
        assert!(!listed.contains(&g["group"]), "the update group is hidden from Home");

        ok(h, json!({"method": "demo_update_post", "body": "sigcord update 1.0.1 (2002)", "path": apk}));
        let v = update(h, "the offer", |v| v["offer"]["code"] == 2002);
        assert_eq!((v["phase"].as_str(), v["offer"]["name"].as_str()), (Some("idle"), Some("1.0.1")));
        assert_eq!(v["offer"]["file"]["file_name"], "app-arm64-v8a-release.apk");
        let key = v["offer"]["key"].as_str().unwrap().to_string();

        let path = ok(h, json!({"method": "update_fetch", "key": key}));
        assert_eq!(std::fs::read(path.as_str().unwrap()).unwrap(), b"PK not an apk");
        assert!(path.as_str().unwrap().starts_with(down.to_str().unwrap()));
        ok(h, json!({"method": "update_refuse", "key": key, "why": "it isn't signed with this app's key"}));
        let v = update(h, "refused", |v| v["phase"] == "refused");
        assert_eq!(v["error"], "it isn't signed with this app's key");
        assert_eq!(ok(h, json!({"method": "update_fetch", "key": key})), path, "asked again: checked again");
        let err: Value = serde_json::from_str(&call(h, &json!({"method": "update_fetch", "key": "nobody:1:2"}).to_string())).unwrap();
        assert_eq!(err["err"], "that update isn't offered any more");
        ok(h, json!({"method": "update_auto", "on": true}));
        ok(h, json!({"method": "update_look"}));
        assert_eq!(ok(h, json!({"method": "update_state"}))["phase"], "downloaded");

        // A build with updates off: no watcher, and the group is listed again.
        assert_eq!(ok(h, json!({"method": "update_off"})), Value::Null);
        assert_eq!(ok(h, json!({"method": "update_state"})), Value::Null);
        let home = ok(h, json!({"method": "channels", "server": "home"}));
        let listed: Vec<Value> = home["categories"].as_array().unwrap().iter().flat_map(|c| c["channels"].as_array().unwrap().clone()).map(|c| c["group"].clone()).collect();
        assert!(listed.contains(&g["group"]), "a group again");
        stop(h);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn refuses_bad_requests_in_words() {
        let h = demo();
        let out = call(h, &json!({"method": "update_refuse", "key": "k"}).to_string());
        assert!(out.contains("updates aren't being watched"), "{out}");
        let out = call(h, &json!({"method": "update_watch", "config": "{}", "platform": "beos", "installed": 1}).to_string());
        assert!(out.contains("bad request"), "{out}");
        stop(h);
    }
}
