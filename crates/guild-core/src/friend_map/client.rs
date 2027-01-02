//! The friend map's side of [`Client`]: it feeds the state machine
//! ([`crate::friend_map::FriendMap`]) fixes, payloads and time, sends what
//! it says to, and keeps its state in `friend-map.json.z` in the data
//! folder, apart from the rest. A child of `client`, so it can reach
//! `Inner`.
//!
//! Lock order: the engine, then the map (never the other way round).

use super::*;
use crate::friend_map::{self as fm, wire, Capture, FriendMap, MapEvent, MapState, MapView, Out, Share, Timings, VisitView};
use crate::{tr, word};

#[path = "extras_client.rs"]
mod extras;

#[path = "client_life.rs"]
mod life;

#[path = "gates_client.rs"]
mod gates;

const FILE: &str = "friend-map.json.z";
/// Where map tiles come from (guild-map checks the same).
const TILE_HOST: &str = "https://tiles.openfreemap.org/";

pub(super) struct MapCell {
    map: Mutex<FriendMap>,
    events: broadcast::Sender<MapEvent>,
    /// When we last saved, so a busy map writes at most every few seconds
    /// (None: on the next tick).
    saved: Mutex<Option<std::time::Instant>>,
    saving: Mutex<()>,
    /// Said once that this backend can't carry the map.
    unsupported: std::sync::atomic::AtomicBool,
}

fn load(dir: Option<&std::path::Path>, vault: &Vault) -> MapState {
    use std::io::Read;
    let Some(dir) = dir else { return MapState::default() };
    let Ok(packed) = vault.read(dir.join(FILE)) else { return MapState::default() };
    let mut json = Vec::new();
    if flate2::read::DeflateDecoder::new(&packed[..]).read_to_end(&mut json).is_err() {
        return MapState::default();
    }
    serde_json::from_slice(&json).unwrap_or_else(|e| {
        tracing::warn!("could not read the friend map's state: {e}");
        MapState::default()
    })
}

fn store(dir: &std::path::Path, state: &MapState, vault: &Vault) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let mut enc = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::fast());
    serde_json::to_writer(&mut enc, state).map_err(std::io::Error::other)?;
    vault.write_synced(dir.join(FILE), &enc.finish()?)
}

impl MapCell {
    pub(super) fn new(dir: Option<&std::path::Path>, vault: &Vault, source: bool) -> MapCell {
        let mut map = FriendMap::new(load(dir, vault), Timings::default());
        map.default_source = source;
        // Before anyone looks, and off the disk with the first tick.
        let saved = if map.forget_old(now_ms()) { None } else { Some(std::time::Instant::now()) };
        MapCell {
            map: Mutex::new(map),
            events: broadcast::channel(256).0,
            saved: Mutex::new(saved),
            saving: Default::default(),
            unsupported: Default::default(),
        }
    }
}

/// Start the map's clock (sends, renewals, expiries, saves).
pub(super) fn spawn(c: &Client) {
    let c = c.clone();
    tokio::spawn(async move {
        let mut packs: Option<std::time::Instant> = None;
        loop {
            let tick = Duration::from_millis(c.inner.map.map.lock().unwrap().timings.tick_ms.max(5));
            tokio::select! {
                _ = tokio::time::sleep(tick) => {}
                _ = c.inner.shutdown.notified() => return,
            }
            if c.stopped() {
                return;
            }
            if packs.is_none_or(|t| t.elapsed() >= Duration::from_secs(60)) {
                packs = Some(std::time::Instant::now());
                c.map_packs().await;
            }
            // However the block came (here, or the phone's list), before
            // anything due is worked out.
            let held = c.inner.map.map.lock().unwrap().held();
            let (blocked, show) = {
                let e = c.inner.engine.lock().unwrap();
                let show: Vec<Aci> = held.into_iter().filter(|(a, known)| *known || !asks_to_talk(&e, a)).map(|x| x.0).collect();
                (e.blocked_list(), show)
            };
            let outs = {
                let mut m = c.inner.map.map.lock().unwrap();
                let now = now_ms();
                let mut outs = m.drop_blocked(&blocked, now);
                outs.extend(m.take_held(&show, now));
                outs.extend(m.tick(now));
                extras::days(&c, &mut m, now);
                outs
            };
            c.map_run(outs).await;
            let due = c.inner.map.saved.lock().unwrap().is_none_or(|t| t.elapsed() >= Duration::from_secs(5));
            if due {
                let c2 = c.clone();
                let _ = tokio::task::spawn_blocking(move || save(&c2)).await;
            }
        }
    });
}

