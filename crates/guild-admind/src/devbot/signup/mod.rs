//! iPhone sign-ups for Ad Hoc builds (docs/design/ios-signup.md): one
//! open page on this daemon's web half; on the iPhone, Safari installs a
//! Profile Service profile that posts the UDID and model back here, then
//! lands on that sign-up's own page, which says where it is and, once a
//! build with it is out, offers the install link. The sign-ups wait in a
//! queue that the Mac takes over SSH (`signup-*` ops on the devbot socket),
//! registers at Apple with its own key, builds and announces.
//!
//! On only with `<data>/ios-signup.json` (`deploy/ios-signup/
//! ios-signup.example.json`). Testers hear nothing over Signal: a member of
//! the update group who messages the bot "iphone" just gets the open link.
//! What the bot sends goes to the update group (the notice) and the
//! developer's short notes at each step (the `developer` setting; by
//! default the bot's own account, which is the `developer` update.json
//! names). A sign-up's page can also ask to be told when it's done, by a
//! browser notification (push.rs).

pub mod profile;
pub mod push;
pub mod state;
#[cfg(test)]
mod tests;
pub mod web;

use super::Rpc;
use serde::Deserialize;
use serde_json::{json, Value};
use state::{Entry, Limits, No, Release, Stage, State, Where, DAY, PLACES};
use std::collections::BTreeMap;
use std::io::Write;
use std::net::SocketAddr;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const CONFIG: &str = "ios-signup.json";
pub const DIR: &str = "ios-signup";
pub const OPS: &[&str] = &["signup-pull", "signup-report", "signup-release", "signup-notify"];
const SEND: Duration = Duration::from_secs(90);
/// Notes a day that anyone with the link could set off (answers that
/// don't read, iPhones signing up again, ones turned away). New iPhones
/// taken don't count: the daily cap bounds those.
pub const WEB_NOTES: u32 = 20;

// --- the config -------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    /// Where nginx serves us, e.g. https://host/some-path (no trailing /).
    /// The open sign-up page is this with a / after.
    pub public_url: String,
    /// Where we listen, on loopback only: nginx is in front.
    pub listen: SocketAddr,
    /// Who gets a short note at each step: a number, an ACI or u:username.
    /// None: the bot's own account (Note to Self), which is the
    /// `developer` that update.json names (scripts/bot.sh sets it so).
    pub developer: Option<String>,
    /// The update group: builds are announced there, and its members get
    /// the link when they message the bot "iphone".
    pub update_group: String,
    pub limits: Limits,
    /// Settings of the personal links, still in older configs: read and
    /// ignored, so an old config keeps sign-ups on.
    pub ignored: Vec<String>,
}

#[derive(Deserialize)]
struct Raw {
    public_url: String,
    #[serde(default)]
    listen: Option<String>,
    #[serde(default)]
    developer: Option<String>,
    update_group: String,
    #[serde(default)]
    daily_cap: Option<u32>,
    #[serde(default)]
    floor: Option<u32>,
    /// The floor's old name, as a count: floor = 100 - year_stop.
    #[serde(default)]
    year_stop: Option<u32>,
    #[serde(default)]
    products: Option<Vec<String>>,
    /// Keys starting with _ are comments; anything else is a typo.
    #[serde(flatten)]
    rest: BTreeMap<String, Value>,
}

/// The personal links' settings: gone with them.
const OBSOLETE: &[&str] = &["per_person", "link_hours"];

/// An https URL with a host, no query, fragment, user or spaces.
pub fn https_url(u: &str) -> bool {
    let Some(rest) = u.strip_prefix("https://") else { return false };
    let host = rest.split('/').next().unwrap_or("");
    u.len() <= 300
        && !host.is_empty()
        && !host.contains('@')
        && host.bytes().all(|b| b.is_ascii_alphanumeric() || b".-:[]".contains(&b))
        && u.bytes().all(|b| b.is_ascii_graphic() && !b"?#\"'<>\\`".contains(&b))
}

/// A Signal recipient signal-cli takes: +number, an ACI, or u:username.
pub fn recipient_ok(r: &str) -> bool {
    if let Some(n) = r.strip_prefix('+') {
        return (7..=15).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()) && !n.starts_with('0');
    }
    if let Some(u) = r.strip_prefix("u:") {
        return (3..=48).contains(&u.len()) && u.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.');
    }
    uuid::Uuid::parse_str(r).is_ok() && r.len() == 36
}

