//! Incoming webhooks over HTTP: `POST /api/webhooks/{id}/{token}` with a
//! Discord-style JSON body. Deliberately small: one request per
//! connection, Content-Length bodies only, tight size and time limits. Put
//! it behind a TLS-terminating reverse proxy.

use crate::avatar::Pictures;
use guild_core::client::{Client, ClientError};
use guild_core::webhook::WebhookPayload;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const MAX_HEAD: usize = 16 * 1024;
const MAX_BODY: usize = 64 * 1024;
const TIMEOUT: Duration = Duration::from_secs(10);

/// A request's line and the headers we use.
#[derive(Debug, PartialEq)]
pub struct Head {
    pub method: String,
    pub path: String,
    pub content_length: Option<usize>,
    pub chunked: bool,
    /// Where the body starts in the buffer.
    pub end: usize,
}

/// Parse a request head, if `buf` holds a whole one. `Err` is a status.
pub fn parse_head(buf: &[u8]) -> Result<Option<Head>, u16> {
    let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") else {
        return if buf.len() > MAX_HEAD { Err(431) } else { Ok(None) };
    };
    let text = std::str::from_utf8(&buf[..end]).map_err(|_| 400u16)?;
    let mut lines = text.split("\r\n");
    let mut first = lines.next().unwrap_or("").split(' ');
    let (method, path, version) = (first.next().unwrap_or(""), first.next().unwrap_or(""), first.next().unwrap_or(""));
    if method.is_empty() || !path.starts_with('/') || !version.starts_with("HTTP/1.") || first.next().is_some() {
        return Err(400);
    }
    let (mut content_length, mut chunked) = (None, false);
    for l in lines {
        let (k, v) = l.split_once(':').ok_or(400u16)?;
        let v = v.trim();
        if k.eq_ignore_ascii_case("content-length") {
            if content_length.is_some() {
                return Err(400);
            }
            content_length = Some(v.parse::<usize>().map_err(|_| 400u16)?);
        } else if k.eq_ignore_ascii_case("transfer-encoding") {
            chunked = true;
        }
    }
    Ok(Some(Head { method: method.into(), path: path.into(), content_length, chunked, end: end + 4 }))
}

/// `/api/webhooks/{id}/{token}` (with or without a query) → (id, token).
pub fn route(path: &str) -> Option<(&str, &str)> {
    let path = path.split('?').next()?;
    let rest = path.strip_prefix("/api/webhooks/")?;
    let (id, token) = rest.trim_end_matches('/').split_once('/')?;
    let ok = |s: &str| !s.is_empty() && s.len() <= 128 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    (ok(id) && ok(token)).then_some((id, token))
}

fn reason(code: u16) -> &'static str {
    match code {
        204 => "No Content",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        411 => "Length Required",
        413 => "Content Too Large",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        _ => "Error",
    }
}

async fn respond(sock: &mut TcpStream, code: u16, message: &str, retry_after: Option<u32>) {
    let body = if code == 204 { String::new() } else { serde_json::json!({ "message": message, "code": code }).to_string() };
    let mut head = format!("HTTP/1.1 {code} {}\r\nConnection: close\r\nContent-Length: {}\r\n", reason(code), body.len());
    if !body.is_empty() {
        head.push_str("Content-Type: application/json\r\n");
    }
    if let Some(s) = retry_after {
        head.push_str(&format!("Retry-After: {s}\r\n"));
    }
    head.push_str("\r\n");
    let _ = sock.write_all(head.as_bytes()).await;
    let _ = sock.write_all(body.as_bytes()).await;
    let _ = sock.shutdown().await;
}

