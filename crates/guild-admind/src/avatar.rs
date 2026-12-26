//! A webhook post's `avatar_url` (Discord's per-post picture): fetched by
//! this host itself, warily, and sent to the server as the post's name's
//! persona, as the bridge sends Discord authors' pictures (see DESIGN.md,
//! Bridges). Members' apps never see the link, so it can't track them.
//!
//! The URL comes from whoever holds the webhook's token, so the fetch is
//! made safe for us: https only; the host's addresses vetted and the one
//! we vetted connected to (no second DNS answer slips in a private one);
//! no redirects; 5 s for all of it; PNG, JPEG, GIF or WebP by both content
//! type and magic bytes; at most 1 MB, read no further. A fetch that fails
//! only costs the post its picture.

use guild_core::client::Client;
use guild_core::ids::ServerId;
use guild_core::webhook::WebhookPayload;
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// A persona's picture's limit (the apps drop bigger ones).
pub const MAX_BYTES: usize = guild_core::engine::bridge::MAX_PERSONA_BYTES as usize;
/// The whole fetch, address lookup to last byte.
const TIMEOUT: Duration = Duration::from_secs(5);
/// A URL that failed isn't tried again for this long (each try may cost a
/// post up to the timeout).
const RETRY_AFTER: Duration = Duration::from_secs(10 * 60);
/// Longer URLs are refused unread.
const MAX_URL: usize = 2048;
/// Remembered (name, URL) pairs and failed URLs, at most.
const MAX_REMEMBERED: usize = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Png,
    Jpeg,
    Gif,
    Webp,
}

impl Kind {
    fn from_mime(m: &str) -> Option<Kind> {
        match m.split(';').next().unwrap_or("").trim().to_ascii_lowercase().as_str() {
            "image/png" => Some(Kind::Png),
            "image/jpeg" | "image/jpg" => Some(Kind::Jpeg),
            "image/gif" => Some(Kind::Gif),
            "image/webp" => Some(Kind::Webp),
            _ => None,
        }
    }

    /// What the bytes are, by their first few.
    pub fn sniff(b: &[u8]) -> Option<Kind> {
        if b.starts_with(b"\x89PNG\r\n\x1a\n") {
            Some(Kind::Png)
        } else if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
            Some(Kind::Jpeg)
        } else if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
            Some(Kind::Gif)
        } else if b.len() >= 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" {
            Some(Kind::Webp)
        } else {
            None
        }
    }

    /// The file's extension, which tells the backend its content type.
    fn ext(self) -> &'static str {
        match self {
            Kind::Png => "png",
            Kind::Jpeg => "jpg",
            Kind::Gif => "gif",
            Kind::Webp => "webp",
        }
    }
}

#[derive(Debug)]
pub struct Picture {
    pub bytes: Vec<u8>,
    pub kind: Kind,
}

/// Why a picture wasn't taken.
#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    BadUrl,
    NotHttps,
    /// The host is, or resolves to, an address that isn't public.
    Private(IpAddr),
    Lookup,
    Redirect(u16),
    Status(u16),
    NotImage,
    TooBig,
    Slow,
    Failed(String),
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refused::BadUrl => write!(f, "not a usable URL"),
            Refused::NotHttps => write!(f, "https only"),
            Refused::Private(ip) => write!(f, "{ip} isn't a public address"),
            Refused::Lookup => write!(f, "the host didn't resolve"),
            Refused::Redirect(s) => write!(f, "redirected ({s}); redirects aren't followed"),
            Refused::Status(s) => write!(f, "HTTP {s}"),
            Refused::NotImage => write!(f, "not a PNG, JPEG, GIF or WebP"),
            Refused::TooBig => write!(f, "over {MAX_BYTES} bytes"),
            Refused::Slow => write!(f, "took over {}s", TIMEOUT.as_secs()),
            Refused::Failed(e) => write!(f, "{e}"),
        }
    }
}

/// Whether we may connect to `ip` for a picture: a public unicast
/// address. Loopback, private, link-local, CGNAT, unspecified, multicast,
/// broadcast, documentation, benchmarking and reserved ranges are not, nor
/// IPv6 ranges that reach them (IPv4-mapped, NAT64, 6to4) or can't be
/// vetted (Teredo).
pub fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => public_v4(v4),
        IpAddr::V6(v6) => public_v6(v6),
    }
}

