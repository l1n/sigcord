//! AutoMod's keyword filter (Discord's): a server's blocked words, matched
//! as whole words, ignoring case, with `*` as a wildcard at either end
//! ("bad*" catches "badly").

use crate::lang::Word;
use crate::word;
use serde::{Deserialize, Serialize};

/// Why AutoMod blocks a message we'd send, or flags one that arrived.
/// Its words (`Display`) are what alerts and the debug log say; what we
/// tell the sender is `ClientError::user_text`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Reason {
    /// A blocked word as the server listed it ("darn", "bad*").
    Word { word: String },
    /// More people and roles mentioned than the server allows.
    Mentions { count: usize },
    /// The spam rule (`crate::spam`).
    Spam { spam: Spam },
}

/// What the spam rule caught.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Spam {
    Flooding,
    /// The same text in this many channels.
    SameInChannels { channels: usize },
    /// The same text this many times in one channel.
    Repeated { times: usize },
    LinkFromNewMember,
}

// Not translated: it goes into the alert in the moderators' channel, and into our log.
impl std::fmt::Display for Reason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Reason::Word { word } => f.write_str(word),
            Reason::Mentions { count } => write!(f, "{count} mentions"),
            Reason::Spam { spam } => spam.fmt(f),
        }
    }
}

// Not translated: as Reason's.
impl std::fmt::Display for Spam {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Spam::Flooding => f.write_str("flooding"),
            Spam::SameInChannels { channels } => write!(f, "the same message in {channels} channels"),
            Spam::Repeated { times } => write!(f, "the same message {times} times"),
            Spam::LinkFromNewMember => f.write_str("a link from a new member"),
        }
    }
}

/// Word lists a server can turn on, like Discord's commonly flagged words:
/// (id, label, words). There's no slur list: add those words yourself.
// Not translated: the words to block are English, whoever reads the list.
pub const PRESETS: &[(&str, Word, &[&str])] = &[
    (
        "profanity",
        word!("Profanity", in "a list of words a server's AutoMod can block"),
        &[
            "fuck*", "*fucker", "*fucking", "fuk", "fck", "shit*", "bullshit", "bitch*", "asshole*", "arsehole*", "bastard*", "cunt*",
            "dickhead*", "motherfuck*", "wank*", "bollocks", "twat*", "douche*", "jackass", "dumbass", "goddamn*", "piss off", "stfu",
        ],
    ),
    (
        "sexual",
        word!("Sexual content", in "a list of words a server's AutoMod can block"),
        &[
            "porn*", "nude", "nudes", "nsfw", "xxx", "onlyfans", "hentai", "blowjob*", "handjob*", "cumshot*", "dildo*", "pussy",
            "boobs", "tits", "milf*", "sexting", "camgirl*", "send pics",
        ],
    ),
];

/// A preset's words, if `id` is one.
pub fn preset(id: &str) -> Option<&'static [&'static str]> {
    PRESETS.iter().find(|(p, _, _)| *p == id).map(|(_, _, w)| *w)
}

/// The first blocked word `text` contains, if any.
pub fn matches<'a>(text: &str, words: &'a [String]) -> Option<&'a str> {
    matches_any(text, words.iter().map(String::as_str), &[])
}

/// The first of `words` that `text` contains, skipping words in `allow`
/// (a preset's false alarms, like a name).
pub fn matches_any<'a>(text: &str, words: impl IntoIterator<Item = &'a str>, allow: &[String]) -> Option<&'a str> {
    let lower = text.to_lowercase();
    let allow: Vec<String> = allow.iter().map(|a| a.trim().to_lowercase()).collect();
    let tokens: Vec<&str> =
        lower.split(|c: char| !c.is_alphanumeric() && c != '\'').filter(|t| !t.is_empty() && !allow.iter().any(|a| a == t)).collect();
    words.into_iter().find(|w| {
        let w = w.trim().to_lowercase();
        let (pre, suf) = (w.starts_with('*'), w.ends_with('*') && w.len() > 1);
        let core = w.trim_matches('*');
        if core.is_empty() {
            return false;
        }
        // A phrase, or a word with no letters (an emoji, as it goes out
        // once its :shortcode: is made one): match it in the text as is.
        if core.contains(' ') || !core.chars().any(char::is_alphanumeric) {
            return lower.contains(core);
        }
        tokens.iter().any(|t| match (pre, suf) {
            (false, false) => *t == core,
            (false, true) => t.starts_with(core),
            (true, false) => t.ends_with(core),
            (true, true) => t.contains(core),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn words_and_wildcards() {
        let w = |xs: &[&str]| xs.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(matches("That's BAD.", &w(&["bad"])), Some("bad"));
        assert_eq!(matches("badly done", &w(&["bad"])), None);
        assert_eq!(matches("badly done", &w(&["bad*"])), Some("bad*"));
        assert_eq!(matches("so unbad", &w(&["*bad"])), Some("*bad"));
        assert_eq!(matches("abadb", &w(&["*bad*"])), Some("*bad*"));
        assert_eq!(matches("buy cheap pills now", &w(&["cheap pills"])), Some("cheap pills"));
        assert_eq!(matches("anything", &w(&["*"])), None);
        // An emoji is a word too.
        assert_eq!(matches("look 🍆 here", &w(&["🍆"])), Some("🍆"));
        assert_eq!(matches("look🍆", &w(&["🍆"])), Some("🍆"));
        assert_eq!(matches("look 🍑", &w(&["🍆"])), None);
    }

    #[test]
    fn reasons_say_what_alerts_said() {
        use super::{Reason, Spam};
        assert_eq!(Reason::Word { word: "bad*".into() }.to_string(), "bad*");
        assert_eq!(Reason::Mentions { count: 3 }.to_string(), "3 mentions");
        assert_eq!(Reason::Spam { spam: Spam::SameInChannels { channels: 3 } }.to_string(), "the same message in 3 channels");
        assert_eq!(Reason::Spam { spam: Spam::Repeated { times: 4 } }.to_string(), "the same message 4 times");
        assert_eq!(Reason::Spam { spam: Spam::LinkFromNewMember }.to_string(), "a link from a new member");
        assert_eq!(serde_json::to_value(Reason::Spam { spam: Spam::Flooding }).unwrap(), serde_json::json!({"kind": "spam", "spam": {"kind": "flooding"}}));
    }

    #[test]
    fn presets_and_allowed_words() {
        let p = super::preset("profanity").unwrap();
        assert!(super::matches_any("well FUCKING hell", p.iter().copied(), &[]).is_some());
        assert!(super::matches_any("what a motherfucker", p.iter().copied(), &[]).is_some());
        assert!(super::matches_any("Scunthorpe and class", p.iter().copied(), &[]).is_none());
        let s = super::preset("sexual").unwrap();
        assert!(super::matches_any("my onlyfans", s.iter().copied(), &[]).is_some());
        assert!(super::matches_any("my onlyfans", s.iter().copied(), &["onlyfans".into()]).is_none());
        assert!(super::preset("slurs").is_none());
    }
}
