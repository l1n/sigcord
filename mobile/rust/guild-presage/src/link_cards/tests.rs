//! Cards made from pages on a web server of the test's own, over HTTPS
//! as ours only come from there.

use super::*;
use base64::Engine as _;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

/// Public-looking, and resolved to this machine by `client`.
const HOST: &str = "cards.sigcord-tests.org";

// A certificate for it and its key, made for these tests and used nowhere
// else (openssl; until 2126).
const CERT: &str = "MIIBcTCCARegAwIBAgIJAOhY++utCQNuMAoGCCqGSM49BAMCMCIxIDAeBgNVBAMMF2NhcmRzLnNpZ2NvcmQtdGVzdHMub3JnMCAXDTI2MTIyNTAxNTkzMloYDzIxMjYxMjAxMDE1OTMyWjAiMSAwHgYDVQQDDBdjYXJkcy5zaWdjb3JkLXRlc3RzLm9yZzBZMBMGByqGSM49AgEGCCqGSM49AwEHA0IABFG+C8gYivafUQ5qSUBMJapZhKfggytEMQwZI9F4DWWxpHjdjmOmdAVV4G1F2v9CGZ0ZZ3iajIpxBKjwMFbNwGmjNDAyMAwGA1UdEwEB/wQCMAAwIgYDVR0RBBswGYIXY2FyZHMuc2lnY29yZC10ZXN0cy5vcmcwCgYIKoZIzj0EAwIDSAAwRQIgeHewrLPKNe135QmQomqmk4i4HDyBbMDQxc06JULzTPkCIQCev7ejwMVOReLyjFLg3TaA6TJ9k94GG/hgMcMJCCblBw==";
const KEY: &str = "MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgOQQwrgasvm++Ywr5Sna2/+9cLoLXWVj/itUehCVVHYqhRANCAARRvgvIGIr2n1EOaklATCWqWYSn4IMrRDEMGSPReA1lsaR43Y5jpnQFVeBtRdr/QhmdGWd4moyKcQSo8DBWzcBp";

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nthe rest";

/// Long enough for this machine at its busiest to serve a page to itself:
/// the tests that run into it wait it out.
const LIMIT: Duration = Duration::from_secs(5);

fn cert() -> CertificateDer<'static> {
    base64::engine::general_purpose::STANDARD.decode(CERT).unwrap().into()
}

struct Page {
    path: &'static str,
    /// Status line and headers.
    head: String,
    body: Vec<u8>,
    /// Then nothing more, with the connection open.
    stalls: bool,
}

fn page(path: &'static str, kind: &str, body: impl Into<Vec<u8>>) -> Page {
    Page { path, head: format!("200 OK\r\nContent-Type: {kind}"), body: body.into(), stalls: false }
}

fn html(path: &'static str, body: &str) -> Page {
    page(path, "text/html; charset=utf-8", body)
}

struct Site {
    base: String,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Site {
    fn new(pages: Vec<Page>) -> Site {
        let key = base64::engine::general_purpose::STANDARD.decode(KEY).unwrap();
        let config = rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![cert()], PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key)))
            .unwrap();
        let (config, pages) = (Arc::new(config), Arc::new(pages));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("https://{HOST}:{}", listener.local_addr().unwrap().port());
        let asked = Arc::new(Mutex::new(vec![]));
        let seen = asked.clone();
        std::thread::spawn(move || {
            for s in listener.incoming() {
                let Ok(s) = s else { continue };
                let (config, pages, seen) = (config.clone(), pages.clone(), seen.clone());
                std::thread::spawn(move || {
                    let mut s = rustls::StreamOwned::new(rustls::ServerConnection::new(config).unwrap(), s);
                    let _ = serve(&mut s, &pages, &seen);
                });
            }
        });
        Site { base, asked }
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

/// One request a connection.
fn serve(s: &mut rustls::StreamOwned<rustls::ServerConnection, std::net::TcpStream>, pages: &[Page], seen: &Mutex<Vec<String>>) -> std::io::Result<()> {
    let mut req = vec![];
    let mut buf = [0u8; 2048];
    while !req.windows(4).any(|w| w == b"\r\n\r\n") {
        match s.read(&mut buf)? {
            0 => return Ok(()),
            n => req.extend_from_slice(&buf[..n]),
        }
    }
    let req = String::from_utf8_lossy(&req).into_owned();
    let path = req.split(' ').nth(1).unwrap_or_default();
    seen.lock().unwrap().push(path.into());
    match pages.iter().find(|p| p.path == path) {
        Some(p) => {
            write!(s, "HTTP/1.1 {}\r\nConnection: close\r\n\r\n", p.head)?;
            s.write_all(&p.body)?;
            s.flush()?;
            if p.stalls {
                // Until the client hangs up.
                while s.read(&mut buf)? > 0 {}
            }
        }
        None => write!(s, "HTTP/1.1 404 Not Found\r\nContent-Type: text/html\r\nConnection: close\r\n\r\n<title>Gone</title>")?,
    }
    s.conn.send_close_notify();
    s.flush()
}

