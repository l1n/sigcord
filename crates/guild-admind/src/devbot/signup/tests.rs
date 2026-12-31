//! Sign-ups: the profile, the answer (from a recorded-format fixture), the
//! rules (challenges, caps, dedupe, each sign-up's page), the queue and the
//! Mac's ops, the open page, and the bot's "iphone", against a stand-in
//! signal-cli that records what it would send. tests/ios_signup.rs runs the
//! real daemon over HTTP and `ctl`.

use super::profile::{self, answer, parse_plist, short_udid, udid, Plist};
use super::state::{Limits, No, Stage, State, Where, CHALLENGE_SECS, DAY};
use super::*;
use crate::devbot::Rpc;
use async_trait::async_trait;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex as StdMutex;

mod told;

const FIXTURE: &[u8] = include_bytes!("../../../tests/fixtures/ios-signup-answer.p7");
const FIXTURE_CHALLENGE: &str = "3c1f0e9a8b7d6c5e4f3a2b1c0d9e8f7a";
const FIXTURE_UDID: &str = "00008120-0000FACEFEED0001";
const G: &str = "RkFLRS1VUERBVEUtR1JPVVAtSUQtRk9SLVRFU1RTMDA=";
const ME: &str = "0b0b0b0b-0000-4000-8000-000000000042";
const TESTER: &str = "aaaaaaaa-1111-4111-8111-111111111111";
const OTHER: &str = "bbbbbbbb-2222-4222-8222-222222222222";
const STRANGER: &str = "cccccccc-3333-4333-8333-333333333333";
/// Where the developer's notes go by default: the bot's Note to Self.
const NOTES: &str = "self";
/// 2026-12-20 12:00 UTC.
const T0: u64 = 1_797_768_000;

fn lim() -> Limits {
    Limits::default()
}

fn ans(udid: &str, product: &str, challenge: &str) -> profile::Answer {
    profile::Answer { udid: udid.into(), product: product.into(), version: "23C55".into(), challenge: challenge.into(), scanned: false }
}

// --- the profile -------------------------------------------------------------------

#[test]
fn the_profile_asks_for_udid_and_model_only_with_its_challenge() {
    let p = profile::mobileconfig("https://example.org/su/t/abc/answer", "ch&<1>", "UUID-1");
    let v = parse_plist(&p).unwrap();
    assert_eq!(v.get("PayloadType").and_then(Plist::str), Some("Profile Service"));
    assert_eq!(v.get("PayloadVersion"), Some(&Plist::Num("1".into())));
    assert_eq!(v.get("PayloadUUID").and_then(Plist::str), Some("UUID-1"));
    assert_eq!(v.get("PayloadIdentifier").and_then(Plist::str), Some("app.sigcord.signup"));
    let c = v.get("PayloadContent").unwrap();
    assert_eq!(c.get("URL").and_then(Plist::str), Some("https://example.org/su/t/abc/answer"));
    assert_eq!(c.get("Challenge").and_then(Plist::str), Some("ch&<1>"), "escaped, and read back");
    assert_eq!(
        c.get("DeviceAttributes"),
        Some(&Plist::Array(vec![Plist::Str("UDID".into()), Plist::Str("PRODUCT".into()), Plist::Str("VERSION".into())]))
    );
    // Nothing else is asked for: no serial, IMEI, MEID, ICCID or name.
    for no in ["SERIAL", "IMEI", "MEID", "ICCID", "DEVICE_NAME", "MAC_ADDRESS"] {
        assert!(!p.contains(no), "{no}");
    }
    // Apple's own reader takes it.
    #[cfg(target_os = "macos")]
    {
        let f = std::env::temp_dir().join(format!("sg-signup-{}.mobileconfig", uuid::Uuid::new_v4().simple()));
        std::fs::write(&f, &p).unwrap();
        let out = std::process::Command::new("/usr/bin/plutil").args(["-convert", "json", "-o", "-"]).arg(&f).output().unwrap();
        std::fs::remove_file(&f).unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let j: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(j["PayloadContent"]["DeviceAttributes"], json!(["UDID", "PRODUCT", "VERSION"]));
        assert_eq!(j["PayloadContent"]["Challenge"], "ch&<1>");
        assert_eq!(j["PayloadType"], "Profile Service");
    }
}

// --- the answer ----------------------------------------------------------------------

#[test]
fn the_recorded_answer_reads() {
    let a = answer(FIXTURE).unwrap();
    assert_eq!(a.udid, FIXTURE_UDID);
    assert_eq!(a.product, "iPhone17,1");
    assert_eq!(a.version, "23C55");
    assert_eq!(a.challenge, FIXTURE_CHALLENGE);
    assert!(!a.scanned, "read through the SignedData, not by scanning");
    let content = profile::signed_content(FIXTURE).unwrap();
    assert!(content.starts_with(b"<?xml") && content.ends_with(b"</plist>\n"));
}

/// DER bytes: tag, length, contents.
fn der(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    let n = body.len();
    if n < 0x80 {
        out.push(n as u8);
    } else if n < 0x100 {
        out.extend([0x81, n as u8]);
    } else {
        out.extend([0x82, (n >> 8) as u8, n as u8]);
    }
    out.extend_from_slice(body);
    out
}

/// BER with an indefinite length.
fn ber(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut out = vec![tag, 0x80];
    out.extend_from_slice(body);
    out.extend([0, 0]);
    out
}

const OID_SD: [u8; 11] = [0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x07, 0x02];
const OID_D: [u8; 11] = [0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x07, 0x01];

/// A SignedData around `econtent` (an [0]-wrapped OCTET STRING, or none),
/// with `wrap` choosing DER or BER for the outer parts.
fn signed(econtent: Option<Vec<u8>>, wrap: fn(u8, &[u8]) -> Vec<u8>) -> Vec<u8> {
    let mut encap = OID_D.to_vec();
    if let Some(e) = econtent {
        encap.extend(wrap(0xa0, &e));
    }
    let mut sd = der(0x02, &[1]);
    sd.extend(der(0x31, &[]));
    sd.extend(wrap(0x30, &encap));
    sd.extend(der(0x31, &[]));
    let mut ci = OID_SD.to_vec();
    ci.extend(wrap(0xa0, &wrap(0x30, &sd)));
    wrap(0x30, &ci)
}

fn plist_of(pairs: &[(&str, &str)]) -> String {
    let body: String = pairs.iter().map(|(k, v)| format!("<key>{k}</key><string>{v}</string>")).collect();
    format!("<?xml version=\"1.0\"?><!DOCTYPE plist><plist version=\"1.0\"><dict>{body}</dict></plist>")
}

