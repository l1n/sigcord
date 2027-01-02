//! Signal's servers, as far as an attachment goes: the chat server gives an
//! upload form, and the file goes to the file server it names, in Google's
//! resumable upload (2) or tus (3). As libsignal-service does it
//! (`push_service/cdn.rs`), but for two things: the form comes over the
//! plain web API, where that one asks on its websocket, and an upload that
//! breaks off goes on from where it was.

use super::login::Login;
use bytes::Bytes;
use reqwest::header::{HeaderMap, CONTENT_RANGE, CONTENT_TYPE, LOCATION, RANGE, RETRY_AFTER};
use reqwest::{Method, RequestBuilder, Response, StatusCode, Url};
use serde::Deserialize;
use std::collections::HashMap;
use std::fmt;
use std::time::Duration;

/// Signal's servers' certificates are signed by its own authority, and no
/// other's will do (libsignal-service's copies).
const AUTHORITIES: [&str; 3] = [
    include_str!("../../../../third_party/presage/libsignal-service/certs/signal-root-ca-2022-01-26.pem"),
    include_str!("../../../../third_party/presage/libsignal-service/certs/signal-root-ca-2026-06-16.pem"),
    include_str!("../../../../third_party/presage/libsignal-service/certs/signal-root-ca-2026-12-04.pem"),
];
/// An answer without a file in it.
const ANSWER: Duration = Duration::from_secs(30);
/// A file takes this long, and its bytes at `SLOWEST` besides.
const FILE: Duration = Duration::from_secs(60);
const SLOWEST: u64 = 50_000;
/// An upload that breaks off is taken up again this many times before it
/// starts over with a new form.
const RESUMES: usize = 4;

/// Where Signal is (or a stand-in, in tests).
#[derive(Clone, Debug)]
pub struct Servers {
    pub chat: String,
    pub cdn2: String,
    pub cdn3: String,
}

impl Servers {
    /// Signal's own (libsignal-service's configuration.rs).
    pub fn signal() -> Servers {
        Servers { chat: "https://chat.signal.org".into(), cdn2: "https://cdn2.signal.org".into(), cdn3: "https://cdn3.signal.org".into() }
    }
}

/// Why a file didn't go. Its words name no file, key or address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// More than Signal takes.
    TooBig,
    /// It isn't the file it should be.
    OtherFile,
    /// Signal says not to ask again for so long.
    Wait(Duration),
    /// Might go another time: no network, or a server's own trouble.
    Later(String),
    /// Trying again won't help.
    Refused(String),
}

impl fmt::Display for Trouble {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Trouble::TooBig => write!(f, "it's bigger than Signal takes"),
            Trouble::OtherFile => write!(f, "it isn't the file that was sent"),
            Trouble::Wait(d) => write!(f, "Signal says to wait {} s", d.as_secs()),
            Trouble::Later(why) | Trouble::Refused(why) => f.write_str(why),
        }
    }
}

/// Where and how a file may go up, once. No `Debug`: whoever has it can
/// upload as us.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Form {
    pub cdn: u32,
    /// The file's name on the file server, which the pointer gives.
    pub key: String,
    headers: HashMap<String, String>,
    signed_upload_location: String,
}

pub struct Web {
    http: reqwest::Client,
    at: Servers,
}

/// What went wrong asking: never reqwest's words, which have the address.
fn broke(what: &str, e: reqwest::Error) -> Trouble {
    Trouble::Later(format!("{what}: {}", if e.is_timeout() { "no answer in time" } else if e.is_connect() { "no connection" } else { "the connection broke" }))
}

/// A server's refusal. Most are worth another try: a form can have run out,
/// a login changed.
fn refused(what: &str, r: &Response) -> Trouble {
    let status = r.status();
    if status == StatusCode::PAYLOAD_TOO_LARGE {
        return Trouble::TooBig;
    }
    // In seconds (Signal-Server's RateLimitExceededExceptionMapper).
    let wait = r.headers().get(RETRY_AFTER).and_then(|v| v.to_str().ok()?.trim().parse::<u64>().ok());
    match wait {
        Some(s) if status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error() => Trouble::Wait(Duration::from_secs(s)),
        _ if status == StatusCode::BAD_REQUEST => Trouble::Refused(format!("{what}: HTTP 400")),
        _ => Trouble::Later(format!("{what}: HTTP {}", status.as_u16())),
    }
}

fn header<T: std::str::FromStr>(h: &HeaderMap, name: impl reqwest::header::AsHeaderName) -> Option<T> {
    h.get(name)?.to_str().ok()?.trim().parse().ok()
}

