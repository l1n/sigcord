//! App lock for the phones (`guild_core::app_lock`; docs/design/app-lock.md):
//! one for the process, which Dart, Kotlin and Swift all ask, through
//! `sg_pure`. The native side opens it before there's a window to draw in,
//! and tells it when the app goes and comes; Dart draws the lock and does
//! what the answers say.
//!
//! ```text
//! app_lock_start {dir?, os, sdk?, now?, missed?, fresh?} → View   (opened already: only the view, but with fresh, tests')
//! app_lock {do, …, now?}        → View                   (do: guild_core::app_lock::Do)
//! app_lock_page                 → Page                   (Settings' rows, in core's words)
//! app_lock_sharing              → what others won't see of a shared screen, or null
//! app_lock_words                → {message, map_title, map_body, widget_title, widget_body}
//!   (now: ms since the phone started; core's own clock without it)
//! ```
//!
//! `app_lock_start` is never refused ([`route`]). An app that got no answer
//! to something else while App lock was on asks for it again with `missed`:
//! it may have been that the app was left, so it's locked first.

use guild_core::app_lock::{clock::since_boot_ms, words, Able, AppLock, Device, Do, Os};
use serde::Deserialize;
use serde_json::{json, Value};
use std::panic::catch_unwind;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

static LOCK: Mutex<Option<AppLock>> = Mutex::new(None);

fn lock() -> MutexGuard<'static, Option<AppLock>> {
    // A panic elsewhere mustn't leave the app without its lock.
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    AppLockStart {
        #[serde(default)]
        dir: Option<PathBuf>,
        os: Os,
        #[serde(default)]
        sdk: u32,
        #[serde(default)]
        now: Option<u64>,
        #[serde(default)]
        missed: bool,
        #[serde(default)]
        fresh: bool,
    },
    AppLock {
        #[serde(flatten)]
        what: Do,
        #[serde(default)]
        now: Option<u64>,
    },
    AppLockPage,
    AppLockSharing,
    AppLockWords,
}

pub(crate) const METHODS: [&str; 5] = ["app_lock_start", "app_lock", "app_lock_page", "app_lock_sharing", "app_lock_words"];

/// As every area's, but a start that fails isn't refused: App lock may be
/// on, and an app told nothing would be open to anybody, or to nobody. It's
/// locked instead, says so, and the phone's own check opens it.
pub(crate) fn route(request: &str) -> Option<String> {
    let answered = || crate::pure_route::route(request, &METHODS, answer);
    if !request.contains("\"app_lock_start\"") {
        return answered();
    }
    match catch_unwind(answered) {
        Ok(None) => None,
        Ok(Some(v)) if v.starts_with("{\"ok\"") => Some(v),
        failed => {
            tracing::warn!("App lock couldn't be started, so it's locked: {}", failed.ok().flatten().unwrap_or_else(|| "a panic".into()));
            Some(json!({"ok": unread()}).to_string())
        }
    }
}

/// How it stands after a start that failed: locked, unless it had been
/// opened before, with App lock off.
fn unread() -> Value {
    let os = if cfg!(target_os = "ios") { Os::Ios } else { Os::Android };
    let mut l = lock();
    let now = since_boot_ms();
    json!(l.get_or_insert_with(|| AppLock::start_unread(Device { os, sdk: 0 }, now)).tell(Do::SystemLocked, now))
}

