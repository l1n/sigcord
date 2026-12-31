//! ios-sync: Apple's API against a stand-in on this machine (the token
//! checked with the key's public half), and whole syncs against the real
//! server half in-process (its sends recorded by a stand-in signal-cli, its
//! sign-up pages read as Safari would), with Apple and the build faked.

use super::asc::{self, AppleError, Asc, Devices, Registered};
use super::*;
use crate::devbot::signup::profile::Answer;
use crate::devbot::signup::state::{Entry, Stage};
use crate::devbot::signup::{web, Config, Signup};
use crate::devbot::Rpc;
use base64::Engine as _;
use ring::signature::{EcdsaKeyPair, KeyPair, UnparsedPublicKey, ECDSA_P256_SHA256_FIXED, ECDSA_P256_SHA256_FIXED_SIGNING};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const G: &str = "RkFLRS1VUERBVEUtR1JPVVAtSUQtRk9SLVRFU1RTMDA=";
const ME: &str = "0b0b0b0b-0000-4000-8000-000000000042";
const TESS: &str = "aaaaaaaa-1111-4111-8111-111111111111";
const OLLY: &str = "bbbbbbbb-2222-4222-8222-222222222222";
/// The developer's notes: by default the bot's Note to Self.
const NOTES: &str = "self";
const KEY_ID: &str = "TESTKEY001";
const ISSUER: &str = "57246542-96fe-1a63-e053-0824d011072a";
const T0: u64 = 1_797_768_000;
const OTA: &str = "https://example.org/ota";

fn u(n: u32) -> String {
    format!("00008110-{n:016X}")
}

/// A throwaway P-256 key, as a .p8 file's text, and its public half.
fn key() -> (String, Vec<u8>) {
    let rng = ring::rand::SystemRandom::new();
    let der = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
    let pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, der.as_ref(), &rng).unwrap();
    let b = base64::engine::general_purpose::STANDARD.encode(der.as_ref());
    let lines: Vec<String> = b.as_bytes().chunks(64).map(|c| String::from_utf8(c.to_vec()).unwrap()).collect();
    (format!("-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----\n", lines.join("\n")), pair.public_key().as_ref().to_vec())
}

/// The token's parts, its signature checked.
fn check_token(token: &str, public: &[u8]) -> (Value, Value) {
    let parts: Vec<&str> = token.split('.').collect();
    assert_eq!(parts.len(), 3);
    let d = |s: &str| base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(s).unwrap();
    UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, public).verify(format!("{}.{}", parts[0], parts[1]).as_bytes(), &d(parts[2])).expect("signed by the key");
    (serde_json::from_slice(&d(parts[0])).unwrap(), serde_json::from_slice(&d(parts[1])).unwrap())
}

#[test]
fn the_token_is_what_apple_asks_for() {
    let (pem, public) = key();
    let a = Asc::new("http://127.0.0.1:9", &pem, KEY_ID, ISSUER).unwrap();
    let (head, claims) = check_token(&a.token(T0).unwrap(), &public);
    assert_eq!(head, json!({"alg": "ES256", "kid": KEY_ID, "typ": "JWT"}));
    assert_eq!(claims, json!({"iss": ISSUER, "iat": T0, "exp": T0 + 600, "aud": "appstoreconnect-v1"}));
    // Refused, never quoting the key.
    for (base, pem2, id, iss, why) in [
        ("https://example.org", pem.as_str(), KEY_ID, ISSUER, "not Apple's"),
        ("http://127.0.0.1:9", pem.as_str(), "short", ISSUER, "KEY_ID"),
        ("http://127.0.0.1:9", pem.as_str(), KEY_ID, "nope", "ISSUER"),
        ("http://127.0.0.1:9", "-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----", KEY_ID, ISSUER, "isn't an App Store Connect key"),
        ("http://127.0.0.1:9", "hello", KEY_ID, ISSUER, ".p8"),
    ] {
        let e = Asc::new(base, pem2, id, iss).err().unwrap();
        assert!(e.contains(why), "{e}");
        assert!(!e.contains("BEGIN"));
    }
    assert_eq!(asc::mask("A device with number '00008110-00000000000000AB' already exists", &u(0xab)), "A device with number '…00AB' already exists");
    assert_eq!(asc::mask("lower 00008110-00000000000000ab here", &u(0xab)), "lower …00AB here");
}

