//! The debug log screen's questions and words (`guild_core::debug_log_words`,
//! with guild-log's note), for the phone's screen.
//!
//! ```text
//! debug_log_words                    → {note, copy_bytes, not_linked, send, share, clear (Confirm),
//!   copied, sent, shake_off, page: {title, about, off, empty, copy, shaken, turn_off}}
//! debug_log_not_sent {why}           → "Couldn't send it: …"
//! debug_log_failed {why}             → "Couldn’t do that: …"
//! ```

use guild_core::debug_log_words as w;
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    DebugLogWords,
    DebugLogNotSent { why: String },
    DebugLogFailed { why: String },
}

pub(crate) const METHODS: [&str; 3] = ["debug_log_words", "debug_log_not_sent", "debug_log_failed"];

pub(crate) fn route(request: &str) -> Option<String> {
    crate::pure_route::route(request, &METHODS, |r: Req| match r {
        Req::DebugLogWords => json!({
            "note": w::NOTE,
            "copy_bytes": w::COPY_BYTES,
            "not_linked": w::NOT_LINKED,
            "send": w::send_confirm(),
            "share": w::share_confirm(w::NOTE.text()),
            "clear": w::clear_confirm(),
            "copied": w::copied(w::NOTE.text()),
            "sent": w::SENT,
            "shake_off": w::shake_off(),
            "page": w::PAGE,
        }),
        Req::DebugLogNotSent { why } => json!(w::not_sent(&why)),
        Req::DebugLogFailed { why } => json!(w::failed(&why)),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    fn ask(req: Value) -> Value {
        serde_json::from_str(&crate::pure::pure(&req.to_string())).unwrap()
    }

    #[test]
    fn through_the_pure_door() {
        let o = ask(json!({"method": "debug_log_words"}));
        // The top of the log says it too, in English.
        assert_eq!((o["ok"]["share"]["body"].as_str(), super::w::NOTE.english()), (Some(guild_log::NOTE), guild_log::NOTE), "{o}");
        assert_eq!(o["ok"]["copy_bytes"], 204_800);
        assert_eq!(o["ok"]["clear"]["danger"], true);
        assert_eq!(ask(json!({"method": "debug_log_not_sent", "why": "offline"}))["ok"], "Couldn't send it: offline");
        assert_eq!(ask(json!({"method": "debug_log_failed", "why": "no room"}))["ok"], "Couldn’t do that: no room");
        assert_eq!(o["ok"]["page"]["copy"], "Copy Log");
        // debug_log_send is sg_call's.
        assert!(super::route(r#"{"method":"debug_log_send"}"#).is_none());
    }
}
