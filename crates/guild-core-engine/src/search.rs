//! Searching message history, Discord's way: words to find (all of them,
//! any case) and filters: `from:name`, `in:channel`, `has:file`,
//! `has:image`, `has:link`, `has:poll`, `has:sticker`, `mentions:me`.
//! Quotes keep a phrase or a name with spaces together: `from:"Ada L"`.

use crate::stored::StoredMessage;
use crate::{tr, tr_n};
use crate::ids::{Aci, GroupId, MessageRef};
use crate::store::MessageSource;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

/// How many hits both apps ask for (the newest first).
pub const SHOWN: usize = 50;

/// The results' heading: "1 Result", "12 Results", "50+ Results" when the
/// list is full (there may be more).
pub fn count_label(hits: usize) -> String {
    if hits >= SHOWN {
        tr_n!(most = SHOWN, "{most}+ Results", in "a heading over what a search found: there may be more")
    } else {
        tr_n!(n = hits, "1 Result", "{n} Results", in "a heading over what a search found")
    }
}

pub use crate::chat_words::{NO_RESULTS, NO_RESULTS_NOTE};

/// Where a search looks: the open server's name (`server`), or all of
/// Signal from Home.
pub fn scope_name(server: Option<&str>) -> String {
    server.unwrap_or(crate::share::SIGNAL).to_string()
}

/// The search box's placeholder, as Discord's: "Search Night Owls", or
/// "Search Signal" from Home. The phone said "Search everywhere".
pub fn placeholder(server: Option<&str>) -> String {
    tr!("Search {place}", in "in an empty search box: a server's name, or Signal", place = scope_name(server))
}

/// Under the search options: where a search looks.
pub fn scope_note(server: Option<&str>) -> String {
    match server {
        Some(server) => tr!("Searches {server}.", in "where a search looks"),
        None => tr!("Searches all your Signal chats and servers.").into(),
    }
}

/// A search option as both apps list it while the box is empty (the
/// computer's popup, the phone's help): the filter, and what follows it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SearchOption {
    pub key: String,
    pub example: String,
}

/// Discord's search options, as its popup lists them. The phone listed
/// its own (with "ada" and "general" for examples, and a third column).
pub fn options() -> Vec<SearchOption> {
    let option = |key: &str, example: &str| SearchOption { key: key.into(), example: example.into() };
    // What's typed is read as it stands here, whatever the language.
    let kinds = tr!(
        "{file}, {image}, {link}, {poll} or {sticker}",
        in "what can be typed after has: in a search; the words themselves stay English",
        file = "file",
        image = "image",
        link = "link",
        poll = "poll",
        sticker = "sticker"
    );
    vec![
        option("from:", tr!("name", in "what's typed after from: in a search: whose messages")),
        option("in:", tr!("channel", in "what's typed after in: in a search: where")),
        option("has:", &kinds),
        option("mentions:", "me"),
        option("\"…\"", tr!("an exact phrase", in "what's typed in quotation marks in a search")),
    ]
}

