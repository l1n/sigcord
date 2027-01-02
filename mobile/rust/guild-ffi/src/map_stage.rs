//! The friend map as it moves (`guild_core::map_stage`), for the phone.
//! Called for each frame drawn while something moves, so the stage goes in
//! and comes back: nothing is kept here.
//!
//! ```text
//! map_opening {pins: [Pin], view: View} → Stage (where the map opens)
//! map_frame {stage, acts: [Act], pins: [Pin], view: View} → {stage, frame: Frame}
//!   (Pin: {key, lat, lon, heading?}, "me" or an ACI; View: {w, h, top?, right?,
//!   bottom?, left?, now, still?}; Act: {"do": "pan", dx, dy}, …; the stage is
//!   the caller's to keep, not to read)
//! map_words                          → the map's words (map_stage::look::Words)
//! map_together {names}               → "Ada, Grace and 3 more"
//! map_spot {names, friends: [[name, line]]} → "Ada and Bo. Ada, at home.": a pin, said aloud
//! map_message_words {name}           → {hint, sent} (the box on a friend's card)
//! ```

use guild_core::map_stage::{look, Act, Pin, Stage, View};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    MapOpening { pins: Vec<Pin>, view: View },
    MapFrame { stage: Stage, #[serde(default)] acts: Vec<Act>, pins: Vec<Pin>, view: View },
    MapWords,
    MapTogether { names: Vec<String> },
    MapSpot { names: Vec<String>, friends: Vec<(String, String)> },
    MapMessageWords { name: String },
    MapWayTo { name: String },
}

pub(crate) const METHODS: [&str; 7] = ["map_opening", "map_frame", "map_words", "map_together", "map_spot", "map_message_words", "map_way_to"];

pub(crate) fn route(request: &str) -> Option<String> {
    crate::pure_route::route(request, &METHODS, |r: Req| match r {
        Req::MapOpening { pins, view } => json!(Stage::opening(&pins, &view)),
        Req::MapFrame { mut stage, acts, pins, view } => {
            let frame = stage.frame(&acts, &pins, &view);
            json!({"stage": stage, "frame": frame})
        }
        Req::MapWords => json!(look::WORDS),
        Req::MapTogether { names } => json!(look::together(&names.iter().map(String::as_str).collect::<Vec<_>>())),
        Req::MapSpot { names, friends } => {
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            json!(look::spot(&names, &friends.iter().map(|(n, l)| (n.as_str(), l.as_str())).collect::<Vec<_>>()))
        }
        Req::MapMessageWords { name } => json!({"hint": look::message_hint(&name), "sent": look::messaged(&name)}),
        Req::MapWayTo { name } => json!(guild_core::friend_map::words::way_to(&name)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn ask(req: Value) -> Value {
        let out: Value = serde_json::from_str(&route(&req.to_string()).expect("a method of this door")).unwrap();
        assert!(out.get("err").is_none(), "{req} -> {out}");
        out["ok"].clone()
    }

    #[test]
    fn a_frame_there_and_back() {
        let pins = json!([{"key": "me", "lat": 37.8, "lon": -122.4}, {"key": "ada", "lat": 37.9, "lon": -122.4}]);
        let view = |now: f64| json!({"w": 400, "h": 800, "bottom": 200, "now": now});
        let stage = ask(json!({"method": "map_opening", "pins": pins, "view": view(0.0)}));
        let r = ask(json!({"method": "map_frame", "stage": stage, "pins": pins, "view": view(0.0)}));
        assert_eq!((r["frame"]["spots"][0]["x"].as_f64(), r["frame"]["edges"][0]["away"].as_str()), (Some(200.0), Some("11 km")));
        assert!(r["frame"].get("next").is_none() && r["frame"]["tiles"].as_array().unwrap().len() > 2);
        // A flight to Ada, a frame at a time.
        let mut r = ask(json!({"method": "map_frame", "stage": r["stage"], "acts": [{"do": "follow", "key": "ada"}], "pins": pins, "view": view(10.0)}));
        assert_eq!(r["frame"]["moving"], true);
        for i in 0..200 {
            r = ask(json!({"method": "map_frame", "stage": r["stage"], "pins": pins, "view": view(10.0 + 16.0 * i as f64)}));
        }
        assert_eq!(r["frame"]["moving"], false);
        assert!((r["frame"]["camera"]["lat"].as_f64().unwrap() - 37.9).abs() < 0.01);
    }

    #[test]
    fn words() {
        assert_eq!(ask(json!({"method": "map_words"}))["on_my_way"], "On My Way");
        assert_eq!(ask(json!({"method": "map_together", "names": ["Ada", "Bea", "Cal", "Dan"]})), "Ada, Bea and 2 more");
        assert_eq!(ask(json!({"method": "map_message_words", "name": "Ada"})), json!({"hint": "Message Ada", "sent": "Sent to Ada"}));
        assert_eq!(ask(json!({"method": "map_way_to", "name": "Ada"})), "On my way to Ada");
    }
}
