//! Rules each app used to decide for itself, now core's (see
//! docs/design/shared-logic.md), for the phone: pure, answered through
//! `sg_pure` as pure.rs's are, here so their door stays apart from
//! pure.rs's long one.
//!
//! ```text
//! timeout_gate {until, now, clock24, server} → {title, body} (in place of the composer)
//! slowmode_note {slowmode, left, exempt}      → {text, tip, waiting, hint}, or null when off
//! type_of_name {name}                         → "video/mp4" (what a file is sent as)
//! ext_of_type {mime}                          → "jpg", or null
//! plain_name {mime}                           → "photo.jpg" (a file that came without a name)
//! media_post_ext {path, mime}                 → "jpg", or null: not a picture or video
//! view_once_failed {code?, why}               → what to say when it couldn't be opened
//! rings_members {members}                     → whether a group chat's call rings them
//! ```
//!
//! Times (until, now) are `{ms, offset}`, as pure.rs's (guild_core::when).

use crate::refusal::bad_request;
use guild_core::when::Local;
use guild_core::{calls, composer_note, file_types};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    TimeoutGate {
        until: Local,
        now: Local,
        #[serde(default)]
        clock24: bool,
        #[serde(default)]
        server: String,
    },
    SlowmodeNote {
        slowmode: u32,
        #[serde(default)]
        left: u32,
        #[serde(default)]
        exempt: bool,
    },
    TypeOfName {
        name: String,
    },
    ExtOfType {
        mime: String,
    },
    PlainName {
        mime: String,
    },
    MediaPostExt {
        path: String,
        #[serde(default)]
        mime: String,
    },
    ViewOnceFailed {
        #[serde(default)]
        code: Option<String>,
        why: String,
    },
    RingsMembers {
        members: usize,
    },
    #[serde(other)]
    Other,
}

/// The methods answered here.
pub(crate) const METHODS: [&str; 8] = ["timeout_gate", "slowmode_note", "type_of_name", "ext_of_type", "plain_name", "media_post_ext", "view_once_failed", "rings_members"];

/// One of ours, answered; None for every other method.
pub(crate) fn route(request: &str) -> Option<String> {
    // Most pure calls aren't ours: don't read them twice.
    if !METHODS.iter().any(|m| request.contains(m)) {
        return None;
    }
    let ok = |v: Value| json!({ "ok": v });
    let out: Value = match serde_json::from_str::<Req>(request) {
        Ok(Req::TimeoutGate { until, now, clock24, server }) => ok(json!(composer_note::timeout_gate(until, now, clock24, &server))),
        Ok(Req::SlowmodeNote { slowmode, left, exempt }) => ok(json!(composer_note::slowmode_note(slowmode, left, exempt))),
        Ok(Req::TypeOfName { name }) => ok(json!(file_types::type_of_name(&name))),
        Ok(Req::ExtOfType { mime }) => ok(json!(file_types::ext_of_type(&mime))),
        Ok(Req::PlainName { mime }) => ok(json!(file_types::plain_name(&mime))),
        Ok(Req::MediaPostExt { path, mime }) => ok(json!(file_types::media_post_ext(&path, &mime))),
        Ok(Req::ViewOnceFailed { code, why }) => ok(json!(guild_core::engine::view_once::open_failed(code.as_deref(), &why))),
        Ok(Req::RingsMembers { members }) => ok(json!(calls::rings_members(members))),
        Ok(Req::Other) => return None,
        // One of ours with the wrong parameters; anything else isn't ours.
        Err(e) => {
            let head: Value = serde_json::from_str(request).ok()?;
            let m = head.get("method")?.as_str()?;
            if !METHODS.contains(&m) {
                return None;
            }
            json!({"err": bad_request(e).to_string()})
        }
    };
    Some(out.to_string())
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    fn ask(req: Value) -> Value {
        serde_json::from_str(&crate::pure::pure(&req.to_string())).unwrap()
    }

    #[test]
    fn through_the_pure_door() {
        let now = json!({"ms": 1_765_810_800_000u64, "offset": 0});
        let g = ask(json!({"method": "timeout_gate", "until": {"ms": 1_765_814_400_000u64, "offset": 0}, "now": now, "server": "Owls"}));
        assert_eq!(g["ok"]["title"], "You're timed out until 4:00 PM", "{g}");
        assert_eq!(ask(json!({"method": "slowmode_note", "slowmode": 30, "left": 9}))["ok"]["hint"], "Wait 9s");
        assert_eq!(ask(json!({"method": "slowmode_note", "slowmode": 0}))["ok"], Value::Null);
        assert_eq!(ask(json!({"method": "type_of_name", "name": "a.m4v"}))["ok"], "video/mp4");
        assert_eq!(ask(json!({"method": "ext_of_type", "mime": "video/x-m4v"}))["ok"], "m4v");
        assert_eq!(ask(json!({"method": "plain_name", "mime": "image/jpeg"}))["ok"], "photo.jpg");
        assert_eq!(ask(json!({"method": "media_post_ext", "path": "/c/x", "mime": "application/pdf"}))["ok"], Value::Null);
        assert_eq!(ask(json!({"method": "view_once_failed", "code": "unreachable", "why": "x"}))["ok"], "Can't load it on this network. Try again later.");
        assert_eq!(ask(json!({"method": "rings_members", "members": 17}))["ok"], false);
        assert!(ask(json!({"method": "rings_members", "members": "lots"}))["err"].as_str().unwrap().starts_with("bad request"));
        // Not ours: pure.rs's, or sg_call's.
        assert!(super::route(r#"{"method":"size_text","bytes":1}"#).is_none());
        assert!(super::route(r#"{"method":"servers","note":"type_of_name"}"#).is_none());
    }
}
