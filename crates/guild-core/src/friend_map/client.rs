//! The friend map's side of [`Client`]: it feeds the state machine
//! ([`crate::friend_map::FriendMap`]) fixes, payloads and time, sends what
//! it says to, and keeps its state in `friend-map.json.z` in the data
//! folder, apart from the rest. A child of `client`, so it can reach
//! `Inner`.
//!
//! Lock order: the engine, then the map (never the other way round).

use super::*;
use crate::friend_map::{self as fm, wire, Capture, FriendMap, MapEvent, MapState, MapView, Out, Share, Timings, VisitView};

const FILE: &str = "friend-map.json.z";
/// Open-Meteo: free, keyless. Asked only for a 0.1°-rounded point.
const WEATHER_URL: &str = "https://api.open-meteo.com/v1/forecast";
/// Where map tiles come from (guild-map checks the same).
const TILE_HOST: &str = "https://tiles.openfreemap.org/";

pub(super) struct MapCell {
    map: Mutex<FriendMap>,
    events: broadcast::Sender<MapEvent>,
    /// When we last saved, so a busy map writes at most every few seconds
    /// (None: on the next tick).
    saved: Mutex<Option<std::time::Instant>>,
    /// Said once that this backend can't carry the map.
    unsupported: std::sync::atomic::AtomicBool,
}

fn load(dir: Option<&std::path::Path>) -> MapState {
    use std::io::Read;
    let Some(dir) = dir else { return MapState::default() };
    let Ok(packed) = std::fs::read(dir.join(FILE)) else { return MapState::default() };
    let mut json = Vec::new();
    if flate2::read::DeflateDecoder::new(&packed[..]).read_to_end(&mut json).is_err() {
        return MapState::default();
    }
    serde_json::from_slice(&json).unwrap_or_else(|e| {
        tracing::warn!("could not read the friend map's state: {e}");
        MapState::default()
    })
}

fn store(dir: &std::path::Path, state: &MapState) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!("{FILE}.tmp"));
    let mut enc = flate2::write::DeflateEncoder::new(std::fs::File::create(&tmp)?, flate2::Compression::fast());
    serde_json::to_writer(&mut enc, state).map_err(std::io::Error::other)?;
    enc.finish()?.sync_all()?;
    std::fs::rename(&tmp, dir.join(FILE))
}

impl MapCell {
    pub(super) fn new(dir: Option<&std::path::Path>) -> MapCell {
        MapCell {
            map: Mutex::new(FriendMap::new(load(dir), Timings::default())),
            events: broadcast::channel(256).0,
            saved: Mutex::new(Some(std::time::Instant::now())),
            unsupported: Default::default(),
        }
    }
}

/// Start the map's clock (sends, renewals, expiries, saves).
pub(super) fn spawn(c: &Client) {
    let c = c.clone();
    tokio::spawn(async move {
        loop {
            let tick = Duration::from_millis(c.inner.map.map.lock().unwrap().timings.tick_ms.max(5));
            tokio::select! {
                _ = tokio::time::sleep(tick) => {}
                _ = c.inner.shutdown.notified() => return,
            }
            if c.stopped() {
                return;
            }
            let outs = c.inner.map.map.lock().unwrap().tick(now_ms());
            c.map_run(outs).await;
            let due = c.inner.map.saved.lock().unwrap().is_none_or(|t| t.elapsed() >= Duration::from_secs(5));
            if due {
                let c2 = c.clone();
                let _ = tokio::task::spawn_blocking(move || save(&c2)).await;
            }
        }
    });
}

/// Save the map's state if it changed.
pub(super) fn save(c: &Client) {
    let Some(dir) = c.inner.opts.data_dir.clone() else { return };
    let state = {
        let mut m = c.inner.map.map.lock().unwrap();
        if !m.take_dirty() {
            return;
        }
        m.state.clone()
    };
    *c.inner.map.saved.lock().unwrap() = Some(std::time::Instant::now());
    if let Err(e) = store(&dir, &state) {
        tracing::error!("could not save the friend map: {e}");
    }
}

