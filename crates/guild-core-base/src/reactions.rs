//! Reactions: merging Signal's one-real-emoji-per-person reactions with our
//! overlay of custom emoji and multiple reactions per person.
//!
//! For each message we keep both layers. A person who has sent overlay events
//! for a message is shown by their overlay set; their Signal reaction is only
//! the projection we keep in step for official clients. A Signal reaction
//! that isn't that projection (say they reacted from their phone later) is
//! shown as well.

use crate::control::ReactionEmoji;
use crate::ids::Aci;
use crate::manifest::Manifest;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Shown to official clients for a custom emoji the manifest doesn't know.
pub const UNKNOWN_FALLBACK: &str = "✨";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ReactionState {
    /// Real Signal reaction per person, with the time we saw it.
    signal: BTreeMap<Aci, (String, u64)>,
    /// Overlay reactions per person with the time each was added.
    #[serde(with = "overlay_serde")]
    overlay: BTreeMap<Aci, BTreeMap<ReactionEmoji, u64>>,
    /// Last overlay event time per person, present even if their set is empty.
    overlay_seen: BTreeMap<Aci, u64>,
    /// Super reactions (Discord's burst reactions), counted apart from the
    /// others: per person, each emoji with when.
    #[serde(default, with = "overlay_serde", skip_serializing_if = "BTreeMap::is_empty")]
    burst: BTreeMap<Aci, BTreeMap<ReactionEmoji, u64>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReactionSummary {
    pub emoji: ReactionEmoji,
    pub users: Vec<Aci>,
    pub me: bool,
    /// Who super-reacted with it, and whether we did.
    pub burst: Vec<Aci>,
    pub me_burst: bool,
}

pub fn fallback_for(emoji: &ReactionEmoji, manifest: Option<&Manifest>) -> String {
    match emoji {
        ReactionEmoji::Unicode(s) => s.clone(),
        ReactionEmoji::Custom(name) => manifest
            .and_then(|m| m.emoji_named(name))
            .map(|e| e.fallback.clone())
            .unwrap_or_else(|| UNKNOWN_FALLBACK.to_string()),
    }
}

impl ReactionState {
    pub fn apply_signal(&mut self, who: &Aci, emoji: &str, remove: bool, at: u64) {
        if remove {
            if self.signal.get(who).map(|(e, _)| e == emoji).unwrap_or(false) {
                self.signal.remove(who);
            }
        } else {
            self.signal.insert(who.clone(), (emoji.to_string(), at));
        }
    }

    pub fn apply_overlay(&mut self, who: &Aci, emoji: ReactionEmoji, add: bool, at: u64) {
        let set = self.overlay.entry(who.clone()).or_default();
        if add {
            set.entry(emoji).or_insert(at);
        } else {
            set.remove(&emoji);
        }
        let seen = self.overlay_seen.entry(who.clone()).or_insert(0);
        *seen = (*seen).max(at);
    }

    pub fn apply_burst(&mut self, who: &Aci, emoji: ReactionEmoji, add: bool, at: u64) {
        let set = self.burst.entry(who.clone()).or_default();
        if add {
            set.entry(emoji).or_insert(at);
        } else {
            set.remove(&emoji);
            if set.is_empty() {
                self.burst.remove(who);
            }
        }
    }

    /// The overlay reactions this person has, most recent last.
    pub fn overlay_of(&self, who: &Aci) -> Vec<ReactionEmoji> {
        let mut v: Vec<(&ReactionEmoji, &u64)> =
            self.overlay.get(who).map(|s| s.iter().collect()).unwrap_or_default();
        v.sort_by_key(|(e, t)| (**t, (*e).clone()));
        v.into_iter().map(|(e, _)| e.clone()).collect()
    }

    /// What this person's single Signal reaction should be, given their
    /// overlay: the fallback of their most recent overlay reaction.
    pub fn signal_projection(&self, who: &Aci, manifest: Option<&Manifest>) -> Option<String> {
        self.overlay_of(who).last().map(|e| fallback_for(e, manifest))
    }

    pub fn signal_of(&self, who: &Aci) -> Option<&str> {
        self.signal.get(who).map(|(e, _)| e.as_str())
    }

    /// Everything to display, grouped by emoji in order of first use.
    pub fn summarize(&self, me: &Aci, manifest: Option<&Manifest>) -> Vec<ReactionSummary> {
        let mut by_emoji: BTreeMap<ReactionEmoji, (u64, BTreeSet<Aci>)> = BTreeMap::new();
        let mut bursts: BTreeMap<ReactionEmoji, BTreeSet<Aci>> = BTreeMap::new();
        for (who, set) in &self.burst {
            for (e, at) in set {
                let slot = by_emoji.entry(e.clone()).or_insert((*at, BTreeSet::new()));
                slot.0 = slot.0.min(*at);
                bursts.entry(e.clone()).or_default().insert(who.clone());
            }
        }
        let mut add = |e: ReactionEmoji, who: &Aci, at: u64| {
            let slot = by_emoji.entry(e).or_insert((at, BTreeSet::new()));
            slot.0 = slot.0.min(at);
            slot.1.insert(who.clone());
        };
        let people: BTreeSet<&Aci> = self.signal.keys().chain(self.overlay_seen.keys()).collect();
        for who in people {
            if self.overlay_seen.contains_key(who) {
                let projection = self.signal_projection(who, manifest);
                if let Some(set) = self.overlay.get(who) {
                    for (e, at) in set {
                        add(e.clone(), who, *at);
                    }
                }
                if let Some((sig, at)) = self.signal.get(who) {
                    let explained = projection.as_deref() == Some(sig.as_str())
                        || self
                            .overlay
                            .get(who)
                            .map(|s| s.keys().any(|e| &fallback_for(e, manifest) == sig))
                            .unwrap_or(false);
                    let newer = *at > *self.overlay_seen.get(who).unwrap_or(&0);
                    if !explained && newer {
                        add(ReactionEmoji::Unicode(sig.clone()), who, *at);
                    }
                }
            } else if let Some((sig, at)) = self.signal.get(who) {
                add(ReactionEmoji::Unicode(sig.clone()), who, *at);
            }
        }
        let mut v: Vec<(u64, ReactionSummary)> = by_emoji
            .into_iter()
            .map(|(emoji, (at, users))| {
                let me_in = users.contains(me);
                let burst = bursts.remove(&emoji).unwrap_or_default();
                let me_burst = burst.contains(me);
                (at, ReactionSummary { emoji, users: users.into_iter().collect(), me: me_in, burst: burst.into_iter().collect(), me_burst })
            })
            .collect();
        v.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.emoji.cmp(&b.1.emoji)));
        v.into_iter().map(|(_, s)| s).collect()
    }

    /// These and `other`'s, a person's own here first: of two messages that
    /// show as one (docs/design/card-videos.md).
    pub fn with(&self, other: &ReactionState) -> ReactionState {
        let mut all = self.clone();
        let new = |who: &Aci| !(self.signal.contains_key(who) || self.overlay_seen.contains_key(who) || self.burst.contains_key(who));
        all.signal.extend(other.signal.iter().filter(|(w, _)| new(w)).map(|(w, x)| (w.clone(), x.clone())));
        all.overlay.extend(other.overlay.iter().filter(|(w, _)| new(w)).map(|(w, x)| (w.clone(), x.clone())));
        all.overlay_seen.extend(other.overlay_seen.iter().filter(|(w, _)| new(w)).map(|(w, x)| (w.clone(), *x)));
        all.burst.extend(other.burst.iter().filter(|(w, _)| new(w)).map(|(w, x)| (w.clone(), x.clone())));
        all
    }

    pub fn is_empty(&self) -> bool {
        self.signal.is_empty() && self.overlay.values().all(|s| s.is_empty()) && self.burst.is_empty()
    }
}

/// JSON object keys must be strings, and `ReactionEmoji` is an enum, so the
/// inner map is stored as a list of pairs.
mod overlay_serde {
    use super::*;
    use serde::{Deserializer, Serializer};

    type Inner = BTreeMap<Aci, BTreeMap<ReactionEmoji, u64>>;

    pub fn serialize<S: Serializer>(v: &Inner, s: S) -> Result<S::Ok, S::Error> {
        let flat: BTreeMap<&Aci, Vec<(&ReactionEmoji, &u64)>> = v.iter().map(|(k, m)| (k, m.iter().collect())).collect();
        flat.serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Inner, D::Error> {
        let flat: BTreeMap<Aci, Vec<(ReactionEmoji, u64)>> = BTreeMap::deserialize(d)?;
        Ok(flat.into_iter().map(|(k, v)| (k, v.into_iter().collect())).collect())
    }
}