fn time_for(len: u64) -> Duration {
    FILE + Duration::from_secs(len / SLOWEST)
}

/// A client that trusts only `authorities` (PEM).
fn trusting(authorities: &[&str]) -> Result<reqwest::Client, String> {
    let authorities = authorities.iter().map(|pem| reqwest::Certificate::from_pem(pem.as_bytes())).collect::<Result<Vec<_>, _>>();
    reqwest::Client::builder()
        .tls_certs_only(authorities.map_err(|e| e.to_string())?)
        .connect_timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("signal-guilds-admind/", env!("CARGO_PKG_VERSION")))
        .http1_only()
        .build()
        .map_err(|e| e.to_string())
}

impl Web {
    pub fn new(at: Servers) -> Result<Web, String> {
        Ok(Web { http: trusting(&AUTHORITIES)?, at })
    }

    /// The upload form for a file `len` bytes long, encrypted.
    pub async fn form(&self, login: &Login, len: u64) -> Result<Form, Trouble> {
        const WHAT: &str = "asking to upload";
        let url = format!("{}/v4/attachments/form/upload?uploadLength={len}", self.at.chat);
        let r = self.http.get(url).basic_auth(&login.user, Some(&login.password)).timeout(ANSWER).send().await.map_err(|e| broke(WHAT, e))?;
        if !r.status().is_success() {
            return Err(refused(WHAT, &r));
        }
        let form = r.bytes().await.map_err(|e| broke(WHAT, e))?;
        serde_json::from_slice(&form).map_err(|_| Trouble::Refused(format!("{WHAT}: an answer we don't know")))
    }