fn numbers(e: &Engine) -> HashMap<&Aci, &str> {
    e.contact_list().filter_map(|c| Some((&c.aci, c.number.as_deref()?.trim())).filter(|(_, n)| !n.is_empty())).collect()
}

/// The line that tells each of `people` apart (see `person.rs`): their
/// number, as New Message shows; without one, the groups we're both in, for
/// those someone else on the list could be taken for.
fn details<'a>(e: &Engine, people: impl Iterator<Item = (&'a Aci, &'a str)>) -> Vec<Option<String>> {
    let people: Vec<(&Aci, &str)> = people.collect();
    let alike = fm::person::alike(&people.iter().map(|(_, n)| *n).collect::<Vec<_>>());
    let numbers = numbers(e);
    people
        .iter()
        .zip(alike)
        .map(|((a, name), alike)| match numbers.get(a) {
            Some(n) => Some(n.to_string()).filter(|n| n != name),
            None if alike => e.groups_in_common(a).member_of,
            None => None,
        })
        .collect()
}

/// Save the map's state if it changed. Whether it's on disk.
pub(super) fn save(c: &Client) -> bool {
    let Some(dir) = c.inner.opts.data_dir.clone() else { return true };
    // One at a time: what another is still writing isn't on disk yet.
    let _one = c.inner.map.saving.lock().unwrap_or_else(|e| e.into_inner());
    let state = {
        let mut m = c.inner.map.map.lock().unwrap();
        if !m.take_dirty() {
            return true;
        }
        m.state.clone()
    };
    *c.inner.map.saved.lock().unwrap() = Some(std::time::Instant::now());
    let done = store(&dir, &state, c.vault());
    if let Err(e) = &done {
        tracing::error!("could not save the friend map: {e}");
    }
    done.is_ok()
}

/// A friend's payload for the log: never whose, or where.
// Not translated: for the log.
fn what(p: &wire::Payload) -> &'static str {
    match p {
        wire::Payload::Loc(l) => match l.m {
            wire::WireMode::Precise => "a precise location",
            wire::WireMode::Approximate => "an approximate location",
            wire::WireMode::Frozen => "a frozen location",
        },
        wire::Payload::Ghost => "a ghost",
        wire::Payload::Stop => "a stop",
        wire::Payload::Watch { .. } => "a watching",
        wire::Payload::Buzz => "a buzz",
        wire::Payload::Claim { .. } => "a claim",
        wire::Payload::Handoff { .. } => "a handoff",
        wire::Payload::Rules { .. } => "our rules",
        wire::Payload::Kept { .. } => "word that our rules are kept",
        wire::Payload::Sharing { .. } => "whom we share with",
        wire::Payload::Whom => "asking whom we share with",
        wire::Payload::Sticker(_) => "a sticker",
        wire::Payload::Unstick { .. } => "a sticker taken down",
        wire::Payload::OwnSticker(_) => "a sticker for our own devices",
        wire::Payload::Music { .. } => "what's playing",
        wire::Payload::Explored { .. } => "explored totals",
        wire::Payload::Burst(_) => "a burst",
        wire::Payload::Ask { .. } => "an ask",
        wire::Payload::Answer { .. } => "an answer",
        wire::Payload::Shake => "a shake",
    }
}

/// Sent every few seconds while someone looks, or holds a burst: too many for the log.
fn often(p: &wire::Payload) -> bool {
    matches!(p, wire::Payload::Watch { .. }) || matches!(p, wire::Payload::Burst(b) if !b.x) || matches!(p, wire::Payload::Loc(l) if l.lv)
}

