//! The message view as the phone reads it: what core puts on each
//! message's JSON (DESIGN.md, The message view), checked through `sg_call`
//! on the demo, so a renamed field shows here and not as a blank row.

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

    /// The demo, and a channel of Night Owls by name.
    fn demo() -> (u64, impl Fn(&str) -> Value) {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        let start = std::time::Instant::now();
        while start.elapsed() < crate::test_wait::WAIT {
            if next_change(h, Duration::from_millis(100)).is_some_and(|s| s.contains(r#""type":"ready""#)) {
                break;
            }
        }
        let servers = ok(h, json!({"method": "servers"}));
        let sid = servers.as_array().unwrap().iter().find(|s| s["name"] == "Night Owls").unwrap()["id"].clone();
        let tree = ok(h, json!({"method": "channels", "server": sid}));
        let channels: Vec<Value> = tree["categories"].as_array().unwrap().iter().flat_map(|c| c["channels"].as_array().unwrap().clone()).collect();
        (h, move |name: &str| channels.iter().find(|c| c["name"] == name).unwrap()["group"].clone())
    }

    fn wait_for(h: u64, g: &Value, what: impl Fn(&[Value]) -> bool) -> Vec<Value> {
        let start = std::time::Instant::now();
        loop {
            let list = ok(h, json!({"method": "messages", "group": g, "limit": 50}));
            let list = list.as_array().unwrap().clone();
            if what(&list) || start.elapsed() > crate::test_wait::WAIT {
                return list;
            }
            let _ = next_change(h, Duration::from_millis(50));
        }
    }

    #[test]
    fn each_message_carries_what_the_apps_draw() {
        let (h, channel) = demo();
        let general = channel("general");
        let at = ok(h, json!({"method": "send_text", "group": general, "text": "see https://www.example.org/owls."}));
        let list = wait_for(h, &general, |l| l.iter().any(|m| m["body"].as_str().is_some_and(|b| b.starts_with("see https")) && !m["previews"].as_array().unwrap().is_empty()));
        let mine = list.iter().find(|m| m["body"].as_str().is_some_and(|b| b.starts_with("see https"))).unwrap_or_else(|| panic!("sent {at}"));
        let a = &mine["actions"];
        assert_eq!((a["can_edit"].as_bool(), a["can_delete"].as_bool(), a["can_report"].as_bool()), (Some(true), Some(true), Some(false)), "ours: {a}");
        assert!(mine["grouped"].is_boolean() && mine["jumbo"] == false);
        // The link marked once in core, without its full stop; the card's words.
        let link: Vec<&Value> = mine["spans"].as_array().unwrap().iter().filter(|s| s.get("link").is_some()).collect();
        assert_eq!(link.len(), 1, "{}", mine["spans"]);
        assert_eq!(link[0]["link"], "https://www.example.org/owls");
        let p = &mine["previews"][0];
        assert_eq!((p["host"].as_str(), p["display_title"].as_str()), (Some("example.org"), Some("www.example.org")));
        // Someone else's: theirs to edit, ours to report.
        let theirs = list.iter().find(|m| m["is_me"] == false && m["deleted"] == false && m["call"].is_null()).unwrap();
        assert_eq!((theirs["actions"]["can_edit"].as_bool(), theirs["actions"]["can_report"].as_bool()), (Some(false), Some(true)), "{}", theirs["actions"]);

        // #memes: three custom emoji alone are big; the GIF says what it is.
        let memes = channel("memes");
        let list = wait_for(h, &memes, |l| l.iter().any(|m| !m["attachments"].as_array().unwrap().is_empty()));
        let parrots = list.iter().find(|m| m["body"] == ":party_parrot: :party_parrot: :party_parrot:").unwrap();
        assert_eq!(parrots["jumbo"], true);
        let gif = list.iter().find(|m| !m["attachments"].as_array().unwrap().is_empty()).unwrap();
        assert_eq!(gif["attachments"][0]["kind"], "picture", "a .gif file is a picture: {}", gif["attachments"][0]);
        assert!(list.iter().all(|m| m["actions"].is_object()));
        stop(h);
    }

    #[test]
    fn typing_line_is_cores() {
        let (h, _) = demo();
        let line = ok(h, json!({"method": "typing_line", "names": ["Ada", "Bo"]}));
        assert_eq!(line, "Ada and Bo are typing…");
        stop(h);
    }
}
