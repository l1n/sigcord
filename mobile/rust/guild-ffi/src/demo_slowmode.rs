//! Slowmode as a member meets it, on the demo (the on-device tests,
//! mobile/app/integration_test/slowmode_test.dart). We own the demo's
//! server, and slowmode never holds whoever may manage channels, so there
//! it shows nothing. Grace's Owl Watchers (demo.invites, join_by_link,
//! demo.welcome) has us as a plain member: this has Grace set its first
//! text channel's slowmode. Demo only.
//!
//! ```text
//! demo_slowmode {seconds} → {server, channel, group}   (once we're in Owl Watchers)
//! ```
//!
//! Not translated: the demo's own.

use crate::Session;
use crate::refusal::panicked;
use guild_core::client::ChannelEdit;
use guild_core::ServerId;
use serde_json::{json, Value};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// `demo_slowmode`; None for every other method.
pub(crate) fn route(s: &Arc<Session>, request: &str) -> Option<String> {
    let head: Value = serde_json::from_str(request).ok()?;
    if head.get("method")?.as_str()? != "demo_slowmode" {
        return None;
    }
    let seconds = head["seconds"].as_u64().unwrap_or(30).min(6 * 3600) as u32;
    let out = catch_unwind(AssertUnwindSafe(|| slowmode(s, seconds))).unwrap_or_else(|_| Err(panicked()));
    Some(match out {
        Ok(v) => json!({"ok": v}).to_string(),
        Err(e) => json!({"err": e.to_string()}).to_string(),
    })
}

fn slowmode(s: &Arc<Session>, seconds: u32) -> anyhow::Result<Value> {
    let (you, grace) = {
        let d = s.demo.lock().unwrap();
        let d = d.as_ref().ok_or_else(|| anyhow::anyhow!("only the demo has bots"))?;
        (d.you.clone(), d.bots[1].clone())
    };
    let sid = grace
        .servers()
        .into_iter()
        .find(|v| v.name == "Owl Watchers")
        .map(|v| ServerId(v.id))
        .ok_or_else(|| anyhow::anyhow!("no Owl Watchers yet (demo.invites)"))?;
    anyhow::ensure!(you.servers().iter().any(|v| v.id == sid.0), "join Owl Watchers first (join_by_link, demo.welcome)");
    let m = grace.manifest(&sid).ok_or_else(|| anyhow::anyhow!("no Owl Watchers yet"))?;
    let ch = m
        .channels
        .iter()
        .find(|c| c.kind == guild_core::ChannelKind::Text)
        .ok_or_else(|| anyhow::anyhow!("Owl Watchers has no text channel"))?
        .clone();
    s.rt.block_on(grace.edit_channel(&sid, &ch.id, ChannelEdit { slowmode: Some(seconds), ..Default::default() }))?;
    // Until our own copy of the manifest says so.
    let end = Instant::now() + Duration::from_secs(5);
    while Instant::now() < end && !you.manifest(&sid).and_then(|m| m.channel(&ch.id).map(|c| c.slowmode == seconds)).unwrap_or(false) {
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(json!({"server": sid.0, "channel": ch.id.0, "group": ch.group.id.to_base64()}))
}

#[cfg(test)]
mod tests {
    use crate::{call, next_change, start_session, stop};
    use serde_json::{json, Value};
    use std::time::{Duration, Instant};

    fn req(h: u64, r: &Value) -> Value {
        serde_json::from_str(&call(h, &r.to_string())).unwrap()
    }
    fn ok(h: u64, r: Value) -> Value {
        let v = req(h, &r);
        assert!(v.get("err").is_none(), "{r} → {v}");
        v["ok"].clone()
    }
    fn wait_for(f: impl Fn() -> bool) -> bool {
        let start = Instant::now();
        while start.elapsed() < crate::test_wait::WAIT {
            if f() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        false
    }

    /// Grace slows Owl Watchers' first channel, and we're held there (our
    /// own server never holds us: we own it).
    #[test]
    fn grace_slows_owl_watchers_for_us() {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        let start = Instant::now();
        while start.elapsed() < crate::test_wait::WAIT {
            if next_change(h, Duration::from_millis(100)).is_some_and(|s| s.contains(r#""type":"ready""#)) {
                break;
            }
        }
        let servers = ok(h, json!({"method": "servers"}));
        let ours = servers.as_array().unwrap().iter().find(|s| s["name"] == "Night Owls").unwrap()["id"].as_str().unwrap().to_string();
        // Not before we're in.
        let early = req(h, &json!({"method": "demo_slowmode", "seconds": 30}));
        assert!(early["err"].as_str().is_some_and(|e| e.contains("Owl Watchers")), "{early}");
        ok(h, json!({"method": "set_invites", "server": ours, "mode": "approval"}));
        assert!(wait_for(|| ok(h, json!({"method": "channels", "server": ours}))["invite_link"].is_string()));
        let link = ok(h, json!({"method": "demo.invites"}))["link"].as_str().unwrap().to_string();
        ok(h, json!({"method": "join_by_link", "url": link}));
        let sid = ok(h, json!({"method": "demo.welcome"})).as_str().unwrap().to_string();
        let slow = ok(h, json!({"method": "demo_slowmode", "seconds": 30}));
        assert_eq!(slow["server"], json!(sid));
        let channel = || {
            let tree = ok(h, json!({"method": "channels", "server": sid}));
            tree["categories"].as_array().unwrap().iter().flat_map(|c| c["channels"].as_array().unwrap().clone()).find(|c| c["group"] == slow["group"])
        };
        assert!(wait_for(|| channel().is_some_and(|c| c["slowmode"] == 30)), "{:?}", channel());
        // A member is held after posting.
        ok(h, json!({"method": "send_text", "group": slow["group"], "text": "hoo"}));
        assert!(wait_for(|| channel().is_some_and(|c| c["slowmode_wait"].as_u64().is_some_and(|w| w > 0))), "{:?}", channel());
        stop(h);
    }
}
