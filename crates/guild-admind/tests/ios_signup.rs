//! iPhone sign-ups end to end, as far as they go without Apple, an iPhone
//! or Signal: the real daemon (`--devbot`, on guild-signalcli's fake
//! signal-cli) with `ios-signup.json`, its open sign-up page and the
//! sign-up's own page over HTTP as nginx would pass them on, and the Mac's
//! real `guild-admind ios-sync` against it, with ssh and scp run locally, a
//! stand-in for App Store Connect (its tokens checked with the key's public
//! half) and a stand-in `./dev`.
//!
//! The iPhone's answer is the recorded-format fixture with its challenge
//! swapped for the one the profile carried (the same length; the signature
//! isn't checked, see docs/design/ios-signup.md).

use base64::Engine as _;
use ring::signature::{EcdsaKeyPair, KeyPair, UnparsedPublicKey, ECDSA_P256_SHA256_FIXED, ECDSA_P256_SHA256_FIXED_SIGNING};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[path = "../../guild-core/tests/support/mod.rs"]
mod support;
use support::WAIT;

const BIN: &str = env!("CARGO_BIN_EXE_guild-admind");
const CAROL: &str = "00000000-0000-4000-8000-00000000000c";
const FIXTURE: &[u8] = include_bytes!("fixtures/ios-signup-answer.p7");
const FIXTURE_CHALLENGE: &str = "3c1f0e9a8b7d6c5e4f3a2b1c0d9e8f7a";
const FIXTURE_UDID: &str = "00008120-0000FACEFEED0001";
const HOST: &str = "tester@server.invalid";

fn tmp() -> PathBuf {
    let base = std::env::temp_dir();
    let base = if base.as_os_str().len() > 40 { PathBuf::from("/tmp") } else { base };
    let d = base.join(format!("sgis-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn script(path: &Path, text: &str) {
    std::fs::write(path, text).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn ctl(data: &Path, req: Value) -> Value {
    let o = Command::new(BIN).args(["ctl", "--data"]).arg(data).arg(req.to_string()).output().unwrap();
    assert!(o.status.success(), "{req}: {}", String::from_utf8_lossy(&o.stderr));
    serde_json::from_slice(&o.stdout).unwrap()
}

fn until(what: &str, mut f: impl FnMut() -> bool) {
    let start = Instant::now();
    while !f() {
        assert!(start.elapsed() < WAIT, "timed out waiting for: {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

struct Daemon(std::process::Child);
impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// What the fake signal-cli sent: (to, message).
fn sent(dir: &Path) -> Vec<(String, String)> {
    std::fs::read_to_string(dir.join("sent.jsonl"))
        .unwrap_or_default()
        .lines()
        .map(|l| {
            let v: Value = serde_json::from_str(l).unwrap();
            (v["to"].as_str().unwrap().to_string(), v["message"].as_str().unwrap().to_string())
        })
        .collect()
}

/// One HTTP request to the sign-up pages: status, headers, body.
fn http(port: u16, method: &str, path: &str, body: &[u8]) -> (u16, String, Vec<u8>) {
    let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(c, "{method} {path} HTTP/1.1\r\nHost: example.org\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).unwrap();
    c.write_all(body).unwrap();
    let mut out = Vec::new();
    c.read_to_end(&mut out).unwrap();
    let end = out.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let head = String::from_utf8(out[..end].to_vec()).unwrap();
    let status = head[9..12].parse().unwrap();
    (status, head, out[end + 4..].to_vec())
}

fn between<'a>(s: &'a str, a: &str, b: &str) -> &'a str {
    let i = s.find(a).unwrap() + a.len();
    &s[i..i + s[i..].find(b).unwrap()]
}

/// App Store Connect's devices, as far as ios-sync uses them. Registered
/// UDIDs also go into `devices` (the stand-in `./dev` puts those in the
/// build's profile, as automatic signing does).
fn fake_apple(public: Vec<u8>, devices: PathBuf, posts: Arc<Mutex<Vec<Value>>>) -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let mut s = s.unwrap();
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4096];
            let end = loop {
                let n = s.read(&mut chunk).unwrap();
                buf.extend_from_slice(&chunk[..n]);
                if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    break i + 4;
                }
            };
            let head = String::from_utf8_lossy(&buf[..end]).to_string();
            let len: usize = head.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length: ").map(|v| v.trim().parse().unwrap())).unwrap_or(0);
            while buf.len() < end + len {
                let n = s.read(&mut chunk).unwrap();
                buf.extend_from_slice(&chunk[..n]);
            }
            // Every request's token, signed by the key.
            let token = head.lines().find(|l| l.to_ascii_lowercase().starts_with("authorization: bearer ")).unwrap()[22..].trim().to_string();
            let p: Vec<&str> = token.split('.').collect();
            let d = |x: &str| base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(x).unwrap();
            UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, &public).verify(format!("{}.{}", p[0], p[1]).as_bytes(), &d(p[2])).unwrap();
            let have = std::fs::read_to_string(&devices).unwrap_or_default();
            let (status, body) = if head.starts_with("GET /v1/devices?") {
                let data: Vec<Value> = have.lines().map(|u| json!({"type": "devices", "id": "D", "attributes": {"udid": u, "deviceClass": "IPHONE", "status": "ENABLED"}})).collect();
                (200, json!({"data": data, "links": {}}))
            } else if head.starts_with("POST /v1/devices ") {
                let req: Value = serde_json::from_slice(&buf[end..end + len]).unwrap();
                let u = req["data"]["attributes"]["udid"].as_str().unwrap().to_string();
                posts.lock().unwrap().push(req);
                std::fs::write(&devices, format!("{have}{u}\n")).unwrap();
                (201, json!({"data": {"type": "devices", "id": "NEW"}}))
            } else {
                (404, json!({"errors": []}))
            };
            let b = body.to_string();
            let _ = write!(s, "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{b}", b.len());
        }
    });
    port
}

