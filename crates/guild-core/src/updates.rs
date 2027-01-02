//! App updates through a Signal group, once for every app (see DESIGN.md,
//! One watcher, in core). The publisher posts each build into the "update group" from
//! their own Signal app, with a line the apps read:
//!
//! ```text
//! sigcord update 1.2.3 (2045)                  Android: an .apk, its versionCode
//! sigcord update mac 0.1.1 (20261216.0900)     the Mac: a zip of sigcord.app,
//! sig=<base64 Ed25519 signature of the zip>    and its signature on a line
//! sigcord update linux 0.1.1 (20261216.0900)   Linux and Windows: a zip of the
//! sigcord update windows 0.1.1 (20261216.0900) app's folder, signed as the Mac's
//! sigcord update ios 1.2.3 (612193923)         iOS: no file, but on a line
//! https://example.org/sigcord/                 of its own, the install page
//! ```
//!
//! Here: reading `update.json` (the group's link and who may publish),
//! reading posts, and which offer wins; the watcher ([`Watcher`]), which
//! joins the group, keeps it quiet and out of every list, looks for offers
//! and downloads them; and when a desktop update may install itself
//! ([`desktop`]). What stays in each app is checking what was downloaded
//! (the desktop's signature and app, Android's APK signer and package) and
//! installing it.
//!
//! Old builds read the same posts, so nothing here may change what a post
//! means: each platform's line is read exactly as that platform's own
//! parser read it before it moved here (the Mac's in Rust, Android's and
//! iOS's in Dart), and `tests/vectors/update_post.json` pins them.
//!
//! Not translated: the update group's lines, which every app there is reads, what's
//! wrong with our own setup, and names of files.

pub mod desktop;
mod watcher;

pub use watcher::{clean, off, quiet, Phase, Timing, UpdateView, Watch, Watcher};

use crate::backend::Attachment;
use crate::views::MessageView;
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Which app reads the posts: each has a line of its own, and only reads
/// its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    Android,
    Mac,
    Ios,
    Linux,
    Windows,
}

impl Platform {
    /// The desktop build's own platform: each reads only its own posts.
    pub const fn desktop(os: crate::desktop_os::DesktopOs) -> Platform {
        match os {
            crate::desktop_os::DesktopOs::Mac => Platform::Mac,
            crate::desktop_os::DesktopOs::Linux => Platform::Linux,
            crate::desktop_os::DesktopOs::Windows => Platform::Windows,
            // Never asked: a page doesn't update itself (Feature::SelfUpdate).
            crate::desktop_os::DesktopOs::Web => Platform::Linux,
        }
    }

    /// The word after `sigcord update` in a desktop post (none for Android,
    /// whose line has none, nor iOS, whose line has a page, not a file).
    pub const fn desktop_word(self) -> Option<&'static str> {
        match self {
            Platform::Mac => Some("mac"),
            Platform::Linux => Some("linux"),
            Platform::Windows => Some("windows"),
            Platform::Android | Platform::Ios => None,
        }
    }
}

// ------------------------------------------------------------------ config

/// The update group and who may publish in it (`mobile/app/assets/update.json`,
/// which the desktop bakes in too).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Config {
    /// The group's invite link (https://signal.group/#…).
    pub link: String,
    /// ACIs whose posts count, lower case.
    pub publishers: BTreeSet<String>,
}

/// What Dart's `trim()` took off: Unicode's whitespace and the BOM (Rust's
/// `is_whitespace` leaves out the BOM).
fn dart_space(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}'
}

fn js_trim(s: &str) -> &str {
    s.trim_matches(dart_space)
}

/// What `\s` matched in Dart's RegExp (JavaScript's): the same, but not
/// U+0085.
fn js_space(c: char) -> bool {
    dart_space(c) && c != '\u{85}'
}

/// An ACI: a UUID in lower case.
pub fn is_aci(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 36
        && b.iter().enumerate().all(|(i, &c)| if matches!(i, 8 | 13 | 18 | 23) { c == b'-' } else { c.is_ascii_digit() || (b'a'..=b'f').contains(&c) })
}

impl Config {
    pub fn enabled(&self) -> bool {
        !self.link.is_empty() && !self.publishers.is_empty()
    }

