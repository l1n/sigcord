//! A bump by shaking: two phones shaken at about the same time, by people
//! who already share exact locations and are near each other, count as a
//! meeting at once. The payload says only "I've just shaken": where, both
//! know already. The phone's sensor is the app's (`map_shake`).

use super::shape::{Shaken, ShakeRules};
use super::urgency::Carry;
use super::wire::{Payload, WireMode};
use super::{geo, FriendMap, Out, Person, ShareMode};
use crate::ids::Aci;
use crate::tr;

/// Both within this long of each other, by when each got here: clocks differ.
const WINDOW_MS: u64 = 8_000;
/// This near. Locations are a little old, and rough indoors.
const NEAR_M: f64 = 150.0;
/// A phone being shaken says so to this many friends at most.
const MOST: usize = 5;
const EVERY_MS: u64 = 3_000;

#[derive(Default)]
pub struct Shakes {
    /// When we last shook, and each friend did (as heard).
    mine: Option<u64>,
    theirs: std::collections::HashMap<Aci, u64>,
    /// Which shake of ours each friend's last went with: each counts once,
    /// on either side.
    met: std::collections::HashMap<Aci, u64>,
}

pub fn rules() -> ShakeRules {
    ShakeRules {
        title: tr!("Bump by shaking", in "two friends shake their phones together, which counts as having met"),
        steps: vec![tr!("Stand next to a friend. You both share exact locations with each other.", in "what it takes to bump by shaking"), tr!("Shake both phones at the same time."), tr!("That counts as a meeting, right away.", in "after: Shake both phones at the same time.")],
        every_ms: EVERY_MS,
    }
}

impl FriendMap {
    fn beside(&self, who: &Aci, now: u64) -> Option<f64> {
        let me = self.state.me.filter(|m| now.saturating_sub(m.at) <= self.timings.fresh_ms)?;
        let h = self.state.heard.get(who).filter(|h| now.saturating_sub(h.received) <= self.timings.quiet_ms)?;
        let l = h.loc.as_ref().filter(|l| l.m == WireMode::Precise)?;
        (self.given_mode(who, now) == Some(ShareMode::Precise)).then_some(())?;
        Some(geo::distance_m((me.lat, me.lon), (l.la, l.lo))).filter(|d| *d <= NEAR_M)
    }

    /// This phone was shaken.
    pub fn shake(&mut self, now: u64, name: &dyn Fn(&Aci) -> String) -> Result<(Shaken, Vec<Out>), String> {
        if !self.state.enabled {
            return Err(tr!("Turn the map on first.").into());
        }
        if self.shakes.mine.is_some_and(|t| now.saturating_sub(t) < EVERY_MS) {
            return Err(tr!("Give it a moment before shaking again.").into());
        }
        self.shakes.mine = Some(now);
        let mut near: Vec<(Aci, f64)> = self.state.heard.keys().filter_map(|a| Some((a.clone(), self.beside(a, now)?))).collect();
        near.sort_by(|a, b| a.1.total_cmp(&b.1));
        near.truncate(MOST);
        let (mut out, mut bumped) = (vec![], vec![]);
        for (a, _) in &near {
            if self.limiter.allow_act(now, &self.timings.caps) {
                out.push(Out::Send { to: a.clone(), payload: Payload::Shake, carry: Carry::Now });
            }
            if self.shakes.theirs.get(a).is_some_and(|t| now.saturating_sub(*t) <= WINDOW_MS) {
                self.shaken_together(a, now, &mut out);
                bumped.push(a.clone());
            }
        }
        let people = |v: Vec<Aci>| v.into_iter().map(|a| Person { name: name(&a), aci: a }).collect::<Vec<_>>();
        let (near, bumped) = (people(near.into_iter().map(|n| n.0).collect()), people(bumped));
        let names = |p: &[Person]| crate::lang::list(&p.iter().map(|p| p.name.clone()).collect::<Vec<_>>());
        let line = match (near.is_empty(), bumped.is_empty()) {
            (true, _) => tr!("No friend close enough to bump with.").into(),
            (_, false) => tr!("Bumped with {names}!", in "friends, by shaking phones together", names = names(&bumped)),
            _ => tr!("Now {name}: shake too.", in "you shook your phone, and it's a friend's turn", name = near[0].name),
        };
        Ok((Shaken { near, bumped, line }, out))
    }

