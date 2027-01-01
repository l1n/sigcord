//! "How Ada sees you": our own pin, status and story exactly as one friend
//! gets them. The pin is worked out from what would be sent, and the rest from
//! what went to them, so it can't flatter. (Only what their own map adds isn't
//! known here: their names for places.)

use super::life::{Life, Point};
use super::shape::SeenAs;
use super::status::{self, Reader, Said};
use super::story;
use super::wire::{Payload, WireMode};
use super::{gates, FriendMap, Heard, Person, Share, ShareMode};
use crate::ids::Aci;
use std::borrow::Cow;

impl FriendMap {
    /// `preview`: as it would be with that choice, rather than the one in
    /// force, and those rules for them. Only looks: nothing is kept, sent, or looked up. `me` is
    /// who we are, by name.
    pub fn seen_as(&self, friend: &Aci, name: String, me: (Aci, String), preview: Option<(&Share, Option<gates::PersonRules>)>, now: u64) -> SeenAs {
        let rules = self.rules_with(friend, preview.and_then(|p| p.1));
        let (mode, share) = match preview.map(|p| p.0) {
            // A trip we're on with them shows where we are, whatever else.
            Some(s) if self.trip_to(friend) => (Some(ShareMode::Precise), s.clone()),
            Some(s) => (s.mode.filter(|_| s.until.is_none_or(|u| now < u)), s.clone()),
            None => (self.chosen_mode(friend, now), self.state.shares.get(friend).cloned().unwrap_or_default()),
        };
        let trip = self.state.trip.as_ref().filter(|t| t.to.contains(friend));
        let payload = mode.filter(|_| self.state.enabled).and_then(|m| self.payload_by(&rules, friend, m, &share, now, false, trip));
        let held = mode.map_or(gates::Held::No, |m| self.held_by(&rules, friend, m, &share, now).0);
        // By a rule nothing goes out, or a rough one only when its turn
        // comes: till then they've what went last.
        let had = self.state.gates.had.get(friend).filter(|_| self.state.told.contains(friend));
        let precise_still = had.is_some_and(|(_, l)| l.m == WireMode::Precise);
        // Nothing at all where the choice would take it back (gates.rs).
        let lesser = (precise_still && mode != Some(ShareMode::Precise)) || (preview.is_some() && (self.held_now(friend, now) != Some(gates::Held::Quiet) || self.has_kept(&rules, friend)));
        let old = match held {
            gates::Held::Quiet => true,
            gates::Held::Rough(_) => preview.is_none() && precise_still && self.sent.get(friend).is_some_and(|s| s.mode == ShareMode::Precise),
            gates::Held::No => false,
        };
        let heard = match payload {
            _ if old => had.filter(|_| !lesser).map(|(at, l)| Heard { ghost: false, battery: l.bt, loc: Some(l.clone()), device: 0, received: *at, sent: *at }),
            Some(Payload::Loc(l)) => Some(Heard { ghost: false, battery: l.bt, loc: Some(l), device: 0, received: now, sent: now }),
            Some(Payload::Ghost) => Some(Heard { ghost: true, battery: None, loc: None, device: 0, received: now, sent: now }),
            _ => None,
        };
        // They measure from where they are, if we know it.
        let from = self.state.heard.get(friend).and_then(|h| h.loc.as_ref()).map(|l| (l.la, l.lo));
        // Precise already: the day they have, and this. Else it begins now.
        let had = self.state.given.get(friend).filter(|_| self.chosen_mode(friend, now) == Some(ShareMode::Precise));
        let precise = heard.as_ref().and_then(|h| h.loc.as_ref()).and_then(|l| Point::of(l, now));
        let life = precise.map(|p| {
            let mut l: Cow<Life> = had.map_or_else(|| Cow::Owned(Life::default()), Cow::Borrowed);
            if !old {
                l.to_mut().feed(p);
            }
            l
        });
        let their_name = |_: &Aci| name.clone();
        let reader = Reader { now, places: &[], homes: vec![], name: &their_name, named: Some(&name) };
        // As it reaches them, the rules applied.
        let seen_mode = match heard.as_ref().and_then(|h| h.loc.as_ref()).map(|l| l.m) {
            Some(WireMode::Precise) => "precise",
            Some(WireMode::Approximate) => "approximate",
            Some(WireMode::Frozen) => "frozen",
            None if held == gates::Held::Quiet => "off",
            None => mode.map_or("off", |m| m.as_str()),
        };
        let whose = story::Whose { who: Some(&me.0), name: me.1.clone(), mode: seen_mode, seen: now };
        let mut story = story::view(life.as_deref(), &whose, &reader);
        // Whom we met is them, not whoever holds this phone.
        for i in story.items.iter_mut().filter(|i| i.with_us) {
            i.with_us = false;
            i.with = vec![Person { aci: friend.clone(), name: name.clone() }];
        }
        let badge = story::badge(life.as_deref(), &whose, &reader);
        let pin = heard.map(|h| {
            let trip = h.loc.as_ref().and_then(|l| l.tr.as_ref());
            let status = status::of(Some(&me.0), life.as_deref(), &Said { mode: whose.mode, received: h.received, trip }, &reader, if old { self.timings.quiet_ms } else { u64::MAX });
            let mut v = self.friend_view(&me.0, &h, from, me.1.clone(), now);
            v.status = Some(status);
            v.story = badge;
            v.bumps = self.state.bumps.get(friend).copied().unwrap_or(0);
            v.together = self.together.contains(friend);
            v.facts = super::words::facts_for(&name, &v, now);
            v.play = Default::default();
            v
        });
        let rule = mode.and_then(|m| self.rule_line(&rules, friend, m, &share, now));
        let mode = if matches!(held, gates::Held::Rough(_)) && mode == Some(ShareMode::Precise) { Some(ShareMode::Approximate) } else { mode };
        let line = match mode {
            _ if old => match &pin {
                Some(p) => format!("{name} sees where you were {}, and nothing newer.", super::words::ago(p.at, now)),
                None => format!("{name} doesn't see you on their map."),
            },
            _ if pin.is_none() && mode.is_some() => format!("{name} will see you once this device knows where it is."),
            Some(ShareMode::Precise) => format!("{name} sees exactly where you are."),
            Some(ShareMode::Approximate) => format!("{name} sees about where you are, to a few kilometres."),
            Some(ShareMode::Frozen) => format!("{name} sees you at one spot, wherever you are."),
            Some(ShareMode::Ghost) => format!("{name} sees that you're on the map, but not where."),
            None => format!("{name} doesn't see you on their map."),
        };
        SeenAs { aci: friend.clone(), title: format!("How {name} sees you"), line, name, pin, story, rule }
    }
}
