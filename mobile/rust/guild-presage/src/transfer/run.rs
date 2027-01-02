//! Getting the phone's archive: from the moment this device is registered
//! until core has the messages on its disk, or it's told why not.
//!
//! What a transfer needs is written down as it begins ([`Record`]), before
//! anything slow, so leaving the link screen, stopping and starting, the
//! app being killed and a download cut short all carry on from there, for
//! the hour Signal's server keeps the phone's answer. The key in it opens
//! the person's whole history: the file goes through the account's
//! [`Vault`], only this account can read it, it's never logged, and it goes
//! once the transfer ends. (It lies beside presage's database, which no
//! backup of ours or the phone's copies.)
//!
//! How it ended stays noted until core has taken that in
//! ([`settled`]): the app may be closed, or still asking about a backup,
//! when it ends.

use super::*;
use base64::Engine as _;
use guild_core::at_rest::Vault;
use guild_core::lang::{self, Why};
use guild_core::tr;
use presage::manager::RegistrationData;
use reqwest::header::{CONTENT_RANGE, RANGE};
use serde_json::{json, Value};

const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD;
/// Answers we can't use, in a row, before giving up. (Being offline isn't
/// one: that's waited out, for the hour.)
const BAD_ANSWERS: u32 = 30;

/// Where an account's transfer is kept.
#[derive(Clone)]
pub(crate) struct Files {
    db: PathBuf,
    vault: Vault,
}

/// Where the phone put the archive.
#[derive(Clone, PartialEq)]
struct Place {
    cdn: u32,
    key: String,
}

/// A transfer under way. No `Debug`: it holds the key.
#[derive(Clone)]
struct Record {
    /// When this device was registered (ms).
    since: u64,
    /// Whose it is, and which of their devices we are: another link's
    /// archive wouldn't open with this key.
    me: Uuid,
    device: Option<u32>,
    key: Option<[u8; 32]>,
    place: Option<Place>,
    /// All of the archive is here.
    whole: bool,
    /// How it ended, if it did (then there's no key).
    ended: Option<TransferStatus>,
}

enum Kept {
    Nothing,
    /// As versions up to 612212622 kept one: when it began, without the
    /// key. There's no carrying on with it.
    Keyless,
    One(Box<Record>),
}

impl Files {
    pub(crate) fn new(db: &Path, vault: &Vault) -> Self {
        Files { db: db.to_owned(), vault: vault.clone() }
    }

    fn record(&self) -> PathBuf {
        self.db.with_extension("history-transfer")
    }

    fn archive(&self) -> PathBuf {
        self.db.with_extension("history-archive")
    }

    /// There while a new link's setting up (the storage service) isn't done.
    fn setup(&self) -> PathBuf {
        self.db.with_extension("link-setup")
    }

    fn load(&self) -> Kept {
        let bytes = match self.vault.read(self.record()) {
            Ok(b) => b,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Kept::Nothing,
            Err(e) => {
                tracing::warn!("history transfer: can't read the note of one under way: {e}");
                return Kept::Keyless;
            }
        };
        match serde_json::from_slice::<Value>(&bytes).ok().as_ref().and_then(Record::from_json) {
            Some(r) => Kept::One(Box::new(r)),
            None => Kept::Keyless,
        }
    }

    fn save(&self, r: &Record) {
        if let Err(e) = self.vault.write_private(self.record(), r.to_json().to_string().as_bytes()) {
            tracing::warn!("history transfer: can't note it's under way, so a restart would lose it: {e}");
        }
    }

    fn forget(&self) {
        for f in [self.archive(), self.record()] {
            if let Err(e) = std::fs::remove_file(f) {
                if e.kind() != io::ErrorKind::NotFound {
                    tracing::warn!("history transfer: can't remove what's left of it: {e}");
                }
            }
        }
    }

    /// There once the person chose to link again, until they have: the
    /// account isn't opened, though it's still there.
    fn again(&self) -> PathBuf {
        self.db.with_extension("link-again")
    }

    pub(crate) fn linking_again(&self) -> bool {
        self.again().exists()
    }

    pub(crate) fn link_again(&self) -> io::Result<()> {
        // What was still coming can't, once unlinked.
        self.forget();
        std::fs::write(self.again(), "")
    }

    /// Linked, but what linking brings (contacts, groups) wasn't all read.
    pub(crate) fn setting_up(&self) -> bool {
        self.setup().exists()
    }

    pub(crate) fn set_up(&self) {
        let _ = std::fs::remove_file(self.setup());
    }
}

