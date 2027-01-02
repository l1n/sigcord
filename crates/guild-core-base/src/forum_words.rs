//! A forum's (or media channel's) words and its tag filter, once for both
//! apps (see docs/design/shared-logic.md). Each app wrote its own and
//! they differed: New Post was "New post" on the phone; a post's replies
//! were "3 replies" on the computer and a bare "3" on the phone; an empty
//! forum, and a filter that left nothing, said different things; the
//! computer filtered by one tag at a time, the phone by any of several;
//! New Post's form named its fields differently, only the phone capped a
//! title at a thread's 100 characters, and only the phone took a picked
//! file's name as a media post's title. Discord's words, and the phone's
//! filter (any of the tags picked).

use crate::when::{self, Local};
use crate::lang::{self, Word};
use crate::{tr, tr_n, word};
use serde::Serialize;

pub const NEW_POST: Word = word!("New Post", in "a button: in a forum");

/// A post marked archived.
pub const ARCHIVED: Word = word!("Archived", in "on a forum's post: it's closed");

/// What a media post's file has to be.
pub const NOT_MEDIA: Word = word!("A media post is a picture or a video.");

/// "No replies", "1 reply", "12 replies".
pub fn replies(count: u32) -> String {
    match count {
        0 => tr!("No replies").into(),
        n => tr_n!(n, "1 reply", "{n} replies"),
    }
}

/// A post's foot: who started it, and when its last message was ("Ada ·
/// Today at 2:05 PM"; who alone before any).
pub fn post_line(by: &str, last_at: Option<Local>, now: Local, clock24: bool) -> String {
    let last = last_at.filter(|a| a.ms > 0).map(|at| when::when_label(at, now, clock24));
    lang::facts([by.to_string(), last.unwrap_or_default()])
}

/// A post's replies and foot, together (`sg_pure`'s `forum_post_words`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PostWords {
    pub replies: String,
    pub line: String,
}

pub fn post_words(count: u32, by: &str, last_at: Option<Local>, now: Local, clock24: bool) -> PostWords {
    PostWords { replies: replies(count), line: post_line(by, last_at, now, clock24) }
}

/// The posts a filter shows: the places in `posts` (each post's tags) of
/// those with any of the `picked` tags. A tag the forum no longer has
/// (`forum_tags`) doesn't count; with none picked, every post shows.
pub fn shown(posts: &[Vec<String>], forum_tags: &[String], picked: &[String]) -> Vec<usize> {
    let picked: Vec<&String> = picked.iter().filter(|t| forum_tags.contains(t)).collect();
    posts.iter().enumerate().filter(|(_, tags)| picked.is_empty() || tags.iter().any(|t| picked.contains(&t))).map(|(i, _)| i).collect()
}

/// What an empty list says, and under it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Empty {
    pub title: String,
    pub body: String,
}

/// The list with nothing to show: a forum with no posts (`any` false), or
/// a filter that leaves none. `media`: a media channel.
pub fn empty(any: bool, media: bool) -> Empty {
    let (title, body) = match (any, media) {
        (true, _) => (tr!("No posts with those tags"), tr!("Pick other tags, or none to see every post.")),
        (false, true) => (tr!("No posts yet"), tr!("Share a picture or video: each post gets its own thread for replies.")),
        (false, false) => (tr!("No posts yet"), tr!("Start one: each post gets its own thread for replies.", in "under: No posts yet")),
    };
    Empty { title: title.into(), body: body.into() }
}

/// New Post's form.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PostForm {
    /// "New Post in #ideas".
    pub title: String,
    /// A media post's file: its heading, its button (and once one's
    /// chosen), and what it says before.
    pub file: String,
    pub choose: String,
    pub change: String,
    pub no_file: String,
    pub name: String,
    /// Discord's thread name cap: core refuses a longer title.
    pub max: usize,
    pub body: String,
    pub body_hint: String,
    pub tags: String,
    pub note: String,
    pub action: String,
}