fn public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(a == 0 // "this network", unspecified
        || a == 10
        || a == 127
        || (a == 100 && (64..128).contains(&b)) // CGNAT
        || (a == 169 && b == 254) // link-local
        || (a == 172 && (16..32).contains(&b))
        || (a == 192 && b == 168)
        || (a == 192 && b == 0 && c == 0) // IETF protocol assignments
        || (a == 192 && b == 0 && c == 2) // documentation
        || (a == 198 && b == 51 && c == 100)
        || (a == 203 && b == 0 && c == 113)
        || (a == 198 && (18..20).contains(&b)) // benchmarking
        || a >= 224) // multicast, reserved, broadcast
}

fn public_v6(ip: Ipv6Addr) -> bool {
    let s = ip.segments();
    if let Some(v4) = ip.to_ipv4_mapped() {
        return public_v4(v4);
    }
    let embedded = |hi: u16, lo: u16| Ipv4Addr::new((hi >> 8) as u8, hi as u8, (lo >> 8) as u8, lo as u8);
    if s[0] == 0x0064 && s[1] == 0xff9b {
        return public_v4(embedded(s[6], s[7])); // NAT64
    }
    if s[0] == 0x2002 {
        return public_v4(embedded(s[1], s[2])); // 6to4
    }
    !(ip.is_unspecified()
        || ip.is_loopback()
        || s[0..6] == [0; 6] // IPv4-compatible (deprecated) and the rest of ::/96
        || (s[0] & 0xfe00) == 0xfc00 // unique local
        || (s[0] & 0xffc0) == 0xfe80 // link-local
        || (s[0] & 0xffc0) == 0xfec0 // site-local (deprecated)
        || (s[0] & 0xff00) == 0xff00 // multicast
        || (s[0] == 0x2001 && s[1] == 0x0db8) // documentation
        || (s[0] == 0x2001 && s[1] == 0x0000)) // Teredo
}

/// Fetches pictures under the rules above.
pub struct Fetcher {
    timeout: Duration,
    /// Tests only: plain http to 127.0.0.1 (a local test server).
    local_http: bool,
}

impl Default for Fetcher {
    fn default() -> Self {
        Fetcher { timeout: TIMEOUT, local_http: false }
    }
}

impl Fetcher {
    /// For tests: plain http to 127.0.0.1 is let through (nothing else
    /// is), and the timeout is short. Never in a release build.
    #[cfg(test)]
    pub fn for_tests(timeout: Duration) -> Self {
        Fetcher { timeout, local_http: true }
    }

    pub async fn fetch(&self, url: &str) -> Result<Picture, Refused> {
        match tokio::time::timeout(self.timeout, self.fetch_inner(url)).await {
            Ok(r) => r,
            Err(_) => Err(Refused::Slow),
        }
    }