    /// Anything incomplete or malformed is off (and logged), never half on.
    pub fn parse(text: &str) -> Config {
        match Self::try_parse(text) {
            Ok(c) => c,
            Err(e) => {
                tracing::warn!("updates: update.json: {e}; updates are off");
                Config::default()
            }
        }
    }

    /// As [`Config::parse`], saying why it's off. Empty is fine (off).
    pub fn try_parse(text: &str) -> Result<Config, String> {
        let j: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let j = j.as_object().ok_or("not an object")?;
        let link = match j.get("invite_link") {
            None | Some(serde_json::Value::Null) => String::new(),
            Some(serde_json::Value::String(s)) => js_trim(s).to_string(),
            Some(_) => return Err("invite_link isn't text".into()),
        };
        let pubs: BTreeSet<String> = match j.get("publishers") {
            None | Some(serde_json::Value::Null) => BTreeSet::new(),
            Some(serde_json::Value::Array(a)) => a
                .iter()
                .map(|p| js_trim(&p.as_str().map(str::to_string).unwrap_or_else(|| p.to_string())).to_lowercase())
                .filter(|p| !p.is_empty())
                .collect(),
            Some(_) => return Err("publishers isn't a list".into()),
        };
        if link.is_empty() && pubs.is_empty() {
            return Ok(Config::default());
        }
        if !link.starts_with("https://signal.group/#") || link.contains(js_space) {
            return Err("invite_link isn't a signal.group link".into());
        }
        if pubs.is_empty() || !pubs.iter().all(|p| is_aci(p)) {
            return Err("publishers must be ACIs (UUIDs)".into());
        }
        Ok(Config { link, publishers: pubs })
    }
}

/// Who Send to developer sends debug logs to: update.json's `developer`,
/// an ACI. Empty, missing or not an ACI: nobody (see DESIGN.md, Debug log).
pub fn developer(text: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let d = js_trim(v.get("developer")?.as_str()?).to_lowercase();
    is_aci(&d).then_some(d)
}

/// update.json as the apps read it: the update group, if it's on, and who
/// Send to developer sends to.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ConfigView {
    pub enabled: bool,
    pub link: String,
    pub publishers: Vec<String>,
    pub developer: Option<String>,
    /// Why updates are off, when the file is wrong rather than empty.
    pub error: Option<String>,
}

pub fn config_view(text: &str) -> ConfigView {
    let (c, error) = match Config::try_parse(text) {
        Ok(c) => (c, None),
        Err(e) => (Config::default(), Some(e)),
    };
    ConfigView { enabled: c.enabled(), link: c.link, publishers: c.publishers.into_iter().collect(), developer: developer(text), error }
}

// ------------------------------------------------------------------ builds

/// A build number: up to three numbers with dots, compared as numbers.
/// The Mac's is CFBundleVersion (bundle.sh writes the build time,
/// `20261215.1432`); Android's is the APK's versionCode and iOS's its
/// CFBundleVersion, one number each. Missing parts are 0, so `2` = `2.0`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Build(pub [u64; 3]);

impl Build {
    pub fn parse(s: &str) -> Option<Build> {
        let parts: Vec<&str> = s.split('.').collect();
        if parts.is_empty() || parts.len() > 3 {
            return None;
        }
        let mut b = [0u64; 3];
        for (i, p) in parts.iter().enumerate() {
            if p.is_empty() || p.len() > 12 || !p.bytes().all(|c| c.is_ascii_digit()) {
                return None;
            }
            b[i] = p.parse().ok()?;
        }
        Some(Build(b))
    }

    /// A one-number build (Android's versionCode, iOS's build).
    pub fn code(n: u64) -> Build {
        Build([n, 0, 0])
    }
}

impl std::fmt::Display for Build {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let [a, b, c] = self.0;
        match (b, c) {
            (0, 0) => write!(f, "{a}"),
            (_, 0) => write!(f, "{a}.{b}"),
            _ => write!(f, "{a}.{b}.{c}"),
        }
    }
}

impl Serialize for Build {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Build {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Build, D::Error> {
        let v = serde_json::Value::deserialize(d)?;
        match &v {
            serde_json::Value::Number(n) => n.as_u64().map(Build::code),
            serde_json::Value::String(s) => Build::parse(s),
            _ => None,
        }
        .ok_or_else(|| serde::de::Error::custom(format!("not a build number: {v}")))
    }
}

// ------------------------------------------------------------------- lines

/// What an update post says, for its platform.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Line {
    /// The version as shown (`1.2.3`).
    pub name: String,
    pub build: Build,
    /// The build as written (`20261215.0745`; [`Build`] drops the 0).
    pub build_text: String,
    /// The Mac's: the zip's signature, base64 of 64 bytes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sig: Option<String>,
    /// iOS's: the install page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
}

