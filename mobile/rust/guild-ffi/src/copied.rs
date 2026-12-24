//! Whether the app says itself that something was copied, and how a copy
//! goes onto the clipboard (`guild_core::copied`), for the phone.
//!
//! ```text
//! app_confirms_copy {os, api?}  → true where the app says "… copied." itself; false on Android 13 and
//!                                 later (api 33 up), whose system shows its own. os: android, ios, mac,
//!                                 linux, windows
//! copy_handling {what}          → {secret, clear_after_secs}: a secret is marked and cleared after that
//!                                 long if it's still ours. what: recovery_key, webhook_url, link, text
//! ```

use guild_core::copied::{self as c, System, What};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    AppConfirmsCopy {
        #[serde(flatten)]
        system: System,
    },
    CopyHandling {
        what: What,
    },
}

pub(crate) const METHODS: [&str; 2] = ["app_confirms_copy", "copy_handling"];

pub(crate) fn route(request: &str) -> Option<String> {
    crate::pure_route::route(request, &METHODS, |r: Req| match r {
        Req::AppConfirmsCopy { system } => json!(c::app_confirms(system)),
        Req::CopyHandling { what } => json!(c::handling(what)),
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
        assert_eq!(ask(json!({"method": "app_confirms_copy", "os": "android", "api": 34}))["ok"], false);
        assert_eq!(ask(json!({"method": "app_confirms_copy", "os": "android", "api": 32}))["ok"], true);
        // iOS has no level to give; one sent anyway changes nothing.
        assert_eq!(ask(json!({"method": "app_confirms_copy", "os": "ios"}))["ok"], true);
        assert_eq!(ask(json!({"method": "app_confirms_copy", "os": "ios", "api": 0}))["ok"], true);
        assert_eq!(ask(json!({"method": "copy_handling", "what": "recovery_key"}))["ok"], json!({"secret": true, "clear_after_secs": 60}));
        assert_eq!(ask(json!({"method": "copy_handling", "what": "link"}))["ok"], json!({"secret": false, "clear_after_secs": null}));
        // Something core doesn't know isn't guessed at.
        assert!(ask(json!({"method": "copy_handling", "what": "password"}))["err"].as_str().unwrap().starts_with("bad request"));
    }
}