/// No chat with them we've accepted.
fn asks_to_talk(e: &Engine, who: &Aci) -> bool {
    dm_group(who).is_none_or(|g| e.is_request(&g))
}

/// A payload from Signal: handled here, under the engine's lock (so
/// blocks and message requests are judged as they stand), its sends run
/// after. `sent`: when Signal took it.
pub(super) fn on_payload(c: &Client, e: &Engine, from: Aci, device: u32, sent: u64, bytes: &[u8]) {
    let Some(payload) = wire::decode(bytes) else { return };
    let mut outs = if &from == e.me() {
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
        let known = m.state.shares.contains_key(&from) || m.state.heard.contains_key(&from) || m.shown_to(&from);
        let blocked = e.is_blocked(&from);
        let trusted = !blocked && (known || !asks_to_talk(e, &from));
        let now = now_ms();
        if !blocked && !(trusted && m.state.enabled) {
            m.hold(&from, device, &payload);
        }
        let (what, often) = (what(&payload), often(&payload));
        match m.take_in_sent(&from, device, payload, sent, now, trusted) {
            Ok(outs) => {
                if !often {
                    tracing::info!("friend map: {what} came in");
                }
                outs
            }
            Err(why) => {
                tracing::info!("friend map: ignored {what}: {why}");
                vec![]
            }
        }
    };
    // The last run may have told of it.
    if e.is_quiet() {
        outs.retain(|o| !matches!(o, Out::Event(e) if *e != MapEvent::Changed));
    }
    if !outs.is_empty() {
        let c = c.clone();
        tokio::spawn(async move { c.map_run(outs).await });
    }
}

impl Client {
    async fn map_run(&self, outs: Vec<Out>) {
        // Who's about to have a location is on disk first (leaving.rs).
        let leaves = self.inner.map.map.lock().unwrap().leave(&outs, now_ms());
        if leaves {
            let c = self.clone();
            let _ = tokio::task::spawn_blocking(move || save(&c)).await;
        }
        let mut went: std::collections::BTreeMap<&str, usize> = Default::default();
        for o in outs {
            match o {
                Out::Event(e) => {
                    if let MapEvent::Bump { with, .. } = &e {
                        self.inner.map.map.lock().unwrap().met(with, now_ms());
                    }
                    let _ = self.inner.map.events.send(e);
                }
                Out::Send { .. } | Out::Own(_) => {
                    let (to, payload, carry) = match o {
                        Out::Send { to, payload, carry } => (to, payload, carry),
                        Out::Own(payload) => (self.me(), payload, fm::urgency::Carry::Quiet),
                        _ => unreachable!(),
                    };
                    // Someone blocked is only ever told that we stopped.
                    if !matches!(payload, wire::Payload::Stop | wire::Payload::Unstick { .. }) && self.inner.engine.lock().unwrap().is_blocked(&to) {
                        self.inner.map.map.lock().unwrap().left(&to, &payload);
                        continue;
                    }
                    let sent = self.map_send(&to, &payload, carry).await;
                    if payload.is_own() {
                        self.inner.map.map.lock().unwrap().own_sent(&payload, now_ms(), sent.is_ok());
                        if let Err(e) = sent {
                            tracing::info!("friend map: {} didn't get to our other devices: {}", what(&payload), crate::cdn::kind(&e));
                        }
                        continue;
                    }
                    self.inner.map.map.lock().unwrap().sent(&to, &payload, now_ms(), sent.is_ok());
                    match sent {
                        Ok(()) if !often(&payload) => *went.entry(what(&payload)).or_default() += 1,
                        Ok(()) => {}
                        Err(e) => tracing::info!("friend map: {} wasn't sent: {}", what(&payload), crate::cdn::kind(&e)),
                    }
                }
                Out::Weather { lat, lon } => {
                    let c = self.clone();
                    tokio::spawn(async move { c.fetch_weather(lat, lon).await });
                }
            }
        }
        for (what, n) in went {
            tracing::info!("friend map: {what} was sent to {n}");
        }
    }

