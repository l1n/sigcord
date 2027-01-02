//! A friend's location is forgotten once we've heard nothing newer for a day.
//!
//! Else the last one they sent would stay for good if word that they stopped
//! never came: from an app that was taken off a phone, or a phone that was
//! lost. An app that shares repeats a location at every heartbeat, moved or
//! not, for as long as it runs, so a day's silence isn't somebody who sits
//! still by a running one.
//!
//! What stands (still.rs) is left: a ghost and a frozen spot are said once,
//! so silence after them says nothing.

use super::wire::{Payload, WireMode};
use super::{FriendMap, Heard, Out};
use crate::ids::Aci;

pub(super) const FORGET_MS: u64 = 24 * 3_600_000;

impl Heard {
    fn stands(&self) -> bool {
        self.ghost || self.loc.as_ref().is_some_and(|l| l.m == WireMode::Frozen)
    }

    /// When they last said so (an older build kept only when it came).
    pub fn said(&self) -> u64 {
        if self.sent == 0 { self.received } else { self.sent }
    }
}

impl FriendMap {
    /// Never by the time a location carries: that's when their phone last
    /// moved, by their clock.
    pub(super) fn day_old(&self, h: &Heard, now: u64) -> bool {
        !h.stands() && now.saturating_sub(h.said().min(h.received)) >= self.timings.forget_ms
    }

    /// Forget whom we've heard nothing newer from for a day. Whether there
    /// was anyone. Also before the first view, for what an app that was
    /// closed since still has on disk.
    pub fn forget_old(&mut self, now: u64) -> bool {
        // Heard while our clock was ahead: a day from now at the most.
        for h in self.state.heard.values_mut().filter(|h| !h.stands() && h.received > now) {
            h.received = now;
            self.dirty = true;
        }
        let gone: Vec<Aci> = self.state.heard.iter().filter(|(_, h)| self.day_old(h, now)).map(|(a, _)| a.clone()).collect();
        for a in &gone {
            self.off_map(a, now);
            self.dirty = true;
        }
        !gone.is_empty()
    }

    /// All that goes with a friend's place on our map. Not the totals we
    /// compare or their stickers: those they chose to send us by themselves.
    pub(super) fn off_map(&mut self, who: &Aci, now: u64) {
        self.state.heard.remove(who);
        self.watching.remove(who);
        self.near.remove(who);
        self.together.remove(who);
        self.day_forget(who, now);
        self.drop_bursts(who);
    }

    /// A location that Signal kept for this device for a day (`sent`: since
    /// when) isn't shown. All it says is that whatever they'd sent us before
    /// it is over. None: it's not one of those.
    // Not translated: for the log.
    pub(super) fn day_late(&mut self, from: &Aci, payload: &Payload, sent: u64, now: u64) -> Option<Result<Vec<Out>, &'static str>> {
        if !matches!(payload, Payload::Loc(l) if l.m != WireMode::Frozen) || now.saturating_sub(sent) < self.timings.forget_ms {
            return None;
        }
        self.dirty |= self.state.held.remove(from).is_some();
        if self.state.heard.get(from).is_none_or(|h| h.said() > sent) {
            return Some(Err("a day old"));
        }
        self.off_map(from, now);
        let mut out = vec![];
        self.changed(&mut out);
        Some(Ok(out))
    }
}

#[cfg(test)]
mod tests {
    use super::super::wire::{Loc, TripWire};
    use super::super::{MapState, Share, ShareMode, Timings};
    use super::*;

    const MIN: u64 = 60_000;
    const HOUR: u64 = 60 * MIN;
    const T0: u64 = 1_765_000_000_000;

