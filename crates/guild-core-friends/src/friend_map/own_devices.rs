//! What our own devices owe each other (docs/design/friend-map.md, One device
//! sends our location): a word that didn't get out is said again, and the
//! device that sends our location tells the others whom it goes to.
//!
//! Only it knows whom we share with. To the others, someone we share with who
//! doesn't share back was a stranger to the map, and a buzz from them was
//! heard on the phone alone.

use super::wire::Payload;
use super::{FriendMap, Out};
use crate::ids::Aci;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::mem::discriminant;

/// Kept with the map's state.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct OwnDevices {
    /// Said to them, and not known to have got out: again at the next start.
    #[serde(default)]
    pub owed: Vec<Owed>,
    /// Where our location is sent: whom the others think it goes to.
    #[serde(default)]
    pub said: Option<BTreeSet<Aci>>,
    /// On the others: whom it goes to (None: not told yet).
    #[serde(default)]
    pub shown: Option<BTreeSet<Aci>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Owed {
    pub p: Payload,
    /// How often it failed, and when it's tried again.
    #[serde(default)]
    pub times: u32,
    #[serde(default)]
    pub next: u64,
    /// On its way now.
    #[serde(skip)]
    pub going: bool,
}

impl FriendMap {
    /// Whether another of our devices sends our location to `who`.
    pub fn shown_to(&self, who: &Aci) -> bool {
        self.state.enabled && !self.is_source() && self.state.own.shown.as_ref().is_some_and(|s| s.contains(who))
    }

    /// Say `p` to our other devices, in place of an older one of its kind,
    /// until it's out ([`Self::own_sent`]).
    pub(super) fn tell_own(&mut self, p: Payload, out: &mut Vec<Out>) {
        let owed = &mut self.state.own.owed;
        owed.retain(|o| discriminant(&o.p) != discriminant(&p));
        owed.push(Owed { p: p.clone(), times: 0, next: 0, going: true });
        self.dirty = true;
        out.push(Out::Own(p));
    }

    /// How that went. One that failed is tried again as a Stop is, less often
    /// each time.
    pub fn own_sent(&mut self, p: &Payload, now: u64, ok: bool) {
        let Some(i) = self.state.own.owed.iter().position(|o| &o.p == p) else { return };
        self.dirty = true;
        if ok {
            self.state.own.owed.remove(i);
            return;
        }
        let times = self.state.own.owed[i].times + 1;
        let next = now + self.retry_wait(times);
        self.state.own.owed[i] = Owed { times, next, going: false, ..self.state.own.owed[i].clone() };
    }

    /// Whether it's still so, and worth saying again.
    fn still_so(&self, p: &Payload) -> bool {
        let own = &self.state.own;
        match p {
            Payload::Claim { at, .. } => self.state.enabled && self.is_source() && *at == self.state.source_at,
            Payload::Handoff { .. } => !self.is_source(),
            Payload::Sharing { to } => self.state.enabled && self.is_source() && own.said.as_ref() == Some(to),
            Payload::Whom => self.state.enabled && !self.is_source() && own.shown.is_none(),
            _ => false,
        }
    }

    /// What's due: whom we share with, if that changed (or, elsewhere, asking
    /// for it, once a run), and what didn't get out.
    pub(super) fn own_due(&mut self, now: u64, out: &mut Vec<Out>) {
        if self.state.enabled && self.is_source() {
            let to = self.shared_with(now);
            if self.state.own.said.as_ref().map_or(!to.is_empty(), |s| *s != to) {
                self.say_sharing(now, out);
            }
        } else if self.state.enabled && self.state.own.shown.is_none() && !std::mem::replace(&mut self.asked_whom, true) {
            self.tell_own(Payload::Whom, out);
        }
        let (before, owed) = (self.state.own.owed.len(), std::mem::take(&mut self.state.own.owed));
        let mut owed: Vec<Owed> = owed.into_iter().filter(|o| o.going || self.still_so(&o.p)).collect();
        for o in owed.iter_mut().filter(|o| !o.going && o.next <= now) {
            o.going = true;
            out.push(Out::Own(o.p.clone()));
        }
        self.dirty |= owed.len() != before;
        self.state.own.owed = owed;
    }

    fn shared_with(&self, now: u64) -> BTreeSet<Aci> {
        let trip = self.state.trip.iter().flat_map(|t| &t.to);
        self.state.shares.keys().chain(trip).filter(|a| self.chosen_mode(a, now).is_some()).cloned().collect()
    }

