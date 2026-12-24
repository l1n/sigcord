//! Telling someone their sign-up is done, by a notification that comes with
//! its page closed too: Web Push (RFC 8030), our server named by a VAPID
//! key (RFC 8292). See docs/design/ios-signup.md, Told when it's ready.
//!
//! The push carries no payload. The page's worker (worker.js) asks this
//! server which it is and has the words itself, so there's no encryption to
//! get wrong and the push services learn only that something came.
//!
//! The address we post to (a subscription's endpoint) comes from whoever
//! has a sign-up's page, so only the browsers' own push services are taken
//! ([`service`]), over https, with no redirects, a short timeout and an
//! answer we don't read. Neither it nor the page's token is ever logged.
//!
//! What's left to send is worked out from the state ([`run`]), so whatever
//! finished a sign-up counts, a restart carries on, and nothing here holds
//! up a sync.

use super::state::Endpoint;
use super::Signup;
use base64::Engine as _;
use reqwest::header::{HeaderValue, AUTHORIZATION, CONTENT_LENGTH, RETRY_AFTER};
use reqwest::Url;
use ring::rand::SystemRandom;
use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{Notify, Semaphore};

/// The VAPID key (PKCS#8), beside state.json. A file of its own: an older
/// guild-admind put back would drop it from state.json, and every
/// subscription with it.
pub const KEY: &str = "vapid.pk8";
/// A real endpoint is 150 to 600 bytes.
const MAX_ENDPOINT: usize = 1024;
/// How long a push service keeps it for a device that's off.
const TTL_SECS: u64 = 7 * super::state::DAY;
/// A signed token's life, and how old one may be used again: Apple takes
/// at most a day, and asks for no more than a new one an hour.
const TOKEN_SECS: u64 = 12 * 3600;
const TOKEN_REUSE: u64 = 6 * 3600;
const TIMEOUT: Duration = Duration::from_secs(10);
/// Before each try after the first; then it's given up.
const WAITS: &[Duration] = &[Duration::from_secs(15), Duration::from_secs(60), Duration::from_secs(300), Duration::from_secs(1800), Duration::from_secs(7200)];
/// A push service's own "not before" is heeded up to this.
const MAX_RETRY_AFTER: u64 = 3600;
/// Sent at once, at most.
const AT_ONCE: usize = 4;

/// The browsers' push services: a host, or (with a leading dot) any host
/// under it. Safari's is *.push.apple.com, as Apple's docs say to allow;
/// Chrome's (and most browsers' made from it) Google's, Firefox's
/// Mozilla's, Edge's Microsoft's.
const SERVICES: &[(&str, &str)] =
    &[(".push.apple.com", "Apple"), ("fcm.googleapis.com", "Google"), (".push.services.mozilla.com", "Mozilla"), (".notify.windows.com", "Microsoft")];

/// An endpoint we'd post to, and whose it is; None for any other address.
/// Judged by the parsed URL, which is also what's kept and posted to, so
/// there's no second reading of it to disagree.
pub fn service(endpoint: &str) -> Option<(Url, &'static str)> {
    if endpoint.len() > MAX_ENDPOINT || !endpoint.bytes().all(|b| b.is_ascii_graphic()) {
        return None;
    }
    let u = Url::parse(endpoint).ok()?;
    let plain = u.scheme() == "https" && u.port().is_none() && u.username().is_empty() && u.password().is_none() && u.fragment().is_none();
    if !plain || u.path().len() < 2 {
        return None;
    }
    let host = u.host_str()?;
    let whose = SERVICES.iter().find(|(h, _)| if h.starts_with('.') { host.ends_with(h) } else { host == *h })?.1;
    Some((u, whose))
}

fn b64(b: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b)
}

/// The key that names this server to the push services: made once, kept.
/// Each subscription is tied to it, so a new one would silence them all.
pub struct Vapid {
    key: EcdsaKeyPair,
    rng: SystemRandom,
}