impl Config {
    pub fn parse(text: &str) -> Result<Config, String> {
        let mut raw: Raw = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let ignored: Vec<String> = OBSOLETE.iter().filter(|k| raw.rest.remove(**k).is_some()).map(|k| k.to_string()).collect();
        if let Some(k) = raw.rest.keys().find(|k| !k.starts_with('_')) {
            return Err(format!("unknown setting \"{k:.40}\""));
        }
        let public_url = raw.public_url.trim_end_matches('/').to_string();
        if !https_url(&public_url) {
            return Err("public_url: an https:// address with no query, fragment or spaces".into());
        }
        let listen: SocketAddr = raw.listen.as_deref().unwrap_or("127.0.0.1:8795").parse().map_err(|_| "listen: an address and port, e.g. 127.0.0.1:8795")?;
        if !listen.ip().is_loopback() {
            return Err("listen: loopback only (127.0.0.1 or ::1); nginx is in front".into());
        }
        let developer = raw.developer.filter(|d| !d.trim().is_empty());
        if developer.as_deref().is_some_and(|d| !recipient_ok(d)) {
            return Err("developer: +number, an ACI, or u:username (or leave it out: the bot's own account)".into());
        }
        let update_group = guild_core::ids::GroupId::from_base64(&raw.update_group)
            .map(|g| g.to_base64())
            .map_err(|_| "update_group: the update group's id (base64)")?;
        let d = Limits::default();
        let floor = match (raw.floor, raw.year_stop) {
            (Some(_), Some(_)) => return Err("floor and year_stop: set floor only (year_stop is its old name: floor = 100 - year_stop)".into()),
            (Some(f), None) if f >= PLACES => return Err("floor: 0 to 99 (places kept unused, of the year's 100)".into()),
            (Some(f), None) => f,
            (None, Some(s)) if s == 0 || s > PLACES => return Err("year_stop: 1 to 100 (better: floor, the places kept unused)".into()),
            (None, Some(s)) => PLACES - s,
            (None, None) => d.floor,
        };
        let limits = Limits { daily_cap: raw.daily_cap.unwrap_or(d.daily_cap), floor, products: raw.products.unwrap_or(d.products) };
        if limits.products.is_empty() || limits.products.iter().any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_alphabetic())) {
            return Err("products: model name prefixes, e.g. [\"iPhone\"]".into());
        }
        Ok(Config { public_url, listen, developer, update_group, limits, ignored })
    }

    /// `<data>/ios-signup.json`: none (sign-ups off), or the config.
    pub fn load(data: &Path) -> Result<Option<Config>, String> {
        match std::fs::read_to_string(data.join(CONFIG)) {
            Ok(t) => Config::parse(&t).map(Some).map_err(|e| format!("{CONFIG}: {e}")),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("{CONFIG}: {e}")),
        }
    }

    /// The open sign-up page.
    pub fn open_url(&self) -> String {
        format!("{}/", self.public_url)
    }
}

// --- what the bot says --------------------------------------------------------------

pub fn link_text(url: &str) -> String {
    format!(
        "sigcord's iPhone sign-up page:\n{url}\n\n\
         Open it in Safari on the iPhone. It sends the iPhone's UDID (a hardware id Apple needs \
         before a test build will install) and its model, nothing else. Safari then shows your \
         sign-up's own page, with the install link once a build for that iPhone is out."
    )
}

/// For sign-ups from before the open link only: they were told they'd get
/// it in Signal.
pub fn install_text(version: &str, build: &str, url: &str) -> String {
    format!("sigcord for your iPhone is ready ({version}, build {build}). Open this in Safari on that iPhone and tap Install:\n{url}")
}

pub fn notice_text(version: &str, build: &str, url: &str) -> String {
    format!("sigcord update ios {version} ({build})\n{url}")
}

/// The tester as the note names them: the name Signal gave, and the
/// first 8 of their ACI.
fn who_is(name: &str, aci: &str) -> String {
    let name = if name.is_empty() { "someone" } else { name };
    format!("{name} ({}…)", &aci[..aci.len().min(8)])
}