impl Record {
    fn to_json(&self) -> Value {
        json!({
            "since": self.since,
            "me": self.me.to_string(),
            "device": self.device,
            "key": self.key.map(|k| B64.encode(k)),
            "place": self.place.as_ref().map(|p| json!({"cdn": p.cdn, "key": p.key})),
            "whole": self.whole,
            "ended": self.ended,
        })
    }

    fn from_json(v: &Value) -> Option<Record> {
        Some(Record {
            since: v.get("since")?.as_u64()?,
            me: Uuid::parse_str(v.get("me")?.as_str()?).ok()?,
            device: v["device"].as_u64().and_then(|d| u32::try_from(d).ok()),
            key: v["key"].as_str().and_then(|k| B64.decode(k).ok()).and_then(|k| k.try_into().ok()),
            place: v["place"].as_object().and_then(|p| Some(Place { cdn: u32::try_from(p.get("cdn")?.as_u64()?).ok()?, key: p.get("key")?.as_str()?.into() })),
            whole: v["whole"].as_bool().unwrap_or(false),
            ended: serde_json::from_value(v["ended"].clone()).ok().flatten(),
        })
    }
}

/// Signal has just registered this device: note what must survive from here
/// on, before anything else. Whatever an earlier link left is over.
pub(crate) fn registered(f: &Files, reg: &RegistrationData) {
    f.forget();
    let _ = std::fs::remove_file(f.again());
    if let Err(e) = std::fs::write(f.setup(), "") {
        tracing::warn!("can't note that setting up began: {e}");
    }
    let Some(key) = reg.ephemeral_backup_key() else {
        tracing::info!("history transfer: the phone didn't offer one (chats come from storage and new messages)");
        return;
    };
    tracing::info!("history transfer: the phone offered one");
    f.save(&Record { since: now_ms(), me: reg.service_ids.aci, device: reg.device_id, key: Some(key), place: None, whole: false, ended: None });
}

/// The account is open: carry on with a transfer that hasn't ended (or
/// begin the one [`registered`] just noted), or say how one ended if core
/// hasn't heard.
pub(crate) fn carry_on(m: &Mgr, f: &Files, ev: &UnboundedSender<BackendEvent>) {
    let r = match f.load() {
        Kept::Nothing => return,
        Kept::Keyless => {
            tracing::warn!("history transfer: one was under way, but its key wasn't kept");
            end(f, None, ev, failed(tr!("sigcord was closed before it had all arrived", in "why your older messages didn't come from your phone")));
            return;
        }
        Kept::One(r) => *r,
    };
    let reg = m.registration_data();
    if (r.me, r.device) != (reg.service_ids.aci, reg.device_id) {
        tracing::info!("history transfer: dropping one for an earlier link");
        f.forget();
        return;
    }
    if let Some(status) = r.ended.clone() {
        let _ = ev.send(BackendEvent::HistoryTransfer { status });
        return;
    }
    tracing::info!(minutes = now_ms().saturating_sub(r.since) / 60_000, found = r.place.is_some(), downloaded = r.whole, "history transfer: under way");
    // Again through the vault: how files are kept may have changed.
    f.save(&r);
    tokio::task::spawn_local(run(m.clone(), ev.clone(), f.clone(), r));
}

/// Core has the messages, or the news of how it ended, on its disk.
pub(crate) fn settled(f: &Files) {
    if let Kept::One(r) = f.load() {
        if r.whole || r.ended.is_some() {
            f.forget();
        }
    }
}

fn failed(reason: &str) -> TransferStatus {
    TransferStatus::Failed { reason: reason.into() }
}

/// It ended without the history: its key and archive go now, and how it
/// ended once core has it.
fn end(f: &Files, r: Option<Record>, ev: &UnboundedSender<BackendEvent>, status: TransferStatus) {
    f.forget();
    let r = r.unwrap_or(Record { since: 0, me: Uuid::nil(), device: None, key: None, place: None, whole: false, ended: None });
    f.save(&Record { key: None, place: None, whole: false, ended: Some(status.clone()), ..r });
    let _ = ev.send(BackendEvent::HistoryTransfer { status });
}

async fn run(m: Mgr, ev: UnboundedSender<BackendEvent>, f: Files, mut r: Record) {
    let done = fetch(&m, &ev, &f, &mut r).await;
    if ev.is_closed() {
        tracing::info!("history transfer: the account was closed; carrying on when it's next open");
        return;
    }
    match done {
        // Kept until core has them on disk (`settled`).
        Ok(status @ TransferStatus::Done { .. }) => {
            let _ = ev.send(BackendEvent::HistoryTransfer { status });
        }
        Ok(status) => end(&f, Some(r), &ev, status),
        Err(e) => {
            tracing::warn!("history transfer failed: {e:#}");
            end(&f, Some(r), &ev, failed(&crate::words(&e)));
        }
    }
}