/// The filters to put in the box with a tap (the phone's chips), in
/// order: each one [`SearchQuery::parse`] reads.
pub const FILTERS: [&str; 8] = ["from:", "in:", "has:file", "has:image", "has:link", "has:poll", "has:sticker", "mentions:me"];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchQuery {
    /// Lowercased words and phrases that must all appear.
    pub words: Vec<String>,
    pub from: Option<String>,
    pub in_channel: Option<String>,
    pub has: Vec<Has>,
    pub mentions_me: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Has {
    File,
    Image,
    Link,
    Poll,
    Sticker,
}

impl SearchQuery {
    pub fn parse(q: &str) -> SearchQuery {
        let mut out = SearchQuery::default();
        for tok in tokens(q) {
            let (key, val) = match tok.split_once(':') {
                Some((k, v)) if !v.is_empty() && matches!(k, "from" | "in" | "has" | "mentions") => (k, v.trim_matches('"')),
                _ => ("", tok.as_str()),
            };
            match (key, val.to_lowercase().as_str()) {
                ("from", v) => out.from = Some(v.trim_start_matches('@').to_string()),
                ("in", v) => out.in_channel = Some(v.trim_start_matches('#').to_string()),
                ("has", "file" | "files" | "attachment") => out.has.push(Has::File),
                ("has", "image" | "images" | "photo") => out.has.push(Has::Image),
                ("has", "link" | "links") => out.has.push(Has::Link),
                ("has", "poll") => out.has.push(Has::Poll),
                ("has", "sticker") => out.has.push(Has::Sticker),
                ("mentions", "me") => out.mentions_me = true,
                (_, w) => {
                    // An unknown filter is searched for as written.
                    let lower = tok.to_lowercase();
                    let w = if key.is_empty() { w } else { lower.as_str() };
                    let w = w.trim_matches('"').trim();
                    if !w.is_empty() {
                        out.words.push(w.to_string());
                    }
                }
            }
        }
        out
    }

    pub fn is_empty(&self) -> bool {
        *self == SearchQuery::default()
    }

    /// Does a message match? `authors`: who `from:` names (`None`: anyone).
    /// `discord`: a bridge's from there brings the author's messages.
    pub fn matches(&self, m: &StoredMessage, authors: Option<&BTreeSet<Aci>>, me: &Aci, discord: bool) -> bool {
        // View-once media is never found (see DESIGN.md, View-once media).
        if m.deleted || m.view_once {
            return false;
        }
        if authors.is_some_and(|a| !a.contains(&m.author)) {
            return false;
        }
        if self.mentions_me && !crate::rich::mentions(&m.ranges, me) {
            return false;
        }
        for h in &self.has {
            let ok = match h {
                Has::File => !m.attachments.is_empty(),
                Has::Image => m.attachments.iter().any(|a| a.content_type.starts_with("image/")),
                Has::Link => m.body.contains("http://") || m.body.contains("https://"),
                Has::Poll => m.poll.is_some(),
                Has::Sticker => m.sticker.is_some(),
            };
            if !ok {
                return false;
            }
        }
        if self.words.is_empty() {
            return true;
        }
        let mut text = match discord {
            true => crate::discord::searched(&m.body, &m.ranges).to_lowercase(),
            false => m.body.to_lowercase(),
        };
        if let Some(p) = &m.poll {
            text.push('\n');
            text.push_str(&p.question.to_lowercase());
            for o in &p.options {
                text.push('\n');
                text.push_str(&o.to_lowercase());
            }
        }
        // A shared contact's name, numbers and emails (special.rs).
        if let Some(s) = &m.special {
            text.push('\n');
            text.push_str(&s.search_text().to_lowercase());
        }
        for a in &m.attachments {
            if let Some(n) = &a.file_name {
                text.push('\n');
                text.push_str(&n.to_lowercase());
            }
        }
        self.words.iter().all(|w| text.contains(w.as_str()))
    }
}

/// Words, with "quoted phrases" (also after a `key:`) kept whole.
fn tokens(q: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut quoted = false;
    for c in q.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                cur.push(c);
            }
            c if c.is_whitespace() && !quoted => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// What a search needs, taken from the engine so the scan of the disk
/// can run without holding it.
pub struct SearchPlan {
    pub query: SearchQuery,
    pub me: Aci,
    pub groups: Vec<GroupId>,
    pub authors: Option<BTreeSet<Aci>>,
    /// Who brings messages from Discord, in the groups of servers that have
    /// such a bridge.
    pub discord: HashMap<GroupId, BTreeSet<Aci>>,
    /// Matching messages from memory (newer than what's on disk).
    pub held: Vec<(GroupId, StoredMessage)>,
    /// Messages whose memory copy wins over the disk's, matching or not,
    /// and messages being erased.
    pub skip: HashSet<MessageRef>,
    pub store: Option<Arc<dyn MessageSource>>,
}

impl SearchPlan {
    /// The newest `limit` matches, newest first.
    pub fn run(self, limit: usize) -> Vec<(GroupId, StoredMessage)> {
        let mut hits = self.held;
        if let Some(store) = &self.store {
            for g in &self.groups {
                let mut found = 0;
                let discord = self.discord.get(g);
                store.scan_newest(g, &mut |m| {
                    let r = MessageRef { group: *g, author: m.author.clone(), sent_at: m.sent_at };
                    if !self.skip.contains(&r) && self.query.matches(&m, self.authors.as_ref(), &self.me, discord.is_some_and(|d| d.contains(&m.author))) {
                        hits.push((*g, m));
                        found += 1;
                    }
                    found < limit
                });
            }
        }
        hits.sort_by(|a, b| (b.1.sent_at, &b.1.author).cmp(&(a.1.sent_at, &a.1.author)));
        hits.truncate(limit);
        hits
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn options_and_filters_are_what_parse_reads() {
        assert_eq!(options().iter().map(|o| o.key.as_str()).collect::<Vec<_>>(), ["from:", "in:", "has:", "mentions:", "\"…\""]);
        for f in FILTERS {
            let q = SearchQuery::parse(&if f.ends_with(':') { format!("{f}x") } else { f.to_string() });
            assert!(q.words.is_empty(), "{f} is a filter, not words: {q:?}");
        }
    }

    use super::*;

    #[test]
    fn scope_words() {
        assert_eq!(placeholder(Some("Night Owls")), "Search Night Owls");
        assert_eq!(placeholder(None), "Search Signal");
        assert_eq!(scope_note(Some("Night Owls")), "Searches Night Owls.");
        assert_eq!(scope_note(None), "Searches all your Signal chats and servers.");
    }

    #[test]
    fn parsing() {
        let q = SearchQuery::parse(r#"Pizza "next week" from:"Ada L" in:#general has:image mentions:me has:nope"#);
        assert_eq!(q.words, vec!["pizza", "next week", "has:nope"]);
        assert_eq!(q.from.as_deref(), Some("ada l"));
        assert_eq!(q.in_channel.as_deref(), Some("general"));
        assert_eq!(q.has, vec![Has::Image]);
        assert!(q.mentions_me);
        assert!(SearchQuery::parse("   ").is_empty());
        assert_eq!(SearchQuery::parse("time: 5pm").words, vec!["time:", "5pm"]);
    }
}
