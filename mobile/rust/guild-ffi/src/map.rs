//! The friend map for the apps (guild_core::friend_map).
//!
//! Requests go through `sg_call` like any other, with `map_`-prefixed
//! methods (handled here, before lib.rs's `Req`):
//!
//! ```text
//! map_view                       → {view: MapView, people: [{aci,name}],
//!                                   credits: [[text, url]], trouble?: why the map
//!                                   isn't loading (guild_map::Trouble)}
//! map_look                       → {land, night: [[day, night]]} (RGB)
//! map_enable {on}
//! map_source {on}                (send our location from this device)
//! map_share {aci, mode: "off"|"precise"|"approximate"|"frozen"|"ghost",
//!            until?: ms, frozen?: [lat,lon], place_names?, weather?}
//! map_fix {lat, lon, acc?, at, speed?, heading?, battery?, charging?}
//! map_capture                    → "off"|"foreground"|"background"|"live"
//! map_watch {aci, on}            map_buzz {aci} → "Buzzed Ada"
//! map_pick {query?}              → [{aci, name, detail?, line?}] (Share with
//!                                   someone…: friend_map/person.rs)
//! map_start_trip {dest: {kind:"place",name,lat,lon}|{kind:"friend",aci}, to:[aci]}
//! map_end_trip
//! map_add_place {name, kind:"home"|"work"|"custom", lat, lon} → id
//! map_remove_place {id}          map_visits {limit?}   map_clear_visits
//! map_clear_footprint            map_footprint {x0,y0,x1,y1} → [[x,y]] (zoom 15)
//! map_sticker_shelf {query?}     → [{title, art: [{emoji, files, sticker?}]}]
//! map_place_sticker {at: {spot: [lat,lon]}|{friend: aci},
//!                    art: {emoji}|{sticker}, to: [aci], size?} → id
//! map_move_sticker {id, lat, lon} map_size_sticker {id, size}
//! map_remove_sticker {id}        map_hide_sticker {from, id}
//! ```
//!
//! Moments come with the changes as `{"type":"map","event":"buzz"|"bump"|
//! "watching"|"arrived"|"friend_arrived"|"sticker", ...}` (with the friend's `name`,
//! an arrival's `place`, and core's words for one worth a notification,
//! `title` and `body`). A friend in the view carries their card's lines,
//! `facts: [{icon, text}]` (guild_core::friend_map::words). Map tiles, styled into draw lists
//! (guild_map::draw), come as bytes from `sg_map_tile`, freed with
//! `sg_free_bytes`. In the demo they are recorded ones, and nothing goes
//! online.

use super::{Config, Session};
use guild_core::friend_map::places::PlaceKind;
use guild_core::friend_map::stickers::{Art, At};
use guild_core::friend_map::trip::TripDest;
use guild_core::friend_map::{Fix, MapEvent, Share, ShareMode};
use guild_core::{Aci, Client};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, LazyLock, Mutex, Weak};

/// Disk space a session's map tiles may take.
const TILE_CACHE: u64 = 150 << 20;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum MapReq {
    MapView,
    MapEnable { on: bool },
    MapShare {
        aci: String,
        mode: String,
        #[serde(default)]
        until: Option<u64>,
        #[serde(default)]
        frozen: Option<(f64, f64)>,
        #[serde(default)]
        place_names: bool,
        #[serde(default)]
        weather: bool,
    },
    MapFix(Fix),
    MapCapture,
    MapLook,
    MapSource { on: bool },
    MapWatch { aci: String, on: bool },
    MapBuzz { aci: String },
    MapPick {
        #[serde(default)]
        query: String,
    },
    MapStartTrip { dest: Dest, to: Vec<String> },
    MapEndTrip,
    MapAddPlace { name: String, kind: String, lat: f64, lon: f64 },
    MapRemovePlace { id: String },
    MapVisits {
        #[serde(default)]
        limit: Option<usize>,
    },
    MapClearVisits,
    MapClearFootprint,
    MapFootprint { x0: u32, y0: u32, x1: u32, y1: u32 },
    MapStickerShelf {
        #[serde(default)]
        query: String,
    },
    MapPlaceSticker {
        at: At,
        art: Art,
        #[serde(default)]
        to: BTreeSet<Aci>,
        #[serde(default = "usual_size")]
        size: u16,
    },
    MapMoveSticker { id: u32, lat: f64, lon: f64 },
    MapSizeSticker { id: u32, size: u16 },
    MapRemoveSticker { id: u32 },
    MapHideSticker { from: Aci, id: u32 },
}