#[test]
fn ber_and_pieces_read_too_and_bad_answers_dont() {
    let xml = plist_of(&[("UDID", "00008110-0001020304050607"), ("PRODUCT", "iPhone14,5"), ("CHALLENGE", "c1")]);
    // BER, indefinite lengths throughout, the content in two pieces.
    let half = xml.len() / 2;
    let mut pieces = der(0x04, &xml.as_bytes()[..half]);
    pieces.extend(der(0x04, &xml.as_bytes()[half..]));
    let a = answer(&signed(Some(ber(0x24, &pieces)), ber)).unwrap();
    assert_eq!((a.udid.as_str(), a.product.as_str(), a.version.as_str(), a.challenge.as_str(), a.scanned), ("00008110-0001020304050607", "iPhone14,5", "", "c1", false));
    // DER, one piece; lower-case UDID and Challenge keys of another case.
    let xml2 = plist_of(&[("udid", "00008110-000a0b0c0d0e0f10"), ("PRODUCT", "iPhone14,5"), ("Challenge", "c2")]);
    let a = answer(&signed(Some(der(0x04, xml2.as_bytes())), der)).unwrap();
    assert_eq!(a.udid, "00008110-000A0B0C0D0E0F10");
    // Not a SignedData we read, but the plist is in it: found by scanning.
    let mut junk = b"\x30\x80garbage".to_vec();
    junk.extend(xml.as_bytes());
    assert!(answer(&junk).unwrap().scanned);
    // Detached (no content), or nothing like an answer.
    assert!(answer(&signed(None, der)).is_err());
    assert!(answer(b"").is_err());
    assert!(answer(&FIXTURE[..120]).is_err(), "cut short, in the plist");
    // Cut after the plist: the SignedData doesn't read, the plist still does.
    assert!(answer(&FIXTURE[..FIXTURE.len() / 2]).unwrap().scanned);
    for (pairs, why) in [
        (vec![("PRODUCT", "iPhone14,5"), ("CHALLENGE", "c")], "no UDID"),
        (vec![("UDID", "not-a-udid"), ("PRODUCT", "iPhone14,5"), ("CHALLENGE", "c")], "isn't one"),
        (vec![("UDID", "00008110-0001020304050607"), ("CHALLENGE", "c")], "no PRODUCT"),
        (vec![("UDID", "00008110-0001020304050607"), ("PRODUCT", "<script>"), ("CHALLENGE", "c")], "model id"),
        (vec![("UDID", "00008110-0001020304050607"), ("PRODUCT", "iPhone14,5")], "no CHALLENGE"),
        (vec![("UDID", "00008110-0001020304050607"), ("PRODUCT", "iPhone14,5"), ("CHALLENGE", "c"), ("VERSION", "1 2")], "VERSION"),
    ] {
        let x = plist_of(&pairs);
        let e = answer(&signed(Some(der(0x04, x.as_bytes())), der)).unwrap_err();
        assert!(e.contains(why), "{pairs:?}: {e}");
    }
    // Two plists: which one would be the answer? Neither.
    let mut two = junk.clone();
    two.extend(xml.as_bytes());
    assert!(answer(&two).is_err());
}

#[test]
fn udids_models_and_plists() {
    assert_eq!(udid(" 00008120-0000facefeed0001 ").as_deref(), Some("00008120-0000FACEFEED0001"));
    assert_eq!(udid(&"ab".repeat(20)).as_deref(), Some("AB".repeat(20).as_str()));
    for bad in ["", "00008120-0000FACEFEED000", "00008120_0000FACEFEED0001", "0000812-00000FACEFEED0001", &"g".repeat(40), "00008120-0000FACEFEED0001\n00"] {
        assert_eq!(udid(bad), None, "{bad:?}");
    }
    for ok in ["iPhone17,1", "iPhone9,3", "iPad13,4"] {
        assert!(profile::product_ok(ok), "{ok}");
    }
    for bad in ["iPhone", "17,1", "iPhone17", "iPhone17,", "iPhone 17,1", "iPhone17,1x", ""] {
        assert!(!profile::product_ok(bad), "{bad}");
    }
    assert_eq!(profile::short_udid(FIXTURE_UDID), "…0001");
    let v = parse_plist("<!-- hi --><plist><dict><key>a&amp;b</key><string>&#x41;&#66;&lt;</string><key>n</key><dict><key>x</key><array><true/><integer> 3 </integer><data>AA==</data><string/></array></dict></dict></plist>").unwrap();
    assert_eq!(v.get("a&b").and_then(Plist::str), Some("AB<"));
    assert_eq!(v.get("n").unwrap().get("x"), Some(&Plist::Array(vec![Plist::Bool(true), Plist::Num("3".into()), Plist::Other, Plist::Str(String::new())])));
    assert!(parse_plist("<plist><dict><string>no key</string></dict></plist>").is_err());
    assert!(parse_plist("<plist><dict><key>k</key><string>&bogus;</string></dict></plist>").is_err());
    assert!(parse_plist("<plist><string><![CDATA[x]]></string></plist>").is_err());
    assert!(parse_plist(&format!("<plist>{}</plist>", "<array>".repeat(40))).is_err(), "too deep");
}

// --- the rules -------------------------------------------------------------------------

fn opened() -> State {
    State { key: "k".repeat(64), apple_used: Some(10), ..Default::default() }
}

/// One sign-up through, at `now`: a visit, its profile answered.
fn sign_up(st: &mut State, u: &str, now: u64, l: &Limits) -> Result<(state::Entry, bool), No> {
    let (v, c) = st.visit(&format!("{:032x}", now as u128 * 1000 + st.next_id as u128 + st.used.len() as u128), now);
    st.answer(&v, &ans(u, "iPhone15,2", &c), format!("page-{u}-{now}"), now, l)
}

fn u(n: u32) -> String {
    format!("00008110-{n:016X}")
}

#[test]
fn a_challenge_is_fresh_per_visit_and_used_once() {
    let l = lim();
    let mut st = opened();
    let n = |i: u32| format!("{i:032x}");
    let (v1, c1) = st.visit(&n(1), T0);
    let (v2, c2) = st.visit(&n(2), T0);
    assert_ne!(v1, v2);
    assert_ne!(c1, c2, "each visit its own challenge");
    assert_eq!((c1.len(), v1.as_str()), (32, format!("{}-{}", T0 + CHALLENGE_SECS, n(1)).as_str()));
    assert_eq!(st, opened(), "a visit stores nothing");
    // Another visit's challenge, a made-up one, or one from another key.
    let other_key = State { key: "j".repeat(64), ..opened() };
    for wrong in [c2.clone(), "0".repeat(32), "x".into(), other_key.challenge(&v1)] {
        assert_eq!(st.answer(&v1, &ans(FIXTURE_UDID, "iPhone17,1", &wrong), "p".into(), T0, &l), Err(No::Expired), "{wrong}");
    }
    // A visit made longer by hand: its MAC no longer fits.
    let longer = v1.replacen(&(T0 + CHALLENGE_SECS).to_string(), &(T0 + 9 * CHALLENGE_SECS).to_string(), 1);
    assert_eq!(st.answer(&longer, &ans(FIXTURE_UDID, "iPhone17,1", &c1), "p".into(), T0, &l), Err(No::Expired));
    // Too late.
    assert_eq!(st.answer(&v1, &ans(FIXTURE_UDID, "iPhone17,1", &c1), "p".into(), T0 + CHALLENGE_SECS + 1, &l), Err(No::Expired));
    // Nothing above was taken, or spent a challenge.
    assert!(st.entries.is_empty() && st.used.is_empty());
    // An iPad: refused, and its challenge is spent.
    assert_eq!(st.answer(&v2, &ans(FIXTURE_UDID, "iPad13,4", &c2), "p".into(), T0 + 1, &l), Err(No::NotIphone));
    assert_eq!(st.answer(&v2, &ans(FIXTURE_UDID, "iPhone17,1", &c2), "p".into(), T0 + 2, &l), Err(No::Expired), "used");
    let (v3, c3) = st.visit(&n(3), T0 + 3);
    assert!(st.live(&v3, T0 + 3));
    let (e, again) = st.answer(&v3, &ans(FIXTURE_UDID, "iPhone17,1", &c3), "p3".into(), T0 + 4, &l).unwrap();
    assert_eq!((e.id, e.stage, e.new, again, e.page.as_str(), e.aci.as_str()), (1, Stage::Queued, true, false, "p3", ""));
    // Used up.
    assert!(!st.live(&v3, T0 + 5));
    assert_eq!(st.answer(&v3, &ans(FIXTURE_UDID, "iPhone17,1", &c3), "p4".into(), T0 + 5, &l), Err(No::Expired));
    assert_eq!(st.used(), 11, "waiting for the Mac, it counts");
    // Spent challenges are forgotten once they'd have expired anyway.
    sign_up(&mut st, &u(9), T0 + 3 * CHALLENGE_SECS, &l).unwrap();
    assert_eq!(st.used.len(), 1);
    // Visits as we make them, and nothing else.
    for bad in ["", "-", "123-abc", &n(1), &format!("x-{}", n(1)), &format!("1234567890123-{}", n(1)), &format!("12-{}g", &n(1)[1..])] {
        assert_eq!(state::visit_until(bad), None, "{bad}");
    }
}