/// A post's lines as Dart's multi-line RegExp saw them: `^` and `$` meet at
/// `\n`, `\r`, U+2028 and U+2029 (JavaScript's line terminators). Android's
/// and iOS's lines were read that way.
fn js_lines(body: &str) -> impl Iterator<Item = &str> {
    body.split(['\n', '\r', '\u{2028}', '\u{2029}'])
}

/// `NAME`: as both parsers took it, 1 to 40 of letters, digits and `._+-`,
/// starting with a letter or digit.
fn valid_name(n: &str) -> bool {
    let mut cs = n.chars();
    (1..=40).contains(&n.len()) && cs.next().is_some_and(|c| c.is_ascii_alphanumeric()) && cs.all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '-'))
}

/// `[ \t]*{head}NAME (DIGITS)[ \t\r]*` on a line of its own, DIGITS 1 to
/// 10 of them: the phone's `^[ \t]*sigcord update … \((\d{1,10})\)[ \t\r]*$`.
fn dart_line<'a>(line: &'a str, head: &str) -> Option<(&'a str, &'a str)> {
    let l = line.trim_start_matches([' ', '\t']).trim_end_matches([' ', '\t', '\r']);
    let rest = l.strip_prefix(head)?;
    let (name, rest) = rest.split_once(' ')?;
    let digits = rest.strip_prefix('(')?.strip_suffix(')')?;
    (valid_name(name) && (1..=10).contains(&digits.len()) && digits.bytes().all(|c| c.is_ascii_digit())).then_some((name, digits))
}

/// Android's `sigcord update NAME (CODE)`: the first such line, its
/// versionCode from 1 to Android's largest. The Mac's and iOS's lines never
/// match: a version can't hold a space.
pub fn android_line(body: &str) -> Option<Line> {
    let (name, digits) = js_lines(body).find_map(|l| dart_line(l, "sigcord update "))?;
    let code: u64 = digits.parse().ok()?;
    (1..=2_100_000_000).contains(&code).then(|| Line { name: name.into(), build: Build::code(code), build_text: digits.into(), sig: None, link: None })
}