impl Vapid {
    /// `<dir>/vapid.pk8`, made (mode 600) if it isn't there. One that
    /// doesn't read is left alone. Errors never quote it.
    pub fn open(dir: &Path) -> Result<Vapid, String> {
        let path = dir.join(KEY);
        let rng = SystemRandom::new();
        let der = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let der = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).map_err(|_| "couldn't make a key")?.as_ref().to_vec();
                write_private(&path, &der).map_err(|e| format!("{KEY}: {e}"))?;
                der
            }
            Err(e) => return Err(format!("{KEY}: {e}")),
        };
        let key = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &der, &rng).map_err(|_| format!("{KEY} isn't a P-256 key (move it away for a new one; those waiting then won't be told)"))?;
        Ok(Vapid { key, rng })
    }

    /// The public half, as the page subscribes with it.
    pub fn public(&self) -> String {
        b64(self.key.public_key().as_ref())
    }

    /// A token for one push service (`aud`, its origin), from `sub`.
    pub fn token(&self, aud: &str, sub: &str, now: u64) -> Result<String, String> {
        let claims = json!({"aud": aud, "exp": now + TOKEN_SECS, "sub": sub});
        let msg = format!("{}.{}", b64(br#"{"typ":"JWT","alg":"ES256"}"#), b64(claims.to_string().as_bytes()));
        let sig = self.key.sign(&self.rng, msg.as_bytes()).map_err(|_| "couldn't sign the token")?;
        Ok(format!("{msg}.{}", b64(sig.as_ref())))
    }
}

/// Whole or not at all, and never readable by anyone else.
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    std::fs::rename(&tmp, path)
}

/// What a push service said to one push.
#[derive(Debug, PartialEq)]
pub enum Sent {
    Taken,
    /// 404 or 410: that subscription is over.
    Gone,
    /// Worth another try: why, and how long it asked for at least.
    Again(String, Duration),
}

pub struct Pusher {
    vapid: Vapid,
    /// Who we are, for the push services: our site's origin. Not the
    /// sign-up page's address, which only those given it should have.
    sub: String,
    waits: Vec<Duration>,
    timeout: Duration,
    /// Tests only: plain http to 127.0.0.1, a stand-in push service.
    local_http: bool,
    tokens: Mutex<HashMap<String, (u64, String)>>,
    /// Being told now, so a second wake doesn't tell them twice.
    busy: Mutex<HashSet<(u64, Endpoint)>>,
    wake: Notify,
    slots: Semaphore,
}

impl Pusher {
    pub fn open(dir: &Path, public_url: &str) -> Result<Pusher, String> {
        let sub = Url::parse(public_url).map_err(|e| e.to_string())?.origin().ascii_serialization();
        Ok(Pusher {
            vapid: Vapid::open(dir)?,
            sub,
            waits: WAITS.to_vec(),
            timeout: TIMEOUT,
            local_http: false,
            tokens: Mutex::default(),
            busy: Mutex::default(),
            wake: Notify::new(),
            slots: Semaphore::new(AT_ONCE),
        })
    }

    /// For tests: a stand-in push service on 127.0.0.1 over plain http is
    /// let through (nothing else is), with these waits and timeout.
    #[cfg(test)]
    pub fn for_tests(mut self, waits: &[Duration], timeout: Duration) -> Self {
        (self.waits, self.timeout, self.local_http) = (waits.to_vec(), timeout, true);
        self
    }

    pub fn public(&self) -> String {
        self.vapid.public()
    }

    /// The endpoint as it's kept, and whose it is; None if we wouldn't
    /// post to it.
    pub fn check(&self, endpoint: &str) -> Option<(Url, &'static str)> {
        if self.local_http && endpoint.starts_with("http://127.0.0.1:") {
            return Some((Url::parse(endpoint).ok()?, "the stand-in"));
        }
        service(endpoint)
    }

    /// Something may have finished: look again who's to be told.
    pub fn wake(&self) {
        self.wake.notify_one();
    }