    // Not translated: for the log.
    pub(super) fn receive_shake(&mut self, from: &Aci, now: u64, out: &mut Vec<Out>) -> Result<(), &'static str> {
        if self.beside(from, now).is_none() {
            return Err("not from someone near");
        }
        self.shakes.theirs.insert(from.clone(), now);
        let mine = self.shakes.mine.filter(|t| now.saturating_sub(*t) <= WINDOW_MS);
        if mine.is_some() && self.shakes.met.get(from).copied() != mine {
            self.shaken_together(from, now, out);
        }
        Ok(())
    }

    /// A meeting now, not in two minutes; one that's going on isn't counted twice.
    fn shaken_together(&mut self, who: &Aci, now: u64, out: &mut Vec<Out>) {
        self.shakes.theirs.remove(who);
        self.shakes.met.extend(self.shakes.mine.map(|t| (who.clone(), t)));
        self.near.entry(who.clone()).or_insert(now);
        self.meet(who, true, now, out);
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Fix, MapEvent, MapState, Share, Timings};
    use super::*;

    const T0: u64 = 1_765_000_000_000;

    /// Two people sharing exactly, `m` metres apart.
    fn two(m: f64) -> (FriendMap, FriendMap, Aci, Aci) {
        let (ada, bea) = (Aci("ada".into()), Aci("bea".into()));
        let mut maps = [(bea.clone(), 0.0), (ada.clone(), m)].map(|(to, m)| {
            let mut x = FriendMap::new(MapState::default(), Timings::default());
            x.set_enabled(true, T0);
            x.fix(Fix { lat: 37.77 + m / 111_195.0, lon: -122.45, acc: 5.0, at: T0, ..Default::default() }, T0);
            let out = x.set_share(&to, Share { mode: Some(ShareMode::Precise), ..Default::default() }, T0).unwrap();
            (x, out)
        });
        let outs = [maps[0].1.clone(), maps[1].1.clone()];
        for (i, from) in [(1, &ada), (0, &bea)] {
            for o in &outs[1 - i] {
                if let Out::Send { payload, .. } = o {
                    maps[i].0.take_in(from, 1, payload.clone(), T0, true).unwrap();
                }
            }
        }
        let [(a, _), (b, _)] = maps;
        (a, b, ada, bea)
    }
    fn bumps(out: &[Out]) -> Vec<(u32, bool)> {
        out.iter().filter_map(|o| if let Out::Event(MapEvent::Bump { count, shaken, .. }) = o { Some((*count, *shaken)) } else { None }).collect()
    }
    fn name(a: &Aci) -> String {
        a.0.clone()
    }

    #[test]
    fn shaken_together_is_a_meeting_at_once() {
        let (mut a, mut b, ada, bea) = two(20.0);
        let (said, out) = a.shake(T0 + 1_000, &name).unwrap();
        assert_eq!((said.near.len(), said.bumped.len(), said.line.as_str()), (1, 0, "Now bea: shake too."));
        assert!(matches!(out[0], Out::Send { payload: Payload::Shake, .. }));
        assert!(bumps(&b.take_in(&ada, 1, Payload::Shake, T0 + 1_500, true).unwrap()).is_empty(), "not till she shakes");
        let (said, out) = b.shake(T0 + 3_000, &name).unwrap();
        assert_eq!((said.line.as_str(), bumps(&out)), ("Bumped with ada!", vec![(1, true)]));
        assert_eq!(bumps(&a.take_in(&bea, 1, Payload::Shake, T0 + 3_400, true).unwrap()), [(1, true)], "on both sides");
        // Standing there on doesn't count it again.
        assert!(bumps(&a.tick(T0 + 200_000)).is_empty());
        assert!(a.view(T0 + 200_000, &name).friends[0].together);
        assert!(a.shake(T0 + 2_000, &name).is_err(), "too soon");
    }

    /// Together already: a shake shows on both phones, once each, and isn't
    /// another meeting.
    #[test]
    fn a_shake_shows_when_theyre_together_already() {
        let (mut a, mut b, ada, bea) = two(20.0);
        for m in [&mut a, &mut b] {
            m.tick(T0);
            assert_eq!(bumps(&m.tick(T0 + 120_000)), [(1, false)]);
        }
        let t = T0 + 130_000;
        let take = |m: &mut FriendMap, from: &Aci, t| bumps(&m.take_in(from, 1, Payload::Shake, t, true).unwrap());
        assert!(bumps(&a.shake(t, &name).unwrap().1).is_empty());
        assert!(take(&mut b, &ada, t + 100).is_empty());
        assert_eq!(bumps(&b.shake(t + 1_000, &name).unwrap().1), [(1, true)]);
        assert_eq!(take(&mut a, &bea, t + 1_100), [(1, true)], "the first to shake sees it too");
        // Bea shakes on: nothing more on either, till Ada does.
        assert!(bumps(&b.shake(t + 4_500, &name).unwrap().1).is_empty());
        assert!(take(&mut a, &bea, t + 4_600).is_empty(), "once a shake");
        assert_eq!(bumps(&a.shake(t + 5_000, &name).unwrap().1), [(1, true)]);
        assert_eq!(take(&mut b, &ada, t + 5_100), [(1, true)]);
        for m in [&a, &b] {
            let f = &m.view(t + 6_000, &name).friends[0];
            assert!(f.bumps == 1 && f.together);
        }
        assert_eq!(a.story(None, t + 6_000, &name).items.iter().filter(|i| i.kind == "met").count(), 1);
    }

    #[test]
    fn not_from_afar_or_too_late() {
        let (mut a, mut b, ada, bea) = two(400.0);
        assert_eq!(a.shake(T0, &name).unwrap().0.line, "No friend close enough to bump with.");
        assert!(b.take_in(&ada, 1, Payload::Shake, T0, true).is_err());
        let (mut a, _, _, bea2) = two(20.0);
        a.shake(T0, &name).unwrap();
        assert!(bumps(&a.take_in(&bea2, 1, Payload::Shake, T0 + 9_000, true).unwrap()).is_empty());
        assert_eq!(bea, bea2);
        // Sharing only roughly with them: no.
        a.set_share(&bea, Share { mode: Some(ShareMode::Approximate), ..Default::default() }, T0).unwrap();
        assert!(a.shake(T0 + 60_000, &name).unwrap().0.near.is_empty());
    }
}
