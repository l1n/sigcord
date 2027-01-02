//! sigcord's move to its new Android package, tried on the demo
//! (mobile/app/lib/move.dart, scripts/update-itest.sh; see
//! docs/design/updates.md, The move). The old app backs up its demo; the new
//! one, which can't link a real account in a test, starts as an install just
//! linked to the old one's account instead: `{"mode": "demo", "data_dir": …,
//! "linked_as": "<aci>"}`. That's `link`'s state after a scan, waiting for
//! `restore_backup` or `skip_restore`, on a mock network of its own where
//! the account is that ACI. So the restore is the real one, with its checks
//! (the key, the account, a fresh folder), and with `"resume": true` so is
//! what a start after a kill finds. Demo only.
//!
//! Not translated: the demo's own.

use crate::Session;
use guild_core::mock::MockNetwork;
use guild_core::Aci;
use std::sync::Arc;

/// Make `s` a session just linked as `aci`, its data folder a fresh
/// `sg-demo-moved` in `data_dir`, or with `resume` as it was left.
pub(crate) fn linked(s: &Arc<Session>, aci: &str, data_dir: Option<&str>, resume: bool) -> anyhow::Result<()> {
    let aci = aci.trim().to_lowercase();
    let is_aci = aci.len() == 36
        && aci.char_indices().all(|(i, c)| if [8, 13, 18, 23].contains(&i) { c == '-' } else { c.is_ascii_hexdigit() });
    anyhow::ensure!(is_aci, "linked_as must be an ACI");
    let base = data_dir.ok_or_else(|| anyhow::anyhow!("linked_as needs a data_dir to restore into"))?;
    let base = std::path::Path::new(base);
    anyhow::ensure!(guild_core::files::is_absolute(base), "the demo's data_dir must be absolute");
    let dir = base.join("sg-demo-moved");
    if !resume {
        let _ = std::fs::remove_dir_all(&dir);
        guild_core::linking::restore::will_ask(&dir)?;
    }
    let net = MockNetwork::new();
    let you = net.account_with_aci("You", Aci(aci));
    s.rt.block_on(crate::linking::open(s, Arc::new(you), dir, Default::default()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::{call, next_change, start_session, stop};
    use serde_json::{json, Value};
    use std::time::Duration;

    fn reply(h: u64, req: Value) -> Value {
        serde_json::from_str(&call(h, &req.to_string())).unwrap()
    }

    fn ok(h: u64, req: Value) -> Value {
        let out = reply(h, req.clone());
        assert!(out.get("err").is_none(), "{req} -> {out}");
        out["ok"].clone()
    }

    fn err(h: u64, req: Value) -> String {
        reply(h, req.clone())["err"].as_str().unwrap_or_else(|| panic!("{req} didn't fail")).to_string()
    }

    /// The old app's demo, backed up; the new app just linked as the same
    /// account restores it, and starts on it.
    #[test]
    fn a_demo_backup_restores_into_an_install_linked_as_its_account() {
        let root = std::env::temp_dir().join(format!("sg-ffi-move-demo-{}-{}", std::process::id(), guild_core::ids::now_ms()));
        std::fs::create_dir_all(&root).unwrap();
        let old = start_session(&json!({"mode": "demo", "live": false, "data_dir": root.join("old")}).to_string()).unwrap();
        let start = std::time::Instant::now();
        while start.elapsed() < crate::test_wait::WAIT {
            if next_change(old, Duration::from_millis(100)).is_some_and(|c| c.contains(r#""type":"ready""#)) {
                break;
            }
        }
        let servers = ok(old, json!({"method": "servers"}));
        let sid = servers.as_array().unwrap().iter().find(|s| s["name"] == "Night Owls").unwrap()["id"].as_str().unwrap().to_string();
        let general = ok(old, json!({"method": "channels", "server": sid}));
        let general = general["categories"].as_array().unwrap().iter().flat_map(|c| c["channels"].as_array().unwrap().clone())
            .find(|c| c["name"] == "general").unwrap()["group"].as_str().unwrap().to_string();
        ok(old, json!({"method": "send_text", "group": general, "text": "packed for the move"}));
        let file = root.join("move.sgbackup");
        ok(old, json!({"method": "set_quick_reactions", "emoji": ["🦉", "🌙", "⭐", "🔭", "🌌", "☕"]}));
        let key = ok(old, json!({"method": "export_backup", "path": file, "moving": true})).as_str().unwrap().to_string();
        let me = ok(old, json!({"method": "me"}))["aci"].as_str().unwrap().to_string();
        stop(old);

        // Refused: no ACI, no folder.
        assert!(start_session(&json!({"mode": "demo", "data_dir": root.join("new"), "linked_as": "you"}).to_string()).is_err());
        assert!(start_session(&json!({"mode": "demo", "linked_as": me}).to_string()).is_err());

        let new = start_session(&json!({"mode": "demo", "data_dir": root.join("new"), "linked_as": me}).to_string()).unwrap();
        let st = ok(new, json!({"method": "status"}));
        assert_eq!((st["mode"].as_str(), st["ready"].as_bool(), st["restore"].as_bool()), (Some("demo"), Some(false), Some(true)), "{st}");
        assert_eq!(st["me"].as_str(), Some(me.as_str()));
        // Killed here, it asks again.
        stop(new);
        let again = json!({"mode": "demo", "data_dir": root.join("new"), "linked_as": me, "resume": true}).to_string();
        let new = start_session(&again).unwrap();
        assert_eq!(ok(new, json!({"method": "status"}))["restore"], true);
        let (wrong, _) = guild_core::backup::new_key().unwrap();
        assert!(!err(new, json!({"method": "restore_backup", "path": file, "key": wrong})).is_empty(), "wrong key");
        ok(new, json!({"method": "restore_backup", "path": file, "key": key}));
        let st = ok(new, json!({"method": "status"}));
        assert_eq!((st["ready"].as_bool(), st["restore"].as_bool(), st["me"].as_str()), (Some(true), Some(false), Some(me.as_str())), "{st}");
        assert!(ok(new, json!({"method": "servers"})).as_array().unwrap().iter().any(|s| s["name"] == "Night Owls"));
        assert_eq!(ok(new, json!({"method": "quick_reactions"}))["emoji"][0], "🦉");
        let bodies: Vec<String> = ok(new, json!({"method": "messages", "group": general, "limit": 50}))
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["body"].as_str().unwrap_or("").to_string())
            .collect();
        assert!(bodies.iter().any(|b| b == "packed for the move"), "{bodies:?}");
        stop(new);
        // And killed here, it opens.
        let new = start_session(&again).unwrap();
        assert_eq!(ok(new, json!({"method": "status"}))["ready"], true);
        assert!(ok(new, json!({"method": "servers"})).as_array().unwrap().iter().any(|s| s["name"] == "Night Owls"));
        assert_eq!(ok(new, json!({"method": "quick_reactions"}))["emoji"][0], "🦉");
        stop(new);

        // Another account's install refuses it.
        let other = start_session(
            &json!({"mode": "demo", "data_dir": root.join("other"), "linked_as": "7c1d2e3f-4a5b-4c6d-8e7f-9a0b1c2d3e4f"}).to_string(),
        )
        .unwrap();
        assert!(err(other, json!({"method": "restore_backup", "path": file, "key": key})).contains("another"));
        stop(other);
        let _ = std::fs::remove_dir_all(&root);
    }
}