    /// Upload the encrypted file where `form` says.
    pub async fn put(&self, form: &Form, file: &Bytes) -> Result<(), Trouble> {
        let to = self.begin(form).await?;
        let (mut from, mut left) = (0, RESUMES);
        loop {
            match self.send(form, &to, file, from).await {
                Ok(()) => return Ok(()),
                Err(Trouble::Later(_)) if left > 0 => left -= 1,
                Err(t) => return Err(t),
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
            // What got there already isn't sent again.
            from = self.arrived(form, &to, file.len() as u64).await?;
            if from == file.len() as u64 {
                return Ok(());
            }
        }
    }

    fn with(&self, form: &Form, mut r: RequestBuilder) -> RequestBuilder {
        for (k, v) in &form.headers {
            r = r.header(k, v);
        }
        r
    }

    /// Open the upload; its address on the file server.
    async fn begin(&self, form: &Form) -> Result<Url, Trouble> {
        const WHAT: &str = "opening the upload";
        let r = self.with(form, self.http.post(&form.signed_upload_location)).header("Content-Length", "0").timeout(ANSWER);
        let (r, host) = match form.cdn {
            2 => (r.header(CONTENT_TYPE, "application/octet-stream"), &self.at.cdn2),
            3 => (r.header("Upload-Defer-Length", "1").header("Tus-Resumable", "1.0.0"), &self.at.cdn3),
            n => return Err(Trouble::Refused(format!("{WHAT}: Signal has a file server we don't know ({n})"))),
        };
        let r = r.send().await.map_err(|e| broke(WHAT, e))?;
        if !r.status().is_success() {
            return Err(refused(WHAT, &r));
        }
        // The file server as we know it, whatever name it goes by itself
        // (libsignal-service's `Endpoint::cdn_url`).
        let place = || {
            let to: String = header(r.headers(), LOCATION)?;
            let to = Url::parse(host).ok()?.join(&to).ok()?;
            let query = to.query().map(|q| format!("?{q}")).unwrap_or_default();
            Url::parse(&format!("{host}{}{query}", to.path())).ok()
        };
        place().ok_or_else(|| Trouble::Later(format!("{WHAT}: no address for it")))
    }

    /// Send the file from byte `from` on.
    async fn send(&self, form: &Form, to: &Url, file: &Bytes, from: u64) -> Result<(), Trouble> {
        const WHAT: &str = "uploading";
        let (len, rest) = (file.len() as u64, file.slice(from as usize..));
        let r = match form.cdn {
            2 => {
                let r = self.http.put(to.clone());
                if from == 0 { r } else { r.header(CONTENT_RANGE, format!("bytes {from}-{}/{len}", len - 1)) }
            }
            _ => self
                .with(form, self.http.patch(to.clone()))
                .header("Tus-Resumable", "1.0.0")
                .header("Upload-Offset", from)
                .header("Upload-Length", len)
                .header(CONTENT_TYPE, "application/offset+octet-stream"),
        };
        let r = r.timeout(time_for(rest.len() as u64)).body(rest).send().await.map_err(|e| broke(WHAT, e))?;
        // tus says how much it has: part of it isn't the file.
        let short = form.cdn == 3 && header::<u64>(r.headers(), "upload-offset").is_some_and(|n| n != len);
        match r.status().is_success() {
            true if short => Err(Trouble::Later(format!("{WHAT}: it stopped early"))),
            true => Ok(()),
            // Google's "go on": part of it arrived.
            false if r.status() == StatusCode::PERMANENT_REDIRECT => Err(Trouble::Later(format!("{WHAT}: it stopped early"))),
            false => Err(refused(WHAT, &r)),
        }
    }

    /// How much of the file the file server has.
    async fn arrived(&self, form: &Form, to: &Url, len: u64) -> Result<u64, Trouble> {
        const WHAT: &str = "going on with the upload";
        let r = match form.cdn {
            2 => self.http.request(Method::PUT, to.clone()).header(CONTENT_RANGE, format!("bytes */{len}")).header("Content-Length", "0"),
            _ => self.with(form, self.http.head(to.clone())).header("Tus-Resumable", "1.0.0"),
        };
        let r = r.timeout(ANSWER).send().await.map_err(|e| broke(WHAT, e))?;
        let has = match (form.cdn, r.status()) {
            (2, s) if s.is_success() => Some(len),
            (2, StatusCode::PERMANENT_REDIRECT) => match r.headers().get(RANGE) {
                // "bytes=0-41": it has 42.
                Some(v) => v.to_str().ok().and_then(|v| v.rsplit('-').next()?.parse::<u64>().ok()).map(|last| last + 1),
                None => Some(0),
            },
            (3, s) if s.is_success() => header(r.headers(), "upload-offset"),
            _ => return Err(refused(WHAT, &r)),
        };
        has.filter(|n| *n <= len).ok_or_else(|| Trouble::Later(format!("{WHAT}: it doesn't say how far it is")))
    }

    /// A file off the file server, still encrypted; `size` is what it
    /// should be at most. It takes no login.
    pub async fn get(&self, cdn: u32, key: &str, size: u64) -> Result<Vec<u8>, Trouble> {
        const WHAT: &str = "downloading";
        let host = match cdn {
            2 => &self.at.cdn2,
            3 => &self.at.cdn3,
            _ => return Err(Trouble::Refused(format!("{WHAT}: a file server we don't know"))),
        };
        let mut r = self.http.get(format!("{host}/attachments/{key}")).timeout(time_for(size)).send().await.map_err(|e| broke(WHAT, e))?;
        if !r.status().is_success() {
            return Err(refused(WHAT, &r));
        }
        let mut out = Vec::with_capacity(size.min(super::seal::MAX_SEALED) as usize);
        while let Some(piece) = r.chunk().await.map_err(|e| broke(WHAT, e))? {
            if out.len() + piece.len() > size as usize {
                return Err(Trouble::Refused(format!("{WHAT}: it's bigger than it should be")));
            }
            out.extend_from_slice(&piece);
        }
        Ok(out)
    }
}

#[cfg(test)]
#[path = "../../../guild-calls/tests/tls/picks_chain.rs"]
mod picks_chain;

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::pki_types::{pem::PemObject, CertificateDer};

    /// Each can be read: one that can't is no trust at all.
    #[test]
    fn signal_roots_can_all_be_read() {
        let mut store = rustls::RootCertStore::empty();
        for pem in AUTHORITIES {
            store.add(CertificateDer::from_pem_slice(pem.as_bytes()).unwrap()).unwrap();
        }
        assert_eq!(store.len(), 3);
        Web::new(Servers::signal()).unwrap();
    }

    /// We offer ML-DSA, so that root must be in the list (picks_chain.rs).
    #[tokio::test]
    async fn an_ml_dsa_chain_is_taken_if_its_root_is_listed() {
        let server = picks_chain::Server::start("127.0.0.1");
        let url = format!("https://{}/", server.addr);
        let r = trusting(&[&server.old_root, &server.new_root]).unwrap().get(&url).send().await.unwrap();
        assert_eq!((r.status(), server.gave_new()), (StatusCode::NO_CONTENT, true));
        assert!(server.heard().unwrap().starts_with("GET / "));

        let e = trusting(&[&server.old_root]).unwrap().get(&url).send().await.unwrap_err();
        assert!(server.gave_new() && format!("{e:?}").contains("InvalidCertificate"), "{e:?}");
        assert_eq!(server.heard(), None);
    }
}
