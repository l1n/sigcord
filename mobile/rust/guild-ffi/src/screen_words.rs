//! A forum's, a stage's and the rules gate's words, a chat's call button
//! and AutoMod's saved notice, for the phone (`guild_core::forum_words`,
//! `stage_words`, `rules_words`, `automod_notice`), through `sg_pure` as
//! pure.rs's are.
//!
//! ```text
//! forum_words                        → {new_post, archived, not_media}
//! forum_post_words {count, by, at?, now, clock24} → {replies: "3 replies", line: "Ada · Today at 2:05 PM"}
//!   (at, now: {ms, offset}, as pure.rs's times)
//! forum_shown {posts: [[tag]], forum_tags, picked} → [place] (posts with any tag picked)
//! forum_empty {any, media}           → {title, body} (any: the forum has posts, a filter hid them)
//! forum_post_form {channel, media}   → PostForm {title, file, choose, change, no_file, name, max, body, …}
//! forum_post_problem {title, media, has_file} → why New Post can't go, or null
//! forum_title_from_file {name}       → "Sunset" (a media post's title from its file)
//! rules_words {server}               → {read_rules, bar_title, bar_text, sheet_title, must, agreed, empty, agree, not_now, close}
//! stage_words                        → {end_stage, raise_hand, lower_hand, audience_note, leave, options}
//! stage_lines {speakers, audience, hands, moderator} → {speakers: "SPEAKERS — 2", audience, empty}
//! stage_person {speaking, hand, me}  → {line: "Hand raised", move: "Invite to Speak"}
//! call_button {kind, name, here, people, busy} → {label, tip, green, action}
//!   (action: start, join, open or none)
//! automod_saved {lists, words, spam, mention_limit?} → "AutoMod blocks 3 words."
//! ```

use guild_core::when::Local;
use guild_core::{automod_notice, forum_words as f, rules_words, stage_words as s};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    ForumWords,
    ForumPostWords {
        count: u32,
        by: String,
        #[serde(default)]
        at: Option<Local>,
        now: Local,
        #[serde(default)]
        clock24: bool,
    },
    ForumShown {
        posts: Vec<Vec<String>>,
        #[serde(default)]
        forum_tags: Vec<String>,
        #[serde(default)]
        picked: Vec<String>,
    },
    ForumEmpty {
        any: bool,
        #[serde(default)]
        media: bool,
    },
    ForumPostForm {
        channel: String,
        #[serde(default)]
        media: bool,
    },
    ForumPostProblem {
        title: String,
        #[serde(default)]
        media: bool,
        #[serde(default)]
        has_file: bool,
    },
    ForumTitleFromFile {
        name: String,
    },
    RulesWords {
        server: String,
    },
    StageWords,
    StageLines {
        speakers: usize,
        audience: usize,
        #[serde(default)]
        hands: usize,
        #[serde(default)]
        moderator: bool,
    },
    StagePerson {
        speaking: bool,
        #[serde(default)]
        hand: bool,
        #[serde(default)]
        me: bool,
    },
    CallButton {
        kind: String,
        name: String,
        #[serde(default)]
        here: bool,
        #[serde(default)]
        people: usize,
        #[serde(default)]
        busy: bool,
    },
    AutomodSaved {
        #[serde(default)]
        lists: usize,
        #[serde(default)]
        words: usize,
        #[serde(default)]
        spam: bool,
        #[serde(default)]
        mention_limit: Option<u32>,
    },
}

pub(crate) const METHODS: [&str; 13] = [
    "forum_words",
    "forum_post_words",
    "forum_shown",
    "forum_empty",
    "forum_post_form",
    "forum_post_problem",
    "forum_title_from_file",
    "rules_words",
    "stage_words",
    "stage_lines",
    "stage_person",
    "call_button",
    "automod_saved",
];

pub(crate) fn route(request: &str) -> Option<String> {
    crate::pure_route::route(request, &METHODS, |r: Req| match r {
        Req::ForumWords => json!(f::words()),
        Req::ForumPostWords { count, by, at, now, clock24 } => json!(f::post_words(count, &by, at, now, clock24)),
        Req::ForumShown { posts, forum_tags, picked } => json!(f::shown(&posts, &forum_tags, &picked)),
        Req::ForumEmpty { any, media } => json!(f::empty(any, media)),
        Req::ForumPostForm { channel, media } => json!(f::post_form(&channel, media)),
        Req::ForumPostProblem { title, media, has_file } => json!(f::post_problem(&title, media, has_file)),
        Req::ForumTitleFromFile { name } => json!(f::title_from_file(&name)),
        Req::RulesWords { server } => json!(rules_words::for_server(&server)),
        Req::StageWords => json!(s::words()),
        Req::StageLines { speakers, audience, hands, moderator } => json!(s::lines(speakers, audience, hands, moderator)),
        Req::StagePerson { speaking, hand, me } => json!(s::person(speaking, hand, me)),
        Req::CallButton { kind, name, here, people, busy } => json!(s::call_button(&kind, &name, here, people, busy)),
        Req::AutomodSaved { lists, words, spam, mention_limit } => json!(automod_notice::saved(lists, words, spam, mention_limit)),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    fn ask(req: Value) -> Value {
        serde_json::from_str(&crate::pure::pure(&req.to_string())).unwrap()
    }

    #[test]
    fn through_the_pure_door() {
        assert_eq!(ask(json!({"method": "forum_words"}))["ok"]["new_post"], "New Post");
        assert_eq!(ask(json!({"method": "forum_shown", "posts": [["a"], ["b"]], "forum_tags": ["a", "b"], "picked": ["b"]}))["ok"], json!([1]));
        assert_eq!(ask(json!({"method": "forum_post_problem", "title": "x", "media": true}))["ok"], "Choose a picture or video to post.");
        assert_eq!(ask(json!({"method": "rules_words", "server": "Owls"}))["ok"]["sheet_title"], "Owls Rules");
        assert_eq!(ask(json!({"method": "stage_person", "speaking": false, "me": true}))["ok"]["move"], "Move to Stage");
        assert_eq!(ask(json!({"method": "call_button", "kind": "group", "name": "Fam", "people": 2}))["ok"]["label"], "Join Call · 2");
        assert_eq!(ask(json!({"method": "automod_saved"}))["ok"], "AutoMod is off.");
        assert!(ask(json!({"method": "stage_lines"}))["err"].as_str().unwrap().starts_with("bad request"));
        // Every method here is one Req answers.
        for m in super::METHODS {
            let out = ask(json!({"method": m}));
            assert!(out.get("ok").is_some() || out["err"].as_str().unwrap().starts_with("bad request"), "{m}: {out}");
        }
    }
}