async fn fetch(m: &Mgr, ev: &UnboundedSender<BackendEvent>, f: &Files, r: &mut Record) -> anyhow::Result<TransferStatus> {
    let say = |status| {
        let _ = ev.send(BackendEvent::HistoryTransfer { status });
    };
    let key = r.key.ok_or_else(|| no(word!("its key is gone", in "why your older messages didn't come from your phone")))?;
    let net = Net::of(m, &f.db)?;
    if r.place.is_none() {
        say(TransferStatus::Waiting { since: r.since });
        tracing::info!("history transfer: waiting for the phone");
        match wait(&net, ev, r.since).await? {
            Archive::Ready(p) => {
                r.place = Some(p);
                f.save(r);
            }
            Archive::Declined => {
                tracing::info!("history transfer: declined on the phone");
                return Ok(TransferStatus::Declined);
            }
            Archive::Relink => {
                tracing::info!("history transfer: the phone asks to link again");
                return Ok(TransferStatus::Relink);
            }
        }
    }
    let place = r.place.clone().expect("found above");
    let path = f.archive();
    let keys = ArchiveKeys::new(key, r.me);
    let mut again = false;
    let frames = loop {
        let mut resumed = false;
        if !r.whole {
            tracing::info!(cdn = place.cdn, "history transfer: downloading");
            resumed = download(&net, ev, &place, &path, r.since).await?;
            r.whole = true;
            f.save(r);
            tracing::info!(bytes = std::fs::metadata(&path).map(|x| x.len()).unwrap_or(0), "history transfer: downloaded; reading");
        }
        say(TransferStatus::Adding { done: 0, total: std::fs::metadata(&path).map_or(1, |m| m.len()) });
        let (p, k) = (path.clone(), keys.clone());
        match tokio::task::spawn_blocking(move || super::open(&p, &k)).await? {
            Ok(frames) => break frames,
            // Pieced together, or lying here since before a restart: once
            // more from the start, before calling it damaged.
            Err(e) if !again => {
                tracing::warn!(resumed, "history transfer: {e:#}; downloading it afresh");
                again = true;
                let _ = std::fs::remove_file(&path);
                r.whole = false;
                f.save(r);
            }
            Err(e) => return Err(e),
        }
    };
    let me = mapping::aci_of(r.me);
    let ev2 = ev.clone();
    let mut imported = tokio::task::spawn_blocking(move || import(frames, me, now_ms(), &ev2)).await??;
    // Before the timers: a timer needs its contact in presage's store.
    let (named, _) = learn_people(&mut m.store().clone(), std::mem::take(&mut imported.people)).await;
    for contact in named {
        let _ = ev.send(BackendEvent::Contact { contact });
    }
    crate::timers::from_phone(m, ev, imported.timers).await;
    tracing::info!(messages = imported.messages, dms = imported.dms, "history transfer: done");
    Ok(TransferStatus::Done { messages: imported.messages })
}

/// How we reach Signal for it (in tests, a server of their own).
pub(super) struct Net {
    waiting: Http,
    cdn: Http,
    /// Between tries.
    pause: Duration,
}

enum Http {
    Signal(Box<PushService>, HttpAuthOverride),
    #[cfg(test)]
    Local(reqwest::Client, String),
}

impl Http {
    fn get(&self, at: Endpoint, _path: &str) -> anyhow::Result<reqwest::RequestBuilder> {
        Ok(match self {
            Http::Signal(push, auth) => push.request(reqwest::Method::GET, at, auth.clone())?,
            #[cfg(test)]
            Http::Local(c, base) => c.get(format!("{base}{_path}")),
        })
    }
}

impl Net {
    fn of(m: &Mgr, _db: &Path) -> anyhow::Result<Net> {
        #[cfg(test)]
        if let Some(o) = crate::offline::at(_db) {
            let http = || Http::Local(reqwest::Client::builder().no_proxy().build().expect("a client"), o.server.clone());
            return Ok(Net { waiting: http(), cdn: http(), pause: Duration::from_millis(20) });
        }
        let push = crate::admin::identified_push(m).map_err(|e| anyhow!("{e}"))?;
        let plain = PushService::new(m.registration_data().signal_servers, None, crate::admin::USER_AGENT);
        Ok(Net {
            waiting: Http::Signal(Box::new(push), HttpAuthOverride::NoOverride),
            cdn: Http::Signal(Box::new(plain), HttpAuthOverride::Unidentified),
            pause: Duration::from_secs(10),
        })
    }
}