async fn handle(mut sock: TcpStream, client: Client, pictures: &Pictures) {
    let mut buf = Vec::with_capacity(4096);
    let read = tokio::time::timeout(TIMEOUT, async {
        let mut chunk = [0u8; 4096];
        loop {
            match parse_head(&buf) {
                Ok(Some(h)) => {
                    if h.method != "POST" {
                        return Err((405, "POST only"));
                    }
                    if h.chunked {
                        return Err((411, "send a Content-Length"));
                    }
                    let Some(len) = h.content_length else { return Err((411, "send a Content-Length")) };
                    if len > MAX_BODY {
                        return Err((413, "body too large"));
                    }
                    while buf.len() < h.end + len {
                        let n = sock.read(&mut chunk).await.map_err(|_| (400, "read failed"))?;
                        if n == 0 {
                            return Err((400, "body cut short"));
                        }
                        buf.extend_from_slice(&chunk[..n]);
                    }
                    let body = buf[h.end..h.end + len].to_vec();
                    return Ok((h.path, body));
                }
                Ok(None) => {}
                Err(code) => return Err((code, "bad request")),
            }
            let n = sock.read(&mut chunk).await.map_err(|_| (400, "read failed"))?;
            if n == 0 {
                return Err((400, "closed early"));
            }
            buf.extend_from_slice(&chunk[..n]);
        }
    })
    .await;
    let (path, body) = match read {
        Err(_) => return respond(&mut sock, 408, "too slow", None).await,
        Ok(Err((code, why))) => return respond(&mut sock, code, why, None).await,
        Ok(Ok(x)) => x,
    };
    let Some((id, token)) = route(&path) else { return respond(&mut sock, 404, "not found", None).await };
    let payload = match WebhookPayload::parse(&body) {
        Ok(p) => p,
        Err(e) => return respond(&mut sock, 400, &e, None).await,
    };
    // Its picture first, if it names one: a failure only costs the picture.
    pictures.before_post(&client, id, token, &payload).await;
    match client.webhook_post(id, token, &payload).await {
        Ok(_) => respond(&mut sock, 204, "", None).await,
        Err(ClientError::Slowmode { wait }) => respond(&mut sock, 429, "rate limited", Some(wait.max(1))).await,
        Err(ClientError::Invalid(e)) if &*e == "unknown webhook" => respond(&mut sock, 404, "unknown webhook", None).await,
        Err(ClientError::Invalid(e)) => respond(&mut sock, 400, &e, None).await,
        Err(
            e @ (ClientError::NoSend
            | ClientError::TimedOut { .. }
            | ClientError::RulesFirst
            | ClientError::OnboardFirst
            | ClientError::NotJoined { .. }
            | ClientError::AdminsOnly { .. }
            | ClientError::AgeGate
            | ClientError::SendRefused { .. }),
        ) => {
            respond(&mut sock, 403, &e.to_string(), None).await
        }
        Err(e) => {
            tracing::warn!("webhook post failed: {e}");
            respond(&mut sock, 400, "couldn't post", None).await
        }
    }
}