    async fn fetch_inner(&self, url: &str) -> Result<Picture, Refused> {
        if url.len() > MAX_URL {
            return Err(Refused::BadUrl);
        }
        let u = reqwest::Url::parse(url).map_err(|_| Refused::BadUrl)?;
        // The parser has written any address in its plain form (0x7f.1 is
        // 127.0.0.1; an IPv6 one is in brackets).
        let host = u.host_str().filter(|h| !h.is_empty()).ok_or(Refused::BadUrl)?;
        let literal: Option<IpAddr> = host.trim_start_matches('[').trim_end_matches(']').parse().ok();
        let local = self.local_http && u.scheme() == "http" && literal == Some(IpAddr::V4(Ipv4Addr::LOCALHOST));
        if u.scheme() != "https" && !local {
            return Err(Refused::NotHttps);
        }
        let port = u.port_or_known_default().ok_or(Refused::BadUrl)?;
        // The address we'll connect to, vetted: every address the name has
        // must be public, so no answer of a split or changing DNS can pick
        // a private one.
        let (name, addr) = match literal {
            Some(ip) => (None, SocketAddr::new(ip, port)),
            None => {
                let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host, port)).await.map_err(|_| Refused::Lookup)?.collect();
                if let Some(bad) = addrs.iter().find(|a| !public(a.ip())) {
                    return Err(Refused::Private(bad.ip()));
                }
                (Some(host.to_string()), *addrs.first().ok_or(Refused::Lookup)?)
            }
        };
        if !local && !public(addr.ip()) {
            return Err(Refused::Private(addr.ip()));
        }
        let mut b = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .timeout(self.timeout)
            .connect_timeout(self.timeout)
            // A generic one: nothing that tells who, or which app, is asking.
            .user_agent("Mozilla/5.0");
        if let Some(name) = &name {
            // Connect to the vetted address; TLS still checks the name.
            b = b.resolve(name, addr);
        }
        let client = b.build().map_err(|e| Refused::Failed(e.to_string()))?;
        // reqwest's errors quote the URL: not for the log.
        let mut resp = client.get(u).send().await.map_err(|e| if e.is_timeout() { Refused::Slow } else { Refused::Failed(e.without_url().to_string()) })?;
        let status = resp.status();
        if status.is_redirection() {
            return Err(Refused::Redirect(status.as_u16()));
        }
        if !status.is_success() {
            return Err(Refused::Status(status.as_u16()));
        }
        // Both the type it's sent as and its bytes must be an image we
        // take; the bytes say which.
        resp.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).and_then(Kind::from_mime).ok_or(Refused::NotImage)?;
        if resp.content_length().is_some_and(|n| n as usize > MAX_BYTES) {
            return Err(Refused::TooBig);
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = resp.chunk().await.map_err(|e| if e.is_timeout() { Refused::Slow } else { Refused::Failed(e.without_url().to_string()) })? {
            if bytes.len() + chunk.len() > MAX_BYTES {
                return Err(Refused::TooBig);
            }
            bytes.extend_from_slice(&chunk);
        }
        let kind = Kind::sniff(&bytes).ok_or(Refused::NotImage)?;
        Ok(Picture { bytes, kind })
    }
}

/// Which picture each webhook name has had sent, so a post with the same
/// `avatar_url` as the last costs nothing; and URLs that just failed.
#[derive(Default)]
pub struct Pictures {
    fetcher: Fetcher,
    /// (server, name) → the URL whose picture it has.
    sent: Mutex<HashMap<(String, String), String>>,
    failed: Mutex<HashMap<String, Instant>>,
}

impl Pictures {
    #[cfg(test)]
    pub fn with(fetcher: Fetcher) -> Self {
        Pictures { fetcher, ..Default::default() }
    }

    /// Before a webhook post: if it names a picture that its name doesn't
    /// have yet, fetch it and send it as the name's persona. Only for a post
    /// whose token is right; never an error (the post goes either way), and
    /// never longer than the fetch's timeout and one send.
    pub async fn before_post(&self, client: &Client, id: &str, token: &str, payload: &WebhookPayload) {
        let Some(url) = payload.avatar_url.as_deref().map(str::trim).filter(|u| !u.is_empty()) else { return };
        let Ok((server, _, name)) = client.webhook_target(id, token, payload.username.as_deref()) else { return };
        let key = (server.0.clone(), name.clone());
        if self.sent.lock().unwrap().get(&key).is_some_and(|u| u == url) {
            return;
        }
        if self.failed.lock().unwrap().get(url).is_some_and(|t| t.elapsed() < RETRY_AFTER) {
            return;
        }
        match self.fetcher.fetch(url).await {
            Ok(pic) => match send(client, &server, &name, &pic).await {
                Ok(()) => {
                    let mut sent = self.sent.lock().unwrap();
                    if sent.len() >= MAX_REMEMBERED {
                        sent.clear();
                    }
                    sent.insert(key, url.to_string());
                }
                Err(e) => tracing::warn!("webhook picture not sent: {e}"),
            },
            Err(why) => {
                tracing::info!("webhook picture refused: {why}");
                let mut failed = self.failed.lock().unwrap();
                if failed.len() >= MAX_REMEMBERED {
                    failed.retain(|_, t| t.elapsed() < RETRY_AFTER);
                }
                failed.insert(url.to_string(), Instant::now());
            }
        }
    }
}