/// Apple, as far as these calls go: a device list in two pages, and
/// registering. Every request's token is checked.
struct FakeApple {
    public: Vec<u8>,
    devices: Mutex<Vec<(String, String)>>,
    /// Answer every request with this status.
    status: Mutex<Option<u16>>,
    posts: Mutex<Vec<Value>>,
}

async fn fake_apple(public: Vec<u8>, devices: Vec<(String, String)>) -> (String, Arc<FakeApple>) {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let f = Arc::new(FakeApple { public, devices: Mutex::new(devices), status: Mutex::new(None), posts: Mutex::new(vec![]) });
    let (f2, base2) = (f.clone(), base.clone());
    tokio::spawn(async move {
        loop {
            let (mut sock, _) = l.accept().await.unwrap();
            let (f, base) = (f2.clone(), base2.clone());
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                let h = loop {
                    let n = sock.read(&mut chunk).await.unwrap();
                    buf.extend_from_slice(&chunk[..n]);
                    if let Ok(Some(h)) = crate::http::parse_head(&buf) {
                        break h;
                    }
                };
                let len = h.content_length.unwrap_or(0);
                while buf.len() < h.end + len {
                    let n = sock.read(&mut chunk).await.unwrap();
                    buf.extend_from_slice(&chunk[..n]);
                }
                let head = String::from_utf8_lossy(&buf[..h.end]).to_string();
                let auth = head.lines().find_map(|l| l.strip_prefix("authorization: Bearer ").or_else(|| l.strip_prefix("Authorization: Bearer "))).unwrap().trim().to_string();
                check_token(&auth, &f.public);
                let (status, body) = if let Some(s) = *f.status.lock().unwrap() {
                    (s, json!({"errors": [{"status": s.to_string(), "code": "NOT_AUTHORIZED", "detail": "no"}]}))
                } else if h.method == "GET" {
                    assert!(h.path.starts_with("/v1/devices?filter[platform]=IOS&limit=200"), "{}", h.path);
                    let all = f.devices.lock().unwrap().clone();
                    let page2 = h.path.contains("cursor=2");
                    let (from, to) = if page2 { (2.min(all.len()), all.len()) } else { (0, 2.min(all.len())) };
                    let data: Vec<Value> = all[from..to].iter().map(|(u, c)| json!({"type": "devices", "id": "X", "attributes": {"udid": u, "deviceClass": c, "status": "ENABLED"}})).collect();
                    let mut v = json!({"data": data, "links": {}});
                    if !page2 && all.len() > 2 {
                        v["links"]["next"] = json!(format!("{base}/v1/devices?filter[platform]=IOS&limit=200&cursor=2"));
                    }
                    (200, v)
                } else {
                    let req: Value = serde_json::from_slice(&buf[h.end..h.end + len]).unwrap();
                    f.posts.lock().unwrap().push(req.clone());
                    let udid = req["data"]["attributes"]["udid"].as_str().unwrap().to_string();
                    let mut d = f.devices.lock().unwrap();
                    if d.iter().any(|(x, _)| *x == udid) {
                        (409, json!({"errors": [{"status": "409", "code": "ENTITY_ERROR.ATTRIBUTE.INVALID", "detail": format!("A device with number '{udid}' already exists on this team.")}]}))
                    } else if udid.ends_with("BAD") {
                        (409, json!({"errors": [{"status": "409", "code": "ENTITY_ERROR.ATTRIBUTE.INVALID", "detail": format!("An invalid value '{udid}' was provided.")}]}))
                    } else {
                        d.push((udid, "IPHONE".into()));
                        (201, json!({"data": {"type": "devices", "id": "NEW"}}))
                    }
                };
                let b = body.to_string();
                let out = format!("HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{b}", b.len());
                let _ = sock.write_all(out.as_bytes()).await;
            });
        }
    });
    (base, f)
}