    fn token(&self, aud: &str, now: u64) -> Result<String, String> {
        let mut kept = self.tokens.lock().unwrap_or_else(|p| p.into_inner());
        if let Some((_, t)) = kept.get(aud).filter(|(at, _)| (*at..at + TOKEN_REUSE).contains(&now)) {
            return Ok(t.clone());
        }
        let t = self.vapid.token(aud, &self.sub, now)?;
        kept.insert(aud.to_string(), (now, t.clone()));
        Ok(t)
    }

    /// One push to one device, tried once.
    pub async fn send(&self, to: &Endpoint, now: u64) -> Sent {
        // Checked again: the state file could have been edited.
        let Some((url, _)) = self.check(&to.0) else { return Sent::Gone };
        match self.post(url, now).await {
            Ok(sent) => sent,
            Err(why) => Sent::Again(why, Duration::ZERO),
        }
    }

    async fn post(&self, url: Url, now: u64) -> Result<Sent, String> {
        let token = self.token(&url.origin().ascii_serialization(), now)?;
        let mut auth = HeaderValue::from_str(&format!("vapid t={token}, k={}", self.vapid.public())).map_err(|e| e.to_string())?;
        auth.set_sensitive(true);
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .https_only(!self.local_http)
            .no_proxy()
            .timeout(self.timeout)
            .connect_timeout(self.timeout)
            .build()
            .map_err(|e| e.to_string())?;
        // Topic: a second try of a push that did arrive replaces it, if the
        // device hasn't had it yet. (12 characters: Apple wants base64url.)
        let resp = http
            .post(url)
            .header("TTL", TTL_SECS)
            .header("Urgency", "high")
            .header("Topic", "signup-state")
            .header(CONTENT_LENGTH, 0)
            .header(AUTHORIZATION, auth)
            .send()
            .await
            // reqwest's errors quote the URL: not for the log.
            .map_err(|e| if e.is_timeout() { "it took too long".to_string() } else { e.without_url().to_string() })?;
        let status = resp.status();
        let after = resp.headers().get(RETRY_AFTER).and_then(|v| v.to_str().ok()).and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(0);
        Ok(match status.as_u16() {
            _ if status.is_success() => Sent::Taken,
            404 | 410 => Sent::Gone,
            code => Sent::Again(format!("HTTP {code}"), Duration::from_secs(after.min(MAX_RETRY_AFTER))),
        })
    }
}

/// Tells whoever is to be told, now and each time [`Pusher::wake`] says to
/// look again, until the process ends. Each has a task of its own, so a
/// push service that hangs holds up nobody else.
pub async fn run(s: Arc<Signup>) {
    let Some(p) = &s.push else { return };
    loop {
        for (id, to) in s.read(|st| st.to_tell()) {
            if p.busy.lock().unwrap_or_else(|e| e.into_inner()).insert((id, to.clone())) {
                tokio::spawn(tell(s.clone(), id, to));
            }
        }
        p.wake.notified().await;
    }
}

/// One device: tried until its push service takes it, says it's gone, or
/// the tries run out; forgotten either way.
async fn tell(s: Arc<Signup>, id: u64, to: Endpoint) {
    let Some(p) = &s.push else { return };
    let whose = p.check(&to.0).map_or("an unknown service", |(_, w)| w);
    let mut tries = 0;
    loop {
        let sent = {
            let _slot = p.slots.acquire().await;
            p.send(&to, s.now()).await
        };
        tries += 1;
        match sent {
            Sent::Taken => tracing::info!("signup: sign-up {id}: told through {whose}"),
            Sent::Gone => tracing::info!("signup: sign-up {id}: not told: {whose} says that subscription is over"),
            Sent::Again(why, at_least) => match p.waits.get(tries - 1) {
                Some(wait) => {
                    tracing::warn!("signup: sign-up {id}: not told yet: {whose}: {why}; trying again");
                    tokio::time::sleep((*wait).max(at_least)).await;
                    continue;
                }
                None => tracing::warn!("signup: sign-up {id}: not told: {whose}: {why}; given up after {tries} tries"),
            },
        }
        break;
    }
    s.with(|st| st.told(id, &to));
    p.busy.lock().unwrap_or_else(|e| e.into_inner()).remove(&(id, to));
}
