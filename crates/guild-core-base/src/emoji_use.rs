//! The emoji we use (see DESIGN.md, Recent emoji and quick reactions): what
//! the pickers' Frequently Used section shows, and the quick reactions.
//!
//! Each reaction we add and each emoji in a message we send counts, ranked
//! by Discord's frecency: how often, weighted by how lately. A server's
//! own emoji count too, and show only in that server, where they can be
//! used. It's ours, on this device, as Signal keeps its recents.

use crate::control::ReactionEmoji;
use crate::emoji::{custom_segment, shortcode_of, twemoji_files, Segment};
use crate::ids::ServerId;
use crate::manifest::Manifest;
use serde::{Deserialize, Serialize};

/// Signal's quick reactions until the account picks its own (Signal-Android
/// `EmojiValues.DEFAULT_REACTIONS_LIST`, Signal-Desktop
/// `DEFAULT_PREFERRED_REACTION_EMOJI`, Signal-iOS `ReactionManager.defaultEmoji`).
pub const DEFAULT_REACTIONS: [&str; 6] = ["❤️", "👍", "👎", "😂", "😮", "😢"];

/// How many quick reactions there are, as in Signal.
pub const QUICK_COUNT: usize = 6;

/// How many the pickers' Frequently Used shows, on every device: three
/// rows of nine (the desktop's picker, and a phone's at 48 a cell; Signal-iOS
/// shows three rows of its recents).
pub const PICKER_RECENT: usize = 27;

/// Emoji remembered at most; the least used go first.
const KEPT: usize = 100;

/// Uses remembered per emoji, for its weight (Discord keeps 10).
const SAMPLES: usize = 10;

const DAY_MS: u64 = 24 * 60 * 60 * 1000;

/// One emoji we used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Used {
    /// A standard emoji, in the skin tone we used.
    Unicode(String),
    /// A server's own emoji, by name.
    Custom { server: ServerId, name: String },
}

impl Used {
    /// A reaction we added, in `server` if it's in one.
    pub fn reaction(emoji: &ReactionEmoji, server: Option<&ServerId>) -> Option<Used> {
        match emoji {
            ReactionEmoji::Unicode(s) => Some(Used::Unicode(s.clone())),
            ReactionEmoji::Custom(name) => server.map(|s| Used::Custom { server: s.clone(), name: name.clone() }),
        }
    }

    /// Every emoji in a message's text, each once, in order (a message full
    /// of 🎉 is one use, as Discord counts it).
    pub fn in_text(text: &str, server: Option<&ServerId>, manifest: Option<&Manifest>) -> Vec<Used> {
        let mut out: Vec<Used> = vec![];
        for seg in crate::emoji::segment(text, manifest) {
            let used = match seg {
                Segment::Emoji { text, .. } => Used::Unicode(text),
                Segment::Custom { name, .. } => match server {
                    Some(s) => Used::Custom { server: s.clone(), name },
                    None => continue,
                },
                Segment::Text { .. } => continue,
            };
            let key = key_of(&used);
            if key.is_some() && !out.iter().any(|u| key_of(u) == key) {
                out.push(used);
            }
        }
        out
    }
}

/// A standard emoji as the emoji set spells it (variation selector
/// settled), or None if it isn't one.
pub fn canonical(s: &str) -> Option<&'static str> {
    if s.is_empty() || s.len() > 48 {
        return None;
    }
    let stripped: String = s.chars().filter(|c| *c != '\u{FE0F}').collect();
    emojis::get(s).or_else(|| emojis::get(&stripped)).or_else(|| emojis::get(&format!("{stripped}\u{FE0F}"))).map(|e| e.as_str())
}

/// The emoji without its skin tone: one entry per emoji, whichever tone.
fn base_of(s: &str) -> Option<&'static str> {
    let e = emojis::get(canonical(s)?)?;
    Some(e.skin_tone().and_then(|_| e.with_skin_tone(emojis::SkinTone::Default)).unwrap_or(e).as_str())
}

/// What an emoji is remembered by: standard ones by their base (so 👍 and
/// 👍🏽 are one), a server's by the server and name.
fn key_of(u: &Used) -> Option<String> {
    match u {
        Used::Unicode(s) => base_of(s).map(|b| format!("u:{b}")),
        Used::Custom { server, name } => crate::emoji::is_valid_emoji_name(name).then(|| format!("c:{server}:{name}")),
    }
}

