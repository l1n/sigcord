//! What's around the map: where we've explored, our closest friends, what
//! friends listen to, and the home screen's widgets. The map's own code
//! calls here in a line at each turn.

use super::{closeness, explored, listening, words::Fact, Aci, Fix, FriendMap, MapView, Out, Payload};
use serde::{Deserialize, Serialize};

/// Kept on disk with the map's own.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Extras {
    #[serde(default)]
    pub explored: explored::Explored,
    #[serde(default)]
    pub closeness: closeness::Closeness,
    #[serde(default)]
    pub listening: listening::Listening,
}

#[derive(Default)]
pub struct Memory {
    pub closeness: closeness::Memory,
    pub listening: listening::Memory,
}

impl FriendMap {
    /// A fix went into the footprint; `new` are the squares it added.
    pub(super) fn extras_fix(&mut self, prev: Option<Fix>, f: &Fix, new: &[u64]) {
        self.state.extras.explored.on_fix(prev, f, new);
    }

    pub(super) fn extras_due(&mut self, now: u64, out: &mut Vec<Out>) {
        if self.state.extras.explored.backfill(&self.state.footprint) {
            self.dirty = true;
        }
        self.compare_due(now, out);
        self.listening_due(now, out);
    }

    /// Off tells friends we've stopped, even though nothing more is worked
    /// out after; so does blocking someone.
    pub(super) fn extras_off(&mut self, now: u64, out: &mut Vec<Out>) {
        self.listening_due(now, out);
        self.listening_off();
        let c = &mut self.state.extras.explored.compare;
        c.theirs.clear();
        for a in std::mem::take(&mut c.sent).into_keys() {
            self.limiter.note(&a, now);
            out.push(Out::send(a, Payload::Explored { on: false, n: None }));
        }
    }

    /// Someone left our map, or is blocked: what they showed goes.
    pub(super) fn extras_gone(&mut self, who: &Aci) {
        self.listening_forget(who);
        self.state.extras.explored.compare.theirs.remove(who);
    }

    /// Someone blocked gets nothing more of these, either.
    pub(super) fn extras_blocked(&mut self, who: &Aci) -> bool {
        self.extras_gone(who);
        let x = &mut self.state.extras;
        x.explored.compare.sent.remove(who);
        x.explored.compare.over.remove(who);
        x.explored.compare.with.remove(who) | x.listening.with.remove(who)
    }

    /// Theirs came in. False: not from a friend on our map.
    pub(super) fn extras_heard(&mut self, from: &Aci, payload: Payload, now: u64) -> bool {
        if !self.is_friend(from, now) {
            return false;
        }
        match payload {
            Payload::Music { m } => self.listening_heard(from, m, now),
            Payload::Explored { on, n } => {
                self.compare_heard(from, on, n);
                self.dirty = true;
            }
            _ => {}
        }
        true
    }

    /// One of ours didn't go: again later.
    pub(super) fn extras_failed(&mut self, to: &Aci, payload: &Payload, now: u64) {
        match payload {
            Payload::Music { m } => self.listening_failed(to, m.is_none(), now),
            Payload::Explored { on, .. } => self.compare_failed(to, *on, now),
            _ => return,
        }
        self.dirty = true;
    }

    /// The map's view with ours in it: friends closest first, and what
    /// they're listening to on their card.
    pub fn dress(&self, v: &mut MapView, now: u64) {
        self.by_closeness(&mut v.friends, |f| &f.aci);
        for f in &mut v.friends {
            if let Some(text) = self.listening_line(&f.aci, now) {
                let at = usize::from(f.facts.first().is_some_and(|x| x.icon == "place"));
                f.facts.insert(at, Fact { icon: "listening", text, credit: None });
            }
        }
    }
}

#[cfg(test)]
#[path = "extras_tests.rs"]
mod tests;