    fn a(n: &str) -> Aci {
        Aci(n.into())
    }
    fn on(state: MapState) -> FriendMap {
        let mut m = FriendMap::new(state, Timings::default());
        m.set_enabled(true, T0);
        m
    }
    fn loc(at: u64, m: WireMode) -> Payload {
        let tr = TripWire { id: 3, n: "The harbour".into(), d: Some((37.8111, -122.4111)), you: false, dm: Some(900), eta: None, end: false, arr: false };
        let whole = Loc { m, la: 37.7712, lo: -122.4534, ac: 5, at, bt: Some(41), ch: false, sp: Some(1.5), hd: None, wx: None, pl: Some("The workshop".into()), tr: Some(tr), lv: false };
        Payload::Loc(if m == WireMode::Precise { whole } else { Loc { bt: None, sp: None, pl: None, tr: None, ..whole } })
    }
    /// The app ends, and starts again on what's on disk.
    fn again(m: &FriendMap) -> FriendMap {
        FriendMap::new(serde_json::from_str(&disk(m)).unwrap(), Timings::default())
    }
    fn disk(m: &FriendMap) -> String {
        serde_json::to_string(&m.state).unwrap()
    }
    /// Whom the map shows, without asking what's due first.
    fn shown(m: &FriendMap, now: u64) -> Vec<String> {
        m.view(now, &|a: &Aci| a.0.clone()).friends.into_iter().map(|f| f.name).collect()
    }
    fn nothing_left(m: &FriendMap) {
        for x in ["37.77", "122.45", "37.81", "harbour", "workshop"] {
            assert!(!disk(m).contains(x), "{x} is still on disk: {}", disk(m));
        }
    }

    #[test]
    fn a_day_of_silence_and_its_gone() {
        for mode in [WireMode::Precise, WireMode::Approximate] {
            let (ada, mut m) = (a("ada"), on(MapState::default()));
            m.set_share(&ada, Share { mode: Some(ShareMode::Ghost), ..Default::default() }, T0).unwrap();
            m.tick(T0);
            let before = m.view(T0, &|a: &Aci| a.0.clone());
            m.take_in(&ada, 1, loc(T0, mode), T0, true).unwrap();
            m.watch(&ada, true, T0);
            let shares = m.state.shares.clone();
            m.tick(T0 + 24 * HOUR - 1);
            assert_eq!(shown(&m, T0 + 24 * HOUR - 1), ["ada"]);
            // Not drawn, though nothing has looked at what's due.
            let end = T0 + 24 * HOUR;
            assert!(shown(&m, end).is_empty());
            m.take_dirty();
            let out = m.tick(end);
            assert!(out.contains(&Out::Event(super::super::MapEvent::Changed)) && !out.iter().any(|o| matches!(o, Out::Send { .. } | Out::Own(_))), "{out:?}");
            assert!(m.take_dirty(), "saved");
            nothing_left(&m);
            assert!(m.state.heard.is_empty() && m.state.lives.is_empty() && m.watching.is_empty());
            // As before they first showed us where they are.
            assert_eq!(m.state.shares, shares);
            let v = m.view(T0, &|a: &Aci| a.0.clone());
            assert_eq!((v.friends, v.stories, v.shares), (before.friends, before.stories, before.shares));
            assert!(m.play(&ada, end).ask_location);
            // And back with the next.
            m.take_in(&ada, 1, loc(end + HOUR, mode), end + HOUR, true).unwrap();
            assert_eq!(shown(&m, end + HOUR), ["ada"]);
        }
    }

    /// Someone who sits still says the same fix again, for days.
    #[test]
    fn who_repeats_an_old_fix_stays() {
        let (ada, mut m) = (a("ada"), on(MapState::default()));
        for i in 0..=72 * 6 {
            let now = T0 + i * 10 * MIN;
            m.take_in(&ada, 1, loc(T0, WireMode::Precise), now, true).unwrap();
            m.tick(now + 9 * MIN);
            assert_eq!(shown(&m, now + 9 * MIN), ["ada"]);
        }
    }

    #[test]
    fn an_app_that_was_closed_forgets_as_it_starts() {
        let mut m = on(MapState::default());
        m.take_in(&a("ada"), 1, loc(T0, WireMode::Precise), T0, true).unwrap();
        m.take_in(&a("bea"), 1, loc(T0 + HOUR, WireMode::Precise), T0 + HOUR, true).unwrap();
        // Saved by an older build, too.
        let mut old: serde_json::Value = serde_json::from_str(&disk(&m)).unwrap();
        for h in old["heard"].as_object_mut().unwrap().values_mut() {
            h.as_object_mut().unwrap().remove("sent").unwrap();
        }
        for state in [disk(&m), old.to_string()] {
            let mut m = FriendMap::new(serde_json::from_str(&state).unwrap(), Timings::default());
            assert!(m.forget_old(T0 + 24 * HOUR) && m.take_dirty());
            assert_eq!(m.state.heard.keys().collect::<Vec<_>>(), [&a("bea")]);
            assert_eq!(m.state.lives.keys().collect::<Vec<_>>(), [&a("bea")]);
            assert!(!m.forget_old(T0 + 24 * HOUR) && !m.take_dirty());
            assert!(m.forget_old(T0 + 25 * HOUR));
            nothing_left(&m);
        }
    }