/// Discord's weight for a use `days` ago.
fn weight(days: u64) -> u64 {
    match days {
        0..=3 => 100,
        4..=15 => 70,
        16..=30 => 50,
        31..=45 => 30,
        46..=80 => 10,
        _ => 1,
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    key: String,
    /// A standard emoji as last used (its skin tone), or a server emoji's name.
    emoji: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    server: Option<ServerId>,
    total: u32,
    /// The last uses (ms), oldest first.
    recent: Vec<u64>,
}

impl Entry {
    fn last(&self) -> u64 {
        self.recent.last().copied().unwrap_or(0)
    }

    /// Discord's frecency: uses, times the average weight of the last few.
    fn score(&self, now: u64) -> u64 {
        if self.recent.is_empty() {
            return 0;
        }
        let sum: u64 = self.recent.iter().map(|t| weight(now.saturating_sub(*t) / DAY_MS)).sum();
        (self.total as u64 * sum).div_ceil(self.recent.len() as u64)
    }
}

/// Where the quick reactions come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuickSource {
    /// The account's own, from Signal (`AccountRecord.preferredReactionEmoji`).
    Signal,
    /// Chosen here, on this device (we can't write Signal's).
    Here,
    /// Signal's defaults.
    Default,
}

/// The quick reactions and where they come from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuickReactions {
    pub emoji: Vec<String>,
    pub source: QuickSource,
}

/// Quick reactions chosen here, and Signal's list when we chose them: once
/// Signal's changes (picked on the phone since), Signal's wins again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Chosen {
    emoji: Vec<String>,
    over: Vec<String>,
}

/// An emoji for the pickers' Frequently Used, ready to draw and to use.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum RecentEmoji {
    /// A standard emoji, in the tone last used; `files` are its Twemoji.
    Unicode { emoji: String, files: Vec<String>, shortcode: Option<String> },
    /// One of the server's own (the fields of [`Segment::Custom`]).
    Custom { name: String, pack_id: String, pack_key: String, sticker_id: u32, fallback: String },
}

impl RecentEmoji {
    /// To react with it.
    pub fn reaction(&self) -> ReactionEmoji {
        match self {
            RecentEmoji::Unicode { emoji, .. } => ReactionEmoji::Unicode(emoji.clone()),
            RecentEmoji::Custom { name, .. } => ReactionEmoji::Custom(name.clone()),
        }
    }

    /// To draw it.
    pub fn segment(&self) -> Segment {
        match self.clone() {
            RecentEmoji::Unicode { emoji, files, .. } => Segment::Emoji { text: emoji, files },
            RecentEmoji::Custom { name, pack_id, pack_key, sticker_id, fallback } => Segment::Custom { name, pack_id, pack_key, sticker_id, fallback },
        }
    }

    /// Its tooltip: `:thumbsup:`, `:party_owl:`.
    pub fn label(&self) -> String {
        match self {
            RecentEmoji::Unicode { emoji, shortcode, .. } => shortcode.as_ref().map(|c| format!(":{c}:")).unwrap_or_else(|| emoji.clone()),
            RecentEmoji::Custom { name, .. } => format!(":{name}:"),
        }
    }
}

/// What we keep (emoji.json beside the data).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmojiUse {
    #[serde(default)]
    used: Vec<Entry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    quick: Option<Chosen>,
}

impl EmojiUse {
    /// Count these uses at `now` (ms). Returns whether anything counted.
    pub fn note(&mut self, uses: &[Used], now: u64) -> bool {
        // After every use before, even within the same millisecond, so the
        // latest is always known.
        let now = now.max(self.used.iter().map(Entry::last).max().map_or(0, |t| t + 1));
        let mut any = false;
        for u in uses {
            let Some(key) = key_of(u) else { continue };
            let (emoji, server) = match u {
                Used::Unicode(s) => (canonical(s).unwrap_or(s).to_string(), None),
                Used::Custom { server, name } => (name.clone(), Some(server.clone())),
            };
            match self.used.iter_mut().find(|e| e.key == key) {
                Some(e) => {
                    e.emoji = emoji;
                    e.total = e.total.saturating_add(1);
                    e.recent.push(now);
                    if e.recent.len() > SAMPLES {
                        e.recent.drain(..e.recent.len() - SAMPLES);
                    }
                }
                None => self.used.push(Entry { key, emoji, server, total: 1, recent: vec![now] }),
            }
            any = true;
        }
        if self.used.len() > KEPT {
            self.rank(now);
            self.used.truncate(KEPT);
        }
        any
    }

    /// Most frecent first; the same score, the latest used first.
    fn rank(&mut self, now: u64) {
        self.used.sort_by(|a, b| b.score(now).cmp(&a.score(now)).then(b.last().cmp(&a.last())));
    }

    /// Whether any of `server`'s own emoji are remembered.
    pub fn has_server(&self, server: &ServerId) -> bool {
        self.used.iter().any(|e| e.server.as_ref() == Some(server))
    }