#[tokio::test]
async fn apples_devices_and_registering() {
    let (pem, public) = key();
    let (base, apple) = fake_apple(public, vec![(u(1), "IPHONE".into()), (u(2), "IPAD".into()), (u(3), "IPHONE".into()), (u(4).to_lowercase(), "UNKNOWN".into())]).await;
    let a = Asc::new(&base, &pem, KEY_ID, ISSUER).unwrap();
    let d = a.devices(T0).await.unwrap();
    assert_eq!(d.udids, [u(1), u(2), u(3), u(4)].into_iter().collect(), "both pages, upper case");
    assert_eq!(d.iphones, 3, "the iPad doesn't count; an unknown class does");
    assert_eq!(a.register(&u(5), "sigcord t-aaaaaaaa iPhone17,1", T0).await, Ok(Registered::New));
    assert_eq!(apple.posts.lock().unwrap()[0], json!({"data": {"type": "devices", "attributes": {"name": "sigcord t-aaaaaaaa iPhone17,1", "platform": "IOS", "udid": u(5)}}}));
    assert_eq!(a.register(&u(1), "x", T0).await, Ok(Registered::AlreadyThere));
    let bad = "00008110-0000000000000BAD";
    match a.register(bad, "x", T0).await {
        Err(AppleError::Refused(e)) => assert!(e.contains("HTTP 409, ENTITY_ERROR.ATTRIBUTE.INVALID") && e.contains("'…0BAD'") && !e.contains(bad), "{e}"),
        other => panic!("{other:?}"),
    }
    *apple.status.lock().unwrap() = Some(403);
    assert!(matches!(a.devices(T0).await, Err(AppleError::Key(_))));
    *apple.status.lock().unwrap() = Some(503);
    assert!(matches!(a.register(&u(6), "x", T0).await, Err(AppleError::Down(_))));
}

// --- whole syncs ------------------------------------------------------------------

#[derive(Default)]
struct Rec {
    sent: Mutex<Vec<(String, String)>>,
    members: Vec<String>,
}

#[async_trait]
impl Rpc for Rec {
    async fn call(&self, method: &str, params: Value, _: Duration) -> Result<Value, String> {
        match method {
            "listGroups" => Ok(json!([{"id": G, "members": self.members.iter().map(|m| json!({"uuid": m})).collect::<Vec<_>>()}])),
            "send" => {
                let to = params["recipient"][0].as_str().map(String::from).unwrap_or_else(|| {
                    if params["noteToSelf"] == true {
                        return NOTES.into();
                    }
                    assert_eq!(params["groupId"], G);
                    "group".into()
                });
                self.sent.lock().unwrap().push((to, params["message"].as_str().unwrap().into()));
                Ok(json!({"timestamp": 1}))
            }
            m => Err(format!("no {m}")),
        }
    }
}

struct Fake {
    server: Signup,
    rec: Arc<Rec>,
    ops: Vec<String>,
    /// Every request to the server, whole.
    reqs: Vec<Value>,
    apple: Devices,
    apple_fail: Option<AppleError>,
    registered: Vec<String>,
    builds: u32,
    build_fails: bool,
    /// UDIDs automatic signing leaves out of the next build's profile.
    leave_out: BTreeSet<String>,
    profile: BTreeSet<String>,
    uploads: u32,
}

#[async_trait]
impl World for Fake {
    async fn ctl(&mut self, req: Value) -> Result<Value, String> {
        self.ops.push(req["op"].as_str().unwrap().into());
        self.reqs.push(req.clone());
        crate::devbot::answer_with(self.rec.as_ref(), Some(&self.server), None, &req).await
    }
    async fn apple_devices(&mut self) -> Result<Devices, AppleError> {
        match &self.apple_fail {
            Some(e) => Err(e.clone()),
            None => Ok(self.apple.clone()),
        }
    }
    async fn apple_register(&mut self, udid: &str, name: &str) -> Result<Registered, AppleError> {
        assert!(name.starts_with("sigcord t-") && !name.contains(udid));
        if udid.ends_with("BAD") {
            return Err(AppleError::Refused("ENTITY_ERROR.ATTRIBUTE.INVALID".into()));
        }
        self.registered.push(udid.into());
        self.apple.udids.insert(udid.into());
        self.apple.iphones += 1;
        Ok(Registered::New)
    }
    async fn build(&mut self) -> Result<Ipa, String> {
        if self.build_fails {
            return Err("xcodebuild: No Accounts".into());
        }
        self.builds += 1;
        // Automatic signing puts every device at Apple in the profile.
        self.profile = self.apple.udids.difference(&self.leave_out).cloned().collect();
        Ok(Ipa { path: "/nowhere.ipa".into(), version: "1.0.0".into(), build: format!("61220{}", self.builds) })
    }
    async fn profile_udids(&mut self, _: &Ipa) -> Result<BTreeSet<String>, String> {
        Ok(self.profile.clone())
    }
    async fn upload(&mut self, _: &Ipa) -> Result<(), String> {
        self.uploads += 1;
        Ok(())
    }
}

