//! Activities (Discord's apps that run inside a call). An app lists them
//! in its directory listing, each a web page of its own: "Activity: Sketch
//! Together · https://sketch.example/play". Starting one in a chat posts a
//! line with a fresh session link, "🎮 Started Sketch Together (an
//! activity by Ada): https://sketch.example/play?instance=…", which
//! official Signal users can open too. Everyone who opens that link is in
//! the same session of the app's page. Our apps show the line as a card
//! with Join, and list a call's running activities. The page gets only the
//! session id; who you are stays with you, unless you tell it.

use serde::{Deserialize, Serialize};

/// Most activities an app lists.
pub const MAX_ACTIVITIES: usize = 10;
/// How long a started activity counts as running.
pub const RUNNING_MS: u64 = 6 * 60 * 60 * 1000;
// These are read back, by every app there is.
const LISTING: &str = "Activity: ";
const SEP: &str = " · ";
// Not translated: read back.
const HEAD: &str = "🎮 Started ";
// Not translated: read back.
const BY: &str = " (an activity by ";

/// One of an app's activities.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivityDef {
    pub name: String,
    pub url: String,
}

/// A name that reads in a listing and a start line: 1 to 40 characters,
/// one line, no brackets or " · ".
pub fn valid_name(n: &str) -> bool {
    let c = n.chars().count();
    (1..=40).contains(&c) && n.trim() == n && !n.contains(['\n', '\r', '(', ')']) && !n.contains(SEP) && !n.chars().any(char::is_control)
}

/// An https address we'll open: a host (no login in front of it, as in
/// "https://bank.example@evil.example"), no spaces or fragment, at most
/// 300 characters.
pub fn valid_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else { return false };
    let host = host(url);
    url.len() <= 300
        && !host.is_empty()
        && host.bytes().all(|b| b.is_ascii_alphanumeric() || b".-:[]".contains(&b))
        && !rest.contains('#')
        && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// The address's host (and port), to show where Join goes.
pub fn host(url: &str) -> &str {
    let rest = url.strip_prefix("https://").unwrap_or("");
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    &rest[..end]
}

pub fn valid(a: &ActivityDef) -> bool {
    valid_name(&a.name) && valid_url(&a.url)
}

/// Its line in a listing.
pub fn listing_line(a: &ActivityDef) -> String {
    format!("{LISTING}{}{SEP}{}", a.name, a.url)
}

pub fn parse_listing_line(l: &str) -> Option<ActivityDef> {
    let (name, url) = l.strip_prefix(LISTING)?.rsplit_once(SEP)?;
    let a = ActivityDef { name: name.to_string(), url: url.to_string() };
    valid(&a).then_some(a)
}

/// A session of the activity: its page with a fresh `instance`.
pub fn session_url(url: &str) -> String {
    let id = &uuid::Uuid::new_v4().simple().to_string()[..16];
    let sep = if url.contains('?') { '&' } else { '?' };
    format!("{url}{sep}instance={id}")
}

/// The line that starts one.
pub fn start_text(app: &str, name: &str, session: &str) -> String {
    format!("{HEAD}{name}{BY}{app}): {session}")
}

/// A started activity, from its line.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Started {
    pub app: String,
    pub name: String,
    pub url: String,
    pub host: String,
}

pub fn parse_start(body: &str) -> Option<Started> {
    let rest = body.strip_prefix(HEAD)?;
    if rest.contains('\n') {
        return None;
    }
    let (head, url) = rest.rsplit_once("): ")?;
    let (name, app) = head.split_once(BY)?;
    (valid_name(name) && valid_url(url) && !app.trim().is_empty()).then(|| Started {
        app: app.to_string(),
        name: name.to_string(),
        url: url.to_string(),
        host: host(url).to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_round_trip() {
        let a = ActivityDef { name: "Sketch Together".into(), url: "https://sketch.example/play?mode=team".into() };
        assert_eq!(parse_listing_line(&listing_line(&a)), Some(a.clone()));
        let s = session_url(&a.url);
        assert!(s.starts_with("https://sketch.example/play?mode=team&instance=") && s.len() == a.url.len() + 26, "{s}");
        assert!(session_url("https://x.example").contains("x.example?instance="));
        let line = start_text("Ada (beta): the bot", &a.name, &s);
        let got = parse_start(&line).unwrap();
        assert_eq!((got.app.as_str(), got.name.as_str(), got.url.as_str(), got.host.as_str()), ("Ada (beta): the bot", "Sketch Together", s.as_str(), "sketch.example"));
    }

    #[test]
    fn refuses_what_we_wont_open() {
        for url in ["http://x.example", "javascript:alert(1)", "https://", "https:// x.example", "https://x.example/a#b", "https://x\u{202e}.example", "https://bank.example@evil.example/"] {
            assert!(!valid_url(url), "{url}");
        }
        assert!(valid_url("https://x.example:8443/a?b=c"));
        for name in ["", " pad", "a (b)", "two\nlines", "x · y", &"n".repeat(41)] {
            assert!(!valid_name(name), "{name:?}");
        }
        assert!(parse_start("🎮 Started Chess (an activity by Ada): http://chess.example").is_none());
        assert!(parse_start("🎮 Started Chess (an activity by Ada): https://chess.example\nmore").is_none());
    }
}
