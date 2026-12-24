//! The sign-up's web half, behind nginx on a loopback port: the open page,
//! its profile, the iPhone's answer, and each sign-up's own page. Small on
//! purpose, like the webhooks' (crate::http): one request per connection,
//! a Content-Length body, tight limits.
//!
//!   GET  /                              the open page: the steps, places left
//!   GET  /sigcord-signup.mobileconfig   a profile, with a fresh visit and challenge in it
//!   POST /v/{visit}/answer              the iPhone's answer -> 301 to /s/{page} or /sorry/{why}
//!   GET  /s/{page}                      that sign-up's page: waiting, building, or Install
//!   GET  /s/{page}/state                the same as one word, for its worker
//!   GET  /s/{page}/app.webmanifest      it as a web app, for an iPhone's Home Screen
//!   POST /s/{page}/tell                 a device asks to be told when it's done (push.rs)
//!   GET  /page.js, /worker.js, /icon.png
//!   GET  /sorry/{why}
//!   GET  /t/...                         the old personal links -> 301 to the open page
//!
//! Opening the page or downloading the profile stores nothing: the
//! challenge is a MAC of the visit (state.rs). Only an answer to a
//! visit's own challenge is queued.

use super::profile::{self, escape};
use super::push::Pusher;
use super::state::{Endpoint, No, State, Where, CHALLENGE_SECS, PLACES};
use super::{secret, stop_text, stopped_text, taken_text, Signup};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// An answer is a plist and the device's certificates: a few KB.
const MAX_BODY: usize = 64 * 1024;
const TIMEOUT: Duration = Duration::from_secs(15);
pub const PROFILE_NAME: &str = "sigcord-signup.mobileconfig";
/// How often a sign-up's page refreshes while it waits: a reload without
/// scripts; page.js fetches it anew (its own 60000).
pub const REFRESH_SECS: u32 = 60;
/// With scripts, it still reloads this often, in case page.js didn't load.
const BACKSTOP_SECS: u32 = 600;
/// An ask to be told: one endpoint in a little JSON.
const MAX_TELL_BODY: usize = 4096;
const PAGE_JS: &str = include_str!("page.js");
const WORKER_JS: &str = include_str!("worker.js");
/// The iPhone app's icon (AppIcon.appiconset's), 512 px.
const ICON: &[u8] = include_bytes!("icon.png");
/// The web app's name under its icon: not just "sigcord", which the app
/// it's waiting for will have.
pub const APP_NAME: &str = "sigcord sign-up";

#[derive(Debug, PartialEq)]
pub struct Reply {
    pub status: u16,
    pub content_type: &'static str,
    pub body: Vec<u8>,
    pub location: Option<String>,
    pub download: Option<&'static str>,
    /// What the page may load, past nothing at all: more directives for its
    /// Content-Security-Policy.
    pub may: String,
}

impl Reply {
    fn html(status: u16, title: &str, body: &str) -> Reply {
        Reply { status, ..Reply::of("text/html; charset=utf-8", page(title, &format!("<h1>{}</h1>\n{body}", escape(title)), "")) }
    }
    fn of(content_type: &'static str, body: impl Into<Vec<u8>>) -> Reply {
        Reply { status: 200, content_type, body: body.into(), location: None, download: None, may: String::new() }
    }
    fn json(status: u16, v: &Value) -> Reply {
        Reply { status, ..Reply::of("application/json", v.to_string()) }
    }
    fn redirect(to: String) -> Reply {
        Reply { status: 301, location: Some(to), ..Reply::of("text/html; charset=utf-8", "") }
    }
}

