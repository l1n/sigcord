//! Discord's "NEW" line and jumps to a message (a reply's original):
//! see `guild_core::engine::unread`.
//!
//! ```text
//! unread_marker {group} → {author, sent_at, count, more, depth, acted} or null
//!   (ask before mark_read; depth is the `messages` limit that reaches it)
//! acted_in {group} → int
//!   (when we last acted in the chat; past the marker's `acted`, the chat
//!   has been read since: the line and bar go. See core's engine/acted.rs)
//! message_depth {group, author, sent_at} → int or null
//!   (the `messages` limit that reaches it; null if the chat doesn't show it)
//! newer_than {group, sent_at} → {count, before?, others}
//!   (the page after it, for a list that has let go of its newest messages:
//!   how many, and `messages`' `before` for it, null once it ends with the
//!   newest; others: how many came since from others, in all)
//! mark_server_read {server} → int
//!   (every channel of it with something unread read, as Shift+Esc and the
//!   server menu on the desktop: how many; never Home's chats. From
//!   Client::mark_server_read; the menus offer it where the tree's
//!   can_mark_read says)
//! ```

use super::{parse_aci, to_value, Req};
use guild_core::client::group_id;
use guild_core::{Client, MessageRef};
use serde_json::{json, Value};

pub(crate) fn handle(c: &Client, req: Req) -> anyhow::Result<Value> {
    Ok(match req {
        Req::UnreadMarker { group } => to_value(c.unread_marker(&group_id(&group)?))?,
        Req::ActedIn { group } => json!(c.acted_in(&group_id(&group)?)),
        Req::NewerThan { group, sent_at } => to_value(c.newer_than(&group_id(&group)?, sent_at))?,
        Req::MarkServerRead { server } => json!(c.mark_server_read(&server)),
        Req::MessageDepth { group, author, sent_at } => {
            json!(c.message_depth(&MessageRef { group: group_id(&group)?, author: parse_aci(&author)?, sent_at }))
        }
        _ => unreachable!("not an unread request"),
    })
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

    /// The demo's #memes is all unread: the line goes above its first
    /// message, and reading it takes the line away.
    #[test]
    fn memes_opens_at_its_first_unread_message() {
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
        let memes = tree["categories"].as_array().unwrap().iter().flat_map(|c| c["channels"].as_array().unwrap().clone()).find(|c| c["name"] == "memes").unwrap();
        let g = memes["group"].clone();

        let m = ok(h, json!({"method": "unread_marker", "group": g}));
        let msgs = ok(h, json!({"method": "messages", "group": g, "limit": m["depth"]}));
        let first = &msgs[0];
        assert_eq!((m["author"].clone(), m["sent_at"].clone()), (first["author"].clone(), first["sent_at"].clone()), "{m}");
        assert_eq!(m["count"], memes["unread"], "{m}");
        assert_eq!(m["more"], false);
        let depth = ok(h, json!({"method": "message_depth", "group": g, "author": first["author"], "sent_at": first["sent_at"]}));
        assert_eq!(depth, m["depth"]);
        assert!(ok(h, json!({"method": "message_depth", "group": g, "author": first["author"], "sent_at": 1})).is_null());

        ok(h, json!({"method": "mark_read", "group": g}));
        assert!(ok(h, json!({"method": "unread_marker", "group": g})).is_null());
        stop(h);
    }

    /// A notification's Mark As Read reads the chat as mark_read does; it
    /// answers only once that's saved and told (core's mark_read_reported).
    #[test]
    fn a_notifications_mark_as_read_reads_the_chat() {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        let start = std::time::Instant::now();
        while start.elapsed() < crate::test_wait::WAIT {
            if next_change(h, Duration::from_millis(100)).is_some_and(|s| s.contains(r#""type":"ready""#)) {
                break;
            }
        }
        let servers = ok(h, json!({"method": "servers"}));
        let sid = servers.as_array().unwrap().iter().find(|s| s["name"] == "Night Owls").unwrap()["id"].clone();
        let memes = |h| {
            let tree = ok(h, json!({"method": "channels", "server": sid}));
            tree["categories"].as_array().unwrap().iter().flat_map(|c| c["channels"].as_array().unwrap().clone()).find(|c| c["name"] == "memes").unwrap()
        };
        let g = memes(h)["group"].clone();
        assert!(memes(h)["unread"].as_u64().unwrap() > 0);
        ok(h, json!({"method": "mark_read_reported", "group": g}));
        assert_eq!(memes(h)["unread"], 0);
        assert!(ok(h, json!({"method": "unread_marker", "group": g})).is_null());
        stop(h);
    }

    /// Sending in #memes reads it, and says so: the marker taken as it
    /// opened is behind `acted_in` now, so the app puts its line away.
    #[test]
    fn sending_reads_the_chat_and_moves_acted_in() {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        let start = std::time::Instant::now();
        while start.elapsed() < crate::test_wait::WAIT {
            if next_change(h, Duration::from_millis(100)).is_some_and(|s| s.contains(r#""type":"ready""#)) {
                break;
            }
        }
        let servers = ok(h, json!({"method": "servers"}));
        let sid = servers.as_array().unwrap().iter().find(|s| s["name"] == "Night Owls").unwrap()["id"].clone();
        let memes = |h| {
            let tree = ok(h, json!({"method": "channels", "server": sid}));
            tree["categories"].as_array().unwrap().iter().flat_map(|c| c["channels"].as_array().unwrap().clone()).find(|c| c["name"] == "memes").unwrap()
        };
        let g = memes(h)["group"].clone();
        assert!(memes(h)["unread"].as_u64().unwrap() > 0);
        let m = ok(h, json!({"method": "unread_marker", "group": g}));
        let before = m["acted"].as_u64().unwrap();
        assert_eq!(ok(h, json!({"method": "acted_in", "group": g})).as_u64(), Some(before));

        ok(h, json!({"method": "send_text", "group": g, "text": "lol"}));
        assert!(ok(h, json!({"method": "acted_in", "group": g})).as_u64().unwrap() > before);
        assert_eq!(memes(h)["unread"], 0);
        assert!(ok(h, json!({"method": "unread_marker", "group": g})).is_null());
        stop(h);
    }

    /// A chat's menu flags, set by core for both apps: Mark as read only
    /// with something to read, and Note to Self drawn with its note.
    #[test]
    fn mark_read_and_note_to_self_in_a_chats_flags() {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        let start = std::time::Instant::now();
        while start.elapsed() < crate::test_wait::WAIT {
            if next_change(h, Duration::from_millis(100)).is_some_and(|s| s.contains(r#""type":"ready""#)) {
                break;
            }
        }
        let servers = ok(h, json!({"method": "servers"}));
        let sid = servers.as_array().unwrap().iter().find(|s| s["name"] == "Night Owls").unwrap()["id"].clone();
        let chan = |h, server: &Value, name: &str| {
            let tree = ok(h, json!({"method": "channels", "server": server}));
            tree["categories"].as_array().unwrap().iter().flat_map(|c| c["channels"].as_array().unwrap().clone()).find(|c| c["name"] == name)
        };
        let memes = chan(h, &sid, "memes").unwrap();
        assert!(memes["unread"].as_u64().unwrap() > 0 && memes["can_mark_read"] == true, "{memes}");
        ok(h, json!({"method": "mark_read", "group": memes["group"]}));
        assert_eq!(chan(h, &sid, "memes").unwrap()["can_mark_read"], false);
        // Note to Self, once it has something in it.
        let me = ok(h, json!({"method": "me"}));
        let note = ok(h, json!({"method": "open_dm", "member": me["aci"]}));
        ok(h, json!({"method": "send_text", "group": note, "text": "milk"}));
        let home = ok(h, json!({"method": "channels", "server": "home"}));
        let chats: Vec<Value> = home["categories"].as_array().unwrap().iter().flat_map(|c| c["channels"].as_array().unwrap().clone()).collect();
        let notes: Vec<&Value> = chats.iter().filter(|c| c["note_to_self"] == true).collect();
        assert_eq!(notes.len(), 1, "{chats:?}");
        assert_eq!((notes[0]["group"].clone(), notes[0]["name"].as_str()), (note, Some("Note to Self")));
        stop(h);
    }

    /// The rail's Mark as read, as the desktop's Shift+Esc: every channel
    /// of Night Owls read at once, Home's chats left as they were. And New
    /// Message's people, from core: Note to Self first, then A to Z.
    #[test]
    fn a_whole_server_read_and_new_message_people() {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        let start = std::time::Instant::now();
        while start.elapsed() < crate::test_wait::WAIT {
            if next_change(h, Duration::from_millis(100)).is_some_and(|s| s.contains(r#""type":"ready""#)) {
                break;
            }
        }
        let servers = ok(h, json!({"method": "servers"}));
        let sid = servers.as_array().unwrap().iter().find(|s| s["name"] == "Night Owls").unwrap()["id"].clone();
        let unread = |h, server: &Value| {
            let tree = ok(h, json!({"method": "channels", "server": server}));
            tree["categories"].as_array().unwrap().iter().flat_map(|c| c["channels"].as_array().unwrap().clone()).map(|c| c["unread"].as_u64().unwrap() + c["mentions"].as_u64().unwrap()).sum::<u64>()
        };
        assert!(unread(h, &sid) > 0);
        // The server menus offer it where the tree says, never for Home.
        let can = |h, server: &Value| ok(h, json!({"method": "channels", "server": server}))["can_mark_read"].clone();
        assert_eq!((can(h, &sid), can(h, &json!("home"))), (json!(true), json!(false)));
        let home = unread(h, &json!("home"));
        assert_eq!(ok(h, json!({"method": "mark_server_read", "server": "home"})), 0, "never Home");
        assert!(ok(h, json!({"method": "mark_server_read", "server": sid})).as_u64().unwrap() > 0);
        assert_eq!(unread(h, &sid), 0);
        assert_eq!(can(h, &sid), json!(false), "nothing left to read");
        assert_eq!(unread(h, &json!("home")), home);

        let people = ok(h, json!({"method": "new_message_people"}));
        let people = people.as_array().unwrap();
        assert_eq!((people[0]["name"].as_str(), people[0]["me"].as_bool()), (Some("Note to Self"), Some(true)), "{people:?}");
        let names: Vec<String> = people[1..].iter().map(|p| p["name"].as_str().unwrap().to_lowercase()).collect();
        assert!(names.len() > 1 && names.windows(2).all(|w| w[0] <= w[1]), "A to Z: {names:?}");
        stop(h);
    }
}