/// Take webhook posts on `listener` until the process ends.
pub async fn serve(listener: TcpListener, client: Client, pictures: std::sync::Arc<Pictures>) {
    let open = std::sync::Arc::new(tokio::sync::Semaphore::new(64));
    loop {
        let Ok((sock, _)) = listener.accept().await else { continue };
        let Ok(permit) = open.clone().try_acquire_owned() else {
            drop(sock); // too many at once
            continue;
        };
        let (c, p) = (client.clone(), pictures.clone());
        tokio::spawn(async move {
            handle(sock, c, &p).await;
            drop(permit);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heads_and_routes() {
        assert_eq!(parse_head(b"POST /api/webhooks/a/b HTTP/1.1\r\nHost: x").unwrap(), None);
        let h = parse_head(b"POST /api/webhooks/a/b?wait=true HTTP/1.1\r\nHost: x\r\nContent-Length: 12\r\n\r\n{\"content\":1}").unwrap().unwrap();
        assert_eq!((h.method.as_str(), h.content_length, h.chunked), ("POST", Some(12), false));
        assert_eq!(route(&h.path), Some(("a", "b")));
        assert!(parse_head(b"POST /x HTTP/1.1\r\nContent-Length: 1\r\nContent-Length: 2\r\n\r\n").is_err(), "no smuggling");
        assert!(parse_head(b"POST /x HTTP/1.1\r\nContent-Length: -1\r\n\r\n").is_err());
        assert!(parse_head(b"GARBAGE\r\n\r\n").is_err());
        assert!(parse_head(b"POST /x HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n").unwrap().unwrap().chunked);
        assert!(matches!(parse_head(&vec![b'a'; MAX_HEAD + 1]), Err(431)));
        assert_eq!(route("/api/webhooks/a/../b"), None);
        assert_eq!(route("/api/webhooks/a"), None);
        assert_eq!(route("/other/a/b"), None);
    }

    /// Over a real socket, with the mock network behind it.
    #[tokio::test]
    async fn posts_over_http() {
        use guild_core::client::ClientOptions;
        use guild_core::mock::MockNetwork;
        let net = MockNetwork::new();
        let owner = Client::start(std::sync::Arc::new(net.account("Owner")), ClientOptions { data_dir: None, ..Default::default() }).await;
        let sid = owner.create_server("S", None).await.unwrap();
        let ch = owner.manifest(&sid).unwrap().channels[0].clone();
        owner.host_webhooks("http://127.0.0.1").await.unwrap();
        let (id, token) = owner.create_webhook(&sid, &ch.id, "CI", &owner.me()).await.unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(serve(listener, owner.clone(), std::sync::Arc::new(Pictures::default())));
        let call = |method: &'static str, path: String, body: &'static str| async move {
            let mut s = TcpStream::connect(addr).await.unwrap();
            let req = format!("{method} {path} HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len());
            s.write_all(req.as_bytes()).await.unwrap();
            let mut out = String::new();
            s.read_to_string(&mut out).await.unwrap();
            out.split(' ').nth(1).unwrap_or("").to_string()
        };
        let good = format!("/api/webhooks/{id}/{token}");
        assert_eq!(call("POST", good.clone(), r#"{"content":"Build passed","username":"Builder"}"#).await, "204");
        assert_eq!(call("POST", format!("/api/webhooks/{id}/nope"), r#"{"content":"x"}"#).await, "404");
        assert_eq!(call("GET", good.clone(), "").await, "405");
        assert_eq!(call("POST", good.clone(), "not json").await, "400");
        assert_eq!(call("POST", "/elsewhere".into(), r#"{"content":"x"}"#).await, "404");
        let ms = owner.messages(&ch.group.id, 10, None);
        assert!(ms.iter().any(|m| m.body == "Build passed" && m.webhook.as_deref() == Some("Builder")));
    }

    /// Discord's `avatar_url`: the host fetches the picture (here from a
    /// local server) and sends it as the name's persona before the post;
    /// the same URL isn't fetched again; a picture that can't be had only
    /// costs the post its picture; a bad token fetches nothing.
    #[tokio::test]
    async fn avatar_urls_over_http() {
        use crate::avatar::{test_server, Fetcher};
        use guild_core::client::ClientOptions;
        use guild_core::mock::MockNetwork;
        use std::time::{Duration, Instant};
        let net = MockNetwork::new();
        let opts = || ClientOptions { data_dir: None, ..Default::default() };
        let owner = Client::start(std::sync::Arc::new(net.account("Owner")), opts()).await;
        let ada = Client::start(std::sync::Arc::new(net.account("Ada")), opts()).await;
        let sid = owner.create_server("S", None).await.unwrap();
        let ch = owner.manifest(&sid).unwrap().channels[0].clone();
        owner.host_webhooks("http://127.0.0.1").await.unwrap();
        let (id, token) = owner.create_webhook(&sid, &ch.id, "CI", &owner.me()).await.unwrap();
        owner.invite(&sid, &ada.me(), true).await.unwrap();
        let v = owner.manifest(&sid).unwrap().version;
        async fn until(what: &str, f: impl Fn() -> bool) {
            let start = Instant::now();
            while !f() {
                assert!(start.elapsed() < Duration::from_secs(20), "{what}");
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }
        until("Ada has the server", || ada.manifest(&sid).is_some_and(|m| m.version >= v)).await;

        let pics = test_server::start().await;
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let fetcher = Fetcher::for_tests(Duration::from_millis(500));
        tokio::spawn(serve(listener, owner.clone(), std::sync::Arc::new(Pictures::with(fetcher))));
        let post = |path: String, body: String| async move {
            let mut s = TcpStream::connect(addr).await.unwrap();
            let req = format!("POST {path} HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len());
            s.write_all(req.as_bytes()).await.unwrap();
            let mut out = String::new();
            s.read_to_string(&mut out).await.unwrap();
            out.split(' ').nth(1).unwrap_or("").to_string()
        };
        let good = format!("/api/webhooks/{id}/{token}");
        let body = |text: &str, name: &str, url: &str| serde_json::json!({"content": text, "username": name, "avatar_url": url}).to_string();
        let seen = |text: &str| ada.messages(&ch.group.id, 20, None).into_iter().find(|m| m.body == text);
        let face = |text: &str| seen(text).and_then(|m| m.webhook_avatar).map(|a| a.size);

        // Fetched, sent as CI's persona, and shown on CI's post.
        assert_eq!(post(good.clone(), body("one", "CI", &pics.url("/pic.png"))).await, "204");
        until("Ada sees CI's post with its picture", || face("one") == Some(test_server::PNG.len() as u64)).await;
        assert_eq!(pics.hits(), 1);
        // The same URL again: not fetched, not sent again.
        assert_eq!(post(good.clone(), body("two", "CI", &pics.url("/pic.png"))).await, "204");
        until("Ada sees the second post", || seen("two").is_some()).await;
        assert_eq!(pics.hits(), 1, "cached by name and URL");
        // A new URL for the name: its new picture.
        assert_eq!(post(good.clone(), body("three", "CI", &pics.url("/other.png"))).await, "204");
        until("the new picture", || face("three") == Some((test_server::PNG.len() + test_server::GAMMA.len()) as u64)).await;
        assert_eq!(pics.hits(), 2);

        // Too slow: the post still goes, promptly, without a picture; and
        // that URL isn't tried again for a while.
        let t = Instant::now();
        assert_eq!(post(good.clone(), body("four", "Docs", &pics.url("/slow"))).await, "204");
        assert!(t.elapsed() < Duration::from_secs(2), "waits no longer than the fetch's timeout");
        until("Ada sees Docs' post", || seen("four").is_some_and(|m| m.webhook.as_deref() == Some("Docs"))).await;
        assert_eq!(face("four"), None);
        let hits = pics.hits();
        assert_eq!(post(good.clone(), body("five", "Docs", &pics.url("/slow"))).await, "204");
        until("and the next", || seen("five").is_some()).await;
        assert_eq!(pics.hits(), hits, "a failed URL waits before it's tried again");
        // Not an image: posted, no picture.
        assert_eq!(post(good.clone(), body("six", "Lint", &pics.url("/text"))).await, "204");
        until("Lint's post", || seen("six").is_some()).await;
        assert_eq!(face("six"), None);

        // A wrong token fetches nothing.
        let hits = pics.hits();
        assert_eq!(post(format!("/api/webhooks/{id}/nope"), body("x", "CI", &pics.url("/other.png"))).await, "404");
        assert_eq!(pics.hits(), hits);
        // Nor does a post over the rate limit: pictures are held to it too.
        let plain = serde_json::json!({"content": "filler"}).to_string();
        for _ in 6..guild_core::webhook::PER_MINUTE {
            assert_eq!(post(good.clone(), plain.clone()).await, "204");
        }
        assert_eq!(post(good.clone(), body("over", "Spam", &pics.url("/other.png"))).await, "429");
        assert_eq!(pics.hits(), hits);
    }
}