/// The iPhone as the notes name it: the model and the UDID's last 4, and
/// whose it is for one from the bot's personal links.
fn iphone(e: &Entry) -> String {
    let it = format!("{} {}", e.product, profile::short_udid(&e.udid));
    if e.aci.is_empty() {
        it
    } else {
        format!("{}'s {it}", who_is(&e.who, &e.aci))
    }
}

pub fn taken_text(e: &Entry, again: bool, st: &State, lim: &Limits, now: u64) -> String {
    if again {
        let now_at = match st.where_is(e) {
            Where::Ready(_) => "its page offers the install link",
            Where::Refused => "Apple refused it before",
            Where::Building => "it waits for a build",
            Where::Waiting { .. } => "it waits for the Mac",
        };
        return format!("iPhone sign-up again: {}, signed up before, so it costs nothing; {now_at}.", iphone(e));
    }
    format!(
        "iPhone sign-up: {}, new: {} of the year's {PLACES} places with it (new ones stop at {}), {} of today's {}. The Mac registers it at its next sync.",
        iphone(e),
        st.used(),
        lim.stop(),
        st.today(now),
        lim.daily_cap
    )
}

/// Why an iPhone was turned away, for the developer's note.
pub fn stopped_text(what: &str, no: No, lim: &Limits, used: u32) -> Option<String> {
    let why = match no {
        No::NotOpen => "sign-ups aren't open yet: the Mac hasn't counted Apple's devices (./dev ios-adhoc sync)".to_string(),
        No::Closed => format!("the floor is reached ({used} of {PLACES} used; new ones stop at {})", lim.stop()),
        No::Full => format!("today's cap ({}) is reached", lim.daily_cap),
        No::Quiet | No::Expired | No::NotIphone => return None,
    };
    Some(format!("iPhone sign-up turned away: {what}, but {why}."))
}

pub fn full_text(lim: &Limits) -> String {
    format!(
        "iPhone sign-ups: today's cap of {} new iPhones is reached; more are turned away until tomorrow (UTC), and you won't hear of each. \
         If you didn't expect this many, the link may have got out: set daily_cap lower in {CONFIG}, or turn sign-ups off (docs/release/ios-signup.md).",
        lim.daily_cap
    )
}

pub fn stop_text(used: u32, lim: &Limits) -> String {
    format!(
        "iPhone sign-ups have stopped: {used} of the year's {PLACES} places are used, and {} are kept back (floor). \
         Lower floor in {CONFIG}, or wait for the membership year to renew (then remove devices at Apple).",
        lim.floor
    )
}

pub fn muted_text() -> String {
    format!("iPhone sign-ups: more than {WEB_NOTES} notes from the sign-up page today; the rest of today's are only in the bridge's log. New iPhones are still told.")
}

pub fn registered_text(done: &[Entry]) -> String {
    let parts: Vec<String> = done
        .iter()
        .map(|e| match e.stage {
            Stage::Known => format!("{} (Apple had it already)", iphone(e)),
            _ => iphone(e),
        })
        .collect();
    format!("Registered at Apple: {}. Building next.", parts.join(", "))
}

pub fn held_text(e: &Entry) -> String {
    format!("iPhone sign-up held on the Mac: {}: {}.", iphone(e), e.note)
}

pub fn failed_text(e: &Entry) -> String {
    format!("Apple refused an iPhone sign-up: {}: {}", iphone(e), if e.note.is_empty() { "no reason given" } else { &e.note })
}

// --- the sign-ups -----------------------------------------------------------------------

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// A secret for a page, a visit or the key: hex of fresh randomness (OS RNG).
pub fn secret(uuids: usize) -> String {
    (0..uuids).map(|_| uuid::Uuid::new_v4().simple().to_string()).collect()
}

pub struct Signup {
    pub cfg: Config,
    path: PathBuf,
    state: Mutex<State>,
    rpc: Arc<dyn Rpc>,
    /// Our own ACI: our own messages are never asks.
    me: String,
    clock: Arc<dyn Fn() -> u64 + Send + Sync>,
    /// Notes from the web half today: (day, how many).
    web_notes: Mutex<(u64, u32)>,
    /// Tells those whose page asked (push.rs). None if its key can't be
    /// made or read: the pages then don't offer it.
    pub push: Option<push::Pusher>,
}

