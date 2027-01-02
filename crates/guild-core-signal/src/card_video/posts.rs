//! Posts on X: which links are one, who may be asked about it, and what the
//! answers say. They come from the web, so nothing in them is believed: only
//! addresses on `HOSTS` are used, and a file is looked at before it's sent.

use super::{allowed, host};
use serde::{Deserialize, Serialize};

/// The most lines a video has (its shorter side): more is bytes that a card
/// doesn't show.
const MAX_LINES: u32 = 720;
/// The longest title and text a card takes from an answer, in characters.
const MAX_TITLE: usize = 200;
const MAX_TEXT: usize = 1000;

/// Where a link to a post goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Site {
    /// X itself.
    X,
    /// fxtwitter.com and fixupx.com, which answer for what they show.
    Fx,
    /// vxtwitter.com and fixvx.com, the same.
    Vx,
}

/// A link to a post.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    pub site: Site,
    /// Whose, as the link has it ("i" in one that doesn't say).
    pub user: String,
    /// The post's number.
    pub id: String,
}

impl Link {
    /// The post `url` is a link to, if it is one.
    pub fn of(url: &str) -> Option<Link> {
        let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
        let rest = rest.split(['?', '#']).next()?;
        let (host, path) = rest.split_once('/')?;
        let host = host.to_ascii_lowercase();
        let host = ["www.", "mobile.", "m."].iter().find_map(|p| host.strip_prefix(p)).unwrap_or(&host);
        let site = match host {
            "x.com" | "twitter.com" => Site::X,
            "fxtwitter.com" | "fixupx.com" => Site::Fx,
            "vxtwitter.com" | "fixvx.com" => Site::Vx,
            _ => return None,
        };
        let parts: Vec<&str> = path.split('/').collect();
        let (user, id) = match parts[..] {
            ["i", "web", "status", id, ..] | ["i", "status", id, ..] => ("i", id),
            [user, "status" | "statuses", id, ..] => (user, id),
            _ => return None,
        };
        let named = (1..=30).contains(&user.len()) && user.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
        (named && is_id(id)).then(|| Link { site, user: user.into(), id: id.into() })
    }

    /// What to ask about it, or nothing: who shares what is told only to
    /// the site the link goes to already. X itself says nothing of a
    /// post's video to anyone but its own pages, and whether another may
    /// be asked about a link to X is the user's to decide.
    pub fn ask(&self) -> Option<String> {
        let host = match self.site {
            Site::X => return None,
            Site::Fx => "api.fxtwitter.com",
            Site::Vx => "api.vxtwitter.com",
        };
        Some(format!("https://{host}/{}/status/{}", self.user, self.id))
    }

    /// The answer to [`Link::ask`], if it's about this post.
    pub fn read(&self, answer: &[u8]) -> Option<Post> {
        let v = serde_json::from_slice(answer).ok()?;
        let post = match self.site {
            Site::X => None,
            Site::Fx => read_fx(&v),
            Site::Vx => read_vx(&v),
        }?;
        (post.id == self.id).then_some(post)
    }
}

fn is_id(s: &str) -> bool {
    (1..=20).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())
}

/// What an answer says of a post.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Post {
    pub id: String,
    pub name: String,
    pub handle: String,
    pub text: String,
    /// X, or who wrote it, marks it as not for everyone: it goes without
    /// its pictures and its video.
    pub sensitive: bool,
    /// Its picture, or its video's still.
    pub still: Option<String>,
    pub video: Option<Video>,
}

impl Post {
    /// The card's title: "Ada (@ada)".
    pub fn title(&self) -> String {
        match (self.name.is_empty(), self.handle.is_empty()) {
            (false, false) => format!("{} (@{})", self.name, self.handle),
            (false, true) => self.name.clone(),
            _ => format!("@{}", self.handle),
        }
    }

    /// The picture a card may show.
    pub fn picture(&self) -> Option<&str> {
        self.still.as_deref().filter(|_| !self.sensitive)
    }