    fn say_sharing(&mut self, now: u64, out: &mut Vec<Out>) {
        let to = self.shared_with(now);
        self.state.own.said = Some(to.clone());
        self.tell_own(Payload::Sharing { to }, out);
    }

    /// Another device says whom our location goes to.
    pub(super) fn receive_sharing(&mut self, to: BTreeSet<Aci>, out: &mut Vec<Out>) {
        if !self.is_source() && self.state.own.shown.as_ref() != Some(&to) {
            self.state.own.shown = Some(to);
            self.changed(out);
        }
    }

    /// Another device asks.
    pub(super) fn receive_whom(&mut self, now: u64, out: &mut Vec<Out>) {
        if self.is_source() {
            self.say_sharing(now, out);
        }
    }

    /// Which device sends our location changed, or the map went on or off
    /// here: what was known of the others' is old.
    pub(super) fn own_anew(&mut self) {
        (self.state.own.said, self.state.own.shown) = (None, None);
        self.asked_whom = false;
    }
}

#[cfg(test)]
mod tests {
    use super::super::{MapEvent, MapState, Share, ShareMode, Timings};
    use super::*;

    const S: u64 = 1_000;
    const MIN: u64 = 60 * S;
    const T0: u64 = 1_765_000_000_000;

    fn a(s: &str) -> Aci {
        Aci::new(s)
    }

    fn device(source: bool) -> FriendMap {
        let mut m = FriendMap::new(MapState::default(), Timings::default());
        m.default_source = source;
        m
    }

    fn own(out: &[Out]) -> Vec<Payload> {
        out.iter().filter_map(|o| if let Out::Own(p) = o { Some(p.clone()) } else { None }).collect()
    }

    /// What `out` says to our own devices gets out, and to `to`, with what
    /// they answer, until nobody has more to say.
    fn deliver(from: &mut FriendMap, out: Vec<Out>, to: &mut FriendMap, now: u64) {
        let (mut ways, mut out) = ([from, to], out);
        while !own(&out).is_empty() {
            let mut answers = vec![];
            for p in own(&out) {
                ways[0].own_sent(&p, now, true);
                answers.extend(ways[1].receive_own(p, now));
            }
            ways.reverse();
            out = answers;
        }
    }

    fn buzzed(m: &mut FriendMap, from: &Aci, now: u64) -> bool {
        m.take_in(from, 1, Payload::Buzz, now, true).is_ok_and(|o| o.contains(&Out::Event(MapEvent::Buzz { from: from.clone() })))
    }

    /// The same after the app was closed and opened again.
    fn again(m: FriendMap, source: bool) -> FriendMap {
        let state = serde_json::from_str(&serde_json::to_string(&m.state).unwrap()).unwrap();
        let mut m = FriendMap::new(state, Timings::default());
        m.default_source = source;
        m
    }

    #[test]
    fn a_device_that_doesnt_send_hears_who_may_buzz() {
        let (bea, cy, dee) = (a("bea"), a("cy"), a("dee"));
        let precise = || Share { mode: Some(ShareMode::Precise), ..Default::default() };
        let (mut phone, mut mac) = (device(true), device(false));
        let out = phone.set_enabled(true, T0);
        deliver(&mut phone, out, &mut mac, T0);
        phone.set_share(&bea, precise(), T0).unwrap();
        phone.set_share(&cy, Share { until: Some(T0 + 60 * MIN), ..precise() }, T0).unwrap();
        // The Mac's map goes on later: it asks, once.
        let out = phone.tick(T0 + S);
        deliver(&mut phone, out, &mut mac, T0 + S);
        mac.set_enabled(true, T0 + MIN);
        assert!(!buzzed(&mut mac, &bea, T0 + MIN));
        let out = mac.tick(T0 + MIN);
        assert_eq!(own(&out), [Payload::Whom]);
        assert!(own(&mac.tick(T0 + MIN + S)).is_empty());
        deliver(&mut mac, out, &mut phone, T0 + MIN);
        for (who, may) in [(&bea, true), (&cy, true), (&dee, false)] {
            assert_eq!(buzzed(&mut mac, who, T0 + 2 * MIN), may, "{who:?}");
        }
        assert!(mac.can_buzz(&bea, T0 + 2 * MIN), "and from here");
        assert!(mac.capture(T0 + 2 * MIN) == super::super::Capture::Off && mac.mode_for(&bea, T0 + 2 * MIN).is_none(), "it still sends nothing");
        // A share that ran out, or was stopped, is said. Nothing else is.
        assert!(own(&phone.tick(T0 + 30 * MIN)).is_empty());
        let out = phone.tick(T0 + 61 * MIN);
        assert_eq!(own(&out), [Payload::Sharing { to: [bea.clone()].into() }]);
        deliver(&mut phone, out, &mut mac, T0 + 61 * MIN);
        assert!(buzzed(&mut mac, &bea, T0 + 62 * MIN) && !buzzed(&mut mac, &cy, T0 + 62 * MIN));
        // Known after a restart, without asking; gone with the map.
        let mut mac = again(mac, false);
        assert!(own(&mac.tick(T0 + 63 * MIN)).is_empty() && buzzed(&mut mac, &bea, T0 + 63 * MIN));
        mac.set_enabled(false, T0 + 64 * MIN);
        assert!(mac.state.own.shown.is_none());
    }

