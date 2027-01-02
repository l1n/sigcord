//! A channel's editor (`guild_core::channel_editor`) and a webhook's
//! origin line, for the phone: pure, answered through `sg_pure` as
//! pure.rs's are, in their own door as choices.rs's are.
//!
//! ```text
//! channel_kind_choices {current}     → [{key, label, help}] (Discord's kinds; a newer current kept)
//! channel_kind_key {kind, forum, media} → "text", "forum", "media", …
//! channel_kind_parts {key}           → {kind, forum, media} (what a picked kind saves)
//! directory_ok {key}                 → whether its Directory switch shows
//! override_choices                   → [{key, label, help}] (a channel's Permissions page)
//! webhook_channels {channels}        → [{id, name, kind, locked}] (where a webhook may post)
//! webhook_origin {host, bridged_from?} → "Posted through a webhook that Ada's app hosts."
//! ```

use crate::refusal::bad_request;
use guild_core::channel_editor as ce;
use guild_core::event_rules::ChannelPick;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    ChannelKindChoices {
        #[serde(default)]
        current: String,
    },
    ChannelKindKey {
        kind: String,
        #[serde(default)]
        forum: bool,
        #[serde(default)]
        media: bool,
    },
    ChannelKindParts {
        key: String,
    },
    DirectoryOk {
        key: String,
    },
    OverrideChoices,
    WebhookChannels {
        channels: Vec<ChannelPick>,
    },
    WebhookOrigin {
        host: String,
        #[serde(default)]
        bridged_from: Option<String>,
    },
    #[serde(other)]
    Other,
}

/// The methods answered here.
pub(crate) const METHODS: [&str; 7] =
    ["channel_kind_choices", "channel_kind_key", "channel_kind_parts", "directory_ok", "override_choices", "webhook_channels", "webhook_origin"];

/// One of ours, answered; None for every other method.
pub(crate) fn route(request: &str) -> Option<String> {
    if !METHODS.iter().any(|m| request.contains(m)) {
        return None;
    }
    let out: Value = match serde_json::from_str::<Req>(request) {
        Ok(Req::ChannelKindChoices { current }) => json!({"ok": ce::kind_choices(&current)}),
        Ok(Req::ChannelKindKey { kind, forum, media }) => json!({"ok": ce::kind_key(&kind, forum, media)}),
        Ok(Req::ChannelKindParts { key }) => json!({"ok": ce::kind_parts(&key)}),
        Ok(Req::DirectoryOk { key }) => json!({"ok": ce::directory_ok(&key)}),
        Ok(Req::OverrideChoices) => json!({"ok": ce::override_choices()}),
        Ok(Req::WebhookChannels { channels }) => json!({"ok": ce::webhook_channels(&channels)}),
        Ok(Req::WebhookOrigin { host, bridged_from }) => json!({"ok": guild_core::webhook::origin_line(&host, bridged_from.as_deref())}),
        Ok(Req::Other) => return None,
        Err(e) => {
            let head: Value = serde_json::from_str(request).ok()?;
            if !METHODS.contains(&head.get("method")?.as_str()?) {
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
        assert_eq!(ask(json!({"method": "channel_kind_choices", "current": "text"}))["ok"].as_array().unwrap().len(), 6);
        assert_eq!(ask(json!({"method": "channel_kind_key", "kind": "announcement", "forum": true}))["ok"], "forum");
        assert_eq!(ask(json!({"method": "channel_kind_parts", "key": "media"}))["ok"], json!({"kind": "text", "forum": true, "media": true}));
        assert_eq!(ask(json!({"method": "directory_ok", "key": "voice"}))["ok"], false);
        assert_eq!(ask(json!({"method": "override_choices"}))["ok"][0]["label"], "Send Messages");
        let w = ask(json!({"method": "webhook_channels", "channels": [{"id": "a", "name": "a", "kind": "forum"}, {"id": "b", "name": "b", "kind": "voice"}]}));
        assert_eq!(w["ok"], json!([{"id": "b", "name": "b", "kind": "voice", "locked": false, "label": "b"}]), "no \"#\" before a voice channel");
        assert_eq!(ask(json!({"method": "webhook_origin", "host": "Ada", "bridged_from": "Discord"}))["ok"], "From Discord, bridged by Ada's account.");
        assert!(ask(json!({"method": "directory_ok"}))["err"].as_str().unwrap().starts_with("bad request"));
        assert!(super::route(r#"{"method":"channel_settings"}"#).is_none(), "sg_call's");
    }
}
