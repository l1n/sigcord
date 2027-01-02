//! The lengths people pick from (`guild_core::choices`), for the phone's
//! pickers: pure, answered through `sg_pure` as pure.rs's are, here so
//! the lists' door stays apart from pure.rs's long one.
//!
//! ```text
//! timeout_choices                    → [{secs, label}] (a member's Time Out)
//! automod_timeout_choices {current?} → [{secs, label}] (None first: Off)
//! mute_choices                       → [{secs, label}] (None last: until turned back on)
//! slowmode_choices {current?}        → [{secs, label}] (0 first: Off)
//! disappearing_choices {current?}    → [{secs, label}] (None first: Off)
//! ```
//!
//! A `current` that isn't one of the list's stays among them, in order.

use crate::refusal::bad_request;
use guild_core::choices;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    TimeoutChoices,
    AutomodTimeoutChoices {
        #[serde(default)]
        current: Option<u64>,
    },
    MuteChoices,
    SlowmodeChoices {
        #[serde(default)]
        current: Option<u64>,
    },
    DisappearingChoices {
        #[serde(default)]
        current: Option<u64>,
    },
    #[serde(other)]
    Other,
}

/// The methods answered here.
pub(crate) const METHODS: [&str; 5] = ["timeout_choices", "automod_timeout_choices", "mute_choices", "slowmode_choices", "disappearing_choices"];

/// One of ours, answered; None for every other method.
pub(crate) fn route(request: &str) -> Option<String> {
    // Most pure calls aren't ours: don't read them twice.
    if !METHODS.iter().any(|m| request.contains(m)) {
        return None;
    }
    let out: Value = match serde_json::from_str::<Req>(request) {
        Ok(Req::TimeoutChoices) => json!({"ok": choices::timeout_choices()}),
        Ok(Req::AutomodTimeoutChoices { current }) => json!({"ok": choices::automod_timeout_choices(current)}),
        Ok(Req::MuteChoices) => json!({"ok": choices::mute_choices()}),
        Ok(Req::SlowmodeChoices { current }) => json!({"ok": choices::slowmode_choices(current.unwrap_or(0))}),
        Ok(Req::DisappearingChoices { current }) => json!({"ok": choices::disappearing_choices(current)}),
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
        let t = ask(json!({"method": "timeout_choices"}));
        assert_eq!(t["ok"][0], json!({"secs": 60, "label": "60 Seconds"}), "{t}");
        let am = ask(json!({"method": "automod_timeout_choices", "current": 7200}));
        assert_eq!(am["ok"][0], json!({"secs": null, "label": "Off"}));
        assert!(am["ok"].as_array().unwrap().iter().any(|c| c["label"] == "2 hours"), "{am}");
        assert_eq!(ask(json!({"method": "mute_choices"}))["ok"][5], json!({"secs": null, "label": "Until I turn it back on"}));
        assert_eq!(ask(json!({"method": "slowmode_choices"}))["ok"][0], json!({"secs": 0, "label": "Off"}));
        assert_eq!(ask(json!({"method": "disappearing_choices", "current": null}))["ok"][1], json!({"secs": 2419200, "label": "4 weeks"}), "Signal's order, longest first");
        assert!(ask(json!({"method": "slowmode_choices", "current": "lots"}))["err"].as_str().unwrap().starts_with("bad request"));
        // Not ours: pure.rs's, or sg_call's.
        assert!(super::route(r#"{"method":"size_text","bytes":1}"#).is_none());
        assert!(super::route(r#"{"method":"servers","note":"mute_choices"}"#).is_none());
    }
}