/// A page we'd open: https, a host, no name or password in it. As Dart's
/// `Uri.tryParse` read it for the iOS app (`isInstallPage`): the address's
/// authority ends at `/`, `\`, `?` or `#`; a name before an `@` (an empty
/// one is no name), a second `@`, a stray bracket, a port that isn't digits
/// or a bracketed address that isn't IPv6 (or IPvFuture) make it no page.
pub fn is_install_page(link: &str) -> bool {
    let Some(rest) = link.strip_prefix("https://") else { return false };
    let authority = &rest[..rest.find(['/', '\\', '?', '#']).unwrap_or(rest.len())];
    let host_port = match authority.split_once('@') {
        Some((user, hp)) => {
            if !user.is_empty() || hp.contains('@') {
                return false;
            }
            hp
        }
        None => authority,
    };
    let digits = |p: &str| p.bytes().all(|c| c.is_ascii_digit());
    if let Some(inner) = host_port.strip_prefix('[') {
        let Some((literal, after)) = inner.split_once(']') else { return false };
        let port_ok = after.is_empty() || after.strip_prefix(':').is_some_and(digits);
        let ipv6 = literal.parse::<std::net::Ipv6Addr>().is_ok();
        let future = literal.strip_prefix(['v', 'V']).and_then(|v| v.split_once('.')).is_some_and(|(hex, rest)| {
            !hex.is_empty()
                && hex.bytes().all(|c| c.is_ascii_hexdigit())
                && !rest.is_empty()
                && rest.bytes().all(|c| c.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:".contains(&c))
        });
        return port_ok && (ipv6 || future);
    }
    let (host, port) = host_port.split_once(':').unwrap_or((host_port, ""));
    !host.is_empty() && !host.contains(['[', ']']) && digits(port)
}

/// iOS's `sigcord update ios NAME (BUILD)` and, on a line of its own, the
/// install page: the first line that is only an https address (of up to
/// 2000 UTF-16 units, as Dart counted) and a page we'd open.
pub fn ios_line(body: &str) -> Option<Line> {
    let (name, digits) = js_lines(body).find_map(|l| dart_line(l, "sigcord update ios "))?;
    let code: u64 = digits.parse().ok()?;
    if code < 1 {
        return None;
    }
    let link = js_lines(body).find_map(|l| {
        let l = l.trim_start_matches([' ', '\t']).trim_end_matches([' ', '\t', '\r']);
        let after = l.strip_prefix("https://")?;
        let units = after.encode_utf16().count();
        ((1..=2000).contains(&units) && !after.contains(js_space) && is_install_page(l)).then(|| l.to_string())
    })?;
    Some(Line { name: name.into(), build: Build::code(code), build_text: digits.into(), sig: None, link: Some(link) })
}

/// A `sig=` value: base64 of exactly 64 bytes.
pub fn decode_sig(text: &str) -> Option<[u8; 64]> {
    B64.decode(text.trim()).ok()?.try_into().ok()
}

/// The Mac's `sigcord update mac NAME (BUILD)` on a line of its own, and
/// `sig=` with the zip's signature on another (either first): the first of
/// each that reads. Android's line isn't one, even with a signature.
pub fn mac_line(body: &str) -> Option<Line> {
    signed_line(body, "mac")
}

/// Linux's and Windows' lines: the Mac's, with their own word
/// (`sigcord update linux …`, `sigcord update windows …`), read the same
/// way, so each desktop reads only its own.
pub fn desktop_line(platform: Platform, body: &str) -> Option<Line> {
    signed_line(body, platform.desktop_word()?)
}

/// `sigcord update WORD NAME (BUILD)` and its `sig=` line, as the Mac's
/// parser read them.
fn signed_line(body: &str, word: &str) -> Option<Line> {
    let trim = |l: &'_ str| -> String { l.trim_start_matches([' ', '\t']).trim_end_matches([' ', '\t', '\r']).to_string() };
    let head = format!("sigcord update {word} ");
    let (name, build, build_text) = body.lines().find_map(|l| {
        let l = trim(l);
        let rest = l.strip_prefix(head.as_str())?;
        let (name, rest) = rest.split_once(' ')?;
        let text = rest.strip_prefix('(')?.strip_suffix(')')?;
        let build = Build::parse(text)?;
        valid_name(name).then(|| (name.to_string(), build, text.to_string()))
    })?;
    let sig = body.lines().find_map(|l| {
        let l = trim(l);
        let v = l.strip_prefix("sig=")?;
        decode_sig(v).map(|_| v.trim().to_string())
    })?;
    Some(Line { name, build, build_text, sig: Some(sig), link: None })
}

/// `body`'s update line for `platform`, if it has one.
pub fn line(platform: Platform, body: &str) -> Option<Line> {
    match platform {
        Platform::Android => android_line(body),
        Platform::Mac => mac_line(body),
        Platform::Ios => ios_line(body),
        Platform::Linux | Platform::Windows => desktop_line(platform, body),
    }
}

// ------------------------------------------------------------------ offers

pub const APK_MIME: &str = "application/vnd.android.package-archive";

/// An .apk: by its type, or by its name (Signal Desktop may send one as
/// application/octet-stream). What's inside is the app's to check.
pub fn is_apk(a: &Attachment) -> bool {
    !a.id.is_empty() && (a.content_type == APK_MIME || a.file_name.as_deref().is_some_and(|n| n.to_lowercase().ends_with(".apk")))
}

/// A zip, the same way.
pub fn is_zip(a: &Attachment) -> bool {
    !a.id.is_empty()
        && (matches!(a.content_type.as_str(), "application/zip" | "application/x-zip-compressed") || a.file_name.as_deref().is_some_and(|n| n.to_lowercase().ends_with(".zip")))
}

/// What an offer is read from: a message, as far as updates care.
#[derive(Clone, Copy, Debug)]
pub struct Post<'a> {
    pub author: &'a str,
    pub body: &'a str,
    pub attachments: &'a [Attachment],
    pub sent_at: u64,
    /// Deleted, or view-once.
    pub gone: bool,
}

