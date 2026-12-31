//! Hard caps on how many payloads we send, per friend and in all, so the
//! map stays far inside what Signal's servers allow an account.

use crate::ids::Aci;
use std::collections::{HashMap, VecDeque};

const MINUTE: u64 = 60_000;
const HOUR: u64 = 60 * MINUTE;

/// The caps. Live sharing (one location every 5 s) is 12 a minute to one
/// friend and 720 an hour, so the per-friend caps leave room for a
/// "watching" on top, and the overall caps hold however many friends watch
/// at once.
///
/// What goes by itself (locations, "watching") fills these for as long as
/// a friend looks at our pin, so what the person does (a buzz, setting out
/// on a trip, a change of what they share) isn't held to a friend's caps,
/// and what goes by itself leaves room for it under the overall ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Caps {
    pub per_friend_minute: usize,
    pub per_friend_hour: usize,
    pub all_minute: usize,
    pub all_hour: usize,
    /// Of the overall caps, kept for what the person does.
    pub acts_minute: usize,
    pub acts_hour: usize,
}

impl Default for Caps {
    fn default() -> Self {
        Caps { per_friend_minute: 15, per_friend_hour: 800, all_minute: 60, all_hour: 2400, acts_minute: 12, acts_hour: 100 }
    }
}

/// Sliding windows of what was sent.
#[derive(Default)]
pub struct Limiter {
    per: HashMap<Aci, VecDeque<u64>>,
    all: VecDeque<u64>,
}

fn count(q: &mut VecDeque<u64>, now: u64) -> (usize, usize) {
    while q.front().is_some_and(|t| now.saturating_sub(*t) >= HOUR) {
        q.pop_front();
    }
    let minute = q.iter().rev().take_while(|t| now.saturating_sub(**t) < MINUTE).count();
    (minute, q.len())
}

impl Limiter {
    /// Whether one more payload that goes by itself to `to` stays within
    /// the caps; if so, it's counted.
    pub fn allow(&mut self, to: &Aci, now: u64, caps: &Caps) -> bool {
        let (am, ah) = count(&mut self.all, now);
        let q = self.per.entry(to.clone()).or_default();
        let (fm, fh) = count(q, now);
        if am + caps.acts_minute >= caps.all_minute || ah + caps.acts_hour >= caps.all_hour || fm >= caps.per_friend_minute || fh >= caps.per_friend_hour {
            return false;
        }
        q.push_back(now);
        self.all.push_back(now);
        true
    }

    /// Whether something the person did may go: only the overall caps hold
    /// it (a buzz has limits of its own). If so, it's counted.
    pub fn allow_act(&mut self, now: u64, caps: &Caps) -> bool {
        let (am, ah) = count(&mut self.all, now);
        if am >= caps.all_minute || ah >= caps.all_hour {
            return false;
        }
        self.all.push_back(now);
        true
    }

    /// Count a payload that goes whatever the caps say (telling a friend
    /// we stopped sharing must never wait).
    pub fn note(&mut self, to: &Aci, now: u64) {
        self.per.entry(to.clone()).or_default().push_back(now);
        self.all.push_back(now);
    }

    /// Forget friends with nothing in the last hour.
    pub fn prune(&mut self, now: u64) {
        self.per.retain(|_, q| {
            count(q, now);
            !q.is_empty()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caps_per_friend_and_in_all() {
        let caps = Caps { per_friend_minute: 3, per_friend_hour: 5, all_minute: 4, all_hour: 100, acts_minute: 0, acts_hour: 0 };
        let (a, b) = (Aci::new("a"), Aci::new("b"));
        let mut l = Limiter::default();
        assert!(l.allow(&a, 0, &caps) && l.allow(&a, 1, &caps) && l.allow(&a, 2, &caps));
        assert!(!l.allow(&a, 3, &caps), "a's minute is full");
        assert!(l.allow(&b, 3, &caps), "b has room");
        assert!(!l.allow(&b, 4, &caps), "but the overall minute is full");
        // A minute on, there's room again, until a's hour is full.
        assert!(l.allow(&a, MINUTE + 2, &caps) && l.allow(&a, MINUTE + 3, &caps));
        assert!(!l.allow(&a, 3 * MINUTE, &caps), "a's hour is full");
        assert!(l.allow(&a, HOUR + 2, &caps), "and empties after an hour");
        l.note(&b, HOUR + 3);
        l.prune(3 * HOUR);
        assert!(l.per.is_empty());
    }

    #[test]
    fn what_the_person_does_has_room() {
        let caps = Caps { per_friend_minute: 3, per_friend_hour: 5, all_minute: 6, all_hour: 100, acts_minute: 2, acts_hour: 0 };
        let mut l = Limiter::default();
        let sent = (0..10).filter(|i| l.allow(&Aci::new(format!("f{}", i % 3)), *i, &caps)).count();
        assert_eq!(sent, 4, "two are left");
        assert!(l.allow_act(10, &caps) && l.allow_act(11, &caps));
        assert!(!l.allow_act(12, &caps), "the overall minute is hard");
    }
}
