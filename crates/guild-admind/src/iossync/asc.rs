//! App Store Connect's API, the two calls sign-ups need: the team's iOS
//! devices (`GET /v1/devices`) and registering one (`POST /v1/devices`).
//! Each request carries a fresh ES256 token made from the team key
//! (Apple's "Generating Tokens for API Requests": kid, iss, aud
//! appstoreconnect-v1, at most 20 minutes). The key is a team key with the
//! Admin role (docs/release/ios-signup.md); its file never leaves this Mac
//! and nothing here prints it.

use base64::Engine as _;
use ring::rand::SystemRandom;
use ring::signature::{EcdsaKeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::time::Duration;

pub const API: &str = "https://api.appstoreconnect.apple.com";
/// Each token's life; Apple refuses more than 20 minutes.
const TOKEN_SECS: u64 = 600;
const PAGES: usize = 20;

/// The team's iOS devices: every UDID, and how many count toward the
/// iPhone limit (disabled ones too: they keep their place until the
/// membership year renews).
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Devices {
    pub udids: BTreeSet<String>,
    pub iphones: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Registered {
    New,
    /// Apple says the team has it already.
    AlreadyThere,
}

#[derive(Debug, Clone, PartialEq)]
pub enum AppleError {
    /// This device was refused (a bad UDID, say): the others may go on.
    Refused(String),
    /// The key was refused (401, 403): nothing will work until it's fixed.
    Key(String),
    /// Apple or the network is down or busy: try again later.
    Down(String),
}

impl std::fmt::Display for AppleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AppleError::Refused(e) => write!(f, "refused: {e}"),
            AppleError::Key(e) => write!(f, "the key was refused: {e}"),
            AppleError::Down(e) => write!(f, "not reachable: {e}"),
        }
    }
}

/// Counts toward the iPhone limit: anything iOS that isn't another
/// family's (an unknown class counts, to be safe).
fn counts_as_iphone(class: Option<&str>) -> bool {
    !matches!(class, Some("IPAD" | "APPLE_WATCH" | "APPLE_TV" | "MAC" | "APPLE_VISION_PRO"))
}

pub struct Asc {
    base: String,
    key: EcdsaKeyPair,
    key_id: String,
    issuer: String,
    http: reqwest::Client,
    rng: SystemRandom,
}

fn b64(b: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b)
}

/// A .p8 file's PKCS#8 DER (PEM, "PRIVATE KEY").
pub fn pkcs8_from_pem(pem: &str) -> Option<Vec<u8>> {
    let body = pem.split("-----BEGIN PRIVATE KEY-----").nth(1)?.split("-----END PRIVATE KEY-----").next()?;
    let b: String = body.chars().filter(|c| !c.is_whitespace()).collect();
    base64::engine::general_purpose::STANDARD.decode(b).ok()
}

/// Only Apple, or (for tests) a server on this Mac.
pub fn base_ok(base: &str) -> bool {
    base == API || base.starts_with("http://127.0.0.1:")
}