impl Signup {
    /// The sign-ups, their state read from `<data>/ios-signup/state.json`.
    pub fn open(cfg: Config, data: &Path, rpc: Arc<dyn Rpc>, me: &str) -> Result<Signup, String> {
        let dir = data.join(DIR);
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir).map_err(|e| e.to_string())?;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
        let path = dir.join("state.json");
        let mut state: State = match std::fs::read(&path) {
            Ok(b) => serde_json::from_slice(&b).map_err(|e| format!("{}: {e} (fix or move it; it holds who signed up)", path.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => State::default(),
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        if state.key.is_empty() {
            state.key = secret(2);
            save(&path, &state).map_err(|e| format!("{}: {e}", path.display()))?;
        }
        let push = push::Pusher::open(&dir, &cfg.public_url).inspect_err(|e| tracing::error!("signup: the pages can't offer notifications: {e}")).ok();
        Ok(Signup { cfg, path, state: Mutex::new(state), rpc, me: me.to_string(), clock: Arc::new(now_secs), web_notes: Mutex::new((0, 0)), push })
    }

    #[cfg(test)]
    pub fn with_clock(mut self, clock: Arc<dyn Fn() -> u64 + Send + Sync>) -> Self {
        self.clock = clock;
        self
    }

    pub fn now(&self) -> u64 {
        (self.clock)()
    }

    /// The state, changed by `f`, then saved (mode 600, swapped in whole).
    pub fn with<R>(&self, f: impl FnOnce(&mut State) -> R) -> R {
        let mut st = self.state.lock().unwrap_or_else(|p| p.into_inner());
        let r = f(&mut st);
        if let Err(e) = save(&self.path, &st) {
            tracing::error!("signup: couldn't save {}: {e}", self.path.display());
        }
        r
    }

    /// The state, read only (nothing saved).
    pub fn read<R>(&self, f: impl FnOnce(&State) -> R) -> R {
        f(&self.state.lock().unwrap_or_else(|p| p.into_inner()))
    }

    pub fn snapshot(&self) -> State {
        self.read(State::clone)
    }

    /// Of `want`, the notes the web half may send now: [`WEB_NOTES`] a
    /// day, then one saying the rest are only logged.
    pub fn budget(&self, now: u64, want: Vec<String>) -> Vec<String> {
        let mut b = self.web_notes.lock().unwrap_or_else(|p| p.into_inner());
        if b.0 != now / DAY {
            *b = (now / DAY, 0);
        }
        let mut out = Vec::new();
        for t in want {
            b.1 = b.1.saturating_add(1);
            if b.1 <= WEB_NOTES {
                out.push(t);
            } else {
                tracing::info!("signup: a note not sent (today's are used up): {t}");
                if b.1 == WEB_NOTES + 1 {
                    out.push(muted_text());
                }
            }
        }
        out
    }

    async fn send_to(&self, recipient: &str, text: &str) -> Result<(), String> {
        self.rpc.call("send", json!({"recipient": [recipient], "message": text}), SEND).await.map(|_| ())
    }

    /// A short note to the developer; a failure is only logged.
    pub async fn note(&self, text: &str) {
        let params = match &self.cfg.developer {
            Some(d) if !d.eq_ignore_ascii_case(&self.me) => json!({"recipient": [d], "message": text}),
            _ => json!({"noteToSelf": true, "message": text}),
        };
        if let Err(e) = self.rpc.call("send", params, SEND).await {
            tracing::warn!("signup: couldn't send the developer a note: {e}");
        }
    }

    async fn member(&self, aci: &str) -> Result<bool, String> {
        let v = self.rpc.call("listGroups", json!({"groupId": [self.cfg.update_group]}), SEND).await?;
        let g = v.as_array().and_then(|a| a.first()).ok_or("the update group isn't there")?;
        Ok(g.get("members").and_then(Value::as_array).is_some_and(|m| m.iter().any(|m| m.get("uuid").and_then(Value::as_str) == Some(aci))))
    }

    /// Someone messaged the bot "iphone": a member gets the open link.
    pub async fn asked(&self, aci: &str) {
        let short = &aci[..aci.len().min(8)];
        match self.member(aci).await {
            Ok(true) => {}
            Ok(false) => {
                tracing::info!("signup: {short}… asked for the link but isn't in the update group; no answer");
                return;
            }
            Err(e) => {
                tracing::warn!("signup: couldn't check {short}… is in the update group ({e}); no answer");
                return;
            }
        }
        let now = self.now();
        if self.with(|st| st.ask(aci, now)).is_err() {
            tracing::info!("signup: {short}… asked again too soon; no answer");
            return;
        }
        tracing::info!("signup: the link for {short}…");
        if let Err(e) = self.send_to(aci, &link_text(&self.cfg.open_url())).await {
            tracing::warn!("signup: couldn't answer {short}…: {e}");
        }
    }

    /// Watches what arrives for "iphone" asks, until the envelopes stop.
    pub async fn watch(self: Arc<Self>, mut envs: tokio::sync::broadcast::Receiver<Value>) {
        loop {
            let env = match envs.recv().await {
                Ok(e) => e,
                Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => {
                    tracing::warn!("signup: {n} messages went by unread (an iphone ask among them would go unanswered)");
                    continue;
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            };
            if let Some((aci, _)) = ask(&env, &self.me) {
                let s = self.clone();
                tokio::spawn(async move { s.asked(&aci).await });
            }
        }
    }

    /// Something may have finished a sign-up: tell those who asked, in the
    /// background (push.rs).
    fn wake(&self) {
        if let Some(p) = &self.push {
            p.wake();
        }
    }

    /// One of the socket's `signup-*` ops, for the Mac.
    pub async fn op(&self, op: &str, req: &Value) -> Result<Value, String> {
        let lim = self.cfg.limits.clone();
        match op {
            "signup-pull" => {
                // A newer Mac says which build is out, so sign-ups told
                // before we kept it can offer it too. An older one doesn't.
                // One that doesn't read is only logged: the pull is what
                // keeps the queue moving.
                match req.get("out").filter(|v| !v.is_null()).map(release_of) {
                    Some(Ok(r)) if self.read(|st| st.release.as_ref() != Some(&r)) => {
                        self.with(|st| st.release = Some(r));
                        self.wake();
                    }
                    Some(Err(e)) => tracing::warn!("signup: the Mac's pull named a build that doesn't read ({e}); ignored"),
                    _ => {}
                }
                Ok(self.view())
            }
            "signup-report" => {
                let used = req.get("apple_used").and_then(Value::as_u64).filter(|n| *n <= 10_000).ok_or("apple_used: Apple's count of iPhones")? as u32;
                let list = req.get("results").and_then(Value::as_array).ok_or("no results")?;
                let mut results = Vec::new();
                for r in list.iter().take(500) {
                    let id = r.get("id").and_then(Value::as_u64).ok_or("results: each with an id")?;
                    let stage: Stage = serde_json::from_value(r.get("stage").cloned().unwrap_or(Value::Null)).map_err(|_| "results: stage registered, known or failed")?;
                    let note = r.get("note").and_then(Value::as_str).unwrap_or("").to_string();
                    results.push((id, stage, note));
                }
                let mut held = Vec::new();
                for h in req.get("held").and_then(Value::as_array).into_iter().flatten().take(500) {
                    let id = h.get("id").and_then(Value::as_u64).ok_or("held: each with an id")?;
                    held.push((id, h.get("why").and_then(Value::as_str).unwrap_or("").to_string()));
                }
                let (failed, done, newly_held, stop, used) = self.with(|st| {
                    // Only those that were queued are news when registered.
                    let queued: Vec<u64> = st.entries.iter().filter(|e| e.stage == Stage::Queued).map(|e| e.id).collect();
                    let f = st.report(used, &results, &lim);
                    let done: Vec<Entry> = st
                        .entries
                        .iter()
                        .filter(|e| queued.contains(&e.id) && matches!(e.stage, Stage::Registered | Stage::Known))
                        .cloned()
                        .collect();
                    let h: Vec<Entry> = held.iter().filter_map(|(id, why)| st.hold(*id, why)).collect();
                    (f, done, h, st.stop_news(&lim), st.used())
                });
                self.wake();
                if !done.is_empty() {
                    self.note(&registered_text(&done)).await;
                }
                for e in &failed {
                    self.note(&failed_text(e)).await;
                }
                for e in &newly_held {
                    self.note(&held_text(e)).await;
                }
                if stop {
                    self.note(&stop_text(used, &lim)).await;
                }
                Ok(self.view())
            }
            "signup-release" => self.release(req).await,
            "signup-notify" => {
                let text = req.get("text").and_then(Value::as_str).ok_or("no text")?;
                if text.trim().is_empty() || text.len() > 2000 {
                    return Err("text: 1 to 2000 bytes".into());
                }
                self.note(&format!("iPhone sign-ups, from the Mac: {text}")).await;
                Ok(json!({"told": true}))
            }
            _ => Err("not a sign-up op".into()),
        }
    }

    /// What the Mac sees: the open entries in full (it registers UDIDs).
    /// `requester` names the device at Apple: 8 of the ACI of who asked,
    /// for sign-ups from the personal links; `web` and the id for the open
    /// link's. The shape is what every sync since the first reads.
    fn view(&self) -> Value {
        let st = self.snapshot();
        let lim = &self.cfg.limits;
        let entries: Vec<Value> = st
            .pending()
            .into_iter()
            .map(|e| {
                let requester = if e.aci.is_empty() { format!("web{:05}", e.id) } else { e.aci[..e.aci.len().min(8)].to_string() };
                json!({"id": e.id, "udid": e.udid, "product": e.product, "version": e.version, "stage": e.stage,
                       "new": e.new, "at": e.at, "requester": requester})
            })
            .collect();
        json!({"entries": entries, "used": st.used(), "apple_used": st.apple_used, "year_stop": lim.stop(), "floor": lim.floor, "daily_cap": lim.daily_cap})
    }

    /// A build is out: the notice to the update group (if `announce`), and
    /// the sign-ups in it marked so their pages offer it. Sign-ups from the
    /// personal links get the link over Signal as they were promised; those
    /// not reached stay open for next time.
    async fn release(&self, req: &Value) -> Result<Value, String> {
        let r = release_of(req)?;
        let ids: Vec<u64> = req.get("ids").and_then(Value::as_array).ok_or("no ids")?.iter().filter_map(Value::as_u64).take(500).collect();
        let announce = req.get("announce").and_then(Value::as_bool).unwrap_or(false);
        if announce {
            self.rpc
                .call("send", json!({"groupId": self.cfg.update_group, "message": notice_text(&r.version, &r.build, &r.url)}), SEND)
                .await
                .map_err(|e| format!("the update notice wasn't posted: {e}"))?;
            tracing::info!("signup: posted the update notice for {} ({})", r.version, r.build);
        }
        let ready: Vec<Entry> = self.snapshot().entries.into_iter().filter(|e| ids.contains(&e.id) && matches!(e.stage, Stage::Registered | Stage::Known)).collect();
        let (old, web): (Vec<Entry>, Vec<Entry>) = ready.into_iter().partition(|e| !e.aci.is_empty());
        let web_ids: Vec<u64> = web.iter().map(|e| e.id).collect();
        let shown = self.with(|st| {
            st.release = Some(r.clone());
            st.release(&web_ids)
        });
        self.wake();
        let (mut sent, mut unsent) = (Vec::new(), Vec::new());
        for e in old {
            match self.send_to(&e.aci, &install_text(&r.version, &r.build, &r.url)).await {
                Ok(()) => {
                    self.with(|st| st.release(&[e.id]));
                    self.wake();
                    sent.push(e);
                }
                Err(err) => {
                    tracing::warn!("signup: couldn't send {}… their link: {err}", &e.aci[..e.aci.len().min(8)]);
                    unsent.push(e.id);
                }
            }
        }
        let mut text = format!("iOS build out: sigcord {} ({}), {}", r.version, r.build, r.url);
        if announce {
            text.push_str("\nPosted to the update group.");
        }
        if !shown.is_empty() {
            text.push_str(&format!("\nIts sign-up pages now offer it: {}.", shown.iter().map(iphone).collect::<Vec<_>>().join(", ")));
        }
        if !sent.is_empty() {
            text.push_str(&format!("\nSent the install link to: {}.", sent.iter().map(|e| who_is(&e.who, &e.aci)).collect::<Vec<_>>().join(", ")));
        }
        if !unsent.is_empty() {
            text.push_str(&format!("\n{} couldn't be sent theirs; the Mac tries again at its next sync.", unsent.len()));
        }
        if announce || !shown.is_empty() || !sent.is_empty() {
            self.note(&text).await;
        }
        let told: Vec<u64> = shown.iter().chain(&sent).map(|e| e.id).collect();
        Ok(json!({"told": told, "unsent": unsent}))
    }
}

/// A build as the Mac names it: version, build and the install page.
fn release_of(v: &Value) -> Result<Release, String> {
    let s = |k: &str| v.get(k).and_then(Value::as_str).ok_or_else(|| format!("no {k}"));
    let (version, build, url) = (s("version")?, s("build")?, s("url")?);
    if version.is_empty() || version.len() > 32 || !version.bytes().all(|b| b.is_ascii_alphanumeric() || b"._+-".contains(&b)) {
        return Err("version: like 1.2.3".into());
    }
    if build.is_empty() || build.len() > 20 || !build.bytes().all(|b| b.is_ascii_digit()) {
        return Err("build: digits".into());
    }
    if !https_url(url) {
        return Err("url: the install page's https address".into());
    }
    Ok(Release { version: version.into(), build: build.into(), url: url.into() })
}

/// An "iphone" ask in an envelope: a 1:1 message from someone else whose
/// whole text is "iphone" (any case, a leading / or ! allowed). Their ACI
/// and the name Signal gave (or their number).
pub fn ask(env: &Value, me: &str) -> Option<(String, String)> {
    let aci = env.get("sourceUuid")?.as_str().filter(|s| uuid::Uuid::parse_str(s).is_ok())?;
    if aci == me {
        return None;
    }
    let d = env.get("dataMessage")?;
    if d.get("groupInfo").is_some_and(|g| !g.is_null()) {
        return None;
    }
    let text = d.get("message")?.as_str()?.trim();
    let text = text.strip_prefix(['/', '!']).unwrap_or(text);
    if !text.eq_ignore_ascii_case("iphone") {
        return None;
    }
    let name = env.get("sourceName").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).or_else(|| env.get("sourceNumber").and_then(Value::as_str)).unwrap_or("");
    let who: String = name.chars().filter(|c| !c.is_control()).take(64).collect();
    Some((aci.to_ascii_lowercase(), who.trim().to_string()))
}

/// The state file, whole or not at all.
fn save(path: &Path, st: &State) -> std::io::Result<()> {
    let tmp = path.with_extension("json.tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
    f.write_all(&serde_json::to_vec_pretty(st).map_err(std::io::Error::other)?)?;
    f.sync_all()?;
    std::fs::rename(&tmp, path)
}

/// Starts sign-ups if `<data>/ios-signup.json` says so: the web half on
/// its loopback port and the "iphone" watcher. None when off; a config
/// that doesn't read is logged and leaves them off (the bridge runs on).
pub fn start(rpc: Arc<dyn Rpc>, envs: tokio::sync::broadcast::Receiver<Value>, data: &Path, me: &str) -> Option<Arc<Signup>> {
    let cfg = match Config::load(data) {
        Ok(Some(c)) => c,
        Ok(None) => return None,
        Err(e) => {
            tracing::error!("signup: off: {e}");
            return None;
        }
    };
    if !cfg.ignored.is_empty() {
        tracing::warn!("signup: {CONFIG}: {} no longer used (they were the personal links'); ignored", cfg.ignored.join(", "));
    }
    let listen = cfg.listen;
    let s = match Signup::open(cfg, data, rpc, me) {
        Ok(s) => Arc::new(s),
        Err(e) => {
            tracing::error!("signup: off: {e}");
            return None;
        }
    };
    let listener = std::net::TcpListener::bind(listen).and_then(|l| {
        l.set_nonblocking(true)?;
        tokio::net::TcpListener::from_std(l)
    });
    let listener = match listener {
        Ok(l) => l,
        Err(e) => {
            tracing::error!("signup: off: can't listen on {listen}: {e}");
            return None;
        }
    };
    tokio::spawn(web::serve(listener, s.clone()));
    tokio::spawn(push::run(s.clone()));
    tokio::spawn(s.clone().watch(envs));
    tracing::info!("signup: on, listening on {listen}");
    Some(s)
}