    /// Frequently Used, best first, at most `limit`: standard emoji, and
    /// `server`'s own where it still has them (`manifest`). Others' stay
    /// remembered for when we're back there.
    pub fn recent(&self, limit: usize, server: Option<&ServerId>, manifest: Option<&Manifest>, now: u64) -> Vec<RecentEmoji> {
        let mut ranked = self.clone();
        ranked.rank(now);
        ranked
            .used
            .iter()
            .filter_map(|e| match &e.server {
                None => Some(RecentEmoji::Unicode { emoji: e.emoji.clone(), files: twemoji_files(&e.emoji), shortcode: shortcode_of(&e.emoji).map(String::from) }),
                Some(s) if Some(s) == server => {
                    let ce = manifest?.own_emoji().find(|x| x.name == e.emoji)?;
                    match custom_segment(ce) {
                        Segment::Custom { name, pack_id, pack_key, sticker_id, fallback } => Some(RecentEmoji::Custom { name, pack_id, pack_key, sticker_id, fallback }),
                        _ => None,
                    }
                }
                Some(_) => None,
            })
            .take(limit)
            .collect()
    }

    /// The quick reactions: chosen here (while Signal's list is still the
    /// one we chose over), else the account's from Signal, else Signal's
    /// defaults. `signal` is `AccountRecord.preferredReactionEmoji`.
    pub fn quick(&self, signal: &[String]) -> QuickReactions {
        let signal = valid_quick(signal);
        if let Some(c) = self.quick.as_ref().filter(|c| c.over == signal.clone().unwrap_or_default()) {
            return QuickReactions { emoji: c.emoji.clone(), source: QuickSource::Here };
        }
        if let Some(s) = signal {
            return QuickReactions { emoji: s, source: QuickSource::Signal };
        }
        QuickReactions { emoji: DEFAULT_REACTIONS.map(String::from).to_vec(), source: QuickSource::Default }
    }

    /// Choose the quick reactions here: six emoji Signal accepts as
    /// reactions, none twice. `signal` is the account's list as now read.
    pub fn choose_quick(&mut self, emoji: &[String], signal: &[String]) -> Result<(), String> {
        let chosen = valid_quick(emoji).ok_or_else(|| crate::tr_n!(n = QUICK_COUNT, "pick 1 emoji", "pick {n} different emoji"))?;
        self.quick = Some(Chosen { emoji: chosen, over: valid_quick(signal).unwrap_or_default() });
        Ok(())
    }

    /// Back to the account's own from Signal, or Signal's defaults.
    pub fn reset_quick(&mut self) {
        self.quick = None;
    }
}