#[test]
fn caps_count_only_new_iphones_and_dedupe_costs_nothing() {
    // New ones stop at 14 used; 2 a day.
    let l = Limits { daily_cap: 2, floor: 86, ..lim() };
    assert_eq!(l.stop(), 14);
    let mut st = State { apple_used: None, ..opened() };
    // Until the Mac has counted Apple's devices: no new iPhones.
    assert_eq!(sign_up(&mut st, &u(1), T0, &l).unwrap_err(), No::NotOpen);
    st.apple_used = Some(10);
    let (first, _) = sign_up(&mut st, &u(1), T0, &l).unwrap();
    sign_up(&mut st, &u(2), T0, &l).unwrap();
    // Today's cap.
    assert_eq!(sign_up(&mut st, &u(3), T0, &l).unwrap_err(), No::Full);
    // The same iPhone again: its own sign-up, its page, at no cost.
    let (again, was) = sign_up(&mut st, &u(1), T0 + 5, &l).unwrap();
    assert!(was);
    assert_eq!((again.id, again.page.as_str()), (first.id, first.page.as_str()));
    assert_eq!((st.entries.len(), st.used(), st.today(T0)), (2, 12, 2), "nothing new");
    // Tomorrow there's room again.
    sign_up(&mut st, &u(3), T0 + DAY, &l).unwrap();
    // The Mac registers two; Apple refuses the third, which then counts
    // against nothing, and can sign up anew.
    let id = |st: &State, n: u32| st.entries.iter().find(|e| e.udid == u(n)).unwrap().id;
    let r = [(id(&st, 1), Stage::Registered, String::new()), (id(&st, 2), Stage::Registered, String::new()), (id(&st, 3), Stage::Failed, "Apple: invalid".into())];
    st.report(12, &r, &l);
    assert_eq!(st.used(), 12);
    let (anew, was) = sign_up(&mut st, &u(3), T0 + DAY + 1, &l).unwrap();
    assert!(!was && anew.new && anew.id != id(&st, 3));
    assert_eq!(st.used(), 13, "12 at Apple + 1 waiting");
    // The floor: 14 used, so no new ones; one signed up before still goes through.
    st.apple_used = Some(13);
    assert_eq!(sign_up(&mut st, &u(6), T0 + 2 * DAY, &l).unwrap_err(), No::Closed);
    assert!(sign_up(&mut st, &u(1), T0 + 2 * DAY, &l).unwrap().1);
    assert_eq!(st.left(), Some(86));
}

#[test]
fn the_queue_moves_only_forward() {
    let l = Limits { floor: 87, ..lim() };
    let mut st = opened();
    let (a, _) = sign_up(&mut st, &u(1), T0, &l).unwrap();
    let (b, _) = sign_up(&mut st, &u(2), T0, &l).unwrap();
    let (c, _) = sign_up(&mut st, &u(3), T0, &l).unwrap();
    assert_eq!(st.pending().len(), 3);
    assert!(st.stop_news(&l), "10 + 3 waiting = the stop: tell, once");
    assert!(!st.stop_news(&l));
    // The Mac: a registered, b already at Apple, c refused; nonsense ignored.
    let failed = st.report(11, &[(a.id, Stage::Registered, String::new()), (b.id, Stage::Known, String::new()), (c.id, Stage::Failed, "bad\u{7}udid".into()), (99, Stage::Registered, String::new()), (a.id, Stage::Told, String::new())], &l);
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0].note, "badudid", "control characters dropped");
    assert_eq!(st.used(), 11);
    assert!(!st.stop_told, "below the stop again: it may be told again later");
    // Released: only registered or known ones, once.
    let told = st.release(&[a.id, b.id, c.id]);
    assert_eq!(told.iter().map(|e| e.id).collect::<Vec<_>>(), vec![a.id, b.id]);
    assert!(st.release(&[a.id]).is_empty());
    assert!(st.pending().is_empty());
    // A failed entry can't come back by a report.
    st.report(11, &[(c.id, Stage::Registered, String::new())], &l);
    assert_eq!(st.entries[2].stage, Stage::Failed);
}

#[test]
fn a_sign_ups_page_follows_it() {
    let l = lim();
    let mut st = opened();
    let (e, _) = sign_up(&mut st, &u(1), T0, &l).unwrap();
    let at = |st: &State| st.where_is(st.page(&e.page).unwrap());
    assert_eq!(at(&st), Where::Waiting { held: false });
    st.hold(e.id, "the Mac's cap");
    assert_eq!(at(&st), Where::Waiting { held: true });
    st.report(11, &[(e.id, Stage::Registered, String::new())], &l);
    assert_eq!(at(&st), Where::Building);
    st.release(&[e.id]);
    assert_eq!(at(&st), Where::Building, "told, but which build isn't known yet");
    let r = state::Release { version: "1.0.0".into(), build: "612201030".into(), url: "https://example.org/ota/index.html".into() };
    st.release = Some(r.clone());
    assert_eq!(at(&st), Where::Ready(r));
    let (f, _) = sign_up(&mut st, &u(2), T0, &l).unwrap();
    st.report(11, &[(f.id, Stage::Failed, "no".into())], &l);
    assert_eq!(st.where_is(st.page(&f.page).unwrap()), Where::Refused);
    // Pages by their whole token only.
    assert!(st.page(&e.page[..e.page.len() - 1]).is_none() && st.page("").is_none());
}

// --- the bot and the Mac's ops, with a stand-in signal-cli ----------------------------------

#[derive(Default)]
struct Fake {
    calls: StdMutex<Vec<(String, Value)>>,
    members: StdMutex<Vec<String>>,
    /// Sends to these fail.
    unreachable: StdMutex<Vec<String>>,
}

#[async_trait]
impl Rpc for Fake {
    async fn call(&self, method: &str, params: Value, _: Duration) -> Result<Value, String> {
        self.calls.lock().unwrap().push((method.into(), params.clone()));
        match method {
            "listGroups" => {
                assert_eq!(params["groupId"], json!([G]));
                let m: Vec<Value> = self.members.lock().unwrap().iter().map(|a| json!({"uuid": a})).collect();
                Ok(json!([{"id": G, "members": m}]))
            }
            "send" => {
                let to = params["recipient"][0].as_str().unwrap_or("");
                if self.unreachable.lock().unwrap().iter().any(|u| u == to) {
                    return Err("Failed to send".into());
                }
                Ok(json!({"timestamp": 1}))
            }
            _ => Err(format!("the fake has no {method}")),
        }
    }
}

