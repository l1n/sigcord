//! A chat's photos, files and links, for the phone: core's pages (guild-
//! core's `chat_media.rs`), as the computer has them. The words are
//! `sg_pure`'s `chat_media_words`. All from this device: nothing here
//! waits on the network.
//!
//! ```text
//! chat_media {group, thread?, tab: "media" | "files" | "links" | "audio",
//!             before?: {sent_at, author}, limit}
//!     → {items: [{group, author, author_name, is_me, sent_at, place, thread?,
//!                 attachment?, link?: {url, title, host, image?}, can_forward}],
//!        next: {sent_at, author} | null}
//! chat_media_again {group, thread?, tab, to: {sent_at, author} | null}
//!     → the same, of the whole list down to `to` (all of it: null)
//! ```
//!
//! Newest first; `next` is the `before` to go on with, null at the end. A
//! page can be short, or empty, with a `next`. A list that's open is asked
//! for again, down to where it had got, when its chat's messages change.

use crate::refusal::{bad_request, err_json};
use super::Session;
use guild_core::chat_media::{Cursor, Tab, PAGE};
use guild_core::ids::GroupId;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Deserialize)]
struct Ask {
    group: String,
    #[serde(default)]
    thread: Option<String>,
    tab: Tab,
    #[serde(default)]
    before: Option<Cursor>,
    #[serde(default)]
    to: Option<Cursor>,
    #[serde(default = "page")]
    limit: usize,
}

fn page() -> usize {
    PAGE
}

/// Both, answered; None for every other method.
pub(crate) fn route(s: &Arc<Session>, request: &str) -> Option<String> {
    if !request.contains("chat_media") {
        return None;
    }
    let head: Value = serde_json::from_str(request).ok()?;
    let again = match head.get("method")?.as_str()? {
        "chat_media" => false,
        "chat_media_again" => true,
        _ => return None,
    };
    Some(match serde_json::from_value::<Ask>(head).map_err(bad_request).and_then(|a| handle(s, a, again)) {
        Ok(v) => json!({"ok": v}).to_string(),
        Err(e) => err_json(&e),
    })
}

fn handle(s: &Arc<Session>, a: Ask, again: bool) -> anyhow::Result<Value> {
    // Not translated: the app's own mistake.
    let g = GroupId::from_base64(&a.group).map_err(|e| anyhow::anyhow!("bad group id: {e}"))?;
    let c = s.client()?;
    let thread = a.thread.as_deref();
    let page = if again { c.chat_media_again(&g, thread, a.tab, a.to.as_ref()) } else { c.chat_media(&g, thread, a.tab, a.before.as_ref(), a.limit) };
    Ok(serde_json::to_value(page)?)
}

#[cfg(test)]
mod tests {
    use crate::{call, next_change, start_session, stop};
    use serde_json::{json, Value};
    use std::time::Duration;

    #[test]
    fn the_demos_photos_and_links_a_page_at_a_time() {
        let h = start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        let start = std::time::Instant::now();
        while start.elapsed() < crate::test_wait::WAIT {
            if next_change(h, Duration::from_millis(100)).is_some_and(|s| s.contains(r#""type":"ready""#)) {
                break;
            }
        }
        let ask = |req: Value| -> Value {
            let out: Value = serde_json::from_str(&call(h, &req.to_string())).unwrap();
            assert!(out.get("err").is_none(), "{req} -> {out}");
            out["ok"].clone()
        };
        let targets = ask(json!({"method": "share_targets"}));
        let group = |name: &str| targets.as_array().unwrap().iter().find(|t| t["name"] == name).unwrap_or_else(|| panic!("{name} in {targets}"))["group"].clone();
        let gifs = ask(json!({"method": "chat_media", "group": group("memes"), "tab": "media", "limit": 1}));
        let one = &gifs["items"][0];
        assert_eq!((one["attachment"]["kind"].as_str(), one["attachment"]["content_type"].as_str(), one["can_forward"].as_bool()), (Some("picture"), Some("image/gif"), Some(true)), "{gifs}");
        assert!(one["author_name"].is_string() && one["sent_at"].is_u64() && one.get("link").is_none());
        // From its `next` on.
        let mut at = gifs["next"].clone();
        let mut seen = vec![one["sent_at"].as_u64().unwrap()];
        while !at.is_null() {
            let more = ask(json!({"method": "chat_media", "group": group("memes"), "tab": "media", "limit": 1, "before": at}));
            seen.extend(more["items"].as_array().unwrap().iter().map(|i| i["sent_at"].as_u64().unwrap()));
            at = more["next"].clone();
        }
        assert!(seen.windows(2).all(|w| w[0] >= w[1]), "newest first: {seen:?}");
        let again = ask(json!({"method": "chat_media_again", "group": group("memes"), "tab": "media", "to": null}));
        assert_eq!((again["items"].as_array().unwrap().len(), again["next"].is_null()), (seen.len(), true), "all of it at once");
        let links = ask(json!({"method": "chat_media", "group": group("announcements"), "tab": "links"}));
        let link = &links["items"][0]["link"];
        assert!(link["url"].as_str().unwrap().starts_with("http") && link["title"].is_string() && link["host"].is_string(), "{links}");
        assert!(serde_json::from_str::<Value>(&call(h, &json!({"method": "chat_media", "group": "x", "tab": "media"}).to_string())).unwrap().get("err").is_some());
        stop(h);
    }
}