enum Archive {
    Ready(Place),
    Declined,
    Relink,
}

/// [`no`], for words with parts.
fn reason(words: impl Fn() -> String) -> Reason {
    Reason(Why::said(words))
}

/// Why a try got nothing.
enum Miss {
    /// Couldn't reach Signal, or was cut off: worth waiting out.
    Offline(String),
    /// Signal answered with something we can't use.
    Bad(Reason),
    /// Nothing more will come of it.
    Final(anyhow::Error),
}

impl From<reqwest::Error> for Miss {
    /// Without the URL, which has the archive's address.
    fn from(e: reqwest::Error) -> Self {
        Miss::Offline(crate::reconnect::chain(&e.without_url()))
    }
}

/// Try until it works, the hour is up or `ev`'s other end has gone.
struct Tries<'a> {
    what: &'static str,
    ev: &'a UnboundedSender<BackendEvent>,
    since: u64,
    pause: Duration,
    offline: u32,
    bad: u32,
}

impl Tries<'_> {
    fn check(&self) -> anyhow::Result<()> {
        // Not translated: it goes on when the account is next open.
        ensure!(!self.ev.is_closed(), "the account was closed");
        if now_ms() >= self.since + WAIT_MS {
            bail!(no(if self.offline > 0 { word!("sigcord couldn't reach Signal in time", in "why your older messages didn't come from your phone") } else { word!("your phone didn't send it within an hour", in "why your older messages didn't come from your phone") }));
        }
        Ok(())
    }

    async fn missed(&mut self, miss: Miss) -> anyhow::Result<()> {
        match miss {
            Miss::Final(e) => return Err(e),
            Miss::Offline(why) => {
                self.offline += 1;
                // The first, then about every five minutes.
                if self.offline % 30 == 1 {
                    tracing::warn!(tries = self.offline, "history transfer: {}: no connection, trying again: {why}", self.what);
                }
            }
            Miss::Bad(why) => {
                self.bad += 1;
                tracing::warn!(tries = self.bad, "history transfer: {}: {why}", self.what);
                ensure!(self.bad < BAD_ANSWERS, why);
            }
        }
        self.wait(self.pause).await;
        Ok(())
    }

    /// A pause, cut short when the account is closed.
    async fn wait(&self, d: Duration) {
        tokio::select! {
            _ = tokio::time::sleep(d) => {}
            _ = self.ev.closed() => {}
        }
    }
}

/// Wait (long polls of 50 s, under the client's 65 s read timeout) until
/// the phone has uploaded the archive or given up.
async fn wait(net: &Net, ev: &UnboundedSender<BackendEvent>, since: u64) -> anyhow::Result<Archive> {
    const PATH: &str = "/v1/devices/transfer_archive?timeout=50";
    let mut tries = Tries { what: "waiting", ev, since, pause: net.pause, offline: 0, bad: 0 };
    loop {
        tries.check()?;
        let ask = async {
            let resp = net.waiting.get(Endpoint::service(PATH), PATH).map_err(Miss::Final)?.send().await?;
            match resp.status().as_u16() {
                200 => {
                    let v: Value = serde_json::from_slice(&resp.bytes().await?).map_err(|_| Miss::Bad(no(word!("Signal's answer makes no sense", in "why your older messages didn't come from your phone"))))?;
                    answer(&v).map(Some).map_err(Miss::Final)
                }
                204 => Ok(None),
                429 => {
                    let after = resp.headers().get("retry-after").and_then(|h| h.to_str().ok()?.parse().ok()).unwrap_or(30u64);
                    tries.wait(Duration::from_secs(after.clamp(5, 300))).await;
                    Ok(None)
                }
                s => Err(Miss::Bad(reason(|| tr!("Signal's server said {status}", in "why your older messages didn't come from your phone", status = s)))),
            }
        };
        let got: Result<Option<Archive>, Miss> = tokio::select! {
            r = ask => r,
            // Not translated: it goes on when the account is next open.
            _ = ev.closed() => bail!("the account was closed"),
        };
        match got {
            Ok(Some(a)) => return Ok(a),
            Ok(None) => (tries.offline, tries.bad) = (0, 0),
            Err(miss) => tries.missed(miss).await?,
        }
    }
}

