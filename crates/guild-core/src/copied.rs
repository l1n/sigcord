//! Saying that something was copied, once for every app (see
//! docs/design/navigation.md, One "copied"). Android 13 (API 33) and later shows its own
//! confirmation whenever an app puts something on the clipboard, with a
//! preview of it, and Android asks apps not to add theirs there: our
//! SnackBar ("Group link copied.") stacked under the system's. Elsewhere
//! (older Android, iOS, the computers) nothing says it, so the app does.
//! Either way the person gets one confirmation. Android's guidance:
//! developer.android.com/develop/ui/views/touch-and-input/copy-paste,
//! "Avoid duplicate notifications".
//!
//! And how a copy goes onto the clipboard, the same on every app (see
//! docs/design/navigation.md, Secrets on the clipboard): each copy names
//! [`What`] it is, and core says whether that's a secret, which each
//! system then keeps out of previews, clipboard history and other devices,
//! and takes off the clipboard after a while if it's still ours.

use serde::{Deserialize, Serialize};

/// The first Android API level whose system confirms a copy itself
/// (Android 13).
pub const ANDROID_CONFIRMS_FROM: u32 = 33;

/// Where the app runs, as far as a copy goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "os", rename_all = "snake_case")]
pub enum System {
    /// `api`: Android's API level (Build.VERSION.SDK_INT).
    Android { api: u32 },
    Ios,
    Mac,
    Linux,
    Windows,
}

/// Whether the app says itself that something was copied (a toast, a
/// SnackBar, a "copied" line): everywhere the system doesn't.
pub fn app_confirms(system: System) -> bool {
    !matches!(system, System::Android { api } if api >= ANDROID_CONFIRMS_FROM)
}

/// What a copy puts on the clipboard, as both apps name it at each Copy:
/// they say what it is, and [`handling`] says how it goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    /// The encrypted backup's recovery key: the only way to open it, and
    /// shown once (backup.rs).
    RecoveryKey,
    /// A webhook's address: its token lets whoever has it post in the
    /// channel, and it's shown once (webhooks.rs).
    WebhookUrl,
    /// A link made to be passed on: an invite, a group's, a call's, a
    /// sticker pack's, the source code's.
    Link,
    /// Anything else: an id, a name, a number, a template, the debug log.
    Text,
}

/// How long a secret stays on the clipboard, in seconds: Signal's phones
/// clear a copied recovery key after a minute (Signal-Android's
/// `Util.SENSITIVE_CLIPBOARD_TIMEOUT_SECONDS`, Signal-iOS's
/// `SaveAccountEntropyPoolViewController`, an `expirationDate` a minute on;
/// Signal-Desktop clears its backup key after 45 s).
pub const SECRET_CLEAR_AFTER_SECS: u32 = 60;

/// How a copy goes onto the clipboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Handling {
    /// A secret, marked as each system asks so that it stays out of the
    /// copy's preview, clipboard history and managers, keyboards'
    /// suggestions and other devices' clipboards.
    pub secret: bool,
    /// Taken off the clipboard after this many seconds, if the clipboard
    /// still holds this copy (something copied since is left alone).
    pub clear_after_secs: Option<u32>,
}

/// How a copy of `what` goes: secrets marked and cleared after a minute,
/// as Signal's own apps do for a recovery key; everything else plainly.
pub fn handling(what: What) -> Handling {
    let secret = matches!(what, What::RecoveryKey | What::WebhookUrl);
    Handling { secret, clear_after_secs: secret.then_some(SECRET_CLEAR_AFTER_SECS) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_are_marked_and_cleared_the_rest_go_plainly() {
        for what in [What::RecoveryKey, What::WebhookUrl] {
            assert_eq!(handling(what), Handling { secret: true, clear_after_secs: Some(60) }, "{what:?}");
        }
        for what in [What::Link, What::Text] {
            assert_eq!(handling(what), Handling { secret: false, clear_after_secs: None }, "{what:?}");
        }
    }

    #[test]
    fn named_as_the_apps_name_them() {
        let what: What = serde_json::from_value(serde_json::json!("recovery_key")).unwrap();
        assert_eq!(what, What::RecoveryKey);
        let what: What = serde_json::from_value(serde_json::json!("webhook_url")).unwrap();
        assert_eq!(what, What::WebhookUrl);
        assert!(serde_json::from_value::<What>(serde_json::json!("password")).is_err(), "only what core knows");
        assert_eq!(
            serde_json::to_value(handling(What::RecoveryKey)).unwrap(),
            serde_json::json!({"secret": true, "clear_after_secs": 60})
        );
        assert_eq!(serde_json::to_value(handling(What::Link)).unwrap(), serde_json::json!({"secret": false, "clear_after_secs": null}));
    }

    #[test]
    fn one_confirmation_the_systems_where_it_gives_one() {
        assert!(app_confirms(System::Android { api: 32 }), "Android 12L: nothing but ours");
        assert!(!app_confirms(System::Android { api: 33 }), "Android 13: the system's preview");
        assert!(!app_confirms(System::Android { api: 36 }));
        for s in [System::Ios, System::Mac, System::Linux, System::Windows] {
            assert!(app_confirms(s), "{s:?} says nothing itself");
        }
    }

    #[test]
    fn as_the_phone_names_it() {
        let s: System = serde_json::from_value(serde_json::json!({"os": "android", "api": 34})).unwrap();
        assert_eq!(s, System::Android { api: 34 });
        let s: System = serde_json::from_value(serde_json::json!({"os": "ios"})).unwrap();
        assert_eq!(s, System::Ios);
    }
}
