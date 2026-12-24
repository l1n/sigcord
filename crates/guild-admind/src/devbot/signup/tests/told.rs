//! Told when it's ready: the page's offer and its headers, the endpoint
//! rules, the VAPID token, a stand-in push service, the whole path through
//! the Mac's ops, the state both ways, and the two scripts in macOS's jsc.

use super::*;
use crate::devbot::signup::push::{self, service, Pusher, Sent, Vapid};
use crate::devbot::signup::state::{Endpoint, MAX_TELL};
use base64::Engine as _;
use ring::signature::{UnparsedPublicKey, ECDSA_P256_SHA256_FIXED};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const APPLE: &str = "https://web.push.apple.com/QOkq-abc_123";
const URL: &str = "https://example.org/ota/index.html";

fn get(s: &Signup, path: &str) -> (web::Reply, String) {
    let r = web::respond(s, "GET", path, b"").0;
    let text = String::from_utf8_lossy(&r.body).to_string();
    (r, text)
}

fn header<'a>(wire: &'a str, name: &str) -> &'a str {
    let all: Vec<&str> = wire.split("\r\n\r\n").next().unwrap().lines().filter_map(|l| l.strip_prefix(name)?.strip_prefix(": ")).collect();
    assert_eq!(all.len(), 1, "{name}: once");
    all[0]
}

/// A sign-up in the queue, and its page's token.
async fn one(s: &Signup) -> (u64, String) {
    s.op("signup-report", &json!({"apple_used": 10, "results": []})).await.unwrap();
    let (r, _) = through_web(s, answer_with);
    let token = r.location.unwrap().rsplit('/').next().unwrap().to_string();
    (s.snapshot().page(&token).unwrap().id, token)
}

fn ask_to_be_told(s: &Signup, token: &str, endpoint: &str) -> (u16, Value) {
    let (r, notes) = web::respond(s, "POST", &format!("/s/{token}/tell"), json!({"endpoint": endpoint}).to_string().as_bytes());
    assert!(notes.is_empty(), "not news for the developer");
    (r.status, serde_json::from_slice(&r.body).unwrap_or(Value::Null))
}

fn release(id: u64) -> Value {
    json!({"version": "1.0.0", "build": "612201030", "url": URL, "ids": [id], "announce": false})
}

// --- the page ------------------------------------------------------------------------

