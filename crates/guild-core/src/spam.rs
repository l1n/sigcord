//! AutoMod's spam rule: heuristics for what Discord's "suspected spam"
//! catches. Each app keeps a short memory of what every author sent in each
//! server (never saved), so every app flags the same messages.

use crate::automod::Spam;
use crate::ids::{Aci, GroupId, ServerId};
use std::collections::{HashMap, VecDeque};

/// Flooding: this many messages from one person, in a server, within
/// `FLOOD_MS`.
pub const FLOOD_COUNT: usize = 8;
pub const FLOOD_MS: u64 = 10_000;
/// The same text in this many channels within `DUP_MS`...
pub const DUP_CHANNELS: usize = 3;
pub const DUP_MS: u64 = 300_000;
/// ...or this many times in one channel within `REPEAT_MS`.
pub const REPEATS: usize = 4;
pub const REPEAT_MS: u64 = 60_000;
/// Links from someone who joined this recently.
pub const NEW_MEMBER_MS: u64 = 600_000;
/// Texts shorter than this ("ok", "lol") never count as duplicates.
const MIN_DUP_CHARS: usize = 10;
const KEEP_PER_AUTHOR: usize = 64;

#[derive(Clone, Copy, Debug)]
struct Seen {
    at: u64,
    group: GroupId,
    text: Option<u64>,
}

#[derive(Debug, Default)]
pub struct SpamTracker {
    recent: HashMap<(ServerId, Aci), VecDeque<Seen>>,
}

impl SpamTracker {
    /// Why a message would be spam, given what its author sent before
    /// (counting this one). `joined_at`: when they joined (0 if unknown).
    pub fn check(&self, server: &ServerId, author: &Aci, group: GroupId, at: u64, body: &str, joined_at: u64) -> Option<Spam> {
        let text = text_key(body);
        let empty = VecDeque::new();
        let seen = self.recent.get(&(server.clone(), author.clone())).unwrap_or(&empty);
        // Recent, or stamped later than `at` (clocks differ between devices).
        let within = |ms: u64| seen.iter().filter(move |s| s.at + ms >= at);
        if within(FLOOD_MS).count() + 1 >= FLOOD_COUNT {
            return Some(Spam::Flooding);
        }
        if let Some(t) = text {
            let mut groups: Vec<GroupId> = within(DUP_MS).filter(|s| s.text == Some(t)).map(|s| s.group).collect();
            groups.push(group);
            groups.sort_by_key(|g| g.to_base64());
            groups.dedup();
            if groups.len() >= DUP_CHANNELS {
                return Some(Spam::SameInChannels { channels: groups.len() });
            }
            let repeats = within(REPEAT_MS).filter(|s| s.text == Some(t) && s.group == group).count() + 1;
            if repeats >= REPEATS {
                return Some(Spam::Repeated { times: repeats });
            }
        }
        if joined_at > 0 && at < joined_at + NEW_MEMBER_MS && has_link(body) {
            return Some(Spam::LinkFromNewMember);
        }
        None
    }

    /// Remember a message.
    pub fn note(&mut self, server: &ServerId, author: &Aci, group: GroupId, at: u64, body: &str) {
        if self.recent.len() > 10_000 {
            let newest = self.recent.values().filter_map(|q| q.back()).map(|s| s.at).max().unwrap_or(0);
            self.recent.retain(|_, q| q.back().is_some_and(|s| s.at + DUP_MS >= newest));
        }
        let q = self.recent.entry((server.clone(), author.clone())).or_default();
        q.push_back(Seen { at, group, text: text_key(body) });
        while q.len() > KEEP_PER_AUTHOR || q.front().is_some_and(|s| s.at + DUP_MS < at) {
            q.pop_front();
        }
    }
}

/// The text, ignoring case and spacing, as a key; `None` if it's too short
/// to call a duplicate.
fn text_key(body: &str) -> Option<u64> {
    use std::hash::{Hash, Hasher};
    let norm: String = body.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    if norm.chars().count() < MIN_DUP_CHARS {
        return None;
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    norm.hash(&mut h);
    Some(h.finish())
}

pub fn has_link(body: &str) -> bool {
    let l = body.to_lowercase();
    l.contains("http://") || l.contains("https://") || l.contains("www.") || l.contains("signal.group/") || l.contains("discord.gg/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heuristics() {
        let (s, a) = (ServerId("s".into()), Aci("a".into()));
        let g = |n: u8| GroupId([n; 32]);
        let mut t = SpamTracker::default();
        // Flooding.
        for i in 0..7 {
            assert_eq!(t.check(&s, &a, g(1), 1_000 + i, &format!("msg {i}"), 0), None);
            t.note(&s, &a, g(1), 1_000 + i, &format!("msg {i}"));
        }
        assert_eq!(t.check(&s, &a, g(1), 1_010, "one more", 0), Some(Spam::Flooding));
        assert_eq!(t.check(&s, &a, g(1), 30_000, "one more", 0), None, "after the window");
        // The same text in three channels.
        let mut t = SpamTracker::default();
        let spam = "Free crypto, DM me now";
        t.note(&s, &a, g(1), 100_000, spam);
        t.note(&s, &a, g(2), 110_000, "FREE  crypto, dm me now");
        assert_eq!(t.check(&s, &a, g(3), 120_000, spam, 0), Some(Spam::SameInChannels { channels: 3 }));
        assert_eq!(t.check(&s, &a, g(3), 120_000, "ok", 0), None, "short texts never count");
        // Repeats in one channel.
        for i in 0..3 {
            t.note(&s, &a, g(4), 200_000 + i * 1000, "please answer me!!");
        }
        assert_eq!(t.check(&s, &a, g(4), 204_000, "please answer me!!", 0), Some(Spam::Repeated { times: 4 }));
        // New members' links.
        let t = SpamTracker::default();
        assert!(t.check(&s, &a, g(1), 1_000, "see https://x.example", 500).is_some());
        assert!(t.check(&s, &a, g(1), 1_000_000, "see https://x.example", 500).is_none());
        assert!(t.check(&s, &a, g(1), 1_000, "see https://x.example", 0).is_none());
    }
}
