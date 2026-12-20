//! Searching message history, Discord's way: words to find (all of them,
//! any case) and filters: `from:name`, `in:channel`, `has:file`,
//! `has:image`, `has:link`, `has:poll`, `has:sticker`, `mentions:me`.
//! Quotes keep a phrase or a name with spaces together: `from:"Ada L"`.

use crate::engine::StoredMessage;
use crate::ids::{Aci, GroupId, MessageRef};
use crate::store::MessageSource;
use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

/// How many hits both apps ask for (the newest first).
pub const SHOWN: usize = 50;

/// The results' heading: "1 Result", "12 Results", "50+ Results" when the
/// list is full (there may be more).
pub fn count_label(hits: usize) -> String {
    match hits {
        1 => "1 Result".into(),
        n if n >= SHOWN => format!("{SHOWN}+ Results"),
        n => format!("{n} Results"),
    }
}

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
    pub fn matches(&self, m: &StoredMessage, authors: Option<&BTreeSet<Aci>>, me: &Aci) -> bool {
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
        let mut text = m.body.to_lowercase();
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
                store.scan_newest(g, &mut |m| {
                    let r = MessageRef { group: *g, author: m.author.clone(), sent_at: m.sent_at };
                    if !self.skip.contains(&r) && self.query.matches(&m, self.authors.as_ref(), &self.me) {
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
    use super::*;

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