/// `guild-admind ios-sync` as ./dev ios-adhoc sync runs it: its exit
/// code and output.
fn ios_sync(env: &[(&str, String)]) -> (i32, String) {
    let mut c = Command::new(BIN);
    c.arg("ios-sync").stdin(Stdio::null());
    for (k, _) in std::env::vars().filter(|(k, _)| k.starts_with("SG_")) {
        c.env_remove(k);
    }
    for (k, v) in env {
        c.env(k, v);
    }
    let o = c.output().unwrap();
    (o.status.code().unwrap_or(-1), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}

#[test]
fn an_iphone_from_the_open_page_to_install_link() {
    let dir = tmp();
    let data = dir.join("data");
    std::fs::create_dir_all(&data).unwrap();
    let fake = format!("{}/../guild-signalcli/tests/fake_signal_cli.py", std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let sc = dir.join("signal-cli");
    script(&sc, &format!("#!/bin/sh\nexec python3 -I '{fake}' \"$@\"\n"));

    // The server's config, as the integrator writes it.
    let group = base64::engine::general_purpose::STANDARD.encode([7u8; 32]);
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    std::fs::write(
        data.join("ios-signup.json"),
        json!({"_comment": "test", "public_url": "https://example.org/su", "listen": format!("127.0.0.1:{port}"), "update_group": group}).to_string(),
    )
    .unwrap();
    let _d = Daemon(
        Command::new(BIN)
            .args(["--devbot", "--data"])
            .arg(&data)
            .env("SIGNAL_CLI", &sc)
            .env("FAKE_SIGNAL_GROUP", &group)
            .env("FAKE_SIGNAL_SENT", dir.join("sent.jsonl"))
            .env("RUST_LOG", "info")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    until("the socket", || data.join("devbot.sock").exists() && Command::new(BIN).args(["ctl", "--data"]).arg(&data).arg(r#"{"op":"ping"}"#).output().unwrap().status.success());
    until("the sign-up pages", || TcpStream::connect(("127.0.0.1", port)).is_ok());

    // The Mac's side, all local: ssh runs the command here, scp copies,
    // ./dev builds a stand-in IPA whose profile lists Apple's devices.
    let root = dir.join("root");
    let ota = dir.join("ota");
    std::fs::create_dir_all(root.join("build/out")).unwrap();
    let ssh_log = dir.join("ssh.log");
    script(
        &dir.join("ssh"),
        &format!(
            "#!/bin/sh\nwhile [ $# -gt 0 ]; do case \"$1\" in -o) shift 2;; --) shift; break;; *) break;; esac; done\n\
             [ \"$1\" = '{HOST}' ] || {{ echo \"not the server: $1\" >&2; exit 255; }}\necho x >> '{log}'\n\
             command -v sha256sum >/dev/null || PATH='{dir}/shim':$PATH\nexec /bin/sh -c \"$2\"\n",
            log = ssh_log.display(),
            dir = dir.display()
        ),
    );
    std::fs::create_dir_all(dir.join("shim")).unwrap();
    script(&dir.join("shim/sha256sum"), "#!/bin/sh\nexec shasum -a 256 \"$@\"\n");
    script(
        &dir.join("scp"),
        "#!/bin/sh\nwhile [ $# -gt 0 ]; do case \"$1\" in -q) shift;; -o) shift 2;; *) break;; esac; done\n\
         for last; do :; done\ndest=\"${last#*:}\"\nn=$#; i=1\nfor f; do [ $i -lt $n ] && cp \"$f\" \"$dest\"; i=$((i+1)); done\nexit 0\n",
    );
    let devices = root.join("devices.txt");
    script(
        &root.join("dev"),
        r#"#!/bin/sh
set -e
[ "$1" = ios-adhoc ] && [ $# = 1 ]
root="$(cd "$(dirname "$0")" && pwd)"; w="$root/w"; out="$root/build/out"
rm -rf "$w"; mkdir -p "$w/Payload/Runner.app" "$out/ios-ota"
{ printf '<?xml version="1.0" encoding="UTF-8"?>\n<plist version="1.0"><dict><key>Name</key><string>t</string><key>ProvisionedDevices</key><array>'
  while read -r u; do printf '<string>%s</string>' "$u"; done < "$root/devices.txt"
  printf '</array></dict></plist>\n'; } > "$w/profile.plist"
/usr/bin/openssl req -x509 -newkey rsa:2048 -nodes -subj /CN=t -keyout "$w/k.pem" -out "$w/c.pem" -days 1 2>/dev/null
/usr/bin/openssl smime -sign -binary -nodetach -outform DER -signer "$w/c.pem" -inkey "$w/k.pem" -in "$w/profile.plist" -out "$w/Payload/Runner.app/embedded.mobileprovision"
ipa=sigcord-1.0.0-612201030.ipa
(cd "$w" && /usr/bin/zip -qr "$out/$ipa" Payload)
cp "$out/$ipa" "$out/ios-ota/$ipa"
for f in index.html manifest.plist icon-57.png icon-512.png; do echo "$f" > "$out/ios-ota/$f"; done
"#,
    );
    let rng = ring::rand::SystemRandom::new();
    let der = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
    let public = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, der.as_ref(), &rng).unwrap().public_key().as_ref().to_vec();
    let key = dir.join("AuthKey_TESTKEY001.p8");
    std::fs::write(&key, format!("-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----\n", base64::engine::general_purpose::STANDARD.encode(der.as_ref()))).unwrap();
    let posts = Arc::new(Mutex::new(Vec::new()));
    let apple = fake_apple(public, devices.clone(), posts.clone());
    let env: Vec<(&str, String)> = vec![
        ("SG_ROOT", root.display().to_string()),
        ("SG_BOT_REMOTE", HOST.into()),
        ("SG_BOT_REMOTE_ADMIND", BIN.into()),
        ("SG_BOT_REMOTE_ADMIND_DATA", data.display().to_string()),
        ("SG_BOT_SSH", dir.join("ssh").display().to_string()),
        ("SG_BOT_SCP", dir.join("scp").display().to_string()),
        ("SG_BOT_HOME", dir.join("bot").display().to_string()),
        ("SG_IOS_SYNC_HOME", dir.join("sync").display().to_string()),
        ("SG_IOS_OTA_REMOTE", ota.display().to_string()),
        ("SG_IOS_OTA_URL", "https://example.org/ota/".into()),
        ("SG_IOS_ASC_KEY", key.display().to_string()),
        ("SG_IOS_ASC_KEY_ID", "TESTKEY001".into()),
        ("SG_IOS_ASC_ISSUER", "57246542-96fe-1a63-e053-0824d011072a".into()),
        ("SG_IOS_ASC_API", format!("http://127.0.0.1:{apple}")),
    ];

    // The Mac's first sync opens sign-ups (Apple's count reaches the bot).
    let (code, out) = ios_sync(&env);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("Apple: 0 iPhones registered (stop at 95)"), "{out}");

    // Carol, in the update group, messages the bot "iphone": the open link.
    ctl(&data, json!({"op": "send", "group": group, "message": "dm-iphone:"}));
    until("Carol's link", || sent(&dir).iter().any(|(to, _)| to == CAROL));
    let link = sent(&dir).into_iter().find(|(to, _)| to == CAROL).unwrap().1;
    assert!(link.contains("\nhttps://example.org/su/\n"), "{link}");

    // Safari: the open page, then the profile (behind nginx, the path is
    // public_url's less its prefix).
    let (status, _, page) = http(port, "GET", "/", b"");
    assert_eq!(status, 200);
    let page = String::from_utf8(page).unwrap();
    assert!(page.contains("href=\"https://example.org/su/sigcord-signup.mobileconfig\"") && page.contains("100 of this year's 100 are left"), "{page}");
    let (status, head, profile) = http(port, "GET", "/sigcord-signup.mobileconfig", b"");
    assert_eq!(status, 200);
    assert!(head.lines().any(|l| l == "Content-Type: application/x-apple-aspen-config"), "{head}");
    let profile = String::from_utf8(profile).unwrap();
    let answer_url = between(&profile, "<key>URL</key>\n    <string>", "</string>").to_string();
    let answer_path = answer_url.strip_prefix("https://example.org/su").unwrap().to_string();
    assert!(answer_path.starts_with("/v/") && answer_path.ends_with("/answer"), "{profile}");
    let challenge = between(&profile, "<key>Challenge</key>", "</string>").trim().trim_start_matches("<string>").to_string();
    assert_eq!(challenge.len(), FIXTURE_CHALLENGE.len());

    // The iPhone posts its signed answer; Safari is sent to its own page.
    let at = FIXTURE.windows(FIXTURE_CHALLENGE.len()).position(|w| w == FIXTURE_CHALLENGE.as_bytes()).unwrap();
    let mut answer = FIXTURE.to_vec();
    answer[at..at + challenge.len()].copy_from_slice(challenge.as_bytes());
    let (status, head, _) = http(port, "POST", &answer_path, &answer);
    assert_eq!(status, 301, "{head}");
    let own = head.lines().find_map(|l| l.strip_prefix("Location: https://example.org/su")).unwrap().to_string();
    assert!(own.starts_with("/s/") && own.len() == 3 + 64, "{head}");
    // Used once.
    let (_, head, _) = http(port, "POST", &answer_path, &answer);
    assert!(head.lines().any(|l| l == "Location: https://example.org/su/sorry/expired"), "{head}");
    let title = |port: u16| {
        let (status, _, b) = http(port, "GET", &own, b"");
        assert_eq!(status, 200);
        let b = String::from_utf8(b).unwrap();
        between(&b, "<h1>", "</h1>").to_string()
    };
    assert_eq!(title(port), "Waiting to be registered");
    // It offers to tell her when it's ready, but only through a browser's
    // push service (devbot/signup/tests/told.rs has the rest: a real one
    // here would be posted to).
    let (_, _, b) = http(port, "GET", &own, b"");
    assert!(String::from_utf8(b).unwrap().contains(">Tell me when it's ready</button>"));
    for f in ["/page.js", "/worker.js", "/icon.png", &format!("{own}/app.webmanifest")] {
        assert_eq!(http(port, "GET", f, b"").0, 200, "{f}");
    }
    assert_eq!(http(port, "POST", &format!("{own}/tell"), br#"{"endpoint":"http://127.0.0.1:1/x"}"#).0, 400);
    until("the developer's note", || sent(&dir).iter().any(|(to, m)| to == "self" && m.starts_with("iPhone sign-up: iPhone17,1 …0001, new: 1 of the year's 100 places")));

    // The Mac's next sync: registered at Apple, built, uploaded, released.
    let (code, out) = ios_sync(&env);
    assert_eq!(code, 0, "{out}");
    assert!(!out.contains(FIXTURE_UDID), "UDIDs shortened in what it prints: {out}");
    let posts = posts.lock().unwrap().clone();
    assert_eq!(posts, vec![json!({"data": {"type": "devices", "attributes": {"name": "sigcord t-web00001 iPhone17,1", "platform": "IOS", "udid": FIXTURE_UDID}}})]);
    let mut up: Vec<String> = std::fs::read_dir(&ota).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    up.sort();
    assert_eq!(up, ["icon-512.png", "icon-57.png", "index.html", "manifest.plist", "sigcord-1.0.0-612201030.ipa"]);
    let page = "https://example.org/ota/index.html";
    let all = sent(&dir);
    assert!(all.contains(&(group.clone(), format!("sigcord update ios 1.0.0 (612201030)\n{page}"))), "{all:?}");
    for want in ["Registered at Apple: iPhone17,1 …0001", "iOS build out: sigcord 1.0.0 (612201030)"] {
        assert!(all.iter().any(|(to, m)| to == "self" && m.starts_with(want)), "{want}: {all:?}");
    }
    // Her page offers the build; Signal brought her only the open link.
    assert_eq!(title(port), "Install sigcord");
    let (_, _, b) = http(port, "GET", &own, b"");
    assert!(String::from_utf8(b).unwrap().contains(&format!("href=\"{page}\"")));
    assert_eq!(all.iter().filter(|(to, _)| to == CAROL).count(), 1, "{all:?}");
    // Sent only to the update group, the member who asked for the link, and
    // the developer (the bot's Note to Self); never a whole UDID.
    for (to, m) in &all {
        assert!(*to == group || to == CAROL || to == "self", "sent to {to}");
        assert!(!m.contains(FIXTURE_UDID), "{m}");
    }

    // Nothing waiting: one request, so one ssh connection.
    let before = std::fs::read_to_string(&ssh_log).unwrap().lines().count();
    let (code, out) = ios_sync(&env);
    assert_eq!((code, out.trim()), (0, "nothing waiting"));
    assert_eq!(std::fs::read_to_string(&ssh_log).unwrap().lines().count(), before + 1);
    assert_eq!(ctl(&data, json!({"op": "signup-pull"}))["entries"], json!([]));
    let mode = |p: PathBuf| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(data.join("ios-signup/state.json")), 0o600);
    assert_eq!(mode(data.join("ios-signup/vapid.pk8")), 0o600);
    assert_eq!(mode(dir.join("sync/state.json")), 0o600);

    drop(_d);
    let _ = std::fs::remove_dir_all(&dir);
}