fn usual_size() -> u16 {
    100
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Dest {
    Place { name: String, lat: f64, lon: f64 },
    Friend { aci: String },
}

/// A `map_` request, answered; None for every other method.
pub(crate) fn route(s: &Arc<Session>, request: &str) -> Option<String> {
    let head: Value = serde_json::from_str(request).ok()?;
    if !head.get("method")?.as_str()?.starts_with("map_") {
        return None;
    }
    let out = serde_json::from_value::<MapReq>(head).map_err(|e| anyhow::anyhow!("bad request: {e}")).and_then(|r| s.client().and_then(|c| handle(s, &c, r)));
    Some(match out {
        Ok(v) => json!({"ok": v}).to_string(),
        Err(e) => json!({"err": e.to_string()}).to_string(),
    })
}

fn handle(s: &Arc<Session>, c: &Client, r: MapReq) -> anyhow::Result<Value> {
    let rt = &s.rt;
    Ok(match r {
        MapReq::MapView => view_json(s, c),
        MapReq::MapEnable { on } => {
            rt.block_on(c.map_enable(on));
            Value::Null
        }
        MapReq::MapShare { aci, mode, until, frozen, place_names, weather } => {
            let mode = match mode.as_str() {
                "off" => None,
                m => Some(ShareMode::parse(m).ok_or_else(|| anyhow::anyhow!("unknown mode {m:?}"))?),
            };
            rt.block_on(c.map_share(&Aci(aci), Share { mode, until, frozen, place_names, weather }))?;
            Value::Null
        }
        MapReq::MapFix(f) => {
            rt.block_on(c.map_fix(f));
            Value::Null
        }
        MapReq::MapCapture => serde_json::to_value(c.map_capture())?,
        // The day style's colours and their night ones, for dark themes.
        MapReq::MapLook => json!({
            "land": guild_map::style::LAND >> 8,
            "night": guild_map::style::NIGHT.iter().map(|(d, n)| [*d, *n]).collect::<Vec<_>>(),
        }),
        MapReq::MapSource { on } => {
            rt.block_on(c.map_set_source(on));
            Value::Null
        }
        MapReq::MapWatch { aci, on } => {
            rt.block_on(c.map_watch(&Aci(aci), on));
            Value::Null
        }
        MapReq::MapBuzz { aci } => json!(rt.block_on(c.map_buzz(&Aci(aci)))?),
        MapReq::MapPick { query } => json!(c.map_pick(&query)),
        MapReq::MapStartTrip { dest, to } => {
            let dest = match dest {
                Dest::Place { name, lat, lon } => TripDest::Place { name, lat, lon },
                // Core fills in the name.
                Dest::Friend { aci } => TripDest::Friend { aci: Aci(aci), name: String::new() },
            };
            let to: BTreeSet<Aci> = to.into_iter().map(Aci).collect();
            rt.block_on(c.map_start_trip(dest, to))?;
            Value::Null
        }
        MapReq::MapEndTrip => {
            rt.block_on(c.map_end_trip());
            Value::Null
        }
        MapReq::MapAddPlace { name, kind, lat, lon } => {
            let kind = PlaceKind::parse(&kind).ok_or_else(|| anyhow::anyhow!("unknown place kind {kind:?}"))?;
            json!(c.map_add_place(&name, kind, lat, lon)?)
        }
        MapReq::MapRemovePlace { id } => {
            c.map_remove_place(&id);
            Value::Null
        }
        MapReq::MapVisits { limit } => serde_json::to_value(c.map_visits(limit.unwrap_or(50).min(1000)))?,
        MapReq::MapClearVisits => {
            c.map_clear_visits(None);
            Value::Null
        }
        MapReq::MapClearFootprint => {
            c.map_clear_footprint();
            Value::Null
        }
        MapReq::MapFootprint { x0, y0, x1, y1 } => {
            // A screenful, not the world.
            anyhow::ensure!(x1 >= x0 && y1 >= y0 && (x1 - x0) as u64 * (y1 - y0) as u64 <= 400_000, "too big an area");
            json!(c.map_footprint(x0, y0, x1, y1))
        }
        MapReq::MapStickerShelf { query } => {
            anyhow::ensure!(query.len() <= 200, "the search is too long: make it shorter");
            json!(rt.block_on(c.map_sticker_shelf(&query)))
        }
        MapReq::MapPlaceSticker { at, art, to, size } => json!(rt.block_on(c.map_place_sticker(at, art, to, size))?),
        MapReq::MapMoveSticker { id, lat, lon } => {
            rt.block_on(c.map_move_sticker(id, lat, lon))?;
            Value::Null
        }
        MapReq::MapSizeSticker { id, size } => {
            rt.block_on(c.map_size_sticker(id, size))?;
            Value::Null
        }
        MapReq::MapRemoveSticker { id } => {
            rt.block_on(c.map_remove_sticker(id))?;
            Value::Null
        }
        MapReq::MapHideSticker { from, id } => {
            c.map_hide_sticker(&from, id);
            Value::Null
        }
    })
}

/// The map, plus who may be shared with, and friends' weather in words.
fn view_json(s: &Arc<Session>, c: &Client) -> Value {
    let view = c.map_view();
    let mut v = serde_json::to_value(&view).unwrap_or_default();
    if let Some(friends) = v["friends"].as_array_mut() {
        for (f, fv) in friends.iter_mut().zip(&view.friends) {
            if let Some(w) = &fv.weather {
                f["weather"]["sky"] = json!(w.sky());
            }
        }
    }
    if let (Some(me), Some(w)) = (v.get_mut("me").filter(|m| !m.is_null()), view.me.as_ref().and_then(|m| m.weather)) {
        me["weather"]["sky"] = json!(w.sky());
    }
    json!({"view": v, "people": c.map_people(), "credits": guild_map::CREDITS, "trouble": trouble(s)})
}

/// Moments into the change queue, as `{"type":"map", ...}`.
pub(crate) fn forward_events(s: &Arc<Session>, client: &Client) {
    let tx = s.tx.clone();
    let mut sub = client.map_events();
    let c = client.clone();
    s.rt.spawn(async move {
        loop {
            let e = match sub.recv().await {
                // The map screen polls map_view; a stream of these would only
                // wake the rest of the app.
                Ok(MapEvent::Changed) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Ok(e) => e,
                Err(_) => break,
            };
            if tx.send(event_json(&c, &e).to_string()).is_err() {
                break;
            }
        }
    });
}

fn event_json(c: &Client, e: &MapEvent) -> Value {
    let mut v = serde_json::to_value(e).unwrap_or_default();
    v["type"] = json!("map");
    // Arrivals' "name" is the place's; "name" below is the friend's.
    if let Some(place) = v.get("name").cloned() {
        v["place"] = place;
    }
    let who = match e {
        MapEvent::Buzz { from } | MapEvent::Sticker { from, .. } => Some(from),
        MapEvent::Bump { with, .. } => Some(with),
        MapEvent::Watching { by } => Some(by),
        MapEvent::FriendArrived { who, .. } => Some(who),
        _ => None,
    };
    if let Some(a) = who {
        v["name"] = json!(c.display_name(a));
    }
    // Core's words for it, as the desktop's toast says it.
    if let Some((title, body)) = c.map_moment(e) {
        v["title"] = json!(title);
        v["body"] = json!(body);
    }
    v
}

// ------------------------------------------------------------------ tiles

/// By handle, with whose they are.
static TILES: LazyLock<Mutex<HashMap<u64, (Weak<Session>, Arc<guild_map::Tiles>)>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn demo(s: &Session) -> bool {
    matches!(s.config, Config::Demo { .. })
}

/// Why the map isn't loading, in guild-map's words.
fn trouble(s: &Arc<Session>) -> Option<&'static str> {
    TILES.lock().unwrap().values().find(|(of, _)| of.ptr_eq(&Arc::downgrade(s))).and_then(|(_, t)| t.trouble()).map(guild_map::Trouble::words)
}