#[tokio::test]
async fn the_page_offers_it_only_while_it_waits() {
    let dir = tmp();
    let s = signup(&dir, Arc::new(Fake::default()), Arc::new(AtomicU64::new(T0)));
    let (id, token) = one(&s).await;
    let path = format!("/s/{token}");
    let own = format!("https://example.org/su/s/{token}");
    let state = |s: &Signup| get(s, &format!("{path}/state")).1;
    assert_eq!(state(&s), r#"{"state":"waiting"}"#);
    for (stage, name, heading) in [(None, "waiting", "Waiting to be registered"), (Some("registered"), "building", "Building sigcord for your iPhone")] {
        if let Some(stage) = stage {
            s.op("signup-report", &json!({"apple_used": 11, "results": [{"id": id, "stage": stage}]})).await.unwrap();
        }
        assert_eq!(state(&s), format!(r#"{{"state":"{name}"}}"#));
        let (r, html) = get(&s, &path);
        assert_eq!(title(&html), heading);
        // The plain refresh for no scripts comes first: the first one wins.
        let (plain, backstop) = (html.find(r#"<noscript><meta http-equiv="refresh" content="60"></noscript>"#).unwrap(), html.find(r#"content="600""#).unwrap());
        assert!(plain < backstop);
        for want in [
            "This page refreshes by itself every minute.",
            "You don't need that to get sigcord.",
            ">Tell me when it's ready</button>",
            "<b>Add to Home Screen</b>",
            "You don't need this to get sigcord.",
            &format!("data-key=\"{}\"", s.push.as_ref().unwrap().public()),
            &format!("data-page=\"{own}\""),
            &format!("<link rel=\"manifest\" href=\"{own}/app.webmanifest\">"),
        ] {
            assert!(html.contains(want), "{want}: {html}");
        }
        // Hidden until page.js finds the part that applies.
        assert!(html.contains("<section id=\"tell\"") && html.matches("data-say=").count() == 6);
        for l in html.lines().filter(|l| l.contains("data-say=") || l.contains("<section")) {
            assert!(l.contains(" hidden>"), "{l}");
        }
        // One script, ours; none inline; only this sign-up's addresses.
        assert_eq!(html.matches("<script").count(), 1);
        assert!(html.contains("<script src=\"https://example.org/su/page.js\" defer></script>"));
        let wire = String::from_utf8(web::wire(&r)).unwrap();
        assert_eq!(
            header(&wire, "Content-Security-Policy"),
            format!(
                "default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'; \
                 script-src https://example.org/su/page.js; worker-src https://example.org/su/worker.js; connect-src {own} {own}/; \
                 manifest-src {own}/app.webmanifest; img-src https://example.org/su/icon.png"
            )
        );
        assert_eq!(header(&wire, "Cache-Control"), "no-store");
        assert_eq!(header(&wire, "Referrer-Policy"), "no-referrer");
    }
    // Done: no script, no offer, no refresh.
    s.op("signup-release", &release(id)).await.unwrap();
    assert_eq!(state(&s), r#"{"state":"ready"}"#);
    let (r, html) = get(&s, &path);
    assert!(html.contains("<main id=\"now\">\n<h1>Install sigcord</h1>") && !html.contains("<script") && !html.contains("id=\"tell\"") && !html.contains("http-equiv"), "{html}");
    assert!(!String::from_utf8(web::wire(&r)).unwrap().contains("script-src"));

    // The web app: this sign-up's page, and nothing wider.
    let (r, m) = get(&s, &format!("{path}/app.webmanifest"));
    assert_eq!(r.content_type, "application/manifest+json");
    let m: Value = serde_json::from_str(&m).unwrap();
    for k in ["id", "start_url", "scope"] {
        assert_eq!(m[k], own, "{k}");
    }
    assert_eq!((m["display"].as_str(), m["name"].as_str(), m["icons"][0]["src"].as_str()), (Some("standalone"), Some("sigcord sign-up"), Some("https://example.org/su/icon.png")));
    // The files, and the worker's own policy.
    for (path, kind) in [("/page.js", "text/javascript; charset=utf-8"), ("/worker.js", "text/javascript; charset=utf-8"), ("/icon.png", "image/png")] {
        let (r, _) = get(&s, path);
        assert_eq!((r.status, r.content_type), (200, kind), "{path}");
    }
    let wire = String::from_utf8(web::wire(&get(&s, "/worker.js").0)).unwrap();
    assert!(header(&wire, "Content-Security-Policy").ends_with("; connect-src https://example.org/su/s/; img-src https://example.org/su/icon.png"));
    // Nobody else's.
    let other = "f".repeat(64);
    for p in ["", "/state", "/app.webmanifest"] {
        assert_eq!(get(&s, &format!("/s/{other}{p}")).0.status, 404);
    }
    assert_eq!(get(&s, &format!("{path}/nope")).0.status, 404);
    assert_eq!(get(&s, &format!("{path}/tell")).0.status, 404, "POST only");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn without_a_key_the_page_still_refreshes() {
    let dir = tmp();
    std::fs::create_dir_all(dir.join(DIR)).unwrap();
    std::fs::write(dir.join(DIR).join(push::KEY), "not a key").unwrap();
    let s = signup(&dir, Arc::new(Fake::default()), Arc::new(AtomicU64::new(T0)));
    assert!(s.push.is_none());
    let (_, token) = one(&s).await;
    let html = get(&s, &format!("/s/{token}")).1;
    assert!(!html.contains("id=\"tell\"") && html.contains("page.js") && html.contains("content=\"60\""), "{html}");
    assert_eq!(ask_to_be_told(&s, &token, APPLE).0, 404);
    assert_eq!(std::fs::read(dir.join(DIR).join(push::KEY)).unwrap(), b"not a key", "left alone");
    std::fs::remove_dir_all(&dir).unwrap();
}

// --- what a stranger can send -----------------------------------------------------------

#[test]
fn only_the_browsers_push_services() {
    let (u, whose) = service(APPLE).unwrap();
    assert_eq!((u.as_str(), whose), (APPLE, "Apple"));
    for (ok, whose) in [
        ("https://fcm.googleapis.com/fcm/send/abc:APA91", "Google"),
        ("https://FCM.googleapis.com:443/wp/abc", "Google"),
        ("https://updates.push.services.mozilla.com/wpush/v2/gAAA", "Mozilla"),
        ("https://wns2-by3p.notify.windows.com/w/?token=BQYA%2b", "Microsoft"),
    ] {
        assert_eq!(service(ok).unwrap().1, whose, "{ok}");
    }
    for bad in [
        "",
        "nonsense",
        "http://web.push.apple.com/x",
        "ftp://web.push.apple.com/x",
        "https://web.push.apple.com",
        "https://web.push.apple.com/",
        "https://web.push.apple.com:8443/x",
        "https://u:p@web.push.apple.com/x",
        "https://web.push.apple.com@evil.example/x",
        "https://evil.example/#https://web.push.apple.com/x",
        "https://evil.example#.push.apple.com/x",
        "https://evil.example\\.push.apple.com/x",
        "https://web.push.apple.com/x#y",
        "https://web.push.apple.com./x",
        "https://evilpush.apple.com/x",
        "https://push.apple.com.evil.example/x",
        "https://storage.googleapis.com/x",
        "https://xfcm.googleapis.com/x",
        "https://notify.windows.com.evil.example/x",
        "https://127.0.0.1/x",
        "https://[::1]/x",
        "https://localhost/x",
        "http://127.0.0.1:80/x",
        "https://web.push.apple.com/a b",
        "https://web.push.apple.com/a\r\nX: y",
    ] {
        assert!(service(bad).is_none(), "{bad}");
    }
    assert!(service(&format!("{APPLE}{}", "a".repeat(1024))).is_none());
}

#[tokio::test]
async fn asks_are_kept_with_their_own_sign_up() {
    let dir = tmp();
    let s = signup(&dir, Arc::new(Fake::default()), Arc::new(AtomicU64::new(T0)));
    let (id, token) = one(&s).await;
    s.with(|st| {
        let mut other = st.entries[0].clone();
        (other.id, other.udid, other.page) = (9, u(9), "9".repeat(64));
        st.entries.push(other);
    });
    let kept = |s: &Signup, id: u64| s.snapshot().entries.iter().find(|e| e.id == id).unwrap().tell.iter().map(|t| t.0.clone()).collect::<Vec<_>>();
    let at = |n: u32| format!("{APPLE}{n}");
    assert_eq!(ask_to_be_told(&s, &token, &at(1)), (200, json!({"kept": true})));
    // Each time the page opens it asks again: nothing written.
    let file = dir.join(DIR).join("state.json");
    let before = std::fs::metadata(&file).unwrap().modified().unwrap();
    assert_eq!(ask_to_be_told(&s, &token, &at(1)), (200, json!({"kept": true})));
    assert_eq!(std::fs::metadata(&file).unwrap().modified().unwrap(), before);
    assert_eq!(kept(&s, id), [at(1)]);
    // Two at most; the newest stay.
    ask_to_be_told(&s, &token, &at(2));
    ask_to_be_told(&s, &token, &at(3));
    assert_eq!(kept(&s, id), [at(2), at(3)]);
    assert_eq!(MAX_TELL, 2);
    assert!(kept(&s, 9).is_empty(), "another's page isn't touched");
    // Not without a sign-up's own token, not elsewhere, not junk.
    let same = s.snapshot();
    assert_eq!(ask_to_be_told(&s, &"a".repeat(64), APPLE).0, 404);
    for bad in ["https://evil.example/x", "http://127.0.0.1:1/x", ""] {
        assert_eq!(ask_to_be_told(&s, &token, bad), (400, json!({"kept": false})), "{bad}");
    }
    let long = json!({"endpoint": APPLE, "x": "y".repeat(5000)}).to_string();
    for body in [&b"junk"[..], b"[]", b"{\"endpoint\": 3}", long.as_bytes()] {
        assert_eq!(web::respond(&s, "POST", &format!("/s/{token}/tell"), body).0.status, 400);
    }
    assert_eq!(s.snapshot(), same);
    // The endpoint isn't what a debug print shows.
    assert!(!format!("{same:?}").contains("push.apple.com"));
    // Done already: the page says so, and nothing's kept.
    s.with(|st| st.entries.iter_mut().find(|e| e.id == 9).unwrap().stage = Stage::Failed);
    assert_eq!(ask_to_be_told(&s, &"9".repeat(64), APPLE), (200, json!({"kept": false})));
    assert!(kept(&s, 9).is_empty());
    std::fs::remove_dir_all(&dir).unwrap();
}

// --- the key and its token --------------------------------------------------------------

/// The token's claims, once its signature checks with the public key.
fn claims(token: &str, public: &str) -> Value {
    let d = |x: &str| base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(x).unwrap();
    let p: Vec<&str> = token.split('.').collect();
    assert_eq!(p.len(), 3);
    let key = d(public);
    assert_eq!((key.len(), key[0]), (65, 4), "an uncompressed P-256 point, as browsers want");
    UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, &key).verify(format!("{}.{}", p[0], p[1]).as_bytes(), &d(p[2])).unwrap();
    assert_eq!(serde_json::from_slice::<Value>(&d(p[0])).unwrap(), json!({"typ": "JWT", "alg": "ES256"}));
    serde_json::from_slice(&d(p[1])).unwrap()
}

#[test]
fn the_key_is_made_once_and_signs() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tmp();
    let v = Vapid::open(&dir).unwrap();
    let file = dir.join(push::KEY);
    assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(Vapid::open(&dir).unwrap().public(), v.public(), "kept");
    let c = claims(&v.token("https://web.push.apple.com", "https://example.org", T0).unwrap(), &v.public());
    assert_eq!((c["aud"].as_str(), c["sub"].as_str()), (Some("https://web.push.apple.com"), Some("https://example.org")));
    let exp = c["exp"].as_u64().unwrap();
    assert!(exp > T0 && exp <= T0 + DAY, "RFC 8292: a day at most");
    std::fs::remove_dir_all(&dir).unwrap();
}

// --- a stand-in push service --------------------------------------------------------------

/// Answers each push with the next of `script` (then 201s): a status, or 0
/// to never answer. Keeps the heads it got.
struct Service {
    port: u16,
    got: Arc<StdMutex<Vec<String>>>,
}

impl Service {
    async fn start(script: &[u16]) -> Service {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        let got = Arc::new(StdMutex::new(Vec::new()));
        let (g, mut script) = (got.clone(), script.to_vec().into_iter());
        tokio::spawn(async move {
            loop {
                let (mut c, _) = l.accept().await.unwrap();
                let (code, g) = (script.next().unwrap_or(201), g.clone());
                tokio::spawn(async move {
                    let (mut buf, mut chunk) = (Vec::new(), [0u8; 2048]);
                    while !buf.ends_with(b"\r\n\r\n") {
                        let n = c.read(&mut chunk).await.unwrap_or(0);
                        if n == 0 {
                            return;
                        }
                        buf.extend_from_slice(&chunk[..n]);
                    }
                    g.lock().unwrap().push(String::from_utf8(buf).unwrap());
                    if code == 0 {
                        tokio::time::sleep(Duration::from_secs(60)).await;
                    }
                    let _ = c.write_all(format!("HTTP/1.1 {code} X\r\nLocation: http://127.0.0.1:{port}/moved\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes()).await;
                });
            }
        });
        Service { port, got }
    }
    fn at(&self, name: &str) -> String {
        format!("http://127.0.0.1:{}/{name}", self.port)
    }
    fn got(&self) -> Vec<String> {
        self.got.lock().unwrap().clone()
    }
}

const QUICK: Duration = Duration::from_millis(5);

fn pusher(dir: &Path, waits: &[Duration]) -> Pusher {
    Pusher::open(dir, "https://example.org/su").unwrap().for_tests(waits, Duration::from_millis(400))
}

#[tokio::test]
async fn one_push_and_what_comes_back() {
    let dir = tmp();
    let p = pusher(&dir, &[]);
    let svc = Service::start(&[201, 410, 404, 302, 503, 0]).await;
    let to = Endpoint(svc.at("dev"));
    assert_eq!(p.send(&to, T0).await, Sent::Taken);
    assert_eq!(p.send(&to, T0).await, Sent::Gone);
    assert_eq!(p.send(&to, T0).await, Sent::Gone);
    assert_eq!(p.send(&to, T0).await, Sent::Again("HTTP 302".into(), Duration::ZERO), "redirects aren't followed");
    assert_eq!(p.send(&to, T0).await, Sent::Again("HTTP 503".into(), Duration::ZERO));
    assert_eq!(p.send(&to, T0 + DAY).await, Sent::Again("it took too long".into(), Duration::ZERO));
    let got = svc.got();
    assert_eq!(got.len(), 6);
    let head = got[0].to_ascii_lowercase();
    assert!(head.starts_with("post /dev http/1.1\r\n"), "{head}");
    for want in ["\r\nttl: 604800\r\n", "\r\nurgency: high\r\n", "\r\ntopic: signup-state\r\n", "\r\ncontent-length: 0\r\n"] {
        assert_eq!(head.matches(want).count(), 1, "{want}: {head}");
    }
    assert!(!head.contains("content-encoding"), "no payload");
    assert!(!head.contains("/su"), "the sign-up page's address stays ours: {head}");
    let auth = |h: &str| h.lines().find_map(|l| l.to_ascii_lowercase().starts_with("authorization: ").then(|| l[15..].to_string())).unwrap();
    let a = auth(&got[0]);
    let (t, k) = a.strip_prefix("vapid t=").unwrap().split_once(", k=").unwrap();
    assert_eq!(k, p.public());
    let c = claims(t, k);
    assert_eq!((c["aud"].as_str().unwrap(), c["sub"].as_str().unwrap()), (format!("http://127.0.0.1:{}", svc.port).as_str(), "https://example.org"));
    assert_eq!(auth(&got[4]), a, "Apple asks for no more than one new token an hour");
    assert_ne!(auth(&got[5]), a, "but not one that has run out");
    // An address in an edited state file is judged again.
    assert_eq!(p.send(&Endpoint("https://evil.example/x".into()), T0).await, Sent::Gone);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[derive(Clone, Default)]
struct Log(Arc<StdMutex<Vec<u8>>>);
impl std::io::Write for Log {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

async fn until(what: &str, f: impl Fn() -> bool) {
    for _ in 0..3000 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("timed out waiting for: {what}");
}

/// From the page's button to the push, through the ops the Mac's sync
/// uses; nothing private in the log at its most talkative.
#[tokio::test]
async fn told_once_when_the_build_is_out() {
    let log = Log::default();
    let l = log.clone();
    let _quiet = tracing::subscriber::set_default(tracing_subscriber::fmt().with_max_level(tracing::Level::TRACE).with_writer(move || l.clone()).finish());
    let dir = tmp();
    let clock = Arc::new(AtomicU64::new(T0));
    let mut s = signup(&dir, Arc::new(Fake::default()), clock);
    s.push = Some(pusher(&dir.join(DIR), &[QUICK, QUICK]));
    let s = Arc::new(s);
    tokio::spawn(push::run(s.clone()));
    // The first: a bad moment, then taken. The second: gone.
    let (svc, gone) = (Service::start(&[500, 201]).await, Service::start(&[410]).await);
    let (id, token) = one(&s).await;
    for to in [svc.at("secret-a"), gone.at("secret-b")] {
        assert_eq!(ask_to_be_told(&s, &token, &to), (200, json!({"kept": true})));
    }
    s.op("signup-report", &json!({"apple_used": 11, "results": [{"id": id, "stage": "registered"}]})).await.unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(svc.got().is_empty() && gone.got().is_empty(), "registered isn't done");
    s.op("signup-release", &release(id)).await.unwrap();
    until("both forgotten", || s.snapshot().entries[0].tell.is_empty()).await;
    assert_eq!((svc.got().len(), gone.got().len()), (2, 1));
    // The next build is no news to them.
    s.op("signup-pull", &json!({"out": {"version": "1.0.1", "build": "612211200", "url": URL}})).await.unwrap();
    s.op("signup-release", &release(id)).await.unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!((svc.got().len(), gone.got().len()), (2, 1));
    let saved = std::fs::read_to_string(dir.join(DIR).join("state.json")).unwrap();
    assert!(!saved.contains("secret-") && !saved.contains("\"tell\""), "deleted");
    let log = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    assert!(log.contains("told through the stand-in") && log.contains("that subscription is over"), "{log}");
    for secret in ["secret-", &token, "vapid t="] {
        assert!(!log.contains(secret), "{secret} in the log: {log}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn a_push_service_that_hangs_holds_up_nothing() {
    let dir = tmp();
    let mut s = signup(&dir, Arc::new(Fake::default()), Arc::new(AtomicU64::new(T0)));
    s.push = Some(pusher(&dir.join(DIR), &[QUICK, QUICK]));
    let s = Arc::new(s);
    tokio::spawn(push::run(s.clone()));
    let svc = Service::start(&[0; 10]).await;
    let (id, token) = one(&s).await;
    ask_to_be_told(&s, &token, &svc.at("x"));
    // Apple refuses it: also something to tell. The op doesn't wait.
    let op = json!({"apple_used": 11, "results": [{"id": id, "stage": "failed", "note": "no"}]});
    tokio::time::timeout(Duration::from_millis(300), s.op("signup-report", &op)).await.expect("the sync isn't held up").unwrap();
    assert_eq!(get(&s, &format!("/s/{token}/state")).1, r#"{"state":"refused"}"#);
    until("given up", || s.snapshot().entries[0].tell.is_empty()).await;
    assert_eq!(svc.got().len(), 3, "the first try and one after each wait");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn a_restart_carries_on() {
    let dir = tmp();
    let svc = Service::start(&[]).await;
    {
        // Out, but the process ends before anyone's told.
        let mut s = signup(&dir, Arc::new(Fake::default()), Arc::new(AtomicU64::new(T0)));
        s.push = Some(pusher(&dir.join(DIR), &[]));
        let (id, token) = one(&s).await;
        ask_to_be_told(&s, &token, &svc.at("x"));
        s.op("signup-report", &json!({"apple_used": 11, "results": [{"id": id, "stage": "registered"}]})).await.unwrap();
        s.op("signup-release", &release(id)).await.unwrap();
    }
    let mut s = signup(&dir, Arc::new(Fake::default()), Arc::new(AtomicU64::new(T0)));
    s.push = Some(pusher(&dir.join(DIR), &[]));
    let s = Arc::new(s);
    tokio::spawn(push::run(s.clone()));
    until("told", || s.snapshot().entries[0].tell.is_empty()).await;
    assert_eq!(svc.got().len(), 1);
    std::fs::remove_dir_all(&dir).unwrap();
}

// --- the state, both ways ------------------------------------------------------------------

/// A sign-up and the state as guild-admind read them before this.
#[derive(serde::Serialize, serde::Deserialize)]
struct OldEntry {
    id: u64,
    udid: String,
    product: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    aci: String,
    #[serde(default)]
    who: String,
    at: u64,
    new: bool,
    stage: Stage,
    #[serde(default)]
    note: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    page: String,
}
#[derive(serde::Serialize, serde::Deserialize)]
struct OldState {
    #[serde(default)]
    key: String,
    #[serde(default)]
    entries: Vec<OldEntry>,
    #[serde(default)]
    apple_used: Option<u32>,
    #[serde(default)]
    asks: Vec<(String, u64)>,
    #[serde(default)]
    used: Vec<(String, u64)>,
    #[serde(default)]
    release: Option<state::Release>,
    #[serde(default)]
    stop_told: bool,
    #[serde(default)]
    full_told: u64,
    #[serde(default)]
    next_id: u64,
}

#[test]
fn the_state_reads_both_ways() {
    let mut st = State { key: "k".repeat(64), ..opened() };
    let (e, _) = sign_up(&mut st, &u(1), T0, &lim()).unwrap();
    let plain = serde_json::to_value(&st).unwrap();
    assert!(!plain.to_string().contains("tell"), "nobody asked: the file's as it was");
    // Today's file, through the old code and into ours.
    let old: OldState = serde_json::from_value(plain.clone()).unwrap();
    let old = serde_json::to_value(&old).unwrap();
    assert_eq!(old, plain);
    assert_eq!(serde_json::from_value::<State>(old).unwrap(), st);
    // Ours with someone waiting, put back to the old: all but that is kept.
    assert!(st.tell(&e.page, Endpoint(APPLE.into())));
    let new = serde_json::to_value(&st).unwrap();
    assert_eq!(new["entries"][0]["tell"], json!([APPLE]));
    assert_eq!(serde_json::from_value::<State>(new.clone()).unwrap(), st);
    let back: OldState = serde_json::from_value(new).unwrap();
    assert_eq!(serde_json::to_value(&back).unwrap(), plain);
}

// --- the scripts ---------------------------------------------------------------------------

/// The two scripts against stand-in browsers, in macOS's own JavaScript
/// shell (skipped elsewhere). A real browser's part is in the design note.
#[test]
fn the_scripts_in_a_stand_in_browser() {
    let jsc = "/System/Library/Frameworks/JavaScriptCore.framework/Versions/Current/Helpers/jsc";
    if !Path::new(jsc).exists() {
        eprintln!("no jsc here: skipped");
        return;
    }
    let dir = tmp();
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/devbot/signup");
    let file = dir.join("t.js");
    let q = |p: PathBuf| json!(p.to_str().unwrap()).to_string();
    std::fs::write(&file, format!("const PAGE_JS = readFile({}), WORKER_JS = readFile({});\n{}", q(src.join("page.js")), q(src.join("worker.js")), include_str!("scripts.js"))).unwrap();
    let o = std::process::Command::new(jsc).arg(&file).output().unwrap();
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(o.status.success() && out.trim_end().ends_with("all passed"), "{out}{}", String::from_utf8_lossy(&o.stderr));
    std::fs::remove_dir_all(&dir).unwrap();
}