fn answer(v: &Value) -> anyhow::Result<Archive> {
    if let Some(e) = v.get("error").and_then(|e| e.as_str()) {
        return match e {
            "CONTINUE_WITHOUT_UPLOAD" => Ok(Archive::Declined),
            "RELINK_REQUESTED" => Ok(Archive::Relink),
            _ => bail!(no(word!("your phone couldn't send it", in "why your older messages didn't come from your phone"))),
        };
    }
    // Not translated: what's missing, for us.
    let cdn = v.get("cdn").and_then(|c| c.as_u64()).context("Signal's answer has no CDN")?;
    // Not translated: what's missing, for us.
    let key = v.get("key").and_then(|k| k.as_str()).context("Signal's answer has no key")?;
    Ok(Archive::Ready(Place { cdn: u32::try_from(cdn)?, key: key.to_string() }))
}

/// As JavaScript's encodeURIComponent (what Signal's apps put in the path).
pub(super) fn encode_component(s: &str) -> String {
    s.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") })
        .collect()
}

/// Download the archive to `to`, going on from what's there already.
/// Whether it did go on from something.
async fn download(net: &Net, ev: &UnboundedSender<BackendEvent>, place: &Place, to: &Path, since: u64) -> anyhow::Result<bool> {
    let path = format!("/attachments/{}", encode_component(&place.key));
    let mut tries = Tries { what: "downloading", ev, since, pause: net.pause, offline: 0, bad: 0 };
    let mut resumed = false;
    loop {
        tries.check()?;
        let have = std::fs::metadata(to).map_or(0, |m| m.len());
        let get = async {
            let mut req = net.cdn.get(Endpoint::cdn(place.cdn, path.clone()), &path).map_err(Miss::Final)?;
            if have > 0 {
                req = req.header(RANGE, format!("bytes={have}-"));
            }
            let mut resp = req.send().await?;
            let range = resp.headers().get(CONTENT_RANGE).and_then(|h| h.to_str().ok()).unwrap_or_default().to_string();
            let mut from = match resp.status().as_u16() {
                206 if range.starts_with(&format!("bytes {have}-")) => have,
                200 => 0,
                // Nothing after what we have: it's all here.
                // Not translated: a header, as it is.
                416 if range == format!("bytes */{have}") => return Ok(true),
                206 | 416 => {
                    let _ = std::fs::remove_file(to);
                    return Err(Miss::Bad(no(word!("Signal's CDN sent another part than we asked for", in "why your older messages didn't come from your phone; the CDN is where Signal keeps files"))));
                }
                404 => return Err(Miss::Final(no(word!("it's no longer on Signal's servers", in "why your older messages didn't come from your phone")).into())),
                s => return Err(Miss::Bad(reason(|| tr!("Signal's CDN said {status}", in "why your older messages didn't come from your phone; the CDN is where Signal keeps files", status = s)))),
            };
            if from > 0 {
                tracing::info!(bytes = from, "history transfer: going on with the download");
            }
            let resumed = from > 0;
            // What's still to come, if it says, and what we have.
            let total = resp.content_length().map(|n| from + n);
            let say = |done| ev.send(BackendEvent::HistoryTransfer { status: TransferStatus::Downloading { done, total } });
            let _ = say(from);
            let mut said = from;
            let disk = |e: io::Error| Miss::Final(reason(|| lang::because(tr!("there was no room for it, or the disk failed", in "why your older messages didn't come from your phone"), &e.to_string())).into());
            let mut open = std::fs::OpenOptions::new();
            open.create(true).append(resumed).write(true).truncate(!resumed);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
            let mut f = open.open(to).map_err(disk)?;
            while let Some(chunk) = resp.chunk().await? {
                from += chunk.len() as u64;
                if from > MAX_ARCHIVE {
                    return Err(Miss::Final(no(word!("it's too big", in "why your older messages didn't come from your phone")).into()));
                }
                f.write_all(&chunk).map_err(disk)?;
                // A few hundred times in all (core shows fewer yet).
                if from - said >= total.map_or(256 << 10, |t| (t / 400).max(64 << 10)) {
                    said = from;
                    let _ = say(from);
                }
            }
            f.sync_all().map_err(disk)?;
            Ok(resumed)
        };
        let got: Result<bool, Miss> = tokio::select! {
            r = get => r,
            // Not translated: it goes on when the account is next open.
            _ = ev.closed() => bail!("the account was closed"),
        };
        match got {
            Ok(r) => return Ok(resumed | r),
            Err(miss) => {
                resumed |= std::fs::metadata(to).is_ok_and(|m| m.len() > 0);
                tries.missed(miss).await?;
            }
        }
    }
}
