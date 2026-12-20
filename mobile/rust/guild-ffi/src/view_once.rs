//! View-once media: see `guild_core::engine::view_once` and DESIGN.md,
//! View-once media. A message's `once` says how its bubble shows.
//!
//! ```text
//! open_view_once {group, author, sent_at} → {video, content_type,
//!   data?: base64 (a photo, to show from memory),
//!   path?: a video's private file (the native player's; gone at close)}
//!   (opening marks it viewed here and on our other devices; a second
//!   open is an error, as is one of ours)
//! close_view_once → null   (the view closed: its file is deleted)
//! ```

use super::{parse_aci, Req, Session, B64};
use base64::Engine as _;
use guild_core::client::group_id;
use guild_core::{Client, MessageRef};
use serde_json::{json, Value};
use std::sync::Arc;

pub(crate) fn handle(s: &Arc<Session>, c: &Client, req: Req) -> anyhow::Result<Value> {
    Ok(match req {
        Req::OpenViewOnce { group, author, sent_at } => {
            let r = MessageRef { group: group_id(&group)?, author: parse_aci(&author)?, sent_at };
            let o = s.rt.block_on(c.open_view_once(&r))?;
            let mut v = json!({"video": o.video, "content_type": o.content_type});
            match o.path {
                Some(p) => v["path"] = json!(p),
                None => v["data"] = json!(B64.encode(&o.bytes)),
            }
            v
        }
        Req::CloseViewOnce => {
            c.close_view_once();
            Value::Null
        }
        _ => unreachable!("not a view-once request"),
    })
}

#[cfg(test)]
mod tests {
    use crate::{call, next_change, start_session, stop, B64};
    use base64::Engine as _;
    use serde_json::{json, Value};
    use std::time::Duration;

    fn ok(h: u64, req: Value) -> Value {
        let out: Value = serde_json::from_str(&call(h, &req.to_string())).unwrap();
        assert!(out.get("err").is_none(), "{req} -> {out}");
        out["ok"].clone()
    }

    fn err(h: u64, req: Value) -> String {
        let out: Value = serde_json::from_str(&call(h, &req.to_string())).unwrap();
        out["err"].as_str().unwrap_or_else(|| panic!("{req} -> {out}")).to_string()
    }

    /// The demo's view-once photo opens once, from memory, and is viewed
    /// after; nothing of it shows in the chat.
    #[test]
    fn the_demo_view_once_photo_opens_once() {
        let dir = std::env::temp_dir().join(format!("sg-ffi-vo-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        let start = std::time::Instant::now();
        while start.elapsed() < crate::test_wait::WAIT {
            if next_change(h, Duration::from_millis(100)).is_some_and(|s| s.contains(r#""type":"ready""#)) {
                break;
            }
        }
        ok(h, json!({"method": "demo.attachments", "dir": dir.to_string_lossy()}));
        let servers = ok(h, json!({"method": "servers"}));
        let sid = servers.as_array().unwrap().iter().find(|s| s["name"] == "Night Owls").unwrap()["id"].clone();
        let tree = ok(h, json!({"method": "channels", "server": sid}));
        let general = tree["categories"].as_array().unwrap().iter().flat_map(|c| c["channels"].as_array().unwrap().clone()).find(|c| c["name"] == "general").unwrap()["group"].clone();
        let find = |h: u64| ok(h, json!({"method": "messages", "group": general, "limit": 100})).as_array().unwrap().iter().find(|m| m["view_once"] == true).cloned();
        let start = std::time::Instant::now();
        while find(h).is_none() && start.elapsed() < crate::test_wait::WAIT {
            std::thread::sleep(Duration::from_millis(50));
        }
        let m = find(h).expect("the demo's view-once photo");
        assert_eq!(m["once"], json!({"video": false, "state": "unopened", "label": "View photo"}), "{m}");
        assert!(m["attachments"].as_array().unwrap().is_empty() && m["body"] == "", "{m}");
        let at = json!({"method": "open_view_once", "group": general, "author": m["author"], "sent_at": m["sent_at"]});
        let o = ok(h, at.clone());
        assert_eq!((o["video"].as_bool(), o["path"].is_null()), (Some(false), true), "{o}");
        let png = B64.decode(o["data"].as_str().unwrap()).unwrap();
        assert!(png.starts_with(b"\x89PNG"));
        ok(h, json!({"method": "close_view_once"}));
        assert_eq!(find(h).unwrap()["once"], json!({"video": false, "state": "viewed", "label": "Viewed"}));
        assert!(err(h, at).contains("viewed"));
        stop(h);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