impl Asc {
    /// From the key file's text and its ids. Errors never quote the key.
    pub fn new(base: &str, pem: &str, key_id: &str, issuer: &str) -> Result<Asc, String> {
        if !base_ok(base) {
            return Err(format!("not Apple's API: {base}"));
        }
        if key_id.len() != 10 || !key_id.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()) {
            return Err("SG_IOS_ASC_KEY_ID isn't a key id (10 capital letters and digits)".into());
        }
        if uuid::Uuid::parse_str(issuer).is_err() {
            return Err("SG_IOS_ASC_ISSUER isn't an issuer id (a UUID)".into());
        }
        let der = pkcs8_from_pem(pem).ok_or("SG_IOS_ASC_KEY isn't a .p8 key file (PEM, PRIVATE KEY)")?;
        let rng = SystemRandom::new();
        let key = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &der, &rng)
            .map_err(|_| "SG_IOS_ASC_KEY isn't an App Store Connect key (P-256, PKCS#8)".to_string())?;
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(60))
            .connect_timeout(Duration::from_secs(20))
            .user_agent("sigcord-ios-sync")
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Asc { base: base.to_string(), key, key_id: key_id.into(), issuer: issuer.into(), http, rng })
    }

    /// A token good for TOKEN_SECS from `now`.
    pub fn token(&self, now: u64) -> Result<String, String> {
        let head = json!({"alg": "ES256", "kid": self.key_id, "typ": "JWT"});
        let claims = json!({"iss": self.issuer, "iat": now, "exp": now + TOKEN_SECS, "aud": "appstoreconnect-v1"});
        let msg = format!("{}.{}", b64(head.to_string().as_bytes()), b64(claims.to_string().as_bytes()));
        let sig = self.key.sign(&self.rng, msg.as_bytes()).map_err(|_| "couldn't sign the token".to_string())?;
        Ok(format!("{msg}.{}", b64(sig.as_ref())))
    }

    /// Apple's error for a response: its errors' codes and details.
    async fn error(resp: reqwest::Response) -> String {
        let status = resp.status().as_u16();
        let body: Value = resp.bytes().await.ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
        let errs: Vec<String> = body
            .get("errors")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .map(|e| format!("{}: {}", e.get("code").and_then(Value::as_str).unwrap_or("?"), e.get("detail").and_then(Value::as_str).unwrap_or("")))
                    .collect()
            })
            .unwrap_or_default();
        let text = if errs.is_empty() { format!("HTTP {status}") } else { format!("HTTP {status}, {}", errs.join("; ")) };
        text.chars().filter(|c| !c.is_control()).take(400).collect()
    }

    fn sort(status: u16, text: String) -> AppleError {
        match status {
            401 | 403 => AppleError::Key(text),
            429 | 500..=599 => AppleError::Down(text),
            _ => AppleError::Refused(text),
        }
    }

    pub async fn devices(&self, now: u64) -> Result<Devices, AppleError> {
        let mut out = Devices::default();
        let mut url = format!("{}/v1/devices?filter[platform]=IOS&limit=200&fields[devices]=udid,deviceClass,status", self.base);
        for _ in 0..PAGES {
            let token = self.token(now).map_err(AppleError::Down)?;
            let resp = self.http.get(&url).bearer_auth(token).send().await.map_err(|e| AppleError::Down(e.without_url().to_string()))?;
            let status = resp.status().as_u16();
            if status != 200 {
                return Err(Self::sort(status, Self::error(resp).await));
            }
            let b = resp.bytes().await.map_err(|e| AppleError::Down(e.without_url().to_string()))?;
            let v: Value = serde_json::from_slice(&b).map_err(|e| AppleError::Down(format!("an answer that isn't JSON: {e}")))?;
            for d in v.get("data").and_then(Value::as_array).into_iter().flatten() {
                let a = d.get("attributes").unwrap_or(&Value::Null);
                if let Some(u) = a.get("udid").and_then(Value::as_str) {
                    out.udids.insert(u.trim().to_ascii_uppercase());
                    if counts_as_iphone(a.get("deviceClass").and_then(Value::as_str)) {
                        out.iphones += 1;
                    }
                }
            }
            match v.pointer("/links/next").and_then(Value::as_str) {
                Some(next) if next.starts_with(&format!("{}/", self.base)) => url = next.to_string(),
                Some(_) => return Err(AppleError::Down("a next page somewhere else".into())),
                None => return Ok(out),
            }
        }
        Err(AppleError::Down(format!("more than {PAGES} pages of devices")))
    }

    /// Registers one iPhone; its UDID never appears in what comes back.
    pub async fn register(&self, udid: &str, name: &str, now: u64) -> Result<Registered, AppleError> {
        let body = json!({"data": {"type": "devices", "attributes": {"name": name, "platform": "IOS", "udid": udid}}});
        let token = self.token(now).map_err(AppleError::Down)?;
        let resp = self
            .http
            .post(format!("{}/v1/devices", self.base))
            .bearer_auth(token)
            .header("Content-Type", "application/json")
            .body(body.to_string())
            .send()
            .await
            .map_err(|e| AppleError::Down(e.without_url().to_string()))?;
        let status = resp.status().as_u16();
        if status == 201 {
            return Ok(Registered::New);
        }
        let text = mask(&Self::error(resp).await, udid);
        if status == 409 && text.to_ascii_lowercase().contains("already exists") {
            return Ok(Registered::AlreadyThere);
        }
        Err(Self::sort(status, text))
    }
}

/// `text` with `udid` (any case) shortened.
pub fn mask(text: &str, udid: &str) -> String {
    if udid.is_empty() {
        return text.to_string();
    }
    let short = crate::devbot::signup::profile::short_udid(udid);
    let lower = text.to_ascii_lowercase();
    let needle = udid.to_ascii_lowercase();
    let mut out = String::new();
    let mut at = 0;
    while let Some(i) = lower[at..].find(&needle) {
        out.push_str(&text[at..at + i]);
        out.push_str(&short);
        at += i + needle.len();
    }
    out.push_str(&text[at..]);
    out
}
