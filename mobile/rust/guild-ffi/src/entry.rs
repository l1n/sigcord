//! The way in (`guild_core::entry`) for the phone: what to draw at each
//! step, the pictures that move, and a code's countdown.
//!
//! ```text
//! entry_screen {at, facts?}  → Screen (at: "welcome", "which", …; facts: on, signal,
//!                              tablet, demo, way, name, history, old, stand_in)
//! entry_after {trouble}      → the step a linking `error`'s `trouble` leads to
//! entry_scene {scene, from?} → Scene, from the phase `from` on
//! entry_look                 → {dark, light: {colours, inks: ink → 0xAARRGGBB},
//!                              icons, taps: name → {size, paths}}
//! entry_left {until, now}    → {line, part, over, aloud}
//! entry_words                → {opens, moment, getting_code, asking, not_shared, not_opened, code,
//!                              code_coming} (opens: the link that takes Signal to its linked devices)
//! link_stamped {url, until}  → the code to send to Note to Self, with its end
//! ```

use guild_core::entry::{self, countdown, drawings, moving, At, Facts};
use guild_core::link_code;
use guild_core::linking::Trouble;
use serde::Deserialize;
use serde_json::{json, Map, Value};

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    EntryScreen {
        at: At,
        #[serde(default)]
        facts: Facts,
    },
    EntryAfter {
        trouble: Trouble,
    },
    EntryScene {
        scene: moving::Name,
        #[serde(default)]
        from: usize,
    },
    EntryLook,
    EntryLeft {
        until: u64,
        now: u64,
    },
    EntryWords,
    LinkStamped {
        url: String,
        until: u64,
    },
}

const METHODS: [&str; 7] = ["entry_screen", "entry_after", "entry_scene", "entry_look", "entry_left", "entry_words", "link_stamped"];

fn inks(dark: bool) -> Value {
    Value::Object(moving::Ink::ALL.iter().map(|i| (json!(i).as_str().unwrap_or_default().to_string(), json!(i.argb(dark)))).collect::<Map<_, _>>())
}

fn named(l: &[(Value, Value)]) -> Value {
    Value::Object(l.iter().map(|(k, v)| (k.as_str().unwrap_or_default().to_string(), v.clone())).collect())
}

pub(crate) fn route(request: &str) -> Option<String> {
    crate::pure_route::route(request, &METHODS, |r: Req| match r {
        Req::EntryScreen { at, facts } => json!(entry::screen(at, &facts)),
        Req::EntryAfter { trouble: t } => json!(entry::after(&t)),
        Req::EntryScene { scene, from } => json!(moving::scene(scene, from)),
        Req::EntryLook => {
            let of = |dark| json!({"colours": drawings::colours(dark), "inks": inks(dark)});
            let icons = drawings::ICONS.map(|i| (json!(i), json!(drawings::icon(i))));
            let taps = drawings::TAPS.map(|t| (json!(t), json!(drawings::tap(t))));
            json!({"dark": of(true), "light": of(false), "icons": named(&icons), "taps": named(&taps)})
        }
        Req::EntryLeft { until, now } => json!(countdown::left(until, now)),
        Req::EntryWords => json!({
            "opens": entry::OPENS_LINKED_DEVICES,
            "moment": entry::MOMENT,
            "getting_code": entry::GETTING_CODE,
            "asking": entry::ASKING,
            "not_shared": entry::NOT_SHARED,
            "not_opened": entry::NOT_OPENED,
            "code": entry::CODE,
            "code_coming": entry::CODE_COMING,
        }),
        Req::LinkStamped { url, until } => json!(link_code::stamped(&url, until)),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    fn ask(req: Value) -> Value {
        let out: Value = serde_json::from_str(&crate::pure::pure(&req.to_string())).unwrap();
        assert!(out.get("err").is_none(), "{req} -> {out}");
        out["ok"].clone()
    }

    #[test]
    fn the_phone_gets_whole_screens() {
        let s = ask(json!({"method": "entry_screen", "at": "computer_point", "facts": {"on": "ios"}}));
        assert_eq!((s["back"].as_str(), s["main"]["go"]["do"].as_str()), (Some("computer_send"), Some("open_signal")));
        assert_eq!(s["moving"], json!({"scene": "computer", "from": 1}));
        assert_eq!(s["steps"][0]["tap"], "continue");
        assert_eq!(s["steps"][0]["line"][1], json!({"text": "Linked Devices", "bold": true}));
        let s = ask(json!({"method": "entry_screen", "at": "which"}));
        assert_eq!(s["choices"][0]["go"], json!({"do": "to", "at": "computer_send"}));
        assert_eq!(ask(json!({"method": "entry_words"}))["opens"], guild_core::entry::OPENS_LINKED_DEVICES);
    }

    #[test]
    fn everything_drawn_has_a_colour() {
        let look = ask(json!({"method": "entry_look"}));
        let s = ask(json!({"method": "entry_scene", "scene": "photo", "from": 1}));
        assert_eq!((s["fps"].as_u64(), s["phases"].as_array().unwrap().len()), (Some(30), 2));
        let part = &s["parts"][0];
        assert!(part["paths"][0]["d"][0]["m"].is_array() && part["poses"][0]["x"].is_number(), "{}", part["paths"][0]);
        let still = ["icons", "taps"].into_iter().flat_map(|k| look[k].as_object().unwrap().values());
        assert_eq!(still.clone().count(), 11);
        for p in s["parts"].as_array().unwrap().iter().chain(still).flat_map(|p| p["paths"].as_array().unwrap()) {
            for ink in [&p["fill"], &p["stroke"][0]].into_iter().filter_map(Value::as_str) {
                assert!(look["dark"]["inks"][ink].is_u64() && look["light"]["inks"][ink].is_u64(), "{ink} has no colour");
            }
        }
    }

    /// Every `trouble` linking.rs says has a step.
    #[test]
    fn trouble_and_time() {
        let after = |t: &str| ask(json!({"method": "entry_after", "trouble": t}));
        let all = ["ran_out", "offline", "no_room", "no_number", "full", "not_open", "other", "something newer"];
        assert_eq!(all.map(|t| after(t).as_str().unwrap().to_string()), ["ran_out", "offline", "no_room", "no_number", "full", "not_open", "failed", "failed"]);
        assert_eq!(ask(json!({"method": "entry_left", "until": 90_000, "now": 22_000}))["line"][1]["text"], "1:08");
        assert_eq!(ask(json!({"method": "link_stamped", "url": "sgnl://x?a=b", "until": 7})), "sgnl://x?a=b&until=7");
    }
}