    async fn map_send(&self, to: &Aci, payload: &wire::Payload, carry: fm::urgency::Carry) -> Result<(), BackendError> {
        let bytes = wire::encode(payload).map_err(|e| {
            tracing::warn!("friend map: {e}");
            BackendError::Other(e)
        })?;
        let sent = self.inner.backend.send_app_payload_as(to, bytes, carry).await;
        match &sent {
            Ok(()) => {}
            Err(BackendError::Unsupported(what)) => {
                if !self.inner.map.unsupported.swap(true, std::sync::atomic::Ordering::SeqCst) {
                    // Not translated: the apps' own backends carry it.
                    self.notice(format!("This Signal backend can't carry the friend map ({what})."));
                }
            }
            Err(e) => tracing::debug!("friend map: could not send: {e}"),
        }
        sent
    }

    async fn fetch_weather(&self, lat: f64, lon: f64) {
        // Not translated: for the log.
        let got = match self.inner.backend.http_get(&fm::weather::url(lat, lon), fm::weather::MAX).await {
            Ok(b) => fm::weather::parse(&b).ok_or_else(|| "unexpected answer".to_string()),
            Err(e) => Err(e.to_string()),
        };
        match got {
            Ok(w) => {
                self.inner.map.map.lock().unwrap().set_weather(w, lat, lon, now_ms());
                let _ = self.inner.map.events.send(MapEvent::Changed);
            }
            // An answer we can't read backs off like none at all.
            Err(e) => {
                tracing::debug!("weather: {e}");
                self.inner.map.map.lock().unwrap().weather_failed();
            }
        }
    }