/// A tile's draw list, encoded.
pub fn tile(h: u64, z: u8, x: u32, y: u32) -> anyhow::Result<Arc<Vec<u8>>> {
    let s = super::session(h).ok_or_else(|| anyhow::anyhow!("unknown handle"))?;
    let tiles = TILES
        .lock()
        .unwrap()
        .entry(h)
        .or_insert_with(|| {
            // Next to the account's data; the demo's live in memory only.
            let dir = match &s.config {
                Config::Presage { db_path, .. } => std::path::Path::new(db_path).parent().map(|p| p.join("map-tiles")),
                Config::Demo { .. } => None,
            };
            (Arc::downgrade(&s), Arc::new(guild_map::Tiles::new(dir, TILE_CACHE)))
        })
        .1
        .clone();
    if demo(&s) {
        return tiles.draw(z, x, y, &guild_map::fixture_fetch).map_err(anyhow::Error::msg);
    }
    let c = s.client()?;
    let fetch = |url: &str, max: usize| s.rt.block_on(c.map_tile_get(url, max)).map_err(|e| e.to_string());
    tiles.draw(z, x, y, &fetch).map_err(anyhow::Error::msg)
}

pub(crate) fn forget(h: u64) {
    TILES.lock().unwrap().remove(&h);
}

/// A map tile styled into a draw list (see guild_map::draw for the
/// format), or NULL (with `*len` 0) if there's none to be had. Blocks
/// while it's fetched: call it off the UI thread. Free with
/// `sg_free_bytes(p, len)`.
///
/// # Safety
/// `len` must point to writable memory for a `usize`.
#[no_mangle]
pub unsafe extern "C" fn sg_map_tile(h: u64, z: u32, x: u32, y: u32, len: *mut usize) -> *mut u8 {
    if len.is_null() {
        return std::ptr::null_mut();
    }
    *len = 0;
    let got = catch_unwind(AssertUnwindSafe(|| tile(h, z.min(255) as u8, x, y)));
    match got {
        Ok(Ok(bytes)) => {
            let b: Box<[u8]> = bytes.as_slice().into();
            *len = b.len();
            Box::into_raw(b) as *mut u8
        }
        _ => std::ptr::null_mut(),
    }
}