    /// The video that may go along.
    pub fn playable(&self) -> Option<&Video> {
        self.video.as_ref().filter(|v| !self.sensitive && !v.files.is_empty())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Video {
    /// A GIF, as X calls a silent video that loops.
    pub gif: bool,
    /// Its files' addresses, the best first. One that turns out bigger than
    /// [`super::MAX_BYTES`] is passed over for the next.
    pub files: Vec<String>,
}

/// `url`, if it's a file on X's own servers.
fn on_x(url: &str) -> Option<&str> {
    Some(url).filter(|u| allowed(u) && host(u).is_some_and(|h| h.ends_with(".twimg.com")))
}

fn words(v: &serde_json::Value, max: usize) -> String {
    let s = v.as_str().unwrap_or("").trim();
    match s.char_indices().nth(max) {
        Some((i, _)) => format!("{}…", s[..i].trim_end()),
        None => s.into(),
    }
}

fn read_fx(v: &serde_json::Value) -> Option<Post> {
    let t = &v["tweet"];
    let first = |k: &str| t["media"][k].as_array().and_then(|a| a.first()).cloned().unwrap_or_default();
    let (video, photo) = (first("videos"), first("photos"));
    let still = video["thumbnail_url"].as_str().or(photo["url"].as_str());
    let files = match video["formats"].as_array().or(video["variants"].as_array()) {
        Some(list) => list
            .iter()
            .filter(|f| f["codec"].as_str().is_none_or(|c| c.eq_ignore_ascii_case("h264")))
            .filter_map(|f| Some((f["url"].as_str()?, f["bitrate"].as_u64().unwrap_or(0))))
            .collect(),
        None => video["url"].as_str().map(|u| (u, 0)).into_iter().collect(),
    };
    Some(Post {
        id: t["id"].as_str()?.into(),
        name: words(&t["author"]["name"], MAX_TITLE),
        handle: words(&t["author"]["screen_name"], MAX_TITLE),
        text: words(&t["text"], MAX_TEXT),
        sensitive: t["possibly_sensitive"].as_bool().unwrap_or(false),
        still: still.and_then(on_x).map(Into::into),
        video: video.is_object().then(|| Video { gif: video["type"] == "gif", files: in_order(files) }),
    })
}

fn read_vx(v: &serde_json::Value) -> Option<Post> {
    let media = v["media_extended"].as_array().cloned().unwrap_or_default();
    let video = media.iter().find(|m| m["type"] == "video" || m["type"] == "gif");
    let still = video.map(|m| &m["thumbnail_url"]).or(media.first().map(|m| &m["url"])).and_then(|u| u.as_str());
    Some(Post {
        id: v["tweetID"].as_str()?.into(),
        name: words(&v["user_name"], MAX_TITLE),
        handle: words(&v["user_screen_name"], MAX_TITLE),
        text: words(&v["text"], MAX_TEXT),
        sensitive: v["possibly_sensitive"].as_bool().unwrap_or(false),
        still: still.and_then(on_x).map(Into::into),
        video: video.map(|m| Video { gif: m["type"] == "gif", files: in_order(m["url"].as_str().map(|u| (u, 0)).into_iter().collect()) }),
    })
}

/// The MP4s among `files` (address and bitrate) that are worth trying, the
/// best first. The bitrate is the most a file may use, not what it does, so
/// its size isn't guessed from it.
fn in_order(files: Vec<(&str, u64)>) -> Vec<String> {
    let mut files: Vec<(u32, u64, &str)> = files
        .into_iter()
        .filter(|(u, _)| on_x(u).is_some() && u.split('?').next().is_some_and(|p| p.ends_with(".mp4")))
        .map(|(u, rate)| (lines_of(u), rate, u))
        .collect();
    // All of them too big, or a size that isn't said: the smallest first.
    let fits: Vec<_> = files.iter().filter(|f| f.0 <= MAX_LINES).copied().collect();
    if fits.is_empty() {
        files.sort();
    } else {
        files = fits;
        files.sort_by(|a, b| b.cmp(a));
    }
    files.dedup();
    files.truncate(6);
    files.into_iter().map(|f| f.2.into()).collect()
}

/// A file's shorter side, from its address (`…/vid/avc1/640x360/x.mp4`);
/// 0 if that doesn't say, as a GIF's.
fn lines_of(url: &str) -> u32 {
    let size = |part: &str| part.split_once('x').and_then(|(w, h)| Some(w.parse::<u32>().ok()?.min(h.parse().ok()?)));
    url.split('/').find_map(size).unwrap_or(0)
}