    /// OpenFreeMap's style, TileJSON or a map tile: a plain GET without
    /// anything of the account. Nothing else goes out this way, and only
    /// once the person has turned the map on.
    pub async fn map_tile_get(&self, url: &str, max: usize) -> CResult<Vec<u8>> {
        if !url.starts_with(TILE_HOST) || url.contains("..") || url.contains('@') {
            // Not translated: the map's own asking.
            return Err(ClientError::Invalid("not an OpenFreeMap URL".into()));
        }
        if !self.inner.map.map.lock().unwrap().state.enabled {
            // Not translated: the map's own asking.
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
            .filter(|c| c.kind == "dm" && !c.blocked)
            .filter_map(|c| {
                let g = crate::client::group_id(&c.group).ok()?;
                let peer = crate::ids::dm_peer(&g)?;
                (&peer != e.me() && !e.is_request(&g)).then(|| fm::Person { aci: peer, name: c.name.clone() })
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

    /// Whether the map may share with `who`: those it lists, and contacts
    /// whose 1:1 chat isn't open yet. Not ourselves, nor anyone blocked,
    /// nor a stranger, whose app would ignore ours ([`on_payload`]).
    fn map_may_share(&self, e: &Engine, m: &FriendMap, who: &Aci) -> bool {
        let known = m.state.shares.contains_key(who) || m.state.heard.contains_key(who);
        who != e.me() && !e.is_blocked(who) && (known || dm_group(who).is_some_and(|g| !e.is_request(&g)))
    }

    /// The map's rows in `who`'s menu: whether they can be buzzed, and
    /// Share Location's words when we may share with them.
    pub(super) fn map_person_rows(&self, e: &Engine, who: &Aci) -> (bool, Option<String>) {
        let m = self.inner.map.map.lock().unwrap();
        let now = now_ms();
        let buzz = who != e.me() && !e.is_blocked(who) && m.can_buzz(who, now);
        (buzz, self.map_may_share(e, &m, who).then(|| m.share_row(who, now)))
    }

    /// Whom "Share with someone…" offers for `query` (New Message's search,
    /// a name or a number): [`Client::map_people`]'s, in its order, then our
    /// other contacts A to Z.
    pub fn map_pick(&self, query: &str) -> Vec<fm::person::Pick> {
        let mut all: Vec<(Aci, String)> = self.map_people().into_iter().map(|p| (p.aci, p.name)).collect();
        let e = self.inner.engine.lock().unwrap();
        let m = self.inner.map.map.lock().unwrap();
        let listed: HashSet<Aci> = all.iter().map(|(a, _)| a.clone()).collect();
        let mut rest: Vec<(Aci, String)> = e
            .contact_list()
            .filter(|c| !listed.contains(&c.aci) && self.map_may_share(&e, &m, &c.aci))
            .map(|c| (c.aci.clone(), e.display_name(&c.aci, None)))
            .collect();
        rest.sort_by_cached_key(|(a, name)| (name.to_lowercase(), a.clone()));
        all.extend(rest);
        let details = details(&e, all.iter().map(|(a, name)| (a, name.as_str())));
        let numbers = numbers(&e);
        let now = now_ms();
        all.into_iter()
            .zip(details)
            .filter(|((a, name), _)| crate::new_message::finds(query, &[name, numbers.get(a).copied().unwrap_or("")]))
            .map(|((aci, name), detail)| {
                let sharing = m.share_line(&aci, now);
                let line = crate::lang::facts(detail.iter().cloned().chain(sharing));
                fm::person::Pick { aci, name, detail, line: (!line.is_empty()).then_some(line) }
            })
            .collect()
    }

    /// Whom a form that ticks several offers for `query`: On My Way, as
    /// "Share with someone…" does; a sticker, friends on our map. Those
    /// ticked stay listed whatever's searched for, so nobody's told unseen.
    pub fn map_tick(&self, query: &str, form: fm::person::TickFor, ticked: &BTreeSet<Aci>) -> Vec<fm::person::Pick> {
        let mut v = self.map_pick("");
        if form == fm::person::TickFor::Sticker {
            let friends: HashSet<Aci> = self.map_view().sticker_friends.into_iter().map(|p| p.aci).collect();
            v.retain(|p| friends.contains(&p.aci));
        }
        let found: HashSet<Aci> = self.map_pick(query).into_iter().map(|p| p.aci).collect();
        v.retain(|p| found.contains(&p.aci) || ticked.contains(&p.aci));
        v
    }

    /// Everything the map screen shows.
    pub fn map_view(&self) -> MapView {
        let e = self.inner.engine.lock().unwrap();
        let m = self.inner.map.map.lock().unwrap();
        let mut v = m.view(now_ms(), &|a| e.display_name(a, None));
        m.dress(&mut v, now_ms());
        v.stickers.retain(|s| s.from.as_ref().is_none_or(|a| !e.is_blocked(a)));
        v.sticker_friends.retain(|p| !e.is_blocked(&p.aci));
        let details = details(&e, v.shares.iter().map(|s| (&s.aci, s.name.as_str())));
        for (s, d) in v.shares.iter_mut().zip(details) {
            s.detail = d;
        }
        v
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
        self.map_share_as(friend, share, None).await
    }

    /// With what holds for them (friend_map::gates), as their editor saves it.
    pub async fn map_share_as(&self, friend: &Aci, share: Share, person: Option<fm::gates::PersonRules>) -> CResult<()> {
        if friend == &self.me() {
            return Err(ClientError::Invalid(word!("That's you.", in "why your location can't be shared with somebody").into()));
        }
        if share.mode.is_some() && self.inner.engine.lock().unwrap().is_blocked(friend) {
            return Err(ClientError::Invalid(refusals::BLOCKED.into()));
        }
        let outs = self.inner.map.map.lock().unwrap().set_share_as(friend, share, person, now_ms()).map_err(|e| ClientError::Invalid(e.into()))?;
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

    /// Buzz a friend, answering once it's gone (or hasn't, in core's words:
    /// then the next may follow at once). What to say, once it's gone.
    pub async fn map_buzz(&self, friend: &Aci) -> CResult<String> {
        let at = now_ms();
        let outs = self.inner.map.map.lock().unwrap().buzz(friend, at).map_err(|why| {
            tracing::info!("friend map: a buzz wasn't sent: {why}");
            ClientError::Invalid(why.into())
        })?;
        for o in outs {
            let Out::Send { to, payload, carry } = o else { continue };
            if let Err(e) = self.map_send(&to, &payload, carry).await {
                tracing::info!("friend map: a buzz wasn't sent: {}", crate::cdn::kind(&e));
                self.inner.map.map.lock().unwrap().buzz_failed(friend, at);
                return Err(ClientError::said(|| fm::words::buzz_failed(&self.display_name(friend), &e)));
            }
        }
        tracing::info!("friend map: a buzz was sent");
        Ok(fm::words::buzzed(&self.display_name(friend)))
    }

    /// A moment worth a notification, in words ([`fm::words::moment`]), with
    /// the name the person has everywhere, whether or not they share with us.
    /// None under Do Not Disturb too, or if the notification profile that's
    /// on leaves the friend out: no notification and no vibration, on every
    /// app (the map itself still shows it).
    pub fn map_moment(&self, e: &MapEvent) -> Option<(String, String)> {
        let words = fm::words::moment(e, |a| self.display_name(a))?;
        if self.my_presence().do_not_disturb() {
            tracing::info!("friend map: a moment's notification held back: Do Not Disturb");
            return None;
        }
        let friend = e.whose().and_then(crate::ids::dm_group);
        if friend.is_some_and(|g| !self.inner.engine.lock().unwrap().profile_lets(&g, crate::notify_profiles::Kind::Map)) {
            tracing::info!("friend map: a moment's notification held back: a notification profile is on");
            return None;
        }
        Some(words)
    }

    /// Put a sticker up (friend_map::stickers). A pack's must be one of
    /// ours in Signal, as in a 1:1 chat: a server's own pack isn't handed
    /// to someone outside it by a tap on the map.
    pub async fn map_place_sticker(&self, at: fm::stickers::At, art: fm::stickers::Art, to: BTreeSet<Aci>, size: u16) -> CResult<u32> {
        if let fm::stickers::Art::Sticker(s) = &art {
            if !self.installed_sticker_packs().await.iter().any(|p| p.pack == s.pack) {
                return Err(ClientError::Invalid(word!("Add its pack to your stickers first.", in "why a sticker can't be put on the friend map").into()));
            }
        }
        let (id, outs) = {
            let e = self.inner.engine.lock().unwrap();
            let aimed = if let fm::stickers::At::Friend(f) = &at { Some(f) } else { None };
            if to.iter().chain(aimed).any(|a| e.is_blocked(a)) {
                return Err(ClientError::Invalid(refusals::BLOCKED.into()));
            }
            self.inner.map.map.lock().unwrap().place_sticker(at, art, to, size, now_ms()).map_err(|e| ClientError::Invalid(e.into()))?
        };
        self.map_sticker_done(outs).await;
        Ok(id)
    }

    /// Move one of ours at a spot to another.
    pub async fn map_move_sticker(&self, id: u32, lat: f64, lon: f64) -> CResult<()> {
        let outs = self.inner.map.map.lock().unwrap().move_sticker(id, lat, lon, now_ms()).map_err(|e| ClientError::Invalid(e.into()))?;
        self.map_sticker_done(outs).await;
        Ok(())
    }

    pub async fn map_size_sticker(&self, id: u32, size: u16) -> CResult<()> {
        let outs = self.inner.map.map.lock().unwrap().size_sticker(id, size, now_ms()).map_err(|e| ClientError::Invalid(e.into()))?;
        self.map_sticker_done(outs).await;
        Ok(())
    }

    /// Take one of ours down, on their maps too.
    pub async fn map_remove_sticker(&self, id: u32) -> CResult<()> {
        let outs = self.inner.map.map.lock().unwrap().remove_sticker(id, now_ms()).map_err(|e| ClientError::Invalid(e.into()))?;
        self.map_sticker_done(outs).await;
        Ok(())
    }

    /// Take a friend's off our map (they aren't told).
    pub fn map_hide_sticker(&self, from: &Aci, id: u32) {
        let outs = self.inner.map.map.lock().unwrap().hide_sticker(from, id);
        self.map_events_only(outs);
        self.map_save_soon();
    }

    async fn map_sticker_done(&self, outs: Vec<Out>) {
        self.map_run(outs).await;
        self.map_save_soon();
    }

    /// What a sticker can be: the emoji (ours most used first), the
    /// stickers we sent last, then our packs; with a `query`, what it finds
    /// among them. Reads packs' lists (kept once read), never their
    /// pictures.
    pub async fn map_sticker_shelf(&self, query: &str) -> Vec<fm::stickers::Shelf> {
        use crate::emoji::{cached_catalog, search, Found, Segment};
        use fm::stickers::{Shelf, ShelfArt, SHELF_EMOJI};
        let emoji = |e: &str| ShelfArt { emoji: e.to_string(), files: crate::emoji::twemoji_files(e), sticker: None };
        let of = |s: Sticker| ShelfArt { emoji: s.emoji.clone(), files: vec![], sticker: Some(s) };
        if !query.trim().is_empty() {
            let found = search(query, &[], cached_catalog(), SHELF_EMOJI);
            let art = found.into_iter().filter_map(|f| if let Found::Standard(c) = f { Some(emoji(&c.emoji)) } else { None }).collect();
            let stickers = self.search_stickers(None, query).await.into_iter().map(of).collect();
            return [(tr!("Emoji", in "a heading over what can be put on the friend map"), art), (tr!("Stickers", in "a heading over what can be put on the friend map"), stickers)].into_iter().filter(|(_, a): &(_, Vec<ShelfArt>)| !a.is_empty()).map(|(t, art)| Shelf { title: t.into(), art }).collect();
        }
        let used = self.recent_emoji(16, None).into_iter().filter_map(|r| match r.segment() {
            Segment::Emoji { text, .. } => Some(text),
            _ => None,
        });
        let mut seen = std::collections::HashSet::new();
        let art = used.chain(cached_catalog().iter().map(|c| c.emoji.clone())).filter(|e| seen.insert(e.clone())).take(SHELF_EMOJI).map(|e| emoji(&e)).collect();
        let mut out = vec![Shelf { title: tr!("Emoji", in "a heading over what can be put on the friend map").into(), art }];
        let packs = self.sticker_shelf(None).await;
        let recent: Vec<ShelfArt> = self.recent_stickers().into_iter().filter(|s| packs.iter().any(|p| p.pack == s.pack)).map(of).collect();
        if !recent.is_empty() {
            out.push(Shelf { title: tr!("Recent", in "a heading over what can be put on the friend map: the stickers you sent last").into(), art: recent });
        }
        for p in packs {
            // One that can't be read now is left out, as in the picker's search.
            let Ok(info) = self.sticker_pack(&p.pack).await else { continue };
            let art = info.stickers.iter().map(|s| of(Sticker { pack: p.pack.clone(), sticker_id: s.id, emoji: s.emoji.clone() })).collect();
            out.push(Shelf { title: p.title, art });
        }
        out
    }

    /// "On my way" to a place or a friend, live for `to` (and the friend).
    pub async fn map_start_trip(&self, dest: fm::trip::TripDest, to: BTreeSet<Aci>) -> CResult<()> {
        self.map_start_trip_as(dest, to, false).await
    }

    /// `open`: shown the whole way, whatever our rules (`map_trip_ask`).
    pub async fn map_start_trip_as(&self, dest: fm::trip::TripDest, to: BTreeSet<Aci>, open: bool) -> CResult<()> {
        let dest = match dest {
            fm::trip::TripDest::Friend { aci, .. } => {
                let name = self.display_name(&aci);
                fm::trip::TripDest::Friend { aci, name }
            }
            d => d,
        };
        let outs = self.inner.map.map.lock().unwrap().start_trip_as(dest, to, open, now_ms()).map_err(|e| ClientError::Invalid(e.into()))?;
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
        let (id, outs) = self.inner.map.map.lock().unwrap().add_place(name, kind, lat, lon, None, now_ms()).map_err(|e| ClientError::Invalid(e.into()))?;
        self.map_run_behind(outs);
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