/// A payload from Signal: handled here, under the engine's lock (so
/// blocks and message requests are judged as they stand), its sends run
/// after.
pub(super) fn on_payload(c: &Client, e: &Engine, from: Aci, device: u32, bytes: &[u8]) {
    let Some(payload) = wire::decode(bytes) else { return };
    let outs = if &from == e.me() {
        // Our other devices: which of us is the location source.
        if !payload.is_own() {
            return;
        }
        c.inner.map.map.lock().unwrap().receive_own(payload, now_ms())
    } else {
        // Friends send small payloads, and never our own devices' kinds.
        if payload.is_own() || bytes.len() > wire::FRIEND_MAX {
            return;
        }
        let mut m = c.inner.map.map.lock().unwrap();
        // Strangers (message requests) can't put themselves on our map;
        // someone we share with, or who shares with us, can.
        let known = m.state.shares.contains_key(&from) || m.state.heard.contains_key(&from);
        let request = dm_group(&from).is_none_or(|g| e.is_request(&g));
        let trusted = !e.is_blocked(&from) && (known || !request);
        m.receive(&from, device, payload, now_ms(), trusted)
    };
    if !outs.is_empty() {
        let c = c.clone();
        tokio::spawn(async move { c.map_run(outs).await });
    }
}

#[derive(serde::Deserialize)]
struct Current {
    temperature_2m: f32,
    weather_code: u16,
}

#[derive(serde::Deserialize)]
struct Forecast {
    current: Current,
}

impl Client {
    async fn map_run(&self, outs: Vec<Out>) {
        for o in outs {
            match o {
                Out::Event(e) => {
                    let _ = self.inner.map.events.send(e);
                }
                Out::Send { .. } | Out::Own(_) => {
                    let (to, payload) = match o {
                        Out::Send { to, payload } => (to, payload),
                        Out::Own(payload) => (self.me(), payload),
                        _ => unreachable!(),
                    };
                    let bytes = match wire::encode(&payload) {
                        Ok(b) => b,
                        Err(e) => {
                            tracing::warn!("friend map: {e}");
                            continue;
                        }
                    };
                    match self.inner.backend.send_app_payload(&to, bytes).await {
                        Ok(()) => {}
                        Err(BackendError::Unsupported(what)) => {
                            if !self.inner.map.unsupported.swap(true, std::sync::atomic::Ordering::SeqCst) {
                                self.notice(format!("This Signal backend can't carry the friend map ({what})."));
                            }
                        }
                        Err(e) => tracing::debug!("friend map: could not send: {e}"),
                    }
                }
                Out::Weather { lat, lon } => {
                    let c = self.clone();
                    tokio::spawn(async move { c.fetch_weather(lat, lon).await });
                }
            }
        }
    }

    async fn fetch_weather(&self, lat: f64, lon: f64) {
        let url = format!("{WEATHER_URL}?latitude={lat:.1}&longitude={lon:.1}&current=temperature_2m,weather_code");
        let body = match self.inner.backend.http_get(&url, 16 * 1024).await {
            Ok(b) => b,
            Err(e) => {
                tracing::debug!("weather: {e}");
                self.inner.map.map.lock().unwrap().weather_failed();
                return;
            }
        };
        match serde_json::from_slice::<Forecast>(&body) {
            Ok(f) if f.current.temperature_2m.is_finite() => {
                let w = wire::Weather { t: (f.current.temperature_2m * 10.0).round() / 10.0, c: f.current.weather_code };
                self.inner.map.map.lock().unwrap().set_weather(w, lat, lon, now_ms());
                let _ = self.inner.map.events.send(MapEvent::Changed);
            }
            _ => tracing::debug!("weather: unexpected answer"),
        }
    }

