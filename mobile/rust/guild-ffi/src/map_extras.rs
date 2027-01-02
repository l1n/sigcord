//! What's around the friend map, for the apps
//! (guild_core::friend_map::extras):
//!
//! ```text
//! map_explored                   → ExploredView
//! map_explored_cells {z,x0,y0,x1,y1} → {z, cells: [[x,y]], coarse: [[x,y]]}
//! map_recap {month}              → Recap|null
//! map_offset {seconds}           (the phone's from UTC)
//! map_compare {aci, on}
//! map_closest                    → ClosestView      map_set_closest {on}
//! map_listening                  → ListeningView    map_listen_with {aci, on}
//! map_listening_wanted           → bool: look at what's playing?
//! map_playing {playing?: {app, audio, title, artist}}
//! map_widget                     → Widget
//! map_picture {lat, lon, zoom, width, height, scale, dark} → base64 PNG|null
//!                                  (waits for tiles: call it apart)
//! ```

use super::Session;
use crate::map_picture::{draw, Shot};
use crate::refusal::{bad_request, err_json};
use base64::Engine as _;
use guild_core::friend_map::listening::Playing;
use guild_core::{Aci, Client};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    MapExplored,
    MapExploredCells { z: u8, x0: u32, y0: u32, x1: u32, y1: u32 },
    MapRecap { month: u32 },
    MapOffset { seconds: i32 },
    MapCompare { aci: Aci, on: bool },
    MapClosest,
    MapSetClosest { on: bool },
    MapListening,
    MapListenWith { aci: Aci, on: bool },
    MapListeningWanted,
    MapPlaying {
        #[serde(default)]
        playing: Option<Playing>,
    },
    MapWidget,
    MapPicture { lat: f64, lon: f64, zoom: f64, width: u32, height: u32, scale: f64, dark: bool },
}

const OURS: &[&str] = &[
    "map_explored",
    "map_explored_cells",
    "map_recap",
    "map_offset",
    "map_compare",
    "map_closest",
    "map_set_closest",
    "map_listening",
    "map_listen_with",
    "map_listening_wanted",
    "map_playing",
    "map_widget",
    "map_picture",
];

/// One of ours, answered; None for every other method.
pub(crate) fn route(h: u64, s: &Arc<Session>, request: &str) -> Option<String> {
    let head: Value = serde_json::from_str(request).ok()?;
    if !OURS.contains(&head.get("method")?.as_str()?) {
        return None;
    }
    let out = serde_json::from_value::<Req>(head).map_err(bad_request).and_then(|r| s.client().and_then(|c| handle(h, s, &c, r)));
    Some(match out {
        Ok(v) => json!({"ok": v}).to_string(),
        Err(e) => err_json(&e),
    })
}

