//! The demo's update group: Android's updater tried on an emulator with no
//! real account (mobile/app/lib/update_demo.dart, scripts/update-itest.sh;
//! see DESIGN.md, Updates). A publisher on the demo's network, a plain
//! group "sigcord updates" we're already in, with an invite link, and the
//! publisher's posts of an APK from a file on the device. Demo only.
//!
//! ```text
//! demo_update_group → {link, publisher, group}   (made once per demo world)
//! demo_update_post {body, path?} → sent_at      (the publisher posts body, with the file)
//! ```
//!
//! Not translated: the demo's own.

use crate::Session;
use crate::refusal::panicked;
use guild_core::backend::{Backend, GroupChange, OutgoingMessage};
use guild_core::mock::MockBackend;
use guild_core::GroupId;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, LazyLock, Mutex};

/// Each session's publisher and group, by the session's address. A demo
/// started again is a new world, whose network doesn't know the old group.
static MADE: LazyLock<Mutex<HashMap<usize, (MockBackend, GroupId)>>> = LazyLock::new(Default::default);

/// `demo_update_group` and `demo_update_post`; None for every other method.
pub(crate) fn route(s: &Arc<Session>, request: &str) -> Option<String> {
    let head: Value = serde_json::from_str(request).ok()?;
    let m = head.get("method")?.as_str()?;
    if m != "demo_update_group" && m != "demo_update_post" {
        return None;
    }
    let out = catch_unwind(AssertUnwindSafe(|| {
        let (publisher, g, link) = group(s)?;
        if m == "demo_update_group" {
            return Ok(json!({"link": link, "publisher": publisher.me().0, "group": g.to_base64()}));
        }
        let body = head["body"].as_str().unwrap_or_default().to_string();
        let attachments = head["path"].as_str().filter(|p| !p.is_empty()).map(|p| vec![p.to_string()]).unwrap_or_default();
        let at = s.rt.block_on(publisher.send(&g, OutgoingMessage { body, attachments, ..Default::default() }))?;
        Ok(json!(at))
    }))
    .unwrap_or_else(|_| Err(panicked()));
    Some(match out {
        Ok(v) => json!({"ok": v}).to_string(),
        Err(e) => json!({"err": e.to_string()}).to_string(),
    })
}

/// The publisher, the group and its link, made the first time.
fn group(s: &Arc<Session>) -> anyhow::Result<(MockBackend, GroupId, String)> {
    let (net, you) = {
        let d = s.demo.lock().unwrap();
        let d = d.as_ref().ok_or_else(|| anyhow::anyhow!("only the demo has an update group to try"))?;
        (d.network.clone(), d.you.me())
    };
    let key = Arc::as_ptr(s) as usize;
    let made = MADE.lock().unwrap().get(&key).cloned().filter(|(_, g)| net.group(g).is_some());
    let (publisher, g) = match made {
        Some(m) => m,
        None => {
            let publisher = net.account("sigcord bot");
            // We're in already, as after the publisher let us in; the
            // updater's join by link then answers from what's stored.
            let g = s.rt.block_on(publisher.create_group("sigcord updates", "", std::slice::from_ref(&you)))?.id;
            s.rt.block_on(publisher.update_group(&g, GroupChange { invite_link: Some(true), ..Default::default() }))?;
            MADE.lock().unwrap().insert(key, (publisher.clone(), g));
            (publisher, g)
        }
    };
    let link = net.group(&g).and_then(|i| i.invite_link).map(|l| l.url).ok_or_else(|| anyhow::anyhow!("the update group has no link"))?;
    Ok((publisher, g, link))
}

#[cfg(test)]
mod tests {
    use crate::{call, next_change, start_session, stop};
    use serde_json::{json, Value};
    use std::time::Duration;

    fn ok(h: u64, req: Value) -> Value {
        let out: Value = serde_json::from_str(&call(h, &req.to_string())).unwrap();
        assert!(out.get("err").is_none(), "{req} -> {out}");
        out["ok"].clone()
    }

    /// The updater's view of it: its link joins (we're in), and a post
    /// arrives with the APK as an attachment we can fetch.
    #[test]
    fn the_demo_update_group_posts_an_apk() {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        let start = std::time::Instant::now();
        while start.elapsed() < crate::test_wait::WAIT {
            if next_change(h, Duration::from_millis(100)).is_some_and(|s| s.contains(r#""type":"ready""#)) {
                break;
            }
        }
        let g = ok(h, json!({"method": "demo_update_group"}));
        assert!(g["link"].as_str().unwrap().starts_with("https://signal.group/#"), "{g}");
        assert_eq!(ok(h, json!({"method": "demo_update_group"})), g, "made once");
        let joined = ok(h, json!({"method": "join_by_link", "url": g["link"]}));
        assert_eq!((joined["joined"].as_bool(), &joined["group"]), (Some(true), &g["group"]), "{joined}");

        let dir = std::env::temp_dir().join(format!("sg-ffi-update-demo-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let apk = dir.join("b.apk");
        std::fs::write(&apk, b"PK\x03\x04 an apk").unwrap();
        let body = "sigcord update 1.0.1 (2002)";
        ok(h, json!({"method": "demo_update_post", "body": body, "path": apk}));
        let start = std::time::Instant::now();
        let msg = loop {
            let msgs = ok(h, json!({"method": "messages", "group": g["group"], "limit": 50}));
            if let Some(m) = msgs.as_array().unwrap().iter().find(|m| m["body"] == body) {
                break m.clone();
            }
            assert!(start.elapsed() < crate::test_wait::WAIT, "no post");
            std::thread::sleep(Duration::from_millis(20));
        };
        assert_eq!(msg["author"], g["publisher"]);
        let a = &msg["attachments"][0];
        assert_eq!(a["file_name"], "b.apk");
        assert!(ok(h, json!({"method": "attachment", "id": a["id"]})).as_str().is_some_and(|b| !b.is_empty()));
        std::fs::remove_dir_all(&dir).unwrap();
        stop(h);
    }
}