    #[test]
    fn a_clock_that_was_ahead_keeps_nothing_longer() {
        let mut m = on(MapState::default());
        let ahead = T0 + 400 * 24 * HOUR;
        m.take_in(&a("ada"), 1, loc(ahead, WireMode::Precise), ahead, true).unwrap();
        // Set right, and the app started again now and then.
        for h in 0..24 {
            m = again(&m);
            m.forget_old(T0 + h * HOUR);
            assert_eq!(shown(&m, T0 + h * HOUR), ["ada"]);
        }
        m.tick(T0 + 24 * HOUR);
        nothing_left(&m);
        // Their clock has no say, ahead or behind.
        for at in [T0 + 400 * 24 * HOUR, T0 - 400 * 24 * HOUR] {
            m.take_in(&a("ada"), 1, loc(at, WireMode::Precise), T0, true).unwrap();
            m.tick(T0 + 24 * HOUR - 1);
            assert_eq!(m.state.heard.len(), 1);
            m.tick(T0 + 24 * HOUR);
            nothing_left(&m);
        }
    }

    #[test]
    fn what_stands_isnt_forgotten() {
        let mut m = on(MapState::default());
        m.take_in(&a("ada"), 1, loc(T0, WireMode::Frozen), T0, true).unwrap();
        m.take_in(&a("bea"), 1, Payload::Ghost, T0, true).unwrap();
        for day in 1..60 {
            let now = T0 + day * 24 * HOUR;
            m = again(&m);
            assert!(!m.forget_old(now));
            m.tick(now);
            assert_eq!(shown(&m, now), ["ada", "bea"]);
        }
    }

    /// We were away: Signal kept them for us.
    #[test]
    fn late_ones_bring_nothing_back() {
        let ada = a("ada");
        let mut m = on(MapState::default());
        let take = |m: &mut FriendMap, device, p, sent, now| m.take_in_sent(&ada, device, p, sent, now, true);
        take(&mut m, 1, loc(T0, WireMode::Precise), T0, T0).unwrap();
        let now = T0 + 3 * 24 * HOUR;
        m = again(&m);
        m.forget_old(now);
        // Newer than the one we'd forgotten, and still a day old.
        for sent in [T0 + HOUR, now - 24 * HOUR] {
            assert_eq!(take(&mut m, 2, loc(sent, WireMode::Precise), sent, now), Err("a day old"));
            nothing_left(&m);
        }
        // One that isn't yet has what's left of its day.
        let sent = now - 20 * HOUR;
        take(&mut m, 1, loc(sent, WireMode::Precise), sent, now).unwrap();
        assert_eq!(shown(&m, now + 4 * HOUR - 1), ["ada"]);
        m.tick(now + 4 * HOUR);
        nothing_left(&m);
        // Nor does an old one undo a newer.
        take(&mut m, 1, loc(now, WireMode::Precise), now, now).unwrap();
        assert!(take(&mut m, 2, loc(sent, WireMode::Precise), now - 30 * HOUR, now).is_err());
        assert_eq!(m.state.heard[&ada].sent, now);
    }

    /// What they said before a day-old location stands no longer.
    #[test]
    fn a_late_one_ends_what_stood() {
        let ada = a("ada");
        let now = T0 + 5 * 24 * HOUR;
        for stood in [loc(T0, WireMode::Frozen), Payload::Ghost] {
            // While we were there, or late like the rest.
            for came in [T0, now] {
                let mut m = on(MapState::default());
                m.take_in_sent(&ada, 1, stood.clone(), T0, came, true).unwrap();
                m.take_in_sent(&ada, 1, loc(T0 + HOUR, WireMode::Precise), T0 + HOUR, now, true).unwrap();
                assert!(shown(&m, now).is_empty() && m.state.heard.is_empty());
                nothing_left(&m);
                // Chosen after it, it does.
                m.take_in_sent(&ada, 1, stood.clone(), T0 + 2 * HOUR, now, true).unwrap();
                assert!(m.take_in_sent(&ada, 1, loc(T0 + HOUR, WireMode::Precise), T0 + HOUR, now, true).is_err());
                assert_eq!(shown(&m, now), ["ada"]);
            }
        }
    }
}