impl<'a> From<&'a MessageView> for Post<'a> {
    fn from(m: &'a MessageView) -> Self {
        Post { author: &m.author, body: &m.body, attachments: &m.attachments, sent_at: m.sent_at, gone: m.deleted || m.view_once }
    }
}

/// A publisher's post offering a build.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub platform: Platform,
    pub line: Line,
    /// What to download: Android's .apk, a desktop's zip; iOS has none.
    pub file: Option<Attachment>,
    /// The publisher, lower case.
    pub author: String,
    pub sent_at: u64,
}

impl Offer {
    /// Which post and build: a build posted twice is two offers.
    pub fn key(&self) -> String {
        format!("{}:{}:{}", self.author, self.sent_at, self.line.build)
    }

    /// The download's file name in the app's folder, as each app named it
    /// before (so a download kept across a restart is found again).
    pub fn file_name(&self) -> String {
        match self.platform {
            Platform::Android => format!("signal-guilds-{}-{}.apk", self.line.build, self.sent_at),
            Platform::Mac => format!("sigcord-mac-{}-{}.zip", self.line.build, self.sent_at),
            Platform::Linux => format!("sigcord-linux-{}-{}.zip", self.line.build, self.sent_at),
            Platform::Windows => format!("sigcord-windows-{}-{}.zip", self.line.build, self.sent_at),
            // Never downloaded: iOS opens the page.
            Platform::Ios => format!("sigcord-ios-{}-{}", self.line.build, self.sent_at),
        }
    }

    /// A desktop's signature, decoded.
    pub fn sig(&self) -> Option<[u8; 64]> {
        decode_sig(self.line.sig.as_deref()?)
    }

    pub fn view(&self) -> OfferView {
        OfferView {
            key: self.key(),
            platform: self.platform,
            name: self.line.name.clone(),
            build: self.line.build,
            build_text: self.line.build_text.clone(),
            code: match self.platform {
                Platform::Mac | Platform::Linux | Platform::Windows => None,
                Platform::Android | Platform::Ios => Some(self.line.build.0[0]),
            },
            file: self.file.clone(),
            link: self.line.link.clone(),
            sig: self.line.sig.clone(),
            author: self.author.clone(),
            sent_at: self.sent_at,
        }
    }
}

/// An offer as the apps get it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct OfferView {
    pub key: String,
    pub platform: Platform,
    pub name: String,
    pub build: Build,
    pub build_text: String,
    /// Android's versionCode, iOS's build number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<u64>,
    pub file: Option<Attachment>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sig: Option<String>,
    pub author: String,
    pub sent_at: u64,
}

/// `p` as an offer for `platform`: from a publisher, with that platform's
/// line, and its file (an .apk, a desktop's zip; iOS's page is in the line).
pub fn offer_of(p: &Post, cfg: &Config, platform: Platform) -> Option<Offer> {
    if p.gone {
        return None;
    }
    let author = p.author.to_lowercase();
    if !cfg.publishers.contains(&author) {
        return None;
    }
    let line = line(platform, p.body)?;
    let file = match platform {
        Platform::Android => Some(p.attachments.iter().find(|a| is_apk(a))?.clone()),
        Platform::Mac | Platform::Linux | Platform::Windows => Some(p.attachments.iter().find(|a| is_zip(a))?.clone()),
        Platform::Ios => None,
    };
    Some(Offer { platform, line, file, author, sent_at: p.sent_at })
}

/// Every offer above `installed`, best first: the highest build, and of a
/// build posted twice, the later post (of two at once, the one listed
/// first).
pub fn offers<'a>(posts: impl IntoIterator<Item = Post<'a>>, cfg: &Config, platform: Platform, installed: Build) -> Vec<Offer> {
    let mut v: Vec<Offer> = posts.into_iter().filter_map(|p| offer_of(&p, cfg, platform)).filter(|o| o.line.build > installed).collect();
    v.sort_by(|a, b| (b.line.build, b.sent_at).cmp(&(a.line.build, a.sent_at)));
    v
}

/// The best of [`offers`], or none.
pub fn newest_offer<'a>(posts: impl IntoIterator<Item = Post<'a>>, cfg: &Config, platform: Platform, installed: Build) -> Option<Offer> {
    offers(posts, cfg, platform, installed).into_iter().next()
}

#[cfg(test)]
mod tests;