/// As a persona: the backend sends files, so through a file of our own,
/// named for its type, gone once sent.
async fn send(client: &Client, server: &ServerId, name: &str, pic: &Picture) -> Result<(), String> {
    let path = std::env::temp_dir().join(format!("guild-admind-webhook-{}.{}", uuid::Uuid::new_v4(), pic.kind.ext()));
    std::fs::write(&path, &pic.bytes).map_err(|e| e.to_string())?;
    let r = client.send_persona(server, name, &path.to_string_lossy()).await.map_err(|e| e.to_string());
    let _ = std::fs::remove_file(&path);
    r
}

/// A local picture server for tests, on 127.0.0.1: what each path answers,
/// and how many requests it has had.
#[cfg(test)]
pub mod test_server {
    use std::net::SocketAddr;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// A 1×1 PNG.
    pub const PNG: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15,
        0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0xDA, 0x63, 0x64, 0xF8, 0xCF, 0x50, 0x0F, 0x00, 0x03, 0x86, 0x01, 0x80, 0x5A, 0x34, 0x7D, 0x6B, 0x00, 0x00, 0x00, 0x00,
        0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];

    /// What makes [`PNG`] another picture: its gamma, a chunk that stays
    /// when it's sent.
    pub const GAMMA: &[u8] = b"\0\0\0\x04gAMA\0\0\xB1\x8F\x0B\xFC\x61\x05";

    pub struct Server {
        pub addr: SocketAddr,
        pub hits: Arc<AtomicUsize>,
    }

    impl Server {
        pub fn url(&self, path: &str) -> String {
            format!("http://{}{path}", self.addr)
        }
        pub fn hits(&self) -> usize {
            self.hits.load(Ordering::SeqCst)
        }
    }

    /// `/pic.png` a PNG; `/other.png` another; `/moved` a redirect to it;
    /// `/big` 1 MB and a byte with no length given; `/text` text;
    /// `/lies.png` text called a PNG; `/slow` an answer after 3 s.
    pub async fn start() -> Server {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let h = hits.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else { continue };
                h.fetch_add(1, Ordering::SeqCst);
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 4096];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]).to_string();
                    let path = req.split(' ').nth(1).unwrap_or("").to_string();
                    let ok = |ty: &str, body: &[u8]| {
                        let mut r = format!("HTTP/1.1 200 OK\r\nContent-Type: {ty}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).into_bytes();
                        r.extend_from_slice(body);
                        r
                    };
                    let other = [&PNG[..33], GAMMA, &PNG[33..]].concat();
                    let out = match path.as_str() {
                        "/pic.png" => ok("image/png", PNG),
                        "/other.png" => ok("image/png; charset=binary", &other),
                        "/moved" => format!("HTTP/1.1 302 Found\r\nLocation: http://{addr}/pic.png\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").into_bytes(),
                        "/text" => ok("text/plain", b"hello"),
                        "/lies.png" => ok("image/png", b"<html>not a picture</html>"),
                        "/slow" => {
                            tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                            ok("image/png", PNG)
                        }
                        "/big" => {
                            // No length: the reader must stop by itself.
                            let _ = sock.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nConnection: close\r\n\r\n").await;
                            let _ = sock.write_all(PNG).await;
                            let chunk = vec![0u8; 64 * 1024];
                            for _ in 0..(super::MAX_BYTES / chunk.len() + 2) {
                                if sock.write_all(&chunk).await.is_err() {
                                    return;
                                }
                            }
                            return;
                        }
                        _ => b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),
                    };
                    let _ = sock.write_all(&out).await;
                    let _ = sock.shutdown().await;
                });
            }
        });
        Server { addr, hits }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_public_addresses() {
        let no = [
            "0.0.0.0", "10.1.2.3", "127.0.0.1", "100.64.0.1", "100.127.255.254", "169.254.169.254", "172.16.0.1", "172.31.255.255", "192.168.1.1", "192.0.0.8", "192.0.2.1",
            "198.18.0.1", "198.51.100.7", "203.0.113.9", "224.0.0.1", "240.0.0.1", "255.255.255.255", "::", "::1", "fc00::1", "fd12::1", "fe80::1", "fec0::1", "ff02::1",
            "2001:db8::1", "2001::1", "::ffff:127.0.0.1", "::ffff:10.0.0.1", "::127.0.0.1", "64:ff9b::a00:1", "2002:a00:1::1",
        ];
        for a in no {
            assert!(!public(a.parse().unwrap()), "{a} is refused");
        }
        let yes = ["1.1.1.1", "8.8.8.8", "100.63.0.1", "100.128.0.1", "172.15.0.1", "172.32.0.1", "2606:4700::1111", "::ffff:1.1.1.1", "64:ff9b::808:808", "2002:808:808::1"];
        for a in yes {
            assert!(public(a.parse().unwrap()), "{a} is allowed");
        }
    }

    #[test]
    fn pictures_by_their_bytes() {
        assert_eq!(Kind::sniff(test_server::PNG), Some(Kind::Png));
        assert_eq!(Kind::sniff(&[0xFF, 0xD8, 0xFF, 0xE0]), Some(Kind::Jpeg));
        assert_eq!(Kind::sniff(b"GIF89a.."), Some(Kind::Gif));
        assert_eq!(Kind::sniff(b"RIFF\0\0\0\0WEBPVP8 "), Some(Kind::Webp));
        assert_eq!(Kind::sniff(b"<svg"), None);
        assert_eq!(Kind::from_mime("image/PNG; x=y"), Some(Kind::Png));
        assert_eq!(Kind::from_mime("image/svg+xml"), None);
    }

    /// Each refusal, against the local server (and addresses never
    /// reached: they're refused before any connection).
    #[tokio::test]
    async fn fetches_pictures_and_refuses_the_rest() {
        let s = test_server::start().await;
        let f = Fetcher::for_tests(Duration::from_millis(500));
        let pic = f.fetch(&s.url("/pic.png")).await.unwrap();
        assert_eq!((pic.kind, pic.bytes.as_slice()), (Kind::Png, test_server::PNG));

        // The real fetcher takes https only, and no local addresses at all.
        let real = Fetcher::default();
        assert_eq!(real.fetch(&s.url("/pic.png")).await.unwrap_err(), Refused::NotHttps);
        assert_eq!(real.fetch("ftp://example.org/a.png").await.unwrap_err(), Refused::NotHttps);
        assert_eq!(real.fetch(&format!("https://{}/pic.png", s.addr)).await.unwrap_err(), Refused::Private("127.0.0.1".parse().unwrap()));
        assert_eq!(real.fetch("https://10.0.0.7/a.png").await.unwrap_err(), Refused::Private("10.0.0.7".parse().unwrap()));
        assert_eq!(real.fetch("https://[::1]/a.png").await.unwrap_err(), Refused::Private("::1".parse().unwrap()));
        assert_eq!(real.fetch("https://[::ffff:192.168.0.1]/a.png").await.unwrap_err(), Refused::Private("::ffff:192.168.0.1".parse().unwrap()));
        // A name that resolves to loopback (from the hosts file: no DNS).
        assert!(matches!(real.fetch("https://localhost/a.png").await.unwrap_err(), Refused::Private(ip) if ip.is_loopback()));
        assert_eq!(real.fetch("not a url").await.unwrap_err(), Refused::BadUrl);
        // The test allowance is plain http to 127.0.0.1 alone.
        assert_eq!(f.fetch("http://10.0.0.7/a.png").await.unwrap_err(), Refused::NotHttps);

        assert_eq!(f.fetch(&s.url("/moved")).await.unwrap_err(), Refused::Redirect(302));
        assert_eq!(f.fetch(&s.url("/big")).await.unwrap_err(), Refused::TooBig);
        assert_eq!(f.fetch(&s.url("/text")).await.unwrap_err(), Refused::NotImage);
        assert_eq!(f.fetch(&s.url("/lies.png")).await.unwrap_err(), Refused::NotImage);
        assert_eq!(f.fetch(&s.url("/missing.png")).await.unwrap_err(), Refused::Status(404));
        let t = Instant::now();
        assert_eq!(f.fetch(&s.url("/slow")).await.unwrap_err(), Refused::Slow);
        assert!(t.elapsed() < Duration::from_secs(2), "gives up at the timeout");
    }
}