/// New Post in the forum (or media channel, `media`) named `channel`.
pub fn post_form(channel: &str, media: bool) -> PostForm {
    PostForm {
        title: tr!("New Post in #{channel}", in "a dialog's title: in that forum"),
        file: tr!("Picture or Video", in "a heading: the file to post").into(),
        choose: tr!("Choose Picture or Video…", in "a button: the file to post").into(),
        change: tr!("Change…", in "a button: to post another file than the one chosen").into(),
        no_file: tr!("No file chosen").into(),
        name: tr!("Post Title", in "a heading: the title of a forum's post").into(),
        max: crate::thread_words::NAME_MAX,
        body: tr!("Message", in "a heading: what a forum's post says").into(),
        body_hint: if media { tr!("Say something about it (optional)", in "what the box says while it's empty: the picture or video") } else { tr!("What's it about?", in "what the box says while it's empty: a forum's post") }.into(),
        tags: tr!("Tags", in "a heading: the tags of a forum's post").into(),
        note: tr!("The post goes to the channel's Signal group, headed by its title; replies gather in its thread.").into(),
        action: tr!("Post", in "a button: sends a new post to a forum").into(),
    }
}

/// What stops New Post, in its words, or None: no title, a title past a
/// thread's 100 characters, or a media post with no file.
pub fn post_problem(title: &str, media: bool, has_file: bool) -> Option<String> {
    let max = crate::thread_words::NAME_MAX;
    if title.trim().is_empty() {
        Some(tr!("Give the post a title.").into())
    } else if title.trim().chars().count() > max {
        Some(tr_n!(n = max, "Keep the title to 1 character.", "Keep the title to {n} characters."))
    } else if media && !has_file {
        Some(tr!("Choose a picture or video to post.").into())
    } else {
        None
    }
}

/// A media post's title from its picked file's name, when none is typed:
/// the name without its extension ("Sunset.JPG" is "Sunset").
pub fn title_from_file(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    match base.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() && ext.chars().all(|c| c.is_ascii_alphanumeric()) => stem.to_string(),
        _ => base.to_string(),
    }
}

/// The words above that take nothing, for the phone (`sg_pure`'s
/// `forum_words`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Words {
    pub new_post: &'static str,
    pub archived: &'static str,
    pub not_media: &'static str,
}

pub fn words() -> Words {
    Words { new_post: NEW_POST.text(), archived: ARCHIVED.text(), not_media: NOT_MEDIA.text() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(t: &[&str]) -> Vec<String> {
        t.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn counts_and_lines() {
        assert_eq!((replies(0), replies(1), replies(5)), ("No replies".into(), "1 reply".into(), "5 replies".into()));
        let day = 20_000 * 86_400_000;
        let now = Local::new(day + 15 * 3_600_000, 0);
        let at = Local::new(day + 14 * 3_600_000 + 5 * 60_000, 0);
        assert_eq!(post_line("Ada", Some(at), now, false), "Ada · Today at 2:05 PM");
        assert_eq!(post_line("Ada", None, now, false), "Ada");
        assert_eq!(post_line("Ada", Some(Local::new(0, 0)), now, false), "Ada");
    }

    #[test]
    fn any_of_the_tags_picked() {
        let posts = [tags(&["help"]), tags(&["idea", "ui"]), tags(&[])];
        let forum = tags(&["help", "idea", "ui"]);
        assert_eq!(shown(&posts, &forum, &[]), [0, 1, 2]);
        assert_eq!(shown(&posts, &forum, &tags(&["idea"])), [1]);
        assert_eq!(shown(&posts, &forum, &tags(&["help", "ui"])), [0, 1]);
        assert_eq!(shown(&posts, &forum, &tags(&["gone"])), [0, 1, 2], "a tag the forum lost doesn't filter");
    }

    #[test]
    fn the_form() {
        let f = post_form("ideas", false);
        assert_eq!((f.title.as_str(), f.max, f.body_hint.as_str()), ("New Post in #ideas", 100, "What's it about?"));
        assert_eq!(post_problem(" ", false, false).as_deref(), Some("Give the post a title."));
        assert_eq!(post_problem(&"x".repeat(101), false, false).as_deref(), Some("Keep the title to 100 characters."));
        assert_eq!(post_problem("Sunset", true, false).as_deref(), Some("Choose a picture or video to post."));
        assert_eq!(post_problem("Sunset", true, true), None);
        assert_eq!(title_from_file("Sunset.JPG"), "Sunset");
        assert_eq!(title_from_file("/tmp/clip.final.mp4"), "clip.final");
        assert_eq!(title_from_file(".hidden"), ".hidden");
        assert_eq!(title_from_file("notes"), "notes");
        assert_eq!(empty(true, false).title, "No posts with those tags");
        assert_eq!(empty(false, true).body, "Share a picture or video: each post gets its own thread for replies.");
    }
}