fn handle(h: u64, s: &Arc<Session>, c: &Client, r: Req) -> anyhow::Result<Value> {
    let rt = &s.rt;
    Ok(match r {
        Req::MapExplored => json!(c.map_explored()),
        Req::MapExploredCells { z, x0, y0, x1, y1 } => {
            // A few screenfuls.
            // Not translated: the app's own mistake.
            anyhow::ensure!(z <= 17 && x1 >= x0 && y1 >= y0 && u64::from(x1 - x0) * u64::from(y1 - y0) <= 400_000, "too big an area");
            json!(c.map_explored_cells(z, x0, y0, x1, y1))
        }
        Req::MapRecap { month } => json!(c.map_recap(month)),
        Req::MapOffset { seconds } => {
            c.map_set_offset(seconds);
            Value::Null
        }
        Req::MapCompare { aci, on } => {
            rt.block_on(c.map_compare(&aci, on));
            Value::Null
        }
        Req::MapClosest => json!(c.map_closest()),
        Req::MapSetClosest { on } => {
            c.map_set_closest(on);
            Value::Null
        }
        Req::MapListening => json!(c.map_listening()),
        Req::MapListenWith { aci, on } => {
            rt.block_on(c.map_listen_with(&aci, on));
            Value::Null
        }
        Req::MapListeningWanted => json!(c.map_listening_wanted()),
        Req::MapPlaying { playing } => {
            rt.block_on(c.map_playing(playing));
            Value::Null
        }
        Req::MapWidget => json!(c.map_widget()),
        Req::MapPicture { lat, lon, zoom, width, height, scale, dark } => {
            // The palette chosen for the map.
            let look = guild_map::palette::chosen(&crate::map::palette(s, None), dark);
            let shot = Shot { lat, lon, zoom, width, height, scale, look: &look };
            let tile = |z, x, y| guild_map::DrawList::decode(&crate::map::tile(h, z, x, y).ok()?).ok();
            json!(draw(&shot, &tile).map(|png| base64::engine::general_purpose::STANDARD.encode(png)))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn ok(h: u64, req: Value) -> Value {
        let out: Value = serde_json::from_str(&crate::call(h, &req.to_string())).unwrap();
        assert!(out.get("err").is_none(), "{req} -> {out}");
        out["ok"].clone()
    }

    /// A demo, once `method`'s answer is `ready`, and that answer.
    fn demo(method: &str, ready: impl Fn(&Value) -> bool) -> (u64, Value) {
        let h = crate::start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        let start = std::time::Instant::now();
        loop {
            let out: Value = serde_json::from_str(&crate::call(h, &json!({"method": method}).to_string())).unwrap();
            if ready(&out["ok"]) {
                return (h, out["ok"].clone());
            }
            assert!(start.elapsed() < crate::test_wait::WAIT, "{out}");
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn row(v: &Value, name: &str) -> Option<Value> {
        v["rows"].as_array()?.iter().find(|r| r["name"] == name).cloned()
    }

    #[test]
    fn the_demos_explored_through_the_ffi() {
        let (h, v) = demo("map_explored", |v| row(&v["compare"], "Ada").is_some_and(|r| r["on"] == true && !r["rank"].is_null()));
        assert!(v["countries"].as_array().unwrap().iter().any(|c| c["name"] == "Japan"), "{v}");
        let month = v["months"][0]["id"].clone();
        assert!(ok(h, json!({"method": "map_recap", "month": month}))["stats"].is_array());
        let cells = ok(h, json!({"method": "map_explored_cells", "z": 5, "x0": 0, "y0": 0, "x1": 31, "y1": 31}));
        assert!(cells["cells"].as_array().unwrap().len() >= 3, "{cells}");
        ok(h, json!({"method": "map_offset", "seconds": -28800}));
        let ada = row(&v["compare"], "Ada").unwrap()["aci"].clone();
        ok(h, json!({"method": "map_compare", "aci": ada, "on": false}));
        assert_eq!(row(&ok(h, json!({"method": "map_explored"}))["compare"], "Ada").unwrap()["on"], false);
        crate::stop(h);
    }

    #[test]
    fn the_demos_closest_through_the_ffi() {
        let (h, v) = demo("map_closest", |v| v["friends"].as_array().is_some_and(|f| !f.is_empty()));
        assert_eq!(v["on"], true);
        ok(h, json!({"method": "map_set_closest", "on": false}));
        assert_eq!(ok(h, json!({"method": "map_closest"}))["friends"], json!([]));
        crate::stop(h);
    }

    #[test]
    fn the_demos_listening_through_the_ffi() {
        let (h, v) = demo("map_listening", |v| row(v, "Ada").is_some_and(|r| r["line"].as_str().is_some_and(|l| l.starts_with("Listening to"))));
        let ada = row(&v, "Ada").unwrap()["aci"].clone();
        assert_eq!(ok(h, json!({"method": "map_listening_wanted"})), false);
        ok(h, json!({"method": "map_listen_with", "aci": ada, "on": true}));
        assert_eq!(ok(h, json!({"method": "map_listening_wanted"})), true);
        ok(h, json!({"method": "map_playing", "playing": {"app": "com.spotify.music", "title": "Low Tide", "artist": "The Paper Owls"}}));
        assert_eq!(ok(h, json!({"method": "map_listening"}))["now"], "Now: Low Tide by The Paper Owls");
        ok(h, json!({"method": "map_playing"}));
        crate::stop(h);
    }

    #[test]
    fn the_demos_widget_through_the_ffi() {
        let (h, w) = demo("map_widget", |w| {
            let friends = w["friends"].as_array().cloned().unwrap_or_default();
            friends.len() >= 2 && friends[0]["lat"].is_number() && friends.iter().any(|f| f["aside"].as_str().is_some_and(|a| a.starts_with("Listening to")))
        });
        assert_eq!((w["state"].as_str(), w["words"]["credit"].as_str()), (Some("friends"), Some("© OpenStreetMap")));
        let (lat, lon) = (w["friends"][0]["lat"].clone(), w["friends"][0]["lon"].clone());
        let png = ok(h, json!({"method": "map_picture", "lat": lat, "lon": lon, "zoom": 14.5, "width": 200, "height": 200, "scale": 2.0, "dark": false}));
        assert!(png.as_str().is_some_and(|p| p.starts_with("iVBOR")), "{png}");
        crate::stop(h);
    }

    /// The phones list the widgets before any of our code runs, so each has
    /// these few words of its own.
    #[test]
    fn the_phones_own_words_are_these() {
        let app = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../app");
        let read = |p: &str| std::fs::read_to_string(app.join(p)).unwrap();
        let android = read("android/app/src/main/res/values/widgets.xml").replace("\\'", "'");
        let w = guild_core::friend_map::widget::WORDS;
        for (key, word) in [("friend", w.one), ("friend_about", w.one_about), ("friends", w.several), ("friends_about", w.several_about)] {
            assert!(android.contains(&format!("<string name=\"widget_{key}\">{word}</string>")), "{key}");
        }
        let ios = read("ios/MapWidget/MapWidget.swift");
        for (name, about) in [(w.one, w.one_about), (w.several, w.several_about)] {
            assert!(ios.contains(&format!(".configurationDisplayName(\"{name}\")\n      .description(\"{about}\")")), "{name}");
        }
        for word in [w.buzz, w.gone] {
            assert!(ios.contains(&format!("\"{word}\"")), "{word}");
        }
    }
}
