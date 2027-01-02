//! An error as `sg_call` answers it. Core's refusals carry `code` (what
//! the app does about it beyond saying so: hold the composer, reload the
//! channels), the figures behind it (`until`, `wait`, AutoMod's `reason`)
//! and `text`, core's words for the person (`ClientError::user_text`), so
//! the phone says what the desktop says without working it out from
//! core's English. `err` is the log's, so any other of core's errors has
//! `text` too where its words aren't the same: in another language.
//!
//! ```text
//! {"err": "slowmode: wait 90 s", "code": "slowmode", "wait": 90,
//!  "text": "Slowmode is on: you can send another message in 1m 30s."}
//! ```

use guild_core::backend::BackendError;
use guild_core::lang::{Reason, Word};
use guild_core::ClientError;
use serde_json::json;

/// A refusal of ours that people read, as core's are: its English in `err`,
/// their words in `text`.
pub(crate) fn no(why: Word) -> ClientError {
    ClientError::Invalid(why.into())
}

/// The app asked for something in a way we don't take: its own mistake, or
/// ours.
// Not translated: only we read it.
pub(crate) fn bad_request(e: impl std::fmt::Display) -> anyhow::Error {
    anyhow::anyhow!("bad request: {e}")
}

/// What panicked is in the log.
// Not translated: only we read it.
pub(crate) fn panicked() -> anyhow::Error {
    anyhow::anyhow!("internal error (panic)")
}

/// `e` in words for the person: core's, or for an error that isn't core's
/// what it says with all its causes.
pub(crate) fn words(e: &anyhow::Error) -> String {
    if let Some(c) = e.downcast_ref::<ClientError>() {
        return c.user_text(now_ms());
    }
    if let Some(full @ BackendError::Full) = e.downcast_ref() {
        return full.user_text();
    }
    e.downcast_ref::<Reason>().map(|why| why.0.to_string()).unwrap_or_else(|| format!("{e:#}"))
}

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
    if let Some(full @ BackendError::Full) = e.downcast_ref() {
        out["text"] = json!(full.user_text());
    }
    if let Some(c) = e.downcast_ref::<ClientError>() {
        let text = c.user_text(now);
        if c.code().is_some() || out["err"] != text.as_str() {
            out["text"] = json!(text);
        }
        if let Some(code) = c.code() {
            out["code"] = json!(code);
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
        // A full storage, as a refusal and as what stopped a start.
        let full = said(ClientError::Backend(BackendError::Full), 0);
        assert_eq!((full["code"].as_str(), full["text"].as_str()), (Some("full"), Some(BackendError::Full.user_text().as_str())));
        let start = anyhow::Error::from(BackendError::Full).context("opening the account");
        assert_eq!(words(&start), BackendError::Full.user_text());
        assert!(err_json(&start).contains(&json!(BackendError::Full.user_text()).to_string()));
        // A send core refused for what the chat's view says: its words.
        let a = said(ClientError::AdminsOnly { server: true }, 0);
        assert_eq!((a["code"].as_str(), a["text"].as_str()), (Some("admins_only"), Some("Only admins can post in this announcement channel.")));
        // Not a refusal: only its words.
        assert_eq!(said(ClientError::NoServer, 0), json!({"err": "unknown server", "text": "There's no such server."}));
        // Which the log has in English, whatever language they're in.
        let other = guild_core::lang::with(guild_core::lang::MADE_UP, || said(ClientError::NoServer, 0));
        assert_eq!(other["err"], "unknown server");
        assert!(other["text"].as_str().is_some_and(|t| t != "unknown server"), "{other}");
        let other: Value = serde_json::from_str(&err_json(&anyhow::anyhow!("bad request"))).unwrap();
        assert_eq!(other, json!({"err": "bad request"}));
    }

    /// This crate's own refusals, as core's; and what reads them out where
    /// only words go (a start that failed).
    #[test]
    fn ours_are_in_their_language_and_the_logs() {
        let ours = || anyhow::Error::from(no(guild_core::word!("Search for something shorter.")));
        let presages = || anyhow::Error::from(Reason(guild_core::word!("Search for something shorter.").into()));
        let json = || serde_json::from_str::<Value>(&err_json(&ours())).unwrap();
        assert_eq!(json(), json!({"err": "Search for something shorter."}));
        assert_eq!((words(&ours()), words(&presages())), ("Search for something shorter.".into(), "Search for something shorter.".into()));
        guild_core::lang::with(guild_core::lang::MADE_UP, || {
            let (j, said) = (json(), words(&ours()));
            assert!(said.starts_with('['), "{said}");
            assert_eq!((j["err"].as_str(), j["text"].as_str()), (Some("Search for something shorter."), Some(said.as_str())));
            assert_eq!(words(&presages()), said);
        });
        // Anything else with all its causes, as it came.
        assert_eq!(words(&anyhow::anyhow!("no such file").context("the picture")), "the picture: no such file");
    }
}