/// A page: its title (also its heading), and what else goes in its head.
fn page(title: &str, body: &str, head: &str) -> String {
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="robots" content="noindex, nofollow">
{head}<title>{t}</title>
<style>
  body {{ font: 17px -apple-system, system-ui, sans-serif; margin: 2em auto; max-width: 32em; padding: 0 1em; color: #17181C; }}
  a.button, button {{ display: inline-block; background: #E8503A; color: #fff; padding: .7em 1.4em; border-radius: .6em; text-decoration: none; font-weight: 600; }}
  button {{ font: inherit; font-weight: 600; border: 0; }}
  button:disabled {{ opacity: .5; }}
  [hidden] {{ display: none !important; }}
  .home {{ display: none; }}
  @media (display-mode: standalone) {{ .home {{ display: block; }} }}
  p.small, li {{ color: #333; }}
  p.small {{ font-size: 15px; color: #555; }}
  p.notice {{ background: #FFF4E5; border-radius: .4em; padding: .6em .8em; }}
</style>
</head>
<body>
{body}
</body>
</html>
"#,
        t = escape(title)
    )
}

/// Why a sign-up didn't go through, as a page name.
fn why(no: No) -> &'static str {
    match no {
        No::Expired | No::Quiet => "expired",
        No::NotOpen | No::Closed => "closed",
        No::Full => "full",
        No::NotIphone => "iphone",
    }
}

fn sorry(public: &str, why: &str) -> Option<Reply> {
    let again = format!(r#"<p><a href="{}">Start again</a></p>"#, escape(&format!("{public}/")));
    let (title, text) = match why {
        "expired" => ("This sign-up has expired", "The profile was used already, or it was downloaded more than 30 minutes ago. Start again: it takes a new profile."),
        "closed" => ("Sign-ups are closed", "This year's iPhone places are nearly used up, so no new iPhones are taken for now. The developer knows."),
        "full" => ("Today's sign-ups are full", "No more new iPhones today. Try again tomorrow (after midnight UTC)."),
        "iphone" => ("This is for iPhones", "This device isn't an iPhone, and the test builds are made for iPhones."),
        "bad" => ("That didn't work", "The iPhone's answer couldn't be read. Try again later."),
        _ => return None,
    };
    Some(Reply::html(200, title, &format!("<p>{text}</p>\n{again}")))
}

/// The open page: the steps, the Download button, and the places left.
fn open_page(public: &str, st: &State, now: u64, lim: &super::state::Limits) -> Reply {
    let notice = match st.room(now, lim) {
        Ok(()) => String::new(),
        Err(No::NotOpen) => "Sign-ups aren't open yet: new iPhones are turned away for now. Try again later.".into(),
        Err(No::Closed) => "Sign-ups are closed: this year's places are nearly used up, so new iPhones are turned away. An iPhone signed up before can still sign up again here to find its install link.".into(),
        Err(No::Full) => "Today's sign-ups are full: a new iPhone is turned away until tomorrow (after midnight UTC). An iPhone signed up before can still sign up again here to find its install link.".into(),
        Err(_) => String::new(),
    };
    let notice = if notice.is_empty() { notice } else { format!("<p class=\"notice\">{notice}</p>\n") };
    let places = match st.left() {
        Some(left) => format!(" {left} of this year's {PLACES} are left; new sign-ups stop with {} left.", lim.floor),
        None => String::new(),
    };
    let body = format!(
        r#"<p>sigcord's iPhone test builds install only on iPhones registered with Apple. This sends this iPhone's <b>UDID</b> (a hardware id Apple needs for that) and its model to the person who makes sigcord's builds. Nothing else.</p>
{notice}<ol>
<li>Tap <b>Download profile</b>, then <b>Allow</b>.</li>
<li>Open <b>Settings</b>, tap <b>Profile Downloaded</b> near the top (or General, VPN &amp; Device Management), then <b>Install</b>. iOS asks for your passcode and calls the profile "Not Verified": it isn't signed, which is expected.</li>
<li>Safari opens this iPhone's own sign-up page. It says where things are, and offers the install link once a build for this iPhone is out. Keep it (bookmark it) to come back later.</li>
</ol>
<p><a class="button" href="{href}">Download profile</a></p>
<p class="small">Open this page in Safari on the iPhone itself. The profile only sends this answer; it doesn't stay installed, and it works for {mins} minutes. Each new iPhone uses one of the {PLACES} places Apple gives the developer a year, for good.{places}</p>"#,
        href = escape(&format!("{public}/{PROFILE_NAME}")),
        mins = CHALLENGE_SECS / 60,
    );
    Reply::html(200, "Get sigcord on your iPhone", &body)
}

/// A sign-up's own page. While it can still change it refreshes by itself
/// (page.js; a plain reload without scripts), and offers a notification
/// for when it's done (page.js shows that part only where it works).
fn status_page(public: &str, st: &State, e: &super::state::Entry, push: Option<&Pusher>) -> Reply {
    let it = format!("{} ({})", escape(&e.product), escape(&profile::short_udid(&e.udid)));
    let at = st.where_is(e);
    let (title, body) = match &at {
        Where::Waiting { held } => {
            let held = if *held { "\n<p>It's held back for now: today's registrations, or this year's places, are used up. The developer knows.</p>" } else { "" };
            ("Waiting to be registered", format!("<p>This iPhone, {it}, is signed up. It's waiting for the developer's Mac to register it with Apple, which it does every few minutes while it's on.</p>{held}"))
        }
        Where::Building => (
            "Building sigcord for your iPhone",
            format!("<p>This iPhone, {it}, is registered with Apple. A build of sigcord that installs on it is on its way; this page offers it as soon as it's out.</p>"),
        ),
        Where::Ready(r) => (
            "Install sigcord",
            format!(
                "<p>sigcord {v} (build {b}) is out, and installs on this iPhone, {it}.</p>\n<p><a class=\"button\" href=\"{href}\">Install sigcord</a></p>\n<p class=\"small\">Open it in Safari on this iPhone and tap Install. Later builds are announced in the app.</p>\n{HOME_READY}",
                v = escape(&r.version),
                b = escape(&r.build),
                href = escape(&r.url)
            ),
        ),
        Where::Refused => ("Apple refused this iPhone", format!("<p>Apple wouldn't register this iPhone, {it}, so no build will install on it. The developer has been told.</p>")),
    };
    if at.done() {
        return Reply::of("text/html; charset=utf-8", page(title, &format!("<main id=\"now\">\n<h1>{title}</h1>\n{body}\n</main>"), ""));
    }
    let own = format!("{public}/s/{}", e.page);
    let keep = "<p class=\"small\">This page refreshes by itself every minute. Keep it (bookmark it) to come back later.</p>";
    let body = format!("<main id=\"now\" data-page=\"{}\" aria-live=\"polite\">\n<h1>{title}</h1>\n{body}\n{keep}\n</main>\n{}", escape(&own), push.map(|p| tell_block(public, &p.public())).unwrap_or_default());
    let mut head = format!("<noscript><meta http-equiv=\"refresh\" content=\"{REFRESH_SECS}\"></noscript>\n<meta http-equiv=\"refresh\" content=\"{BACKSTOP_SECS}\">\n");
    head.push_str(&format!(
        "<link rel=\"manifest\" href=\"{own}/app.webmanifest\">\n<link rel=\"apple-touch-icon\" href=\"{icon}\">\n<link rel=\"icon\" href=\"{icon}\">\n<script src=\"{js}\" defer></script>\n",
        own = escape(&own),
        icon = escape(&format!("{public}/icon.png")),
        js = escape(&format!("{public}/page.js")),
    ));
    let (all, own) = (source(public), source(&own));
    // Its own files and its own addresses only: not another sign-up's.
    let may = format!("; script-src {all}/page.js; worker-src {all}/worker.js; connect-src {own} {own}/; manifest-src {own}/app.webmanifest; img-src {all}/icon.png");
    Reply { may, ..Reply::of("text/html; charset=utf-8", page(title, &body, &head)) }
}

/// For someone who opened a ready page from their Home Screen (page.js's
/// "home" steps): shown only there.
const HOME_READY: &str = "<p class=\"small home\">If nothing happens when you tap Install, tap the Safari button at the bottom of that page and install from there. Once sigcord is installed, you can delete this sign-up page from your Home Screen.</p>";

/// The offer to be told, all of it hidden until page.js shows the part that
/// applies: `ask` where notifications work, `home` in Safari on an iPhone,
/// where only a page on the Home Screen may send them, none elsewhere.
fn tell_block(public: &str, key: &str) -> String {
    format!(
        r#"<section id="tell" data-worker="{worker}" data-key="{key}" hidden>
<p data-say="ask" hidden>If you like, this device can notify you once, when it's ready, even with this page closed. You don't need that to get sigcord.</p>
<p data-say="failed" class="notice" hidden>That didn't work, so this device won't tell you yet. Try again, or just come back later: this page still refreshes by itself.</p>
<p data-say="ask failed" hidden><button type="button">Tell me when it's ready</button></p>
<p data-say="on" class="notice" hidden>This device will tell you when it's ready. You can close this page.</p>
<p data-say="blocked" class="notice" hidden>Notifications are blocked for this page, so it can't tell you. You can allow them in this device's settings, or just come back later: this page still refreshes by itself.</p>
<p data-say="home" hidden>Want a notification when it's ready? On an iPhone that takes a page on the Home Screen. Tap <b>Share</b> (on newer iPhones it's under <b>•••</b>), then <b>Add to Home Screen</b> (under <b>View More</b> if you don't see it), then <b>Add</b>. Open <b>{APP_NAME}</b> from there and tap <b>Tell me when it's ready</b>. You don't need this to get sigcord.</p>
</section>"#,
        worker = escape(&format!("{public}/worker.js")),
    )
}

/// An address of ours as a Content-Security-Policy source: `;` and `,`
/// would end it there.
fn source(url: &str) -> String {
    url.replace(';', "%3B").replace(',', "%2C")
}

/// The sign-up's page as a web app: its own name, icon and page, so each
/// Home Screen icon opens the sign-up it was made from.
fn manifest(public: &str, own: &str) -> Reply {
    let v = json!({
        "id": own, "start_url": own, "scope": own, "name": APP_NAME, "short_name": APP_NAME, "display": "standalone",
        "background_color": "#ffffff", "theme_color": "#ffffff",
        "icons": [{"src": format!("{public}/icon.png"), "sizes": "512x512", "type": "image/png"}],
    });
    Reply::of("application/manifest+json", v.to_string())
}

/// A sign-up's page asks for its device to be told when it's done.
fn tell(s: &Signup, token: &str, body: &[u8]) -> Reply {
    let Some(p) = &s.push else { return not_found() };
    let Some(id) = s.read(|st| st.page(token).map(|e| e.id)) else { return not_found() };
    let v: Option<Value> = (body.len() <= MAX_TELL_BODY).then(|| serde_json::from_slice(body).ok()).flatten();
    let Some((to, whose)) = v.as_ref().and_then(|v| v.get("endpoint")).and_then(Value::as_str).and_then(|e| p.check(e)) else {
        tracing::info!("signup: sign-up {id}: an ask to be told that doesn't read, or not at a push service we know; refused");
        return Reply::json(400, &json!({"kept": false}));
    };
    let to = Endpoint(to.into());
    // The page asks again each time it's opened: nothing to save then.
    let kept = s.read(|st| st.page(token).is_some_and(|e| e.tell.contains(&to) && !st.where_is(e).done())) || {
        tracing::info!("signup: sign-up {id}: asks to be told, through {whose}");
        s.with(|st| st.tell(token, to))
    };
    Reply::json(200, &json!({"kept": kept}))
}

fn not_found() -> Reply {
    Reply::html(404, "Not found", "<p>Nothing here.</p>")
}

/// One request: its reply, and the developer's notes to send after.
pub fn respond(s: &Signup, method: &str, path: &str, body: &[u8]) -> (Reply, Vec<String>) {
    let path = path.split('?').next().unwrap_or("");
    let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    let now = s.now();
    let public = &s.cfg.public_url;
    let lim = s.cfg.limits.clone();
    match (method, parts.as_slice()) {
        ("GET", [""]) => (s.read(|st| open_page(public, st, now, &lim)), vec![]),
        ("GET", [name]) if *name == PROFILE_NAME => {
            let (visit, challenge) = s.read(|st| st.visit(&secret(1), now));
            tracing::info!("signup: a profile was downloaded");
            let p = profile::mobileconfig(&format!("{public}/v/{visit}/answer"), &challenge, &uuid::Uuid::new_v4().to_string().to_uppercase());
            (Reply { download: Some(PROFILE_NAME), ..Reply::of(profile::MIME, p) }, vec![])
        }
        ("POST", ["v", v, "answer"]) => answer(s, v, body, now, &lim),
        ("GET", ["s", t, rest @ ..]) if super::state::page_ok(t) => {
            let r = s.read(|st| {
                let e = st.page(t)?;
                match rest {
                    [] => Some(status_page(public, st, e, s.push.as_ref())),
                    ["state"] => Some(Reply::json(200, &json!({"state": st.where_is(e).name()}))),
                    ["app.webmanifest"] => Some(manifest(public, &format!("{public}/s/{}", e.page))),
                    _ => None,
                }
            });
            (r.unwrap_or_else(not_found), vec![])
        }
        ("POST", ["s", t, "tell"]) if super::state::page_ok(t) => (tell(s, t, body), vec![]),
        ("GET", ["page.js"]) => (Reply::of("text/javascript; charset=utf-8", PAGE_JS), vec![]),
        ("GET", ["worker.js"]) => {
            let all = source(public);
            (Reply { may: format!("; connect-src {all}/s/; img-src {all}/icon.png"), ..Reply::of("text/javascript; charset=utf-8", WORKER_JS) }, vec![])
        }
        ("GET", ["icon.png"]) => (Reply::of("image/png", ICON), vec![]),
        ("GET", ["sorry", w]) => (sorry(public, w).unwrap_or_else(not_found), vec![]),
        // The bot's personal links, from before the open one.
        ("GET", ["t", ..]) => (Reply::redirect(format!("{public}/")), vec![]),
        ("POST", ["t", ..]) => (Reply::redirect(format!("{public}/sorry/expired")), vec![]),
        _ => (not_found(), vec![]),
    }
}

fn answer(s: &Signup, visit: &str, body: &[u8], now: u64, lim: &super::state::Limits) -> (Reply, Vec<String>) {
    let public = &s.cfg.public_url;
    // The visit first: a post to a made-up, used or old one gets nothing read.
    if !s.read(|st| st.live(visit, now)) {
        return (Reply::redirect(format!("{public}/sorry/expired")), vec![]);
    }
    let a = match profile::answer(body) {
        Ok(a) => a,
        Err(e) => {
            tracing::warn!("signup: an answer ({} bytes) couldn't be read: {e}", body.len());
            let text = format!("An iPhone sign-up's answer couldn't be read ({e}; {} bytes). Safari was told to try later.", body.len());
            return (Reply::redirect(format!("{public}/sorry/bad")), s.budget(now, vec![text]));
        }
    };
    if a.scanned {
        tracing::warn!("signup: an answer's SignedData didn't read; its plist was found by scanning");
    }
    let (r, stop, full, used, taken) = s.with(|st: &mut State| {
        let r = st.answer(visit, &a, secret(2), now, lim);
        let stop = r == Err(No::Closed) && st.stop_news(lim);
        let full = r == Err(No::Full) && st.full_news(now);
        let taken = r.as_ref().ok().map(|(e, again)| taken_text(e, *again, st, lim, now));
        (r, stop, full, st.used(), taken)
    });
    match r {
        Ok((e, again)) => {
            tracing::info!("signup: taken: {} {}{}", e.product, profile::short_udid(&e.udid), if again { " (signed up before)" } else { "" });
            let text = taken.unwrap_or_default();
            // A new iPhone is always news (the daily cap bounds them); one
            // signing up again could be anyone's script.
            let tell = if again { s.budget(now, vec![text]) } else { vec![text] };
            (Reply::redirect(format!("{public}/s/{}", e.page)), tell)
        }
        Err(no) => {
            tracing::info!("signup: an answer not taken: {no:?}");
            // The stop and today's cap are told once, in full; other
            // refusals say which iPhone they turned away.
            let tell = if stop {
                vec![stop_text(used, lim)]
            } else if full {
                vec![super::full_text(lim)]
            } else if no == No::Full {
                vec![]
            } else {
                s.budget(now, stopped_text(&format!("{} {}", a.product, profile::short_udid(&a.udid)), no, lim, used).into_iter().collect())
            };
            (Reply::redirect(format!("{public}/sorry/{}", why(no))), tell)
        }
    }
}

fn reason(code: u16) -> &'static str {
    match code {
        200 => "OK",
        301 => "Moved Permanently",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        411 => "Length Required",
        413 => "Content Too Large",
        431 => "Request Header Fields Too Large",
        _ => "Error",
    }
}

/// The reply as bytes on the wire.
pub fn wire(r: &Reply) -> Vec<u8> {
    let mut head = format!(
        "HTTP/1.1 {} {}\r\nConnection: close\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\n\
         X-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nX-Robots-Tag: noindex, nofollow\r\n\
         Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'{}\r\n",
        r.status,
        reason(r.status),
        r.content_type,
        r.body.len(),
        r.may
    );
    if let Some(l) = &r.location {
        head.push_str(&format!("Location: {l}\r\n"));
    }
    if let Some(d) = r.download {
        head.push_str(&format!("Content-Disposition: attachment; filename=\"{d}\"\r\n"));
    }
    head.push_str("\r\n");
    let mut out = head.into_bytes();
    out.extend_from_slice(&r.body);
    out
}

fn error(code: u16) -> Reply {
    Reply::html(code, reason(code), "<p>That request didn't work.</p>")
}

async fn handle(mut sock: TcpStream, s: &Signup) {
    let mut buf = Vec::with_capacity(4096);
    let read = tokio::time::timeout(TIMEOUT, async {
        let mut chunk = [0u8; 4096];
        loop {
            match crate::http::parse_head(&buf) {
                Ok(Some(h)) => {
                    if h.method != "GET" && h.method != "POST" {
                        return Err(405);
                    }
                    if h.chunked {
                        return Err(411);
                    }
                    let len = h.content_length.unwrap_or(0);
                    if h.method == "POST" && h.content_length.is_none() {
                        return Err(411);
                    }
                    if len > MAX_BODY {
                        return Err(413);
                    }
                    while buf.len() < h.end + len {
                        let n = sock.read(&mut chunk).await.map_err(|_| 400u16)?;
                        if n == 0 {
                            return Err(400);
                        }
                        buf.extend_from_slice(&chunk[..n]);
                    }
                    return Ok((h.method, h.path, buf[h.end..h.end + len].to_vec()));
                }
                Ok(None) => {}
                Err(code) => return Err(code),
            }
            let n = sock.read(&mut chunk).await.map_err(|_| 400u16)?;
            if n == 0 {
                return Err(400);
            }
            buf.extend_from_slice(&chunk[..n]);
        }
    })
    .await;
    let (reply, tell) = match read {
        Err(_) => (error(408), vec![]),
        Ok(Err(code)) => (error(code), vec![]),
        Ok(Ok((method, path, body))) => respond(s, &method, &path, &body),
    };
    let _ = sock.write_all(&wire(&reply)).await;
    let _ = sock.shutdown().await;
    for t in tell {
        s.note(&t).await;
    }
}

/// Answers on `listener` until the process ends.
pub async fn serve(listener: TcpListener, s: Arc<Signup>) {
    let open = Arc::new(tokio::sync::Semaphore::new(32));
    loop {
        let Ok((sock, _)) = listener.accept().await else {
            tokio::time::sleep(Duration::from_millis(200)).await;
            continue;
        };
        let Ok(permit) = open.clone().try_acquire_owned() else {
            drop(sock);
            continue;
        };
        let s = s.clone();
        tokio::spawn(async move {
            handle(sock, &s).await;
            drop(permit);
        });
    }
}
