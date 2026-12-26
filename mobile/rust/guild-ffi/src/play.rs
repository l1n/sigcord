//! Videos and GIFs for the app's own player (see DESIGN.md, Videos and
//! GIFs, and guild_core::client::play).
//!
//! ```text
//! play_file {attachment} → path   (a video or GIF-video, as a file in our
//!   private data named by its type, for the native player; an error for
//!   anything else)
//! ```

use super::Req;
use guild_core::Client;
use serde_json::{json, Value};
use std::sync::Arc;

pub(crate) fn handle(s: &Arc<super::Session>, c: &Client, req: Req) -> anyhow::Result<Value> {
    Ok(match req {
        Req::PlayFile { attachment } => json!(s.rt.block_on(c.play_file(&attachment))?.to_string_lossy()),
        _ => unreachable!("not a play request"),
    })
}

#[cfg(test)]
mod tests {
    use crate::{call, next_change, session, start_session, stop};
    use serde_json::{json, Value};
    use std::time::Duration;

    fn ok(h: u64, req: Value) -> Value {
        let out: Value = serde_json::from_str(&call(h, &req.to_string())).unwrap();
        assert!(out.get("err").is_none(), "{req} -> {out}");
        out["ok"].clone()
    }

    /// Grace's video and GIF come back as private files named by their
    /// type; a picture is refused.
    #[test]
    fn videos_play_from_private_files() {
        let dir = std::env::temp_dir().join(format!("sg-ffi-play-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cfg = json!({"mode": "demo", "live": false, "data_dir": dir.to_string_lossy()});
        let h = start_session(&cfg.to_string()).unwrap();
        let start = std::time::Instant::now();
        while start.elapsed() < crate::test_wait::WAIT {
            if next_change(h, Duration::from_millis(100)).is_some_and(|s| s.contains(r#""type":"ready""#)) {
                break;
            }
        }
        let servers = ok(h, json!({"method": "servers"}));
        let sid = servers.as_array().unwrap().iter().find(|s| s["name"] == "Night Owls").unwrap()["id"].clone();
        let tree = ok(h, json!({"method": "channels", "server": sid}));
        let general = tree["categories"].as_array().unwrap().iter().flat_map(|c| c["channels"].as_array().unwrap().clone()).find(|c| c["name"] == "general").unwrap()["group"].clone();
        let g = guild_core::client::group_id(general.as_str().unwrap()).unwrap();
        let s = session(h).unwrap();
        let grace = s.demo.lock().unwrap().as_ref().unwrap().bots[1].clone();
        let out = dir.join("out");
        s.rt.block_on(guild_core::demo::clips::post(&grace, &grace, &g, &out)).unwrap();
        let atts = |h: u64| -> Vec<Value> {
            ok(h, json!({"method": "messages", "group": general, "limit": 100})).as_array().unwrap().iter().flat_map(|m| m["attachments"].as_array().cloned().unwrap_or_default()).collect()
        };
        let start = std::time::Instant::now();
        while atts(h).iter().filter(|a| a["content_type"] == "video/mp4").count() < 2 {
            assert!(start.elapsed() < crate::test_wait::WAIT, "the clips never came");
            std::thread::sleep(Duration::from_millis(20));
        }
        let all = atts(h);
        let video = all.iter().find(|a| a["content_type"] == "video/mp4" && a.get("gif").is_none()).unwrap();
        let gif = all.iter().find(|a| a["gif"] == true).unwrap();
        let play = dir.join("sg-demo").join("play");
        for (a, bytes) in [(video, guild_core::demo::clips::FLIGHT), (gif, guild_core::demo::clips::BLINK)] {
            let path = std::path::PathBuf::from(ok(h, json!({"method": "play_file", "attachment": a})).as_str().unwrap());
            assert_eq!(path.parent(), Some(play.as_path()));
            assert_eq!(path.extension().and_then(|e| e.to_str()), Some("mp4"));
            assert!(!path.to_string_lossy().contains("owl-"), "named by its id, not the sender: {}", path.display());
            // As it was sent: without its notes on what made it.
            assert_eq!(std::fs::read(&path).unwrap(), guild_core::clean_media::clean(bytes.to_vec()).unwrap());
        }
        let png = json!({"id": "x", "content_type": "image/png"});
        let out: Value = serde_json::from_str(&call(h, &json!({"method": "play_file", "attachment": png}).to_string())).unwrap();
        assert!(out["err"].as_str().is_some_and(|e| e.contains("video")), "{out}");
        stop(h);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