fn answer(r: Req) -> Value {
    let mut l = lock();
    // Read with the lock held: two callers' times are then in order.
    let at = |now: Option<u64>| now.unwrap_or_else(since_boot_ms);
    match r {
        Req::AppLockStart { dir, os, sdk, now, missed, fresh } => {
            if fresh || l.is_none() {
                *l = Some(AppLock::start(dir.as_deref(), Device { os, sdk }, Able::Yes, at(now)));
            }
            let what = if missed { Do::SystemLocked } else { Do::Look };
            json!(l.as_mut().map(|l| l.tell(what, at(now))))
        }
        Req::AppLock { what, now } => json!(l.as_mut().map(|l| l.tell(what, at(now)))),
        Req::AppLockPage => json!(l.as_ref().map(AppLock::page)),
        Req::AppLockSharing => json!(l.as_ref().and_then(AppLock::sharing_note)),
        Req::AppLockWords => json!(words::OUTSIDE),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(req: Value) -> Value {
        serde_json::from_str::<Value>(&crate::pure::pure(&req.to_string())).unwrap()["ok"].clone()
    }

    /// The one test that uses the process's own: from a first start to a
    /// chat asked for while locked, as the phones do it.
    #[test]
    fn a_phones_day() {
        let dir = std::env::temp_dir().join(format!("sg-app-lock-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(ask(json!({"method": "app_lock", "do": "look"})), Value::Null, "nothing opened it");
        let start = |fresh: bool, now: u64| ask(json!({"method": "app_lock_start", "dir": dir, "os": "android", "sdk": 34, "now": now, "fresh": fresh}));
        let tell = |mut v: Value, now: u64| {
            v["method"] = json!("app_lock");
            v["now"] = json!(now);
            ask(v)
        };
        assert_eq!(start(true, 1_000)["on"], false);
        tell(json!({"do": "in_sight"}), 1_000);
        let v = tell(json!({"do": "set", "on": true}), 2_000);
        assert_eq!((&v["on"], &v["ask"]["reason"]), (&json!(false), &json!("Turn on App lock")));
        assert_eq!(tell(json!({"do": "answer", "id": v["ask"]["id"], "answer": "yes"}), 2_500)["on"], true);
        assert_eq!(ask(json!({"method": "app_lock_page"}))["lock"]["switch"]["on"], true);
        assert_eq!(tell(json!({"do": "out_of_sight"}), 3_000)["locks_in"], 60_000);
        // Opened again in the same process (the window was made anew): as it was.
        assert_eq!(start(false, 4_000)["locked"], false);
        // And after a restart: locked, and what's asked for waits.
        assert_eq!(start(true, 5_000)["locked"], true);
        assert_eq!(tell(json!({"do": "arrive"}), 5_000)["wait"], 1);
        let v = tell(json!({"do": "in_sight"}), 5_000);
        let v = tell(json!({"do": "answer", "id": v["ask"]["id"], "answer": "yes"}), 6_000);
        assert_eq!((&v["locked"], &v["open"]), (&json!(false), &json!(1)));
        // The phone's own clock, when none's given.
        assert_eq!(ask(json!({"method": "app_lock", "do": "look"}))["locked"], false);
        assert_eq!(ask(json!({"method": "app_lock_sharing"})), Value::Null);
        tell(json!({"do": "set", "hide": true}), since_boot_ms() + 10);
        assert!(ask(json!({"method": "app_lock_sharing"})).as_str().unwrap().contains("blank"));
        assert_eq!(ask(json!({"method": "app_lock_words"}))["message"], "Locked message");
        assert!(serde_json::from_str::<Value>(&crate::pure::pure(r#"{"method":"app_lock","do":"fly"}"#)).unwrap()["err"].is_string());

        // Told that it missed something: locked, and the check opens it.
        let own = |v: Value| tell(v, since_boot_ms());
        let unlock = || {
            let v = own(json!({"do": "in_sight"}));
            assert_eq!(own(json!({"do": "answer", "id": v["ask"]["id"], "answer": "yes"}))["locked"], false);
        };
        let missed = json!({"method": "app_lock_start", "dir": dir, "os": "android", "sdk": 34, "missed": true});
        assert_eq!(ask(missed.clone())["locked"], true);
        unlock();
        // A start that fails: the same.
        let failed = json!({"method": "app_lock_start", "dir": dir, "os": "none we know"});
        assert_eq!(ask(failed.clone())["locked"], true);
        unlock();
        // The first in its process says why, too.
        *lock() = None;
        let v = ask(failed.clone());
        assert_eq!((&v["locked"], &v["on"], &v["hide_switcher"]), (&json!(true), &json!(true), &json!(true)));
        assert!(v["screen"]["line"].as_str().unwrap().contains("couldn’t read its App lock settings"));
        unlock();
        // With App lock off, neither locks one that's open.
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(start(true, since_boot_ms())["on"], false);
        assert_eq!((&ask(missed)["locked"], &ask(failed)["locked"]), (&json!(false), &json!(false)));
    }
}