/// # Safety
/// `p` and `len` must come from one `sg_map_tile` call (or `p` be NULL).
#[no_mangle]
pub unsafe extern "C" fn sg_free_bytes(p: *mut u8, len: usize) {
    if !p.is_null() {
        let _ = catch_unwind(AssertUnwindSafe(|| drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(p, len)))));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn moments_come_with_cores_words() {
        let h = crate::start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        let s = crate::session(h).unwrap();
        let start = std::time::Instant::now();
        let c = loop {
            if let Ok(c) = s.client() {
                break c;
            }
            assert!(start.elapsed() < crate::test_wait::WAIT, "the demo didn't start");
            std::thread::sleep(Duration::from_millis(50));
        };
        let v = event_json(&c, &MapEvent::Arrived { name: "Cafe".into() });
        assert_eq!((v["type"].as_str(), v["title"].as_str(), v["body"].as_str()), (Some("map"), Some("You've arrived"), Some("Your On My Way to Cafe has ended")));
        // By name, though Linus isn't sharing with us.
        let linus = s.rt.block_on(c.contacts()).into_iter().find(|p| p.name == "Linus").unwrap().aci;
        let v = event_json(&c, &MapEvent::FriendArrived { who: linus.clone(), name: String::new() });
        assert_eq!((v["title"].as_str(), v["body"].as_str()), (Some("Linus has arrived"), Some("They're with you")));
        let v = event_json(&c, &MapEvent::Buzz { from: linus });
        assert_eq!((v["title"].as_str(), v["name"].as_str()), (Some("Linus buzzed you"), Some("Linus")));
        assert!(event_json(&c, &MapEvent::Watching { by: guild_core::Aci("nobody".into()) }).get("title").is_none());
    }

    fn call(h: u64, req: Value) -> Value {
        serde_json::from_str(&crate::call(h, &req.to_string())).unwrap()
    }

    fn ok(h: u64, req: Value) -> Value {
        let out = call(h, req.clone());
        assert!(out.get("err").is_none(), "{req} -> {out}");
        out["ok"].clone()
    }

    #[test]
    fn the_demo_map_through_the_ffi() {
        let h = crate::start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        // The demo's friends arrive on the map within a few seconds.
        let start = std::time::Instant::now();
        let v = loop {
            let v = ok(h, json!({"method": "map_view"}));
            let friends = v["view"]["friends"].as_array().cloned().unwrap_or_default();
            if friends.len() == 2 && friends.iter().any(|f| f["weather"]["sky"] == "Cloudy") {
                break v;
            }
            assert!(start.elapsed() < crate::test_wait::WAIT, "{v}");
            std::thread::sleep(Duration::from_millis(100));
        };
        assert_eq!(v["view"]["enabled"], true);
        assert_eq!(v["credits"][2], json!(["© OpenStreetMap contributors", "https://www.openstreetmap.org/copyright"]));
        assert_eq!(v["trouble"], Value::Null);
        // Each friend's card, in core's words.
        let cloudy = v["view"]["friends"].as_array().unwrap().iter().find(|f| f["weather"]["sky"] == "Cloudy").unwrap().clone();
        let facts = cloudy["facts"].as_array().unwrap();
        assert!(facts.iter().any(|f| f["icon"] == "weather" && f["text"].as_str().unwrap().ends_with("°C, cloudy") && f["credit"][1] == "https://open-meteo.com/"), "{facts:?}");
        assert!(facts.iter().all(|f| f["icon"].is_string() && f["text"].is_string()));
        let people = v["people"].as_array().unwrap();
        let ada = people.iter().find(|p| p["name"] == "Ada").unwrap()["aci"].as_str().unwrap().to_string();
        assert!(!people.iter().any(|p| p["name"] == "You"));
        assert_eq!(ok(h, json!({"method": "map_capture"})), "background");
        assert_eq!(v["view"]["source"], true, "a phone sends its own location by default");
        let look = ok(h, json!({"method": "map_look"}));
        assert_eq!(look["land"], 0xF5F1E8);
        assert!(look["night"].as_array().unwrap().iter().any(|p| p[0] == 0xF5F1E8 && p[1] == 0x1B1D20));

        ok(h, json!({"method": "map_share", "aci": ada, "mode": "approximate", "until": guild_core::ids::now_ms() + 3_600_000, "weather": true}));
        let v = ok(h, json!({"method": "map_view"}));
        let share = v["view"]["shares"].as_array().unwrap().iter().find(|s| s["aci"] == ada.as_str()).unwrap().clone();
        assert_eq!((share["mode"].as_str(), share["weather"].as_bool()), (Some("approximate"), Some(true)));
        assert_eq!(share["can_buzz"], false, "Ada shares back: her card has Buzz");
        assert!(call(h, json!({"method": "map_share", "aci": ada, "mode": "sideways"}))["err"].as_str().unwrap().contains("unknown mode"));

        let id = ok(h, json!({"method": "map_add_place", "name": "Cafe", "kind": "custom", "lat": 37.80, "lon": -122.44}));
        assert!(id.is_string());
        ok(h, json!({"method": "map_remove_place", "id": id}));
        assert!(ok(h, json!({"method": "map_visits", "limit": 5})).is_array());
        assert!(call(h, json!({"method": "map_footprint", "x0": 0, "y0": 0, "x1": 32767, "y1": 32767}))["err"].is_string());
        assert_eq!(ok(h, json!({"method": "map_buzz", "aci": ada})), "Buzzed Ada");
        // Share with someone…, and the same on her menu.
        assert_eq!(v["view"]["pick_words"]["open"], "Share with someone…");
        let found = ok(h, json!({"method": "map_pick", "query": "ada"}));
        assert_eq!((found[0]["aci"].as_str(), found[0]["line"].as_str()), (Some(ada.as_str()), Some("+1 555 010 0101 · Sharing: Approximate")), "{found}");
        assert!(ok(h, json!({"method": "map_pick"})).as_array().unwrap().len() > 1);
        let menu = ok(h, json!({"method": "member_actions", "server": "home", "member": ada}));
        let labels: Vec<&str> = menu["rows"].as_array().unwrap().iter().map(|r| r["label"].as_str().unwrap()).collect();
        assert!(labels.contains(&"Buzz") && labels.contains(&"Sharing Location: Approximate…"), "{labels:?}");
        ok(h, json!({"method": "map_start_trip", "dest": {"kind": "friend", "aci": ada}, "to": [ada]}));
        assert!(ok(h, json!({"method": "map_view"}))["view"]["trip"]["name"] == "Ada");
        ok(h, json!({"method": "map_end_trip"}));
        // Stickers: the friends' for us, and ours put up, moved and down.
        let stickers = || ok(h, json!({"method": "map_view"}))["view"]["stickers"].as_array().cloned().unwrap();
        let start = std::time::Instant::now();
        while stickers().iter().filter(|s| s["mine"] == false).count() < 2 {
            assert!(start.elapsed() < crate::test_wait::WAIT, "{:?}", stickers());
            std::thread::sleep(Duration::from_millis(100));
        }
        let shelf = ok(h, json!({"method": "map_sticker_shelf", "query": "owl"}));
        let art = shelf[0]["art"][0].clone();
        assert!(art["emoji"] == "🦉" && art["files"][0].is_string(), "{shelf}");
        let id = ok(h, json!({"method": "map_place_sticker", "at": {"spot": [37.801234567, -122.44]}, "art": {"emoji": art["emoji"]}, "to": [ada]}));
        ok(h, json!({"method": "map_move_sticker", "id": id, "lat": 37.80, "lon": -122.45}));
        ok(h, json!({"method": "map_size_sticker", "id": id, "size": 160}));
        let up = stickers().into_iter().find(|s| s["id"] == id).unwrap();
        assert_eq!((up["lon"].as_f64(), up["title"].as_str(), up["movable"].as_bool()), (Some(-122.45), Some("For Ada"), Some(true)));
        ok(h, json!({"method": "map_remove_sticker", "id": id}));
        assert!(stickers().iter().all(|s| s["id"] != id));
        let theirs = stickers().into_iter().find(|s| s["from"] == ada.as_str()).unwrap();
        ok(h, json!({"method": "map_hide_sticker", "from": ada, "id": theirs["id"]}));
        assert!(stickers().iter().all(|s| s["from"] != ada.as_str()));
        assert!(call(h, json!({"method": "map_place_sticker", "at": {"friend": ada}, "art": {"emoji": "not one"}}))["err"].is_string());
        // Unknown map methods are the map's errors, not lib.rs's.
        assert!(call(h, json!({"method": "map_nonsense"}))["err"].as_str().unwrap().contains("bad request"));

        // Tiles: the recorded ones, as draw lists; others are NULL.
        let mut len = 0usize;
        let p = unsafe { sg_map_tile(h, 14, 2619, 6331, &mut len) };
        assert!(!p.is_null() && len > 1000);
        let bytes = unsafe { std::slice::from_raw_parts(p, len) }.to_vec();
        unsafe { sg_free_bytes(p, len) };
        let d = guild_map::DrawList::decode(&bytes).unwrap();
        assert_eq!((d.z, d.x, d.y), (14, 2619, 6331));
        let p = unsafe { sg_map_tile(h, 14, 1, 1, &mut len) };
        assert!(p.is_null() && len == 0);
        crate::stop(h);
    }
}
