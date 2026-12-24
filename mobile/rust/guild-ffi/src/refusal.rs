//! An error as `sg_call` answers it. Core's refusals carry `code` (what
//! the app does about it beyond saying so: hold the composer, reload the
//! channels), the figures behind it (`until`, `wait`, AutoMod's `reason`)
//! and `text`, core's words for the person (`ClientError::user_text`), so
//! the phone says what the desktop says without working it out from
//! core's English.
//!
//! ```text
//! {"err": "slowmode: wait 90 s", "code": "slowmode", "wait": 90,
//!  "text": "Slowmode is on: you can send another message in 1m 30s."}
//! ```

use guild_core::ClientError;
use serde_json::json;

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// `e` as `{"err": ...}`, with core's code, figures and words when it's
/// one of core's refusals.
pub(crate) fn err_json(e: &anyhow::Error) -> String {
    err_json_at(e, now_ms())
}

fn err_json_at(e: &anyhow::Error, now: u64) -> String {
    let mut out = json!({"err": e.to_string()});
    if let Some(c) = e.downcast_ref::<ClientError>() {
        if let Some(code) = c.code() {
            out["code"] = json!(code);
            out["text"] = json!(c.user_text(now));
        }
        match c {
            ClientError::TimedOut { until } => out["until"] = json!(until),
            ClientError::Slowmode { wait } => out["wait"] = json!(wait),
            ClientError::AutoMod { reason } => out["reason"] = json!(reason),
            _ => {}
        }
    }
    out.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use guild_core::automod::Reason;
    use serde_json::Value;

    fn said(e: ClientError, now: u64) -> Value {
        serde_json::from_str(&err_json_at(&anyhow::Error::from(e), now)).unwrap()
    }

    #[test]
    fn refusals_carry_code_figures_and_words() {
        assert_eq!(
            said(ClientError::Slowmode { wait: 90 }, 0),
            json!({"err": "slowmode: wait 90 s", "code": "slowmode", "wait": 90, "text": "Slowmode is on: you can send another message in 1m 30s."})
        );
        let t = said(ClientError::TimedOut { until: 3_600_000 }, 0);
        assert_eq!((t["code"].as_str(), t["until"].as_u64()), (Some("timed_out"), Some(3_600_000)));
        assert_eq!(t["text"], "You're timed out for another 1h. You can read, but not send messages or react.");
        let a = said(ClientError::AutoMod { reason: Reason::Word { word: "*darn*".into() } }, 0);
        assert_eq!(a["reason"], json!({"kind": "word", "word": "*darn*"}));
        assert_eq!(a["text"], "Your message was blocked by AutoMod: it contains “darn”.");
        assert_eq!(a["err"], "blocked by AutoMod: *darn*", "the error's own words are as before");
        assert_eq!(said(ClientError::NoSend, 0)["code"], "no_send");
        // A send core refused for what the chat's view says: its words.
        let a = said(ClientError::AdminsOnly { server: true }, 0);
        assert_eq!((a["code"].as_str(), a["text"].as_str()), (Some("admins_only"), Some("Only admins can post in this announcement channel.")));
        // Not a refusal: only its words.
        assert_eq!(said(ClientError::NoServer, 0), json!({"err": "unknown server"}));
        let other: Value = serde_json::from_str(&err_json(&anyhow::anyhow!("bad request"))).unwrap();
        assert_eq!(other, json!({"err": "bad request"}));
    }
}