fn client(b: reqwest::ClientBuilder) -> reqwest::Result<reqwest::Client> {
    b.tls_certs_only([reqwest::Certificate::from_der(&cert()).unwrap()])
        .resolve(HOST, "127.0.0.1:0".parse().unwrap())
        .no_proxy()
        .build()
}

fn text(body: impl Into<String>) -> OutgoingMessage {
    OutgoingMessage { body: body.into(), ..Default::default() }
}

/// An upload that works: its pointer says the type and size.
async fn up(spec: AttachmentSpec, bytes: Vec<u8>) -> Option<AttachmentPointer> {
    Some(AttachmentPointer { content_type: Some(spec.content_type), size: Some(bytes.len() as u32), ..Default::default() })
}

async fn never(_: AttachmentSpec, _: Vec<u8>) -> Option<AttachmentPointer> {
    std::future::pending().await
}

#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl Write for Log {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// `f`'s answer and what it logged at info: never the link, the site or
/// the text.
async fn logged<T>(f: impl Future<Output = T>) -> (T, String) {
    // A subscriber that stays, or another test's thread can have the log
    // lines marked as nobody's before this one listens (as spam_token.rs's).
    let _ = {
        use tracing_subscriber::util::SubscriberInitExt as _;
        tracing_subscriber::registry().try_init()
    };
    let log = Log::default();
    let to = log.clone();
    let sub = tracing_subscriber::fmt().with_max_level(tracing::Level::INFO).with_ansi(false).with_writer(move || to.clone()).finish();
    let on = tracing::subscriber::set_default(sub);
    let out = f.await;
    drop(on);
    let said = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    for private in [HOST, "https://", "http://", "look at", "Owls"] {
        assert!(!said.contains(private), "{said}");
    }
    (out, said)
}

/// The card for a text with a link to `path`, and what was logged.
async fn card_of(site: &Site, path: &str) -> (Option<Preview>, String) {
    logged(make(true, &text(format!("look at {}{path}", site.base)), client, LIMIT, up)).await
}

const OWLS: &str = r#"<html><head><meta property="og:title" content="Owls &amp; you">
    <meta property="og:description" content="Big eyes"><meta property="og:image" content="/owl.png"></head><body>…</body></html>"#;

#[tokio::test]
async fn a_card_has_its_title_text_and_picture() {
    let site = Site::new(vec![html("/owls", OWLS), page("/owl.png", "image/png", PNG)]);
    let (p, said) = card_of(&site, "/owls").await;
    let p = p.unwrap();
    assert_eq!(p.url.unwrap(), format!("{}/owls", site.base), "as in the text, or receivers drop it");
    assert_eq!((p.title.as_deref(), p.description.as_deref()), (Some("Owls & you"), Some("Big eyes")));
    let image = p.image.unwrap();
    assert_eq!((image.content_type.as_deref(), image.size), (Some("image/png"), Some(PNG.len() as u32)));
    assert_eq!(said, "");
}

#[tokio::test]
async fn a_late_picture_costs_only_the_picture() {
    let site = Site::new(vec![html("/owls", OWLS), Page { stalls: true, ..page("/owl.png", "image/png", PNG) }]);
    let (p, said) = card_of(&site, "/owls").await;
    let p = p.expect("the card goes without it");
    assert_eq!((p.title.as_deref(), p.image), (Some("Owls & you"), None));
    assert!(said.contains("a link card without its picture: it took too long"), "{said}");
}

#[tokio::test]
async fn a_late_or_failed_upload_costs_only_the_picture() {
    let site = Site::new(vec![html("/owls", OWLS), page("/owl.png", "image/png", PNG)]);
    let msg = text(format!("look at {}/owls", site.base));
    let (p, said) = logged(make(true, &msg, client, LIMIT, never)).await;
    assert_eq!(p.map(|p| (p.title.unwrap(), p.image)), Some(("Owls & you".into(), None)));
    assert!(said.contains("it took too long"), "{said}");
    let (p, said) = logged(make(true, &msg, client, LIMIT, |_, _| async { None })).await;
    assert_eq!(p.map(|p| (p.title.unwrap(), p.image)), Some(("Owls & you".into(), None)));
    assert!(said.contains("its upload failed"), "{said}");
}