/// Six emoji Signal takes as reactions, none twice (skin tones aside), as
/// the emoji set spells them; None for anything else.
fn valid_quick(list: &[String]) -> Option<Vec<String>> {
    if list.len() != QUICK_COUNT {
        return None;
    }
    let mut out: Vec<String> = vec![];
    for e in list {
        let c = canonical(e)?;
        if out.iter().any(|o| base_of(o) == base_of(c)) {
            return None;
        }
        out.push(c.to_string());
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000_000;

    fn u(s: &str) -> Used {
        Used::Unicode(s.into())
    }

    fn shown(e: &EmojiUse, server: Option<&ServerId>, m: Option<&Manifest>) -> Vec<String> {
        e.recent(50, server, m, NOW).iter().map(|r| r.label()).collect()
    }

    fn strings(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn often_and_lately_come_first() {
        let mut e = EmojiUse::default();
        // 🎉 five times a month ago, 🦉 once today, 👍 three times this week.
        for i in 0..5 {
            e.note(&[u("🎉")], NOW - 31 * DAY_MS + i);
        }
        e.note(&[u("🦉")], NOW);
        for i in 0..3 {
            e.note(&[u("👍")], NOW - 2 * DAY_MS + i);
        }
        // 👍 3×100 = 300, 🎉 5×30 = 150, 🦉 1×100 = 100.
        assert_eq!(shown(&e, None, None), [":thumbsup:", ":tada:", ":owl:"]);
        // Two more owls today: 3×100 beats the thumbs up on recency.
        e.note(&[u("🦉")], NOW);
        e.note(&[u("🦉")], NOW);
        assert_eq!(shown(&e, None, None)[0], ":owl:");
        // Long unused, nearly weightless: still listed, after the rest.
        let mut old = EmojiUse::default();
        old.note(&[u("🍕")], NOW - 200 * DAY_MS);
        old.note(&[u("🌮")], NOW);
        assert_eq!(shown(&old, None, None), [":taco:", ":pizza:"]);
    }

    #[test]
    fn one_entry_per_emoji_whatever_its_tone_or_selector() {
        let mut e = EmojiUse::default();
        e.note(&[u("👍")], NOW - 10);
        e.note(&[u("👍🏽")], NOW - 5);
        e.note(&[u("❤")], NOW - 3);
        e.note(&[u("❤️")], NOW);
        let r = e.recent(10, None, None, NOW);
        assert_eq!(r.len(), 2, "{r:?}");
        assert!(r.iter().any(|r| r.reaction() == ReactionEmoji::Unicode("👍🏽".into())), "the tone last used: {r:?}");
        assert!(r.iter().any(|r| r.reaction() == ReactionEmoji::Unicode("❤️".into())), "as the emoji set spells it: {r:?}");
        // Not emoji: nothing counted.
        assert!(!e.note(&[u("hello"), u("")], NOW));
    }

    #[test]
    fn a_message_counts_each_emoji_once() {
        let uses = Used::in_text("🎉🎉 party 🎉 and 🦉 :not_an_emoji:", None, None);
        assert_eq!(uses, [u("🎉"), u("🦉")]);
    }

    #[test]
    fn kept_to_a_cap_dropping_the_least_used() {
        let mut e = EmojiUse::default();
        let all: Vec<&'static str> = emojis::iter().filter(|x| x.skin_tone().is_none()).map(|x| x.as_str()).take(KEPT + 20).collect();
        // The first used twice, so it stays however many come after.
        e.note(&[u(all[0])], NOW - 1);
        for (i, x) in all.iter().enumerate() {
            e.note(&[u(x)], NOW + i as u64);
        }
        assert_eq!(e.used.len(), KEPT);
        let r = e.recent(KEPT, None, None, NOW + 1000);
        assert_eq!(r[0].reaction(), ReactionEmoji::Unicode(canonical(all[0]).unwrap().into()));
        // Of the rest (one use each) the latest stayed.
        assert!(r.iter().any(|r| r.reaction() == ReactionEmoji::Unicode(canonical(all[KEPT + 19]).unwrap().into())));
        assert!(!r.iter().any(|r| r.reaction() == ReactionEmoji::Unicode(canonical(all[1]).unwrap().into())));
        // Samples per emoji are capped too.
        for _ in 0..30 {
            e.note(&[u("🦉")], NOW + 1000);
        }
        let owl = e.used.iter().find(|x| x.emoji == "🦉").unwrap();
        assert_eq!((owl.total, owl.recent.len()), (30, SAMPLES));
    }

    #[test]
    fn quick_reactions_signal_then_defaults_and_ours_until_signal_changes() {
        let mut e = EmojiUse::default();
        assert_eq!(e.quick(&[]), QuickReactions { emoji: strings(&DEFAULT_REACTIONS), source: QuickSource::Default });
        let signal = strings(&["🔥", "👍🏽", "❤", "😂", "🙏", "🎉"]);
        let q = e.quick(&signal);
        assert_eq!((q.emoji[2].as_str(), q.source), ("❤️", QuickSource::Signal));
        // A list Signal wouldn't keep (5 of them, a word) isn't used.
        assert_eq!(e.quick(&strings(&["🔥", "👍", "❤️", "😂", "🙏"])).source, QuickSource::Default);
        assert_eq!(e.quick(&strings(&["🔥", "👍", "❤️", "😂", "🙏", "lol"])).source, QuickSource::Default);

        // Chosen here: six different emoji.
        assert!(e.choose_quick(&strings(&["🦉", "👍", "👍🏽", "😂", "🙏", "🎉"]), &signal).is_err(), "👍 twice");
        assert!(e.choose_quick(&strings(&["🦉"]), &signal).is_err());
        let mine = strings(&["🦉", "👍", "❤️", "😂", "🙏", "🎉"]);
        e.choose_quick(&mine, &signal).unwrap();
        assert_eq!(e.quick(&signal), QuickReactions { emoji: mine.clone(), source: QuickSource::Here });
        // Signal's list changed on the phone since: it wins again.
        let newer = strings(&["😮", "👍", "❤️", "😂", "🙏", "🎉"]);
        assert_eq!(e.quick(&newer).source, QuickSource::Signal);
        e.reset_quick();
        assert_eq!(e.quick(&signal).source, QuickSource::Signal);
    }

    #[test]
    fn kept_as_json() {
        let mut e = EmojiUse::default();
        e.note(&[u("🦉"), Used::Custom { server: ServerId("s1".into()), name: "party_owl".into() }], NOW);
        e.choose_quick(&strings(&["🦉", "👍", "❤️", "😂", "🙏", "🎉"]), &[]).unwrap();
        let back: EmojiUse = serde_json::from_slice(&serde_json::to_vec(&e).unwrap()).unwrap();
        assert_eq!(back, e);
        assert_eq!(serde_json::from_str::<EmojiUse>("{}").unwrap(), EmojiUse::default());
    }
}