    /// OpenFreeMap's style, TileJSON or a map tile: a plain GET without
    /// anything of the account. Nothing else goes out this way, and only
    /// once the person has turned the map on.
    pub async fn map_tile_get(&self, url: &str, max: usize) -> CResult<Vec<u8>> {
        if !url.starts_with(TILE_HOST) || url.contains("..") || url.contains('@') {
            return Err(ClientError::Invalid("not an OpenFreeMap URL".into()));
        }
        if !self.inner.map.map.lock().unwrap().state.enabled {
            return Err(ClientError::Invalid("the map is off".into()));
        }
        Ok(self.inner.backend.http_get(url, max).await?)
    }

    /// The friend map's changes and moments (buzzes, bumps, arrivals).
    pub fn map_events(&self) -> broadcast::Receiver<MapEvent> {
        self.inner.map.events.subscribe()
    }

    /// Who the map can share with: people we've a 1:1 chat with (not a
    /// message request), most recently talked to first, then anyone
    /// already sharing with us or we with them. Never the blocked.
    pub fn map_people(&self) -> Vec<fm::Person> {
        let e = self.inner.engine.lock().unwrap();
        let tree = e.channels_view(crate::HOME);
        let mut out: Vec<fm::Person> = tree
            .categories
            .iter()
            .flat_map(|c| c.channels.iter())
            .filter(|c| c.kind == "dm" && !c.request && !c.blocked)
            .filter_map(|c| {
                let peer = crate::ids::dm_peer(&crate::client::group_id(&c.group).ok()?)?;
                (&peer != e.me()).then(|| fm::Person { aci: peer, name: c.name.clone() })
            })
            .collect();
        let m = self.inner.map.map.lock().unwrap();
        for a in m.state.shares.keys().chain(m.state.heard.keys()) {
            if a != e.me() && !e.is_blocked(a) && !out.iter().any(|p| &p.aci == a) {
                out.push(fm::Person { aci: a.clone(), name: e.display_name(a, None) });
            }
        }
        out
    }

    /// Everything the map screen shows.
    pub fn map_view(&self) -> MapView {
        let e = self.inner.engine.lock().unwrap();
        let m = self.inner.map.map.lock().unwrap();
        m.view(now_ms(), &|a| e.display_name(a, None))
    }

    /// How much location the app should capture now. Tests never
    /// capture; the phones' demo does only once the person allows it there
    /// (its positions are otherwise made up).
    pub fn map_capture(&self) -> Capture {
        self.inner.map.map.lock().unwrap().capture(now_ms())
    }

    /// Turn the friend map on (after its explanation) or off. Off tells
    /// everyone we shared with, and stops listening.
    pub async fn map_enable(&self, on: bool) {
        let outs = self.inner.map.map.lock().unwrap().set_enabled(on, now_ms());
        self.map_run(outs).await;
        self.map_save_soon();
    }

    /// Whether this device is our location source until told otherwise
    /// (true unless set: phones; the desktop sets false, so a Mac opts in).
    /// Set once at start.
    pub fn map_set_default_source(&self, on: bool) {
        self.inner.map.map.lock().unwrap().default_source = on;
    }

    /// Send our location from this device (our other devices stop and
    /// hand over what they shared), or stop sending it from here.
    pub async fn map_set_source(&self, on: bool) {
        let outs = self.inner.map.map.lock().unwrap().set_source(on, now_ms());
        self.map_run(outs).await;
        self.map_save_soon();
    }

    /// What we share with one friend (`Share::default()`: nothing).
    pub async fn map_share(&self, friend: &Aci, share: Share) -> CResult<()> {
        if friend == &self.me() {
            return Err(ClientError::Invalid("that's you".into()));
        }
        let outs = self.inner.map.map.lock().unwrap().set_share(friend, share, now_ms()).map_err(ClientError::Invalid)?;
        self.map_run(outs).await;
        self.map_save_soon();
        Ok(())
    }