impl Fake {
    fn new(dir: &Path, clock: Arc<AtomicU64>, apple: &[String]) -> Fake {
        let rec = Arc::new(Rec { members: vec![TESS.into(), OLLY.into()], ..Default::default() });
        let cfg = Config::parse(&format!(r#"{{"public_url": "https://example.org/su", "update_group": "{G}", "floor": 80}}"#)).unwrap();
        let server = Signup::open(cfg, dir, rec.clone(), ME).unwrap().with_clock(Arc::new(move || clock.load(Ordering::SeqCst)));
        Fake {
            server,
            rec,
            ops: vec![],
            reqs: vec![],
            apple: Devices { udids: apple.iter().cloned().collect(), iphones: apple.len() as u32 },
            apple_fail: None,
            registered: vec![],
            builds: 0,
            build_fails: false,
            leave_out: BTreeSet::new(),
            profile: BTreeSet::new(),
            uploads: 0,
        }
    }
    /// A tester's iPhone, all the way into the server's queue through the
    /// open page's profile: its page's token.
    fn sign_up(&self, udid: &str, now: u64) -> String {
        let lim = self.server.cfg.limits.clone();
        self.server.with(|st| {
            let (v, c) = st.visit(&crate::devbot::signup::secret(1), now);
            let a = Answer { udid: udid.into(), product: "iPhone15,2".into(), version: String::new(), challenge: c, scanned: false };
            st.answer(&v, &a, crate::devbot::signup::secret(2), now, &lim).unwrap().0.page
        })
    }
    /// What the sign-up's page says (its title), and the page.
    fn page(&self, token: &str) -> (String, String) {
        let html = String::from_utf8(web::respond(&self.server, "GET", &format!("/s/{token}"), b"").0.body).unwrap();
        let i = html.find("<h1>").unwrap() + 4;
        (html[i..i + html[i..].find("</h1>").unwrap()].to_string(), html)
    }
    fn sent(&mut self) -> Vec<(String, String)> {
        std::mem::take(&mut *self.rec.sent.lock().unwrap())
    }
    fn stage(&self, udid: &str) -> Stage {
        self.server.snapshot().entries.iter().rev().find(|e| e.udid == udid).unwrap().stage
    }
}

fn settings() -> Settings {
    Settings { stop: 20, daily_cap: 2, ota_url: OTA.into(), retry_secs: 3600, dry_run: false, force: false, release: false }
}

fn tmp() -> PathBuf {
    let d = std::env::temp_dir().join(format!("sg-iossync-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// The iPhones that have a build get each release, with nobody new waiting.
#[tokio::test]
async fn a_release_reaches_the_iphones_that_have_the_last_one() {
    let dir = tmp();
    let clock = Arc::new(AtomicU64::new(T0));
    let mut w = Fake::new(&dir, clock.clone(), &[u(100)]);
    let mut local = Local::default();
    let release = Settings { release: true, ..settings() };

    // Nobody has one yet: nothing is built or posted.
    sync(&mut w, &release, &mut local, T0).await.unwrap();
    assert_eq!((w.builds, w.sent().len()), (0, 0));

    w.sign_up(&u(1), T0);
    sync(&mut w, &settings(), &mut local, T0 + 60).await.unwrap();
    let first = local.uploaded.clone().unwrap().build;
    w.sent();
    w.ops.clear();

    // Asked what it would do, it does nothing.
    sync(&mut w, &Settings { dry_run: true, ..release.clone() }, &mut local, T0 + 90).await.unwrap();
    assert_eq!((w.builds, w.ops.clone()), (1, vec!["signup-pull".to_string()]));
    w.ops.clear();

    // Even after a build that failed a moment ago.
    local.build_failed_at = Some(T0 + 100);
    sync(&mut w, &release, &mut local, T0 + 120).await.unwrap();
    assert_eq!(w.ops, ["signup-pull", "signup-release"]);
    assert_eq!((w.builds, w.uploads), (2, 2));
    let up = local.uploaded.clone().unwrap();
    assert!(up.announced && up.build != first && up.udids.contains(&u(1)));
    let sent = w.sent();
    assert_eq!(sent.iter().map(|(to, _)| to.as_str()).collect::<Vec<_>>(), ["group", NOTES]);
    assert_eq!(sent[0].1, format!("sigcord update ios 1.0.0 ({})\n{OTA}/index.html", up.build));

    // A plain run after it has nothing to do.
    w.ops.clear();
    sync(&mut w, &settings(), &mut local, T0 + 180).await.unwrap();
    assert_eq!((w.builds, w.ops.clone()), (2, vec!["signup-pull".to_string()]));

    // Somebody new waits at a release: one build has them both.
    w.sign_up(&u(2), T0 + 200);
    w.sent();
    sync(&mut w, &release, &mut local, T0 + 240).await.unwrap();
    assert_eq!((w.builds, w.stage(&u(2))), (3, Stage::Told));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn a_sign_up_from_queue_to_install_link() {
    let dir = tmp();
    let clock = Arc::new(AtomicU64::new(T0));
    let mut w = Fake::new(&dir, clock.clone(), &[u(100), u(101)]);
    let s = settings();
    let mut local = Local::default();

    // The first run opens sign-ups: Apple's count reaches the server.
    sync(&mut w, &s, &mut local, T0).await.unwrap();
    assert_eq!(w.ops, ["signup-pull", "signup-report"]);
    assert_eq!(w.server.snapshot().apple_used, Some(2));
    // Then, with nothing waiting: one request, so one ssh connection.
    w.ops.clear();
    sync(&mut w, &s, &mut local, T0).await.unwrap();
    assert_eq!(w.ops, ["signup-pull"]);
    assert!(w.sent().is_empty());

    // A tester signs up: registered at Apple, built, uploaded, announced, told.
    w.sign_up(&u(1), T0);
    w.sent();
    w.ops.clear();
    sync(&mut w, &s, &mut local, T0 + 60).await.unwrap();
    assert_eq!(w.ops, ["signup-pull", "signup-report", "signup-release"]);
    assert_eq!(w.registered, [u(1)]);
    assert_eq!((w.builds, w.uploads), (1, 1));
    assert_eq!(w.stage(&u(1)), Stage::Told);
    let sent = w.sent();
    assert_eq!(sent.iter().map(|(to, _)| to.as_str()).collect::<Vec<_>>(), [NOTES, "group", NOTES], "the tester hears nothing over Signal: {sent:?}");
    assert_eq!(sent[0].1, "Registered at Apple: iPhone15,2 …0001. Building next.");
    assert_eq!(sent[1].1, format!("sigcord update ios 1.0.0 (612201)\n{OTA}/index.html"));
    assert!(sent[2].1.starts_with("iOS build out: sigcord 1.0.0 (612201)") && sent[2].1.contains("Its sign-up pages now offer it: iPhone15,2 …0001."), "{}", sent[2].1);
    let up = local.uploaded.clone().unwrap();
    assert!(up.announced && up.build == "612201" && up.udids.contains(&u(1)));

    // A second tester whose iPhone Apple already had (and so the build
    // has): no registering, no build, no notice; just their link.
    w.sign_up(&u(100), T0 + 120);
    w.sent();
    w.ops.clear();
    sync(&mut w, &s, &mut local, T0 + 180).await.unwrap();
    assert_eq!(w.ops, ["signup-pull", "signup-report", "signup-release"]);
    assert_eq!((w.registered.len(), w.builds), (1, 1));
    assert_eq!(w.stage(&u(100)), Stage::Told);
    let sent = w.sent();
    assert_eq!(sent.iter().map(|(to, _)| to.as_str()).collect::<Vec<_>>(), [NOTES, NOTES]);
    assert!(sent[0].1.contains("(Apple had it already)"), "{}", sent[0].1);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn caps_stops_and_refusals() {
    let dir = tmp();
    let clock = Arc::new(AtomicU64::new(T0));
    // 18 at Apple already; the stop is at 20.
    let mut w = Fake::new(&dir, clock, &(200..218).map(u).collect::<Vec<_>>());
    let s = settings();
    let mut local = Local::default();
    sync(&mut w, &s, &mut local, T0).await.unwrap();
    // The server's count behind Apple's (a sign-up between syncs): the
    // Mac's own stop, from Apple's count, is what holds.
    w.server.with(|st| st.apple_used = Some(5));
    w.sign_up(&u(1), T0);
    w.sign_up("00008110-0000000000000BAD", T0);
    w.sign_up(&u(2), T0);
    w.sent();
    sync(&mut w, &s, &mut local, T0 + 1).await.unwrap();
    // u(1) registered (19), the bad one refused, u(2) registered (20).
    assert_eq!(w.registered, [u(1), u(2)]);
    assert_eq!(w.stage("00008110-0000000000000BAD"), Stage::Failed);
    let sent = w.sent();
    assert!(sent.iter().any(|(to, t)| to == NOTES && t.starts_with("Apple refused") && t.contains("ENTITY_ERROR")), "{sent:?}");
    assert!(sent.iter().any(|(to, t)| to == NOTES && t.starts_with("iPhone sign-ups have stopped: 20")), "the server says so at the stop: {sent:?}");
    // Past the stop, nothing more is registered, whatever the server says.
    w.server.with(|st| st.apple_used = Some(5));
    w.sign_up(&u(3), T0 + 10);
    w.sent();
    sync(&mut w, &s, &mut local, T0 + 11).await.unwrap();
    assert_eq!(w.registered.len(), 2);
    assert_eq!(w.stage(&u(3)), Stage::Queued);
    let sent = w.sent();
    assert!(sent.len() == 1 && sent[0].1.starts_with("iPhone sign-up held on the Mac: iPhone15,2 …0003: Apple counts the stop"), "{sent:?}");
    sync(&mut w, &s, &mut local, T0 + 12).await.unwrap();
    assert!(w.sent().is_empty(), "held: told once");
    std::fs::remove_dir_all(&dir).unwrap();

    // Today's cap on this Mac (2), whatever the server's.
    let dir = tmp();
    let mut w = Fake::new(&dir, Arc::new(AtomicU64::new(T0)), &[]);
    let mut local = Local::default();
    sync(&mut w, &s, &mut local, T0).await.unwrap();
    for n in 1..=3 {
        w.sign_up(&u(n), T0);
    }
    w.sent();
    sync(&mut w, &s, &mut local, T0 + 1).await.unwrap();
    assert_eq!(w.registered.len(), 2);
    assert_eq!(w.stage(&u(3)), Stage::Queued);
    assert!(w.sent().iter().any(|(to, t)| to == NOTES && t.contains("…0003: the Mac's cap of 2 a day")));
    sync(&mut w, &s, &mut local, T0 + 86_400).await.unwrap();
    assert_eq!(w.registered.len(), 3, "tomorrow");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn failures_are_told_once_and_retried() {
    let dir = tmp();
    let mut w = Fake::new(&dir, Arc::new(AtomicU64::new(T0)), &[]);
    let s = settings();
    let mut local = Local::default();
    // The key refused: the developer hears once; the queue waits.
    w.apple_fail = Some(AppleError::Key("HTTP 403".into()));
    assert!(sync(&mut w, &s, &mut local, T0).await.unwrap_err().contains("key was refused"));
    assert!(sync(&mut w, &s, &mut local, T0 + 60).await.is_err());
    let sent = w.sent();
    assert_eq!(sent.len(), 1);
    assert!(sent[0].0 == NOTES && sent[0].1.contains("Admin role"), "{sent:?}");
    // Apple down: an error, nobody bothered.
    w.apple_fail = Some(AppleError::Down("timeout".into()));
    assert!(sync(&mut w, &s, &mut local, T0 + 120).await.is_err());
    assert!(w.sent().is_empty());
    w.apple_fail = None;
    sync(&mut w, &s, &mut local, T0 + 180).await.unwrap();

    // The build fails: told once, retried after an hour (or --force).
    w.sign_up(&u(1), T0 + 200);
    w.sent();
    w.build_fails = true;
    assert!(sync(&mut w, &s, &mut local, T0 + 300).await.is_err());
    assert_eq!(w.stage(&u(1)), Stage::Registered);
    let sent = w.sent();
    assert_eq!(sent.len(), 2, "registered, then the failed build: {sent:?}");
    assert!(sent[1].1.contains("build for 1 signed-up iPhone(s) failed"), "{sent:?}");
    sync(&mut w, &s, &mut local, T0 + 400).await.unwrap();
    assert_eq!(w.builds, 0, "waiting before trying again");
    w.build_fails = false;
    sync(&mut w, &s, &mut local, T0 + 300 + 3600).await.unwrap();
    assert_eq!((w.builds, w.stage(&u(1))), (1, Stage::Told));
    assert!(!local.build_fail_told);

    // A build whose profile leaves an iPhone out: that tester isn't told.
    w.sign_up(&u(2), T0 + 5000);
    w.leave_out.insert(u(2));
    w.sent();
    sync(&mut w, &s, &mut local, T0 + 5001).await.unwrap();
    assert_eq!(w.stage(&u(2)), Stage::Registered);
    let sent = w.sent();
    assert!(sent.iter().any(|(to, t)| to == NOTES && t.contains("leaves out 1 signed-up iPhone(s)") && t.contains("…0002") && !t.contains(&u(2))), "{sent:?}");
    assert!(sent.iter().all(|(to, _)| to == NOTES || to == "group"));
    // No build after build for it (each posts a notice): it waits for --force.
    let builds = w.builds;
    sync(&mut w, &s, &mut local, T0 + 6000).await.unwrap();
    sync(&mut w, &s, &mut local, T0 + 99_000).await.unwrap();
    assert_eq!(w.builds, builds);
    assert!(w.sent().is_empty());
    w.leave_out.clear();
    sync(&mut w, &Settings { force: true, ..settings() }, &mut local, T0 + 99_100).await.unwrap();
    assert_eq!((w.builds, w.stage(&u(2))), (builds + 1, Stage::Told));
    assert!(local.left_out.is_empty());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// What each sync does shows on the sign-up's page: waiting, building
/// (registered, or a failed build waiting to be tried again), then the
/// install link. The pull says which build is out, so a page told before
/// the server knew the build offers it too.
#[tokio::test]
async fn the_pages_follow_each_sync() {
    let dir = tmp();
    let mut w = Fake::new(&dir, Arc::new(AtomicU64::new(T0)), &[u(100)]);
    let s = settings();
    let mut local = Local::default();
    sync(&mut w, &s, &mut local, T0).await.unwrap();
    assert_eq!(w.reqs[0], json!({"op": "signup-pull"}), "no build out yet");

    let page = w.sign_up(&u(1), T0 + 10);
    assert_eq!(w.page(&page).0, "Waiting to be registered");
    // Registered, but the build fails: still building, as far as the
    // tester can tell, until the retry works.
    w.build_fails = true;
    assert!(sync(&mut w, &s, &mut local, T0 + 20).await.is_err());
    assert_eq!(w.page(&page).0, "Building sigcord for your iPhone");
    w.build_fails = false;
    sync(&mut w, &s, &mut local, T0 + 20 + 3600).await.unwrap();
    let (title, html) = w.page(&page);
    assert_eq!(title, "Install sigcord");
    assert!(html.contains(&format!("href=\"{OTA}/index.html\"")) && html.contains("sigcord 1.0.0 (build 612201)"), "{html}");

    // The same iPhone again: its page offers the build at once, and the
    // Mac has nothing to do.
    w.sent();
    w.ops.clear();
    assert_eq!(w.sign_up(&u(1), T0 + 4000), page);
    assert_eq!(w.page(&page).0, "Install sigcord");
    sync(&mut w, &s, &mut local, T0 + 4001).await.unwrap();
    assert_eq!((w.ops.as_slice(), w.builds), (["signup-pull".to_string()].as_slice(), 1));
    // Each pull now says which build is out.
    assert_eq!(w.reqs.last().unwrap()["out"], json!({"version": "1.0.0", "build": "612201", "url": format!("{OTA}/index.html")}));

    // One Apple had (so the last build has it): released without a build.
    let had = w.sign_up(&u(100), T0 + 5000);
    assert_eq!(w.page(&had).0, "Waiting to be registered");
    sync(&mut w, &s, &mut local, T0 + 5001).await.unwrap();
    assert_eq!((w.page(&had).0.as_str(), w.builds), ("Install sigcord", 1));

    // A server that lost the build (as one does that was deployed after its
    // sign-ups were told): the next pull, with nothing waiting, puts it back.
    w.server.with(|st| st.release = None);
    assert_eq!(w.page(&page).0, "Building sigcord for your iPhone");
    w.ops.clear();
    sync(&mut w, &s, &mut local, T0 + 6000).await.unwrap();
    assert_eq!(w.ops, ["signup-pull"], "still one connection");
    assert_eq!(w.page(&page).0, "Install sigcord");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A queue from before the open link: sign-ups with who asked, which were
/// promised the link over Signal. The new sync reads them, names their
/// devices as before, and they get the link.
#[tokio::test]
async fn sign_ups_from_before_the_open_link() {
    let dir = tmp();
    let mut w = Fake::new(&dir, Arc::new(AtomicU64::new(T0)), &[]);
    let s = settings();
    let mut local = Local::default();
    sync(&mut w, &s, &mut local, T0).await.unwrap();
    w.server.with(|st| {
        st.next_id = 1;
        st.entries.push(Entry { id: 1, udid: u(1), product: "iPhone15,2".into(), version: String::new(), aci: OLLY.into(), who: "Olly".into(), at: T0, new: true, stage: Stage::Queued, note: String::new(), page: String::new(), tell: vec![] });
    });
    w.sent();
    sync(&mut w, &s, &mut local, T0 + 1).await.unwrap();
    assert_eq!(w.registered, [u(1)]);
    assert_eq!(w.stage(&u(1)), Stage::Told);
    let sent = w.sent();
    assert_eq!(sent.iter().map(|(to, _)| to.as_str()).collect::<Vec<_>>(), [NOTES, "group", OLLY, NOTES], "{sent:?}");
    assert!(sent[0].1.starts_with("Registered at Apple: Olly (bbbbbbbb…)'s iPhone15,2 …0001"), "{}", sent[0].1);
    assert!(sent[2].1.contains(&format!("{OTA}/index.html")));
    assert!(sent[3].1.contains("Sent the install link to: Olly (bbbbbbbb…)."), "{}", sent[3].1);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn a_dry_run_changes_nothing() {
    let dir = tmp();
    let mut w = Fake::new(&dir, Arc::new(AtomicU64::new(T0)), &[]);
    let mut local = Local::default();
    sync(&mut w, &settings(), &mut local, T0).await.unwrap();
    w.sign_up(&u(1), T0);
    w.sent();
    w.ops.clear();
    // A build out: a dry run doesn't tell the server even that.
    local.uploaded = Some(Uploaded { version: "1.0.0".into(), build: "612201".into(), udids: BTreeSet::new(), announced: true });
    let before = local.clone();
    sync(&mut w, &Settings { dry_run: true, ..settings() }, &mut local, T0 + 1).await.unwrap();
    assert_eq!(w.ops, ["signup-pull"]);
    assert!(w.reqs.iter().all(|r| r.get("out").is_none()));
    assert!(w.registered.is_empty() && w.builds == 0 && w.sent().is_empty());
    assert_eq!(local, before);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn quoting_names_and_profiles() {
    use super::real::{ipa_name, provisioned, rq, sq};
    assert_eq!(sq("it's"), r#"'it'\''s'"#);
    assert_eq!(rq("~/a b/c"), r#""$HOME"/'a b/c'"#);
    assert_eq!(rq("/srv/x;rm"), "'/srv/x;rm'");
    assert_eq!(rq("~"), "\"$HOME\"");
    assert_eq!(ipa_name("sigcord-1.0.0-612201030.ipa"), Some(("1.0.0".into(), "612201030".into())));
    assert_eq!(ipa_name("sigcord-1.0.0-beta-612201030.ipa"), Some(("1.0.0-beta".into(), "612201030".into())));
    for bad in ["sigcord-1.0.0.ipa", "sigcord--1.ipa", "other-1.0.0-1.ipa", "sigcord-1.0.0-1a.ipa"] {
        assert_eq!(ipa_name(bad), None, "{bad}");
    }
    let xml = format!(
        "<?xml version=\"1.0\"?><plist version=\"1.0\"><dict><key>AppIDName</key><string>x</string><key>CreationDate</key><date>2026-12-20T00:00:00Z</date>\
         <key>DeveloperCertificates</key><array><data>AAAA</data></array><key>ProvisionedDevices</key><array><string>{}</string><string>{}</string></array></dict></plist>",
        u(1).to_lowercase(),
        u(2)
    );
    assert_eq!(provisioned(&xml).unwrap(), [u(1), u(2)].into_iter().collect());
    assert!(provisioned("<plist><dict/></plist>").is_err());
    assert_eq!(device_name(&Pending { id: 1, udid: u(1), product: "iPhone17,1".into(), stage: "queued".into(), requester: "aaaa$aaaa".into() }), "sigcord t-aaaaaaaa iPhone17,1");
}
