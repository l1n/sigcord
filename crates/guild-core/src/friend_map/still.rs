//! What stands until it's changed: a ghost, and a frozen spot. Each is said
//! once. Said again while the app runs, as it starts, or when a friend's map
//! comes on, it would tell when we use our phone. So the friend's app keeps
//! the last one it was sent while its map is off, or our chat is still a
//! request, and shows it once it can: nobody has to ask us.

use super::wire::{Loc, Payload, WireMode};
use super::{geo, FriendMap, Out, Share, ShareMode};
use crate::ids::Aci;

/// People whose word is kept while it can't be shown.
const MOST: usize = 100;

pub(super) fn stands(mode: ShareMode) -> bool {
    matches!(mode, ShareMode::Ghost | ShareMode::Frozen)
}

/// The same spot, but for what a number loses on its way through JSON.
pub(super) fn same_spot(a: Option<(f64, f64)>, b: Option<(f64, f64)>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => geo::distance_m(a, b) < 1.0,
        (a, b) => a.is_none() && b.is_none(),
    }
}

/// What a standing payload says; None for any other.
pub(super) fn said(p: &Payload) -> Option<String> {
    match p {
        Payload::Ghost => Some("ghost".into()),
        Payload::Loc(l) if l.m == WireMode::Frozen => Some(format!("{:.5} {:.5} {}", l.la, l.lo, l.at)),
        _ => None,
    }
}

impl FriendMap {
    /// When `share`'s spot was frozen for them, if it's the one in force.
    pub(super) fn frozen_since(&self, friend: &Aci, share: &Share) -> Option<u64> {
        let now = self.state.shares.get(friend)?;
        (now.mode == Some(ShareMode::Frozen) && same_spot(now.frozen, share.frozen)).then(|| self.state.frozen_at.get(friend).copied()).flatten()
    }

    /// Every frozen share has its moment (one from an older build: now).
    pub(super) fn date_frozen(&mut self, now: u64) {
        let s = &mut self.state;
        let frozen = |a: &Aci| s.shares.get(a).is_some_and(|x| x.mode == Some(ShareMode::Frozen));
        let before = s.frozen_at.len();
        s.frozen_at.retain(|a, _| frozen(a));
        let mut changed = s.frozen_at.len() != before;
        for a in s.shares.iter().filter(|(_, x)| x.mode == Some(ShareMode::Frozen)).map(|(a, _)| a) {
            if !s.frozen_at.contains_key(a) {
                s.frozen_at.insert(a.clone(), now);
                changed = true;
            }
        }
        self.dirty |= changed;
    }

    /// A friend's frozen spot, as we keep it: an older build sends its
    /// battery and "now" along, every ten minutes it's in use.
    pub(super) fn hear_frozen(&self, from: &Aci, l: Loc, now: u64) -> (Loc, u64) {
        let l = Loc { bt: None, ch: false, sp: None, hd: None, wx: None, pl: None, tr: None, lv: false, ..l };
        let had = self.state.heard.get(from).and_then(|h| Some((h.loc.as_ref()?, h.received)));
        match had {
            Some((x, received)) if x.m == WireMode::Frozen && same_spot(Some((x.la, x.lo)), Some((l.la, l.lo))) => (Loc { at: x.at, ..l }, received),
            _ => (l, now),
        }
    }

    /// Sent to us while we can't show it. The caller has seen that they
    /// aren't blocked.
    pub fn hold(&mut self, from: &Aci, device: u32, p: &Payload) {
        let held = &mut self.state.held;
        self.dirty |= if said(p).is_some() {
            if !held.contains_key(from) && held.len() >= MOST {
                return;
            }
            held.insert(from.clone(), (device, p.clone())).is_none_or(|x| x.1 != *p)
        } else {
            matches!(p, Payload::Loc(_) | Payload::Stop) && held.remove(from).is_some()
        };
    }

    /// Our map goes off: what stands with friends is kept, for if it comes
    /// on again. They won't say it twice.
    pub(super) fn hold_all(&mut self) {
        for (a, h) in self.state.heard.clone() {
            let p = if h.ghost { Some(Payload::Ghost) } else { h.loc.map(Payload::Loc) };
            if let Some(p) = p {
                self.hold(&a, h.device, &p);
            }
        }
    }

    /// Whose word is waiting for the map, and whether we know them on it.
    pub fn held(&self) -> Vec<(Aci, bool)> {
        if !self.state.enabled {
            return vec![];
        }
        self.state.held.keys().map(|a| (a.clone(), self.state.shares.contains_key(a) || self.state.heard.contains_key(a))).collect()
    }

    /// These may be shown now.
    pub fn take_held(&mut self, who: &[Aci], now: u64) -> Vec<Out> {
        let mut out = vec![];
        for a in who {
            if let Some((device, p)) = self.state.held.remove(a) {
                self.dirty = true;
                out.extend(self.take_in(a, device, p, now, true).unwrap_or_default());
            }
        }
        out
    }
}