#[tokio::test]
async fn a_page_that_stops_halfway_still_has_a_card_if_its_title_came() {
    let half = |path, body| Page { stalls: true, ..html(path, body) };
    let site = Site::new(vec![
        half("/titled", r#"<html><head><meta property="og:title" content="Owls"><meta property="og:descr"#),
        half("/cut", "<html><head><title>Owls and th"),
    ]);
    let (p, said) = card_of(&site, "/titled").await;
    assert_eq!(p.unwrap().title.as_deref(), Some("Owls"));
    assert_eq!(said, "");
    let (p, said) = card_of(&site, "/cut").await;
    assert_eq!(p, None, "not half a title");
    assert!(said.contains("no link card: it took too long"), "{said}");
}

/// YouTube's pages are around 1.5 MB, their tags in the first 6 KB.
#[tokio::test]
async fn a_huge_page_is_read_from_its_start() {
    let padded = |start: &str| {
        let mut b = start.as_bytes().to_vec();
        b.resize(3 << 20, b' ');
        b
    };
    let site = Site::new(vec![
        page("/long", "text/html", padded("<html><head><title>Owls</title></head><body>")),
        page("/untitled", "text/html", padded("<html><head></head><body>")),
    ]);
    assert_eq!(card_of(&site, "/long").await.0.unwrap().title.as_deref(), Some("Owls"));
    let (p, said) = card_of(&site, "/untitled").await;
    assert_eq!(p, None);
    assert!(said.contains("no link card: the page is too big"), "{said}");
}

#[tokio::test]
async fn tags_by_name_and_twitters_count_too() {
    let site = Site::new(vec![
        html("/name", r#"<meta name="og:title" content="Owls"><meta name="og:description" content="Big eyes"><meta name="og:image" content="/owl.png">"#),
        html("/twitter", r#"<meta name="twitter:title" content="Owls"><meta name="twitter:description" content="Big eyes"><meta name="twitter:image" content="/owl.png"><title>No</title>"#),
        // A picture that can't be fetched gives way to one that can, and an
        // empty title to the next.
        html("/mixed", r#"<meta property="og:title" content=" "><title>Owls</title><meta name="description" content="Big eyes"><meta property="og:image" content="http://a.org/x.png"><meta property="og:image:secure_url" content="/owl.png">"#),
        page("/owl.png", "image/png", PNG),
    ]);
    for path in ["/name", "/twitter", "/mixed"] {
        let p = card_of(&site, path).await.0.unwrap();
        assert_eq!((p.title.as_deref(), p.description.as_deref(), p.image.is_some()), (Some("Owls"), Some("Big eyes"), true), "{path}");
    }
}

/// Signal's apps drop a card without a title.
#[tokio::test]
async fn an_untitled_page_is_named_by_its_site() {
    let site = Site::new(vec![html("/text", r#"<meta name="description" content="Big eyes">"#), html("/nothing", "<p>hoot</p>")]);
    assert_eq!(card_of(&site, "/text").await.0.unwrap().title.as_deref(), Some(HOST));
    let (p, said) = card_of(&site, "/nothing").await;
    assert_eq!(p, None);
    assert!(said.contains("no link card: the page has no title"), "{said}");
}

#[tokio::test]
async fn a_picture_no_app_draws_is_left_out() {
    let mut big = PNG.to_vec();
    big.resize(3 << 20, 0);
    let site = Site::new(vec![
        html("/svg", r#"<title>Owls</title><meta property="og:image" content="/a.svg">"#),
        page("/a.svg", "image/svg+xml", "<svg/>"),
        html("/big", r#"<title>Owls</title><meta property="og:image" content="/big.png">"#),
        page("/big.png", "image/png", big),
    ]);
    for (path, why) in [("/svg", "not a picture Signal's apps draw"), ("/big", "the picture is too big")] {
        let (p, said) = card_of(&site, path).await;
        let p = p.unwrap();
        assert_eq!((p.title.as_deref(), p.image), (Some("Owls"), None), "{path}");
        assert!(said.contains(why), "{said}");
    }
}

#[tokio::test]
async fn redirects_are_followed_to_public_https_only() {
    let to = |path, location: &str| Page { head: format!("302 Found\r\nLocation: {location}"), ..html(path, "<title>Moved</title>") };
    let site = Site::new(vec![
        to("/short", "/deep/owls"),
        html("/deep/owls", r#"<title>Owls</title><meta property="og:image" content="owl.png">"#),
        page("/deep/owl.png", "image/png", PNG),
        to("/plain", "http://a.org/"),
        to("/inside", "https://127.0.0.1/"),
    ]);
    let p = card_of(&site, "/short").await.0.unwrap();
    assert_eq!(p.url.unwrap(), format!("{}/short", site.base));
    assert!(p.image.is_some(), "its picture is relative to where it led");
    for path in ["/plain", "/inside"] {
        let (p, said) = card_of(&site, path).await;
        assert_eq!(p, None);
        assert!(said.contains("no link card: it redirects somewhere"), "{said}");
    }
}

#[tokio::test]
async fn why_there_is_no_card_is_logged() {
    let site = Site::new(vec![page("/a.pdf", "application/pdf", "%PDF")]);
    let (p, said) = card_of(&site, "/gone").await;
    assert_eq!(p, None);
    assert!(said.contains("no link card: the site answered 404"), "{said}");
    let (p, said) = card_of(&site, "/a.pdf").await;
    assert_eq!(p, None);
    assert!(said.contains("not a web page or a picture"), "{said}");
    let asked = site.asked().len();
    let link = format!("look at {}/gone", site.base);
    let (p, said) = logged(make(false, &text(&link), client, LIMIT, up)).await;
    assert_eq!(p, None);
    assert!(said.contains("link previews are off"), "{said}");
    let (p, said) = logged(make(true, &text("look at http://a.org/owls"), client, LIMIT, up)).await;
    assert_eq!(p, None);
    assert!(said.contains("not a link Signal's apps take one for"), "{said}");
    // Nothing to say, and nothing fetched.
    let once = OutgoingMessage { view_once: true, ..text(&link) };
    for msg in [text("look at the owls"), text(""), once] {
        assert_eq!(logged(make(true, &msg, client, LIMIT, up)).await, (None, String::new()));
    }
    assert_eq!(site.asked().len(), asked);
}

/// An edit sends the message's card again, without asking the site; one
/// that changes the link gets a new one.
#[tokio::test]
async fn an_edit_keeps_its_links_card() {
    let site = Site::new(vec![html("/owls", OWLS), page("/owl.png", "image/png", PNG), html("/bats", "<title>Bats</title>")]);
    let first = card_of(&site, "/owls").await.0.unwrap();
    let asked = site.asked().len();
    let had = vec![mapping::preview_of(&first).unwrap()];
    let edit = |path: &str| OutgoingMessage { previews: had.clone(), edit_of: Some(1), ..text(format!("look at {}{path} now", site.base)) };
    let (again, said) = logged(make(true, &edit("/owls"), client, LIMIT, up)).await;
    assert_eq!((again, said.as_str()), (Some(first), ""));
    assert_eq!(site.asked().len(), asked);
    let (new, _) = logged(make(true, &edit("/bats"), client, LIMIT, up)).await;
    assert_eq!(new.unwrap().title.as_deref(), Some("Bats"));
}

/// A forwarded message brings its card, whose picture goes up as a new
/// file: the old one's name on Signal's servers would say it's the same.
#[tokio::test]
async fn a_forwarded_card_has_a_picture_of_its_own() {
    let site = Site::new(vec![html("/owls", OWLS), page("/owl.png", "image/png", PNG)]);
    let first = card_of(&site, "/owls").await.0.unwrap();
    let asked = site.asked().len();
    let mut p = mapping::preview_of(&first).unwrap();
    let id = "picture:1".to_string();
    p.image.as_mut().unwrap().id = id.clone();
    let picture = guild_core::forward::Picture { id, content_type: "image/png".into(), bytes: vec![5; 21], width: 0, height: 0 };
    let msg = OutgoingMessage { previews: vec![p], pictures: vec![picture], ..text(format!("look at {}/owls", site.base)) };
    let sized = |spec: AttachmentSpec, bytes: Vec<u8>| async move { Some(AttachmentPointer { size: Some((spec.length + bytes.len()) as u32), ..Default::default() }) };
    let (got, _) = logged(make(true, &msg, client, LIMIT, sized)).await;
    let got = got.unwrap();
    assert_eq!((got.title, got.image.unwrap().size), (first.title.clone(), Some(42)));
    // Late or refused: the card, without it.
    let (got, said) = logged(make(true, &msg, client, LIMIT, |_, _| async { None })).await;
    assert_eq!(got.map(|p| (p.title, p.image)), Some((first.title, None)));
    assert!(said.contains("without its picture"), "{said}");
    assert_eq!(site.asked().len(), asked, "the site isn't asked again");
}

// ------------------------------------------------------- posts on X

const POST: &str = "https://fixupx.com/owls/status/21";

/// What fixupx.com says of a post nobody wrote.
fn post(sensitive: bool, still: &str) -> Page {
    let body = serde_json::json!({"code": 200, "tweet": {
        "id": "21", "text": "Big eyes", "possibly_sensitive": sensitive,
        "author": {"name": "Owls", "screen_name": "owls"},
        "media": {"videos": [{"type": "video", "thumbnail_url": still, "formats": []}]},
    }});
    page("/owls/status/21", "application/json", body.to_string())
}

/// The card for a text with [`POST`], with `site` in place of fixupx.com,
/// what it's asked at, and X's picture server.
async fn mirror(site: &Site, limit: Duration) -> (Option<Preview>, String) {
    let at: std::net::SocketAddr = format!("127.0.0.1:{}", site.base.rsplit(':').next().unwrap()).parse().unwrap();
    // The certificate names none of them.
    let client = |b: reqwest::ClientBuilder| {
        let b = ["fixupx.com", "api.fxtwitter.com", "pbs.twimg.com"].into_iter().fold(b, |b, h| b.resolve(h, at));
        b.tls_danger_accept_invalid_certs(true).no_proxy().build()
    };
    logged(make(true, &text(format!("look at {POST}")), client, limit, up)).await
}

#[tokio::test]
async fn a_posts_card_is_made_from_what_its_site_says_of_it() {
    let site = Site::new(vec![post(false, "https://pbs.twimg.com/still.png"), page("/still.png", "image/png", PNG)]);
    let (p, said) = mirror(&site, LIMIT).await;
    let p = p.unwrap();
    assert_eq!((p.url.as_deref(), p.title.as_deref(), p.description.as_deref()), (Some(POST), Some("Owls (@owls)"), Some("Big eyes")));
    assert!(p.image.is_some());
    assert_eq!((site.asked(), said.as_str()), (vec!["/owls/status/21".to_string(), "/still.png".into()], ""));
}

#[tokio::test]
async fn a_sensitive_posts_card_has_no_picture() {
    let site = Site::new(vec![post(true, "https://pbs.twimg.com/still.png"), page("/still.png", "image/png", PNG)]);
    let p = mirror(&site, LIMIT).await.0.unwrap();
    assert_eq!((p.title.as_deref(), p.image), (Some("Owls (@owls)"), None));
    assert_eq!(site.asked(), ["/owls/status/21"], "nor is it fetched");
}

/// Nothing says the post is for everyone: its page's picture stays out.
#[tokio::test]
async fn a_post_its_site_wont_tell_of_has_its_page_without_the_picture() {
    let site = Site::new(vec![html("/owls/status/21", OWLS), page("/owl.png", "image/png", PNG)]);
    let p = mirror(&site, LIMIT).await.0.unwrap();
    assert_eq!((p.url.as_deref(), p.title.as_deref(), p.image), (Some(POST), Some("Owls & you"), None));
    assert_eq!(site.asked(), ["/owls/status/21"; 2]);
}

#[tokio::test]
async fn a_posts_picture_comes_from_x_alone() {
    let away = |path| Page { head: format!("302 Found\r\nLocation: https://{HOST}/still.png"), ..page(path, "image/png", "") };
    for (still, asked) in [("https://fixupx.com/still.png", 1), ("https://pbs.twimg.com/away.png", 2)] {
        let site = Site::new(vec![post(false, still), page("/still.png", "image/png", PNG), away("/away.png")]);
        let p = mirror(&site, LIMIT).await.0.unwrap();
        assert_eq!((p.title.as_deref(), p.image), (Some("Owls (@owls)"), None), "{still}");
        assert_eq!(site.asked().len(), asked, "{still}");
    }
}

#[tokio::test]
async fn a_site_that_takes_long_about_a_post_leaves_time_for_its_page() {
    let site = Site::new(vec![Page { stalls: true, ..page("/owls/status/21", "application/json", "{") }]);
    let started = Instant::now();
    let (p, said) = mirror(&site, Duration::from_secs(2)).await;
    assert_eq!(p, None);
    assert!(said.contains("no link card") && started.elapsed() < LIMIT, "{said}");
    assert_eq!(site.asked().len(), 2, "its page was still asked for");
}