    /// A location from this device (or, in the demo, a made-up one, or
    /// the phone's once allowed there).
    pub async fn map_fix(&self, fix: fm::Fix) {
        let outs = self.inner.map.map.lock().unwrap().fix(fix, now_ms());
        self.map_run(outs).await;
    }

    /// We opened (or closed) a friend's pin: they send live while we look.
    pub async fn map_watch(&self, friend: &Aci, on: bool) {
        let outs = self.inner.map.map.lock().unwrap().watch(friend, on, now_ms());
        self.map_run(outs).await;
    }

    pub async fn map_buzz(&self, friend: &Aci) -> CResult<()> {
        let outs = self.inner.map.map.lock().unwrap().buzz(friend, now_ms()).map_err(ClientError::Invalid)?;
        self.map_run(outs).await;
        Ok(())
    }

    /// "On my way" to a place or a friend, live for `to` (and the friend).
    pub async fn map_start_trip(&self, dest: fm::trip::TripDest, to: BTreeSet<Aci>) -> CResult<()> {
        let dest = match dest {
            fm::trip::TripDest::Friend { aci, .. } => {
                let name = self.display_name(&aci);
                fm::trip::TripDest::Friend { aci, name }
            }
            d => d,
        };
        let outs = self.inner.map.map.lock().unwrap().start_trip(dest, to, now_ms()).map_err(ClientError::Invalid)?;
        self.map_run(outs).await;
        self.map_save_soon();
        Ok(())
    }

    pub async fn map_end_trip(&self) {
        let outs = self.inner.map.map.lock().unwrap().end_trip(now_ms());
        self.map_run(outs).await;
        self.map_save_soon();
    }

    /// Name a place (home, work or our own). Returns its id.
    pub fn map_add_place(&self, name: &str, kind: fm::places::PlaceKind, lat: f64, lon: f64) -> CResult<String> {
        let (id, outs) = self.inner.map.map.lock().unwrap().add_place(name, kind, lat, lon, None).map_err(ClientError::Invalid)?;
        self.map_events_only(outs);
        self.map_save_soon();
        Ok(id)
    }

    pub fn map_remove_place(&self, id: &str) {
        let outs = self.inner.map.map.lock().unwrap().remove_place(id);
        self.map_events_only(outs);
        self.map_save_soon();
    }

    /// Our visits (kept on this device only), newest first.
    pub fn map_visits(&self, limit: usize) -> Vec<VisitView> {
        self.inner.map.map.lock().unwrap().visits(limit)
    }

    /// Forget one visit (by its start) or all.
    pub fn map_clear_visits(&self, start: Option<u64>) {
        let outs = self.inner.map.map.lock().unwrap().clear_visits(start);
        self.map_events_only(outs);
        self.map_save_soon();
    }

    pub fn map_clear_footprint(&self) {
        let outs = self.inner.map.map.lock().unwrap().clear_footprint();
        self.map_events_only(outs);
        self.map_save_soon();
    }

    /// Footprint cells (zoom-15 tiles) inside a box of them.
    pub fn map_footprint(&self, x0: u32, y0: u32, x1: u32, y1: u32) -> Vec<(u32, u32)> {
        self.inner.map.map.lock().unwrap().footprint_cells(x0, y0, x1, y1)
    }

    /// Change the map's timings (tests and the demo speed them up).
    pub fn map_set_timings(&self, t: Timings) {
        self.inner.map.map.lock().unwrap().timings = t;
    }

    /// Outputs of a local change that sends nothing.
    fn map_events_only(&self, outs: Vec<Out>) {
        for o in outs {
            if let Out::Event(e) = o {
                let _ = self.inner.map.events.send(e);
            }
        }
    }

    /// Save on the next tick rather than in a few seconds.
    fn map_save_soon(&self) {
        *self.inner.map.saved.lock().unwrap() = None;
    }
}