    /// The Mac takes over: then the phone hears from it.
    #[test]
    fn whoever_sends_says_to_whom() {
        let bea = a("bea");
        let (mut phone, mut mac) = (device(true), device(false));
        let out = phone.set_enabled(true, T0);
        deliver(&mut phone, out, &mut mac, T0);
        mac.set_enabled(true, T0);
        phone.set_share(&bea, Share { mode: Some(ShareMode::Precise), ..Default::default() }, T0).unwrap();
        let out = phone.tick(T0 + S);
        deliver(&mut phone, out, &mut mac, T0 + S);
        let out = mac.set_source(true, T0 + MIN);
        deliver(&mut mac, out, &mut phone, T0 + MIN);
        assert!(mac.is_source() && !phone.is_source() && !mac.shown_to(&bea));
        let out = mac.tick(T0 + MIN + S);
        deliver(&mut mac, out, &mut phone, T0 + MIN + S);
        assert!(phone.shown_to(&bea) && buzzed(&mut phone, &bea, T0 + 2 * MIN));
    }

    #[test]
    fn a_claim_that_didnt_get_out_is_made_again() {
        let mut mac = device(true);
        let claim = Payload::Claim { at: T0, rules: true };
        assert_eq!(own(&mac.set_enabled(true, T0)), [claim.clone()]);
        assert!(own(&mac.tick(T0 + 30 * S)).is_empty(), "it's still on its way");
        mac.own_sent(&claim, T0 + 30 * S, false);
        assert!(own(&mac.tick(T0 + 44 * S)).is_empty());
        assert_eq!(own(&mac.tick(T0 + 45 * S)), [claim.clone()]);
        mac.own_sent(&claim, T0 + 45 * S, false);
        assert!(own(&mac.tick(T0 + 74 * S)).is_empty(), "less often each time");
        // Closed for good while it was owed, or on its way.
        let mut mac = again(mac, true);
        assert_eq!(own(&mac.tick(T0 + 75 * S)), [claim.clone()]);
        let mut mac = again(mac, true);
        assert_eq!(own(&mac.tick(T0 + 76 * S)), [claim.clone()]);
        mac.own_sent(&claim, T0 + 77 * S, true);
        assert!(own(&mac.tick(T0 + 600 * MIN)).is_empty() && mac.state.own.owed.is_empty(), "once it's out, never again");
    }

    /// Another device claimed it since, or it was given up: what was owed
    /// would take it back.
    #[test]
    fn a_claim_thats_over_isnt_made_again() {
        let bea = a("bea");
        for given_up in [false, true] {
            let mut mac = device(false);
            mac.set_enabled(true, T0);
            let claim = own(&mac.set_source(true, T0)).remove(0);
            mac.own_sent(&claim, T0, false);
            if given_up {
                mac.set_source(false, T0 + S);
            } else {
                mac.set_share(&bea, Share { mode: Some(ShareMode::Precise), ..Default::default() }, T0 + S).unwrap();
                let out = mac.receive_own(Payload::Claim { at: T0 + S, rules: true }, T0 + S);
                let [handoff @ Payload::Handoff { .. }] = &own(&out)[..] else { panic!("{out:?}") };
                // The handover is owed like a claim: without it the other
                // device shares with nobody.
                mac.own_sent(handoff, T0 + S, false);
                assert!(own(&mac.tick(T0 + 10 * S)).iter().all(|p| *p == Payload::Whom));
                assert_eq!(own(&mac.tick(T0 + 16 * S)), [handoff.clone()]);
                mac.own_sent(handoff, T0 + 16 * S, true);
            }
            let later = (1..60).flat_map(|i| own(&mac.tick(T0 + MIN + i * MIN))).filter(|p| *p != Payload::Whom).collect::<Vec<_>>();
            assert!(later.is_empty() && mac.state.own.owed.iter().all(|o| o.p == Payload::Whom), "{later:?}");
        }
    }
}