impl Fake {
    /// (to, text) of each send: a recipient or "group".
    fn sent(&self) -> Vec<(String, String)> {
        self.calls
            .lock()
            .unwrap()
            .iter()
            .filter(|(m, _)| m == "send")
            .map(|(_, p)| {
                let to = p["recipient"][0].as_str().map(String::from).unwrap_or_else(|| {
                    if p["noteToSelf"] == true {
                        return NOTES.into();
                    }
                    assert_eq!(p["groupId"], G, "the only group it posts to");
                    "group".into()
                });
                (to, p["message"].as_str().unwrap().to_string())
            })
            .collect()
    }
    fn clear(&self) {
        self.calls.lock().unwrap().clear();
    }
}

fn tmp() -> PathBuf {
    let d = std::env::temp_dir().join(format!("sg-signup-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn config() -> Config {
    Config::parse(&format!(r#"{{"public_url": "https://example.org/su/", "update_group": "{G}", "daily_cap": 3}}"#)).unwrap()
}

fn signup(dir: &Path, fake: Arc<Fake>, clock: Arc<AtomicU64>) -> Signup {
    Signup::open(config(), dir, fake, ME).unwrap().with_clock(Arc::new(move || clock.load(Ordering::SeqCst)))
}

#[test]
fn configs() {
    let c = config();
    assert_eq!(c.public_url, "https://example.org/su");
    assert_eq!(c.open_url(), "https://example.org/su/");
    assert_eq!(c.listen.to_string(), "127.0.0.1:8795");
    assert_eq!((c.limits.daily_cap, c.limits.floor, c.limits.stop()), (3, 10, 90));
    assert!(c.ignored.is_empty());
    let base = format!(r#""public_url": "https://example.org/su", "update_group": "{G}""#);
    let parse = |extra: &str| Config::parse(&format!("{{{base}{extra}}}"));
    for (extra, why) in [
        (r#", "listen": "0.0.0.0:8795""#, "loopback"),
        (r#", "dailycap": 3"#, "unknown setting"),
        (r#", "floor": 100"#, "floor"),
        (r#", "year_stop": 101"#, "year_stop"),
        (r#", "year_stop": 0"#, "year_stop"),
        (r#", "year_stop": 95, "floor": 5"#, "set floor only"),
        (r#", "products": []"#, "products"),
    ] {
        let e = parse(extra).unwrap_err();
        assert!(e.contains(why), "{extra}: {e}");
    }
    assert_eq!(parse(r#", "floor": 0, "daily_cap": 0"#).unwrap().limits, Limits { daily_cap: 0, floor: 0, ..lim() });
    // A config from before the open link: year_stop is the floor's old
    // name, and the personal links' settings are read and ignored, so
    // sign-ups stay on through the deploy.
    let old = parse(r#", "daily_cap": 5, "year_stop": 95, "per_person": 2, "link_hours": 24, "products": ["iPhone"]"#).unwrap();
    assert_eq!((old.limits.floor, old.limits.stop(), old.ignored.clone()), (5, 95, vec!["per_person".to_string(), "link_hours".to_string()]));
    assert!(parse(r#", "_comment": "fine""#).is_ok());
    for bad in ["http://example.org/x", "https://example.org/x?y", "https://u@example.org/", "https:///x", "https://example.org/a b"] {
        assert!(!https_url(bad), "{bad}");
    }
    for (r, ok) in [("+15550000099", true), (TESTER, true), ("u:claude.01", true), ("15550000099", false), ("+0123456789", false), ("u:x", false), ("group.abc", false)] {
        assert_eq!(recipient_ok(r), ok, "{r}");
    }
    // The developer's notes: the bot's own account unless set.
    assert_eq!(c.developer, None);
    let e = parse(r#", "developer": "nobody""#).unwrap_err();
    assert!(e.contains("developer"), "{e}");
    assert_eq!(parse(&format!(r#", "developer": "{TESTER}""#)).unwrap().developer.as_deref(), Some(TESTER));
    assert_eq!(parse(r#", "developer": " ""#).unwrap().developer, None);
    let e = parse(r#", "contact": "+15550000099""#).unwrap_err();
    assert!(e.contains("unknown setting"), "the old setting is gone: {e}");
}

#[test]
fn asks_are_1to1_iphone_from_others() {
    let env = |text: &str, group: bool, from: &str| {
        let mut d = json!({"timestamp": 1, "message": text});
        if group {
            d["groupInfo"] = json!({"groupId": G});
        }
        json!({"sourceUuid": from, "sourceName": "Tess\u{1b}[31m Ter", "sourceNumber": "+15550000011", "dataMessage": d})
    };
    assert_eq!(ask(&env("iphone", false, TESTER), ME), Some((TESTER.into(), "Tess[31m Ter".into())));
    for t in [" iPhone ", "/iphone", "!IPHONE"] {
        assert!(ask(&env(t, false, TESTER), ME).is_some(), "{t}");
    }
    for t in ["iphones", "my iphone", "", "ipad"] {
        assert!(ask(&env(t, false, TESTER), ME).is_none(), "{t}");
    }
    assert!(ask(&env("iphone", true, TESTER), ME).is_none(), "in a group");
    assert!(ask(&env("iphone", false, ME), ME).is_none(), "our own");
    assert!(ask(&env("iphone", false, "not-an-aci"), ME).is_none());
    let sync = json!({"sourceUuid": TESTER, "syncMessage": {"sentMessage": {"message": "iphone"}}});
    assert!(ask(&sync, ME).is_none());
    let mut nameless = env("iphone", false, TESTER);
    nameless["sourceName"] = json!("");
    assert_eq!(ask(&nameless, ME).unwrap().1, "+15550000011");
}

#[tokio::test]
async fn the_bot_gives_members_the_open_link() {
    let dir = tmp();
    let fake = Arc::new(Fake::default());
    fake.members.lock().unwrap().extend([TESTER.to_string(), ME.to_string()]);
    let clock = Arc::new(AtomicU64::new(T0));
    let s = signup(&dir, fake.clone(), clock.clone());

    // The same link whether or not the Mac has counted yet: the page says
    // what's open. Nothing for the developer: asking isn't news.
    s.asked(TESTER).await;
    assert_eq!(fake.sent(), vec![(TESTER.into(), link_text("https://example.org/su/"))]);
    assert!(fake.sent()[0].1.contains("\nhttps://example.org/su/\n"));
    fake.clear();
    // A stranger: nothing sent at all.
    s.asked(STRANGER).await;
    assert!(fake.sent().is_empty());
    // Quiet after three asks in a day; a day later it answers again.
    s.asked(TESTER).await;
    s.asked(TESTER).await;
    s.asked(TESTER).await;
    assert_eq!(fake.sent().len(), 2);
    clock.store(T0 + DAY, Ordering::SeqCst);
    s.asked(TESTER).await;
    assert_eq!(fake.sent().len(), 3);
    // No personal links, nothing queued: only who asked when.
    let st = s.snapshot();
    assert!(st.entries.is_empty() && st.asks.iter().all(|(a, _)| a == TESTER));

    // Saved privately, and read back.
    let file = dir.join(DIR).join("state.json");
    use std::os::unix::fs::PermissionsExt as _;
    assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(std::fs::metadata(dir.join(DIR)).unwrap().permissions().mode() & 0o777, 0o700);
    let again = signup(&dir, fake.clone(), clock);
    assert_eq!(again.snapshot(), s.snapshot());
    assert_eq!(again.snapshot().key.len(), 64, "made once, kept");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn notes_go_where_developer_says() {
    let dev = "dddddddd-4444-4444-8444-444444444444";
    for (setting, to) in [(Some(dev), dev), (Some(ME), NOTES), (None, NOTES)] {
        let dir = tmp();
        let fake = Arc::new(Fake::default());
        let mut cfg = config();
        cfg.developer = setting.map(String::from);
        let s = Signup::open(cfg, &dir, fake.clone(), ME).unwrap().with_clock(Arc::new(|| T0));
        s.op("signup-notify", &json!({"text": "hello"})).await.unwrap();
        assert_eq!(fake.sent(), vec![(to.to_string(), "iPhone sign-ups, from the Mac: hello".into())]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

/// The fixture as the iPhone would answer `challenge` (the same length, so
/// the SignedData still reads).
fn answer_with(challenge: &str) -> Vec<u8> {
    assert_eq!(challenge.len(), FIXTURE_CHALLENGE.len());
    let at = FIXTURE.windows(FIXTURE_CHALLENGE.len()).position(|w| w == FIXTURE_CHALLENGE.as_bytes()).unwrap();
    let mut b = FIXTURE.to_vec();
    b[at..at + challenge.len()].copy_from_slice(challenge.as_bytes());
    b
}

/// The profile Safari gets: where it answers (the path, as nginx passes it
/// on) and its challenge.
fn profile_from(s: &Signup) -> (String, String) {
    let (p, tell) = web::respond(s, "GET", &format!("/{}", web::PROFILE_NAME), b"");
    assert_eq!((p.status, p.content_type, p.download, tell.len()), (200, profile::MIME, Some(web::PROFILE_NAME), 0));
    let v = parse_plist(std::str::from_utf8(&p.body).unwrap()).unwrap();
    let c = v.get("PayloadContent").unwrap();
    let url = c.get("URL").and_then(Plist::str).unwrap();
    let path = url.strip_prefix("https://example.org/su").unwrap().to_string();
    assert!(path.starts_with("/v/") && path.ends_with("/answer"), "{path}");
    (path, c.get("Challenge").and_then(Plist::str).unwrap().to_string())
}

/// Through the web half as Safari and the iPhone would: the open page, the
/// profile, its answer. The reply (301 somewhere) and the notes.
fn through_web(s: &Signup, body: impl FnOnce(&str) -> Vec<u8>) -> (web::Reply, Vec<String>) {
    let (page, _) = web::respond(s, "GET", "/", b"");
    assert_eq!(page.status, 200);
    let html = String::from_utf8(page.body).unwrap();
    assert!(html.contains(&format!("href=\"https://example.org/su/{}\"", web::PROFILE_NAME)), "{html}");
    let (path, challenge) = profile_from(s);
    web::respond(s, "POST", &path, &body(&challenge))
}

/// The page a 301 lands on.
fn landed(s: &Signup, r: &web::Reply) -> (u16, String) {
    assert_eq!(r.status, 301);
    let to = r.location.as_deref().unwrap().strip_prefix("https://example.org/su").unwrap().to_string();
    let (p, _) = web::respond(s, "GET", &to, b"");
    (p.status, String::from_utf8(p.body).unwrap())
}

fn title(html: &str) -> &str {
    let i = html.find("<h1>").unwrap() + 4;
    &html[i..i + html[i..].find("</h1>").unwrap()]
}

#[tokio::test]
async fn a_sign_up_end_to_end_and_the_macs_ops() {
    let dir = tmp();
    let fake = Arc::new(Fake::default());
    let clock = Arc::new(AtomicU64::new(T0));
    let s = signup(&dir, fake.clone(), clock.clone());
    // The Mac's first sync: Apple's count.
    let v = s.op("signup-report", &json!({"apple_used": 10, "results": []})).await.unwrap();
    assert_eq!(v["entries"], json!([]));
    assert_eq!((v["used"].clone(), v["year_stop"].clone(), v["floor"].clone()), (json!(10), json!(90), json!(10)));

    // An answer to a made-up visit reads nothing.
    let (r, tell) = web::respond(&s, "POST", &format!("/v/{}-{}/answer", T0 + 60, "0".repeat(32)), FIXTURE);
    assert_eq!((r.location.as_deref(), tell.len()), (Some("https://example.org/su/sorry/expired"), 0));
    // The iPhone's answer to its own profile: its page.
    let mut spent = String::new();
    let (r, tell) = through_web(&s, |c| {
        spent = c.to_string();
        answer_with(c)
    });
    let page = r.location.clone().unwrap();
    let token = page.strip_prefix("https://example.org/su/s/").unwrap().to_string();
    assert_eq!(token.len(), 64, "{page}");
    let (status, html) = landed(&s, &r);
    assert_eq!((status, title(&html)), (200, "Waiting to be registered"));
    assert!(html.contains("iPhone17,1 (…0001)") && !html.contains(FIXTURE_UDID) && html.contains("http-equiv=\"refresh\" content=\"60\""), "{html}");
    let short = short_udid(FIXTURE_UDID);
    assert_eq!(tell, vec![format!("iPhone sign-up: iPhone17,1 {short}, new: 11 of the year's 100 places with it (new ones stop at 90), 1 of today's 3. The Mac registers it at its next sync.")]);
    // Its challenge, answered again: refused.
    let visit = s.snapshot().used[0].0.clone();
    let (r, _) = web::respond(&s, "POST", &format!("/v/{visit}/answer"), &answer_with(&spent));
    assert_eq!(r.location.as_deref(), Some("https://example.org/su/sorry/expired"), "used once");
    // An answer that won't read: "bad", and the developer hears.
    let (r, tell) = through_web(&s, |_| b"\x30\x03junk".to_vec());
    assert_eq!(r.location.as_deref(), Some("https://example.org/su/sorry/bad"));
    assert!(tell[0].contains("couldn't be read"), "{tell:?}");

    // The Mac pulls: full UDIDs; the device's name from the sign-up's id.
    let v = s.op("signup-pull", &json!({})).await.unwrap();
    assert_eq!(v["entries"].as_array().unwrap().len(), 1);
    let e = &v["entries"][0];
    assert_eq!((e["udid"].as_str(), e["product"].as_str(), e["stage"].as_str(), e["requester"].as_str(), e["new"].as_bool()), (Some(FIXTURE_UDID), Some("iPhone17,1"), Some("queued"), Some("web00001"), Some(true)));
    assert!(!v.to_string().contains(&token), "the page's token stays on the server");
    assert_eq!(v["used"], 11);
    let id = e["id"].as_u64().unwrap();
    // Registered at Apple: the page says it's building.
    fake.clear();
    let v = s.op("signup-report", &json!({"apple_used": 11, "results": [{"id": id, "stage": "registered"}]})).await.unwrap();
    assert_eq!(v["entries"][0]["stage"], "registered");
    assert_eq!(fake.sent(), vec![(NOTES.into(), format!("Registered at Apple: iPhone17,1 {short}. Building next."))], "the developer only");
    let status = |s: &Signup| String::from_utf8(web::respond(s, "GET", &format!("/s/{token}"), b"").0.body).unwrap();
    assert_eq!(title(&status(&s)), "Building sigcord for your iPhone");
    fake.clear();
    s.op("signup-report", &json!({"apple_used": 11, "results": [{"id": id, "stage": "known"}]})).await.unwrap();
    assert!(fake.sent().is_empty(), "news once");
    // Bad releases are refused before anything is sent.
    for (bad, why) in [
        (json!({"version": "1.0.0", "build": "6122", "url": "http://x.org/i", "ids": [id]}), "url"),
        (json!({"version": "1 0", "build": "6122", "url": "https://x.org/i", "ids": [id]}), "version"),
        (json!({"version": "1.0.0", "build": "61a", "url": "https://x.org/i", "ids": [id]}), "build"),
    ] {
        assert!(s.op("signup-release", &bad).await.unwrap_err().contains(why));
    }
    assert!(fake.sent().is_empty());
    // Out: the notice to the group, a note to the developer, and the page
    // offers it. Nothing to the tester over Signal.
    let url = "https://example.org/ota/index.html";
    let v = s.op("signup-release", &json!({"version": "1.0.0", "build": "612201030", "url": url, "ids": [id], "announce": true})).await.unwrap();
    assert_eq!((v["told"].clone(), v["unsent"].clone()), (json!([id]), json!([])));
    let sent = fake.sent();
    assert_eq!(sent.iter().map(|(to, _)| to.as_str()).collect::<Vec<_>>(), ["group", NOTES], "{sent:?}");
    assert_eq!(sent[0].1, format!("sigcord update ios 1.0.0 (612201030)\n{url}"));
    assert_eq!(sent[1].1, format!("iOS build out: sigcord 1.0.0 (612201030), {url}\nPosted to the update group.\nIts sign-up pages now offer it: iPhone17,1 {short}."));
    let html = status(&s);
    assert_eq!(title(&html), "Install sigcord");
    assert!(html.contains(&format!("<a class=\"button\" href=\"{url}\">Install sigcord</a>")) && html.contains("sigcord 1.0.0 (build 612201030)") && !html.contains("refresh"), "{html}");
    assert!(s.op("signup-pull", &json!({})).await.unwrap()["entries"].as_array().unwrap().is_empty());

    // The same iPhone again: straight to its page, which offers the build;
    // no new entry, no place spent.
    fake.clear();
    let (r, tell) = through_web(&s, answer_with);
    assert_eq!(r.location.as_deref(), Some(page.as_str()));
    assert_eq!(title(&landed(&s, &r).1), "Install sigcord");
    assert_eq!(tell, vec![format!("iPhone sign-up again: iPhone17,1 {short}, signed up before, so it costs nothing; its page offers the install link.")]);
    assert_eq!((s.snapshot().entries.len(), s.snapshot().used()), (1, 11));

    // The Mac holding one back: the page says so, and the developer hears
    // once for each reason.
    s.with(|st| st.entries.push(state::Entry { id: 8, udid: u(8), product: "iPhone15,2".into(), version: String::new(), aci: String::new(), who: String::new(), at: T0, new: true, stage: Stage::Queued, note: String::new(), page: "8".repeat(64), tell: vec![] }));
    fake.clear();
    let held = json!({"apple_used": 11, "results": [], "held": [{"id": 8, "why": "the Mac's cap of 5 a day is reached"}, {"id": id, "why": "not queued"}]});
    s.op("signup-report", &held).await.unwrap();
    assert_eq!(fake.sent(), vec![(NOTES.into(), "iPhone sign-up held on the Mac: iPhone15,2 …0008: the Mac's cap of 5 a day is reached.".into())]);
    let html = String::from_utf8(web::respond(&s, "GET", &format!("/s/{}", "8".repeat(64)), b"").0.body).unwrap();
    assert!(title(&html) == "Waiting to be registered" && html.contains("held back for now"), "{html}");
    fake.clear();
    s.op("signup-report", &held).await.unwrap();
    assert!(fake.sent().is_empty(), "the same reason again: no note");

    // A refusal from Apple and the stop, told to the developer; the page says so.
    fake.clear();
    s.op("signup-report", &json!({"apple_used": 90, "results": [{"id": 8, "stage": "failed", "note": "ENTITY_ERROR"}]})).await.unwrap();
    let sent = fake.sent();
    assert_eq!(sent.iter().map(|(to, _)| to.as_str()).collect::<Vec<_>>(), vec![NOTES, NOTES]);
    assert!(sent[0].1.starts_with("Apple refused an iPhone sign-up: iPhone15,2 …0008: ENTITY_ERROR"), "{}", sent[0].1);
    assert!(sent[1].1.starts_with("iPhone sign-ups have stopped: 90 of the year's 100 places are used, and 10 are kept back"), "{}", sent[1].1);
    assert_eq!(title(&String::from_utf8(web::respond(&s, "GET", &format!("/s/{}", "8".repeat(64)), b"").0.body).unwrap()), "Apple refused this iPhone");
    // And the Mac's own news, to the developer only.
    fake.clear();
    s.op("signup-notify", &json!({"text": "the build failed"})).await.unwrap();
    assert_eq!(fake.sent(), vec![(NOTES.into(), "iPhone sign-ups, from the Mac: the build failed".into())]);
    assert!(s.op("signup-notify", &json!({"text": " "})).await.is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn the_daily_cap_and_the_floor_on_the_page() {
    let dir = tmp();
    let fake = Arc::new(Fake::default());
    let clock = Arc::new(AtomicU64::new(T0));
    let s = signup(&dir, fake.clone(), clock.clone());
    let open = |s: &Signup| String::from_utf8(web::respond(s, "GET", "/", b"").0.body).unwrap();
    // Before the Mac has counted: the page says so; answers are turned away.
    assert!(open(&s).contains("Sign-ups aren't open yet") && !open(&s).contains("are left"));
    let (r, tell) = through_web(&s, answer_with);
    assert_eq!(r.location.as_deref(), Some("https://example.org/su/sorry/closed"));
    assert!(tell[0].contains("sign-ups aren't open yet"), "{tell:?}");
    s.op("signup-report", &json!({"apple_used": 10, "results": []})).await.unwrap();
    assert!(open(&s).contains("90 of this year's 100 are left; new sign-ups stop with 10 left."), "{}", open(&s));
    assert!(!open(&s).contains("class=\"notice\""));

    // Three new iPhones a day (the config's daily_cap), then the page and
    // the answers say it's full, and the developer hears once that day.
    let mut n = 0u32;
    let mut new_iphone = |s: &Signup| {
        n += 1;
        through_web(s, |c| {
            let mut b = answer_with(c);
            let at = b.windows(FIXTURE_UDID.len()).position(|w| w == FIXTURE_UDID.as_bytes()).unwrap();
            b[at..at + FIXTURE_UDID.len()].copy_from_slice(u(n).as_bytes());
            b
        })
    };
    for _ in 0..3 {
        let (r, _) = new_iphone(&s);
        assert!(r.location.unwrap().contains("/s/"));
    }
    assert!(open(&s).contains("Today's sign-ups are full"), "{}", open(&s));
    let (r, tell) = new_iphone(&s);
    assert_eq!(r.location.as_deref(), Some("https://example.org/su/sorry/full"));
    assert_eq!(tell, vec![full_text(&s.cfg.limits)]);
    assert!(tell[0].contains("the link may have got out"));
    let (_, tell) = new_iphone(&s);
    assert!(tell.is_empty(), "once a day");
    // One signed up before still gets through on a full day.
    let (r, _) = through_web(&s, |c| {
        let mut b = answer_with(c);
        let at = b.windows(FIXTURE_UDID.len()).position(|w| w == FIXTURE_UDID.as_bytes()).unwrap();
        b[at..at + FIXTURE_UDID.len()].copy_from_slice(u(1).as_bytes());
        b
    });
    assert!(r.location.unwrap().contains("/s/"));
    // The next day there's room again; the developer would hear again.
    clock.store(T0 + DAY, Ordering::SeqCst);
    assert!(!open(&s).contains("full"));
    let (r, _) = new_iphone(&s);
    assert!(r.location.unwrap().contains("/s/"));
    assert_eq!(s.snapshot().used(), 14);

    // The floor: once taking one more would leave fewer than 10 places,
    // new ones are turned away. The developer hears once, from whichever
    // gets there first: here the Mac's count.
    fake.clear();
    s.op("signup-report", &json!({"apple_used": 86, "results": []})).await.unwrap();
    assert_eq!(fake.sent(), vec![(NOTES.into(), stop_text(90, &s.cfg.limits))]);
    assert_eq!(s.snapshot().used(), 90);
    assert!(open(&s).contains("Sign-ups are closed") && open(&s).contains("10 of this year's 100 are left"), "{}", open(&s));
    let (r, tell) = new_iphone(&s);
    assert_eq!(r.location.as_deref(), Some("https://example.org/su/sorry/closed"));
    assert!(tell[0].starts_with("iPhone sign-up turned away: iPhone17,1 …") && tell[0].contains("the floor is reached (90 of 100 used; new ones stop at 90)"), "{tell:?}");
    // Or a sign-up's answer, when the floor came from the queue.
    s.with(|st| {
        st.apple_used = Some(85);
        st.stop_told = false;
    });
    assert_eq!(s.snapshot().used(), 89);
    new_iphone(&s);
    let (r, tell) = new_iphone(&s);
    assert_eq!(r.location.as_deref(), Some("https://example.org/su/sorry/closed"));
    assert_eq!(tell, vec![stop_text(90, &s.cfg.limits)]);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn notes_from_the_page_are_capped_a_day() {
    let dir = tmp();
    let fake = Arc::new(Fake::default());
    let clock = Arc::new(AtomicU64::new(T0));
    let s = signup(&dir, fake.clone(), clock.clone());
    let mut all = Vec::new();
    for _ in 0..WEB_NOTES + 5 {
        all.extend(through_web(&s, |_| b"junk".to_vec()).1);
    }
    assert_eq!(all.len() as u32, WEB_NOTES + 1);
    assert_eq!(all.last().unwrap(), &muted_text());
    // A new iPhone is still news.
    s.op("signup-report", &json!({"apple_used": 10, "results": []})).await.unwrap();
    let (_, tell) = through_web(&s, answer_with);
    assert!(tell[0].starts_with("iPhone sign-up: iPhone17,1"), "{tell:?}");
    // The next day, the page's notes again.
    clock.store(T0 + DAY, Ordering::SeqCst);
    assert_eq!(through_web(&s, |_| b"junk".to_vec()).1.len(), 1);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn ops_without_sign_ups_say_so() {
    let fake = Fake::default();
    let e = crate::devbot::answer_with(&fake, None, None, &json!({"op": "signup-pull"})).await.unwrap_err();
    assert!(e.contains("ios-signup.json"), "{e}");
    assert!(fake.calls.lock().unwrap().is_empty());
    let e = crate::devbot::answer_with(&fake, None, None, &json!({"op": "signup-bogus"})).await.unwrap_err();
    assert!(e.contains("not an op here"), "{e}");
}

#[test]
fn pages_and_their_headers() {
    let dir = tmp();
    let s = signup(&dir, Arc::new(Fake::default()), Arc::new(AtomicU64::new(T0)));
    for (path, status) in [("/", 200), ("/?x=1", 200), ("/sorry/full", 200), ("/sorry/nope", 404), ("/s/short", 404), (&format!("/s/{}", "a".repeat(64)), 404), ("/thanks", 404), ("/x", 404), ("/s/../etc", 404)] {
        assert_eq!(web::respond(&s, "GET", path, b"").0.status, status, "{path}");
    }
    // The bot's personal links, from before: to the open page.
    let (r, _) = web::respond(&s, "GET", &format!("/t/{}", "a".repeat(64)), b"");
    assert_eq!((r.status, r.location.as_deref()), (301, Some("https://example.org/su/")));
    let (r, _) = web::respond(&s, "POST", &format!("/t/{}/answer", "a".repeat(64)), FIXTURE);
    assert_eq!(r.location.as_deref(), Some("https://example.org/su/sorry/expired"));
    let sorry = String::from_utf8(web::respond(&s, "GET", "/sorry/expired", b"").0.body).unwrap();
    assert!(sorry.contains("<a href=\"https://example.org/su/\">Start again</a>"), "{sorry}");
    // The open page and its profile store nothing, however often.
    let file = dir.join(DIR).join("state.json");
    let before = std::fs::read(&file).unwrap();
    let st = s.snapshot();
    for _ in 0..50 {
        web::respond(&s, "GET", "/", b"");
        profile_from(&s);
    }
    assert_eq!((std::fs::read(&file).unwrap(), s.snapshot()), (before, st));
    // Two downloads, two challenges.
    assert_ne!(profile_from(&s), profile_from(&s));
    let w = String::from_utf8(web::wire(&web::respond(&s, "GET", "/", b"").0)).unwrap();
    assert!(w.starts_with("HTTP/1.1 200 OK\r\n") && w.contains("Cache-Control: no-store\r\n") && w.contains("Content-Security-Policy: default-src 'none'") && w.contains("Referrer-Policy: no-referrer"));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A state.json from before the open link: personal links, asks, and
/// sign-ups with who asked. It reads; the links are dropped; an open one
/// still gets its install link over Signal, as it was promised.
#[tokio::test]
async fn a_state_from_before_the_open_link() {
    let dir = tmp();
    std::fs::create_dir_all(dir.join(DIR)).unwrap();
    let old = json!({
        "links": [{"token": "a".repeat(64), "aci": OTHER, "who": "Olly", "issued": T0, "expires": T0 + DAY, "challenge": "c", "challenge_until": T0 + 60}],
        "entries": [
            {"id": 1, "udid": u(1), "product": "iPhone15,2", "version": "23C55", "aci": TESTER, "who": "Tess", "at": T0 - DAY, "new": true, "stage": "told", "note": ""},
            {"id": 2, "udid": u(2), "product": "iPhone14,5", "aci": OTHER, "who": "Olly", "at": T0 - 60, "new": true, "stage": "registered"}
        ],
        "apple_used": 12, "asks": [[TESTER, T0 - 60]], "stop_told": false, "next_id": 2
    });
    std::fs::write(dir.join(DIR).join("state.json"), old.to_string()).unwrap();
    let fake = Arc::new(Fake::default());
    let s = signup(&dir, fake.clone(), Arc::new(AtomicU64::new(T0)));
    let st = s.snapshot();
    assert_eq!((st.entries.len(), st.apple_used, st.next_id, st.asks.len(), st.key.len()), (2, Some(12), 2, 1, 64));
    assert!(!std::fs::read_to_string(dir.join(DIR).join("state.json")).unwrap().contains("\"links\""), "the personal links are gone");
    // The Mac sees the open one as before, named by who asked.
    let v = s.op("signup-pull", &json!({})).await.unwrap();
    assert_eq!((v["entries"][0]["id"].clone(), v["entries"][0]["requester"].clone()), (json!(2), json!("bbbbbbbb")));
    // Released: Olly gets the link over Signal, as the bot told him then.
    let url = "https://example.org/ota/index.html";
    let v = s.op("signup-release", &json!({"version": "1.0.0", "build": "612201030", "url": url, "ids": [2], "announce": false})).await.unwrap();
    assert_eq!(v["told"], json!([2]));
    let sent = fake.sent();
    assert_eq!(sent[0], (OTHER.into(), install_text("1.0.0", "612201030", url)));
    assert!(sent[1].0 == NOTES && sent[1].1.contains("Sent the install link to: Olly (bbbbbbbb…)."), "{sent:?}");
    // Tess's iPhone, told before, signs up through the open page: it gets
    // a page of its own, which offers the build.
    let (r, tell) = through_web(&s, |c| {
        let mut b = answer_with(c);
        let at = b.windows(FIXTURE_UDID.len()).position(|w| w == FIXTURE_UDID.as_bytes()).unwrap();
        b[at..at + FIXTURE_UDID.len()].copy_from_slice(u(1).as_bytes());
        b
    });
    assert_eq!(title(&landed(&s, &r).1), "Install sigcord");
    assert!(tell[0].starts_with("iPhone sign-up again: Tess (aaaaaaaa…)'s iPhone15,2 …0001"), "{tell:?}");
    assert_eq!(s.snapshot().entries.len(), 2);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// What the Mac's sync from before this change sends, and reads back: it
/// keeps working against this server through the deploy.
#[tokio::test]
async fn the_old_macs_requests_still_work() {
    let dir = tmp();
    let fake = Arc::new(Fake::default());
    let s = signup(&dir, fake.clone(), Arc::new(AtomicU64::new(T0)));
    let v = s.op("signup-pull", &json!({"op": "signup-pull"})).await.unwrap();
    assert!(v["apple_used"].is_null(), "not counted yet: the old sync asks Apple");
    s.op("signup-report", &json!({"op": "signup-report", "apple_used": 3, "results": [], "held": []})).await.unwrap();
    let (r, _) = through_web(&s, answer_with);
    let page = r.location.unwrap().rsplit('/').next().unwrap().to_string();
    let v = s.op("signup-pull", &json!({"op": "signup-pull"})).await.unwrap();
    let e = &v["entries"][0];
    // The fields the old sync reads (iossync::Pending), and apple_used.
    for k in ["id", "udid", "product", "stage", "requester"] {
        assert!(!e[k].is_null(), "{k}: {v}");
    }
    assert_eq!(v["apple_used"], 3);
    let id = e["id"].as_u64().unwrap();
    s.op("signup-report", &json!({"op": "signup-report", "apple_used": 4, "results": [{"id": id, "stage": "registered", "note": ""}], "held": []})).await.unwrap();
    let v = s.op("signup-release", &json!({"op": "signup-release", "version": "1.0.0", "build": "612201030", "url": "https://example.org/ota/index.html", "ids": [id], "announce": true})).await.unwrap();
    assert_eq!((v["told"].as_array().unwrap().len(), v["unsent"].as_array().unwrap().len()), (1, 0));
    assert_eq!(s.snapshot().where_is(s.snapshot().page(&page).unwrap()), Where::Ready(state::Release { version: "1.0.0".into(), build: "612201030".into(), url: "https://example.org/ota/index.html".into() }));
    // A newer Mac also says which build is out when it pulls.
    s.op("signup-pull", &json!({"op": "signup-pull", "out": {"version": "1.0.1", "build": "612211200", "url": "https://example.org/ota/index.html"}})).await.unwrap();
    assert_eq!(s.snapshot().release.unwrap().build, "612211200");
    // One that doesn't read changes nothing, and the pull still works.
    let v = s.op("signup-pull", &json!({"out": {"version": "1.0.1", "build": "x", "url": "https://example.org/ota/index.html"}})).await.unwrap();
    assert!(v["entries"].is_array());
    assert_eq!(s.snapshot().release.unwrap().build, "612211200");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Over a real socket: what nginx would pass on.
#[tokio::test]
async fn over_http() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let dir = tmp();
    let fake = Arc::new(Fake::default());
    let s = Arc::new(signup(&dir, fake.clone(), Arc::new(AtomicU64::new(T0))));
    s.with(|st| st.apple_used = Some(1));
    let (path, challenge) = profile_from(&s);
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(web::serve(l, s.clone()));
    let req = |head: String, body: Vec<u8>| async move {
        let mut c = tokio::net::TcpStream::connect(addr).await.unwrap();
        c.write_all(head.as_bytes()).await.unwrap();
        c.write_all(&body).await.unwrap();
        let mut out = Vec::new();
        c.read_to_end(&mut out).await.unwrap();
        String::from_utf8_lossy(&out).to_string()
    };
    let body = answer_with(&challenge);
    let out = req(format!("POST {path} HTTP/1.1\r\nHost: x\r\nContent-Type: application/pkcs7-signature\r\nContent-Length: {}\r\n\r\n", body.len()), body).await;
    assert!(out.starts_with("HTTP/1.1 301 ") && out.contains("Location: https://example.org/su/s/"), "{out}");
    let page = out.split("Location: https://example.org/su").nth(1).unwrap().split("\r\n").next().unwrap().to_string();
    let out = req(format!("GET {page} HTTP/1.1\r\nHost: x\r\n\r\n"), vec![]).await;
    assert!(out.starts_with("HTTP/1.1 200 ") && out.contains("<h1>Waiting to be registered</h1>"), "{out}");
    let out = req("POST /v/x/answer HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n".into(), vec![]).await;
    assert!(out.starts_with("HTTP/1.1 411 "), "{out}");
    let out = req("POST /v/x/answer HTTP/1.1\r\nContent-Length: 999999\r\n\r\n".into(), vec![]).await;
    assert!(out.starts_with("HTTP/1.1 413 "), "{out}");
    let out = req("DELETE / HTTP/1.1\r\n\r\n".into(), vec![]).await;
    assert!(out.starts_with("HTTP/1.1 405 "), "{out}");
    // The developer heard of the sign-up (sent after the reply).
    for _ in 0..100 {
        if fake.sent().iter().any(|(to, _)| to == NOTES) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(fake.sent().iter().any(|(to, t)| to == NOTES && t.contains(&short_udid(FIXTURE_UDID)) && !t.contains(FIXTURE_UDID)));
    assert_eq!(s.snapshot().entries.len(), 1);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_example_config_reads() {
    let t = include_str!("../../../../../deploy/ios-signup/ios-signup.example.json");
    let c = Config::parse(&t.replace("https://<host>/<long random path>", "https://example.org/su").replace("<group id, base64>", G)).unwrap();
    assert_eq!((c.developer, c.limits, c.ignored), (None, Limits::default(), vec![]), "the example shows the defaults");
    assert_eq!(c.listen.to_string(), "127.0.0.1:8795");
}
