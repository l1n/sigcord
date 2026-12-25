//! The friend map's share editor (`guild_core::friend_map::share_editor`)
//! for the phone.
//!
//! ```text
//! map_share_editor {mode, until?, now: {ms, offset}, located, probes?} → ShareEditor
//!   {modes: [{mode, label, chosen, enabled}], explain,
//!    how_long: [{label, until, chosen}], place_names: {label, enabled}, weather: {label, enabled}}
//!   (probes: midnight_probes' moments, each {ms, offset} as the phone reads it there)
//! map_sticker_editor {pin?}            → {title, note, action, nobody, search, none}: putting
//!   a sticker at a spot, or by `pin`'s pin (guild_core::friend_map::stickers)
//! midnight_probes {now}               → [ms, ms]: the moments whose offsets say when
//!   tomorrow starts (guild_core::when::next_midnight; status_clear_at takes them too)
//! ```

use guild_core::friend_map::share_editor;
use guild_core::when::Local;
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    MapShareEditor {
        mode: String,
        #[serde(default)]
        until: Option<u64>,
        now: Local,
        #[serde(default)]
        located: bool,
        #[serde(default)]
        probes: Vec<Local>,
    },
    MapStickerEditor {
        #[serde(default)]
        pin: Option<String>,
    },
    MidnightProbes {
        now: Local,
    },
}

pub(crate) const METHODS: [&str; 3] = ["map_share_editor", "map_sticker_editor", "midnight_probes"];

pub(crate) fn route(request: &str) -> Option<String> {
    crate::pure_route::route(request, &METHODS, |r: Req| match r {
        Req::MapShareEditor { mode, until, now, located, probes } => json!(share_editor::editor(&mode, until, now, located, &probes)),
        Req::MapStickerEditor { pin } => json!(guild_core::friend_map::stickers::editor(pin.as_deref())),
        Req::MidnightProbes { now } => json!(guild_core::when::midnight_probes(now)),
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
        let e = ask(json!({"method": "map_share_editor", "mode": "precise", "now": {"ms": 1_000_000, "offset": 0}, "located": false}));
        assert_eq!(e["ok"]["modes"][3]["enabled"], false, "{e}");
        assert_eq!(e["ok"]["how_long"][2]["chosen"], true, "{e}");
        let e = ask(json!({"method": "map_sticker_editor"}));
        assert!(e["ok"]["note"].as_str().unwrap().contains("see this spot"), "{e}");
        let e = ask(json!({"method": "map_sticker_editor", "pin": "Ada"}));
        assert_eq!(e["ok"]["title"], "A sticker by Ada's pin");
    }
}
