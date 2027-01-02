//! Asks: "share your location with me?" and "want to hang out?", with yes
//! and maybe later. An ask carries no location. The first is rare, only
//! between people who talk (the client judges that), and can be refused for
//! good, which the asker isn't told: they hear "maybe later", as anyone
//! does. A yes to it is a share begun in the editor, so no tap shares a
//! location by itself.

use super::shape::{Answer, AnswerButton, Answered, AskKind, AskView};
use super::urgency::Carry;
use super::wire::Payload;
use super::{FriendMap, MapEvent, Out};
use crate::ids::Aci;
use crate::tr;
use serde::{Deserialize, Serialize};

const HOUR: u64 = 3_600_000;
/// How long one stays open.
const OPEN_LOCATION_MS: u64 = 7 * 24 * HOUR;
const OPEN_HANG_MS: u64 = 3 * HOUR;
/// One friend may be asked again after this.
const AGAIN_LOCATION_MS: u64 = 7 * 24 * HOUR;
const AGAIN_HANG_MS: u64 = OPEN_HANG_MS;
/// Locations asked for in a day, of everyone.
const A_DAY: usize = 5;
/// A little sooner than their app would send one again counts still.
const SLACK_MS: u64 = 60_000;
/// Answered: shown this much longer.
const SHOWN_MS: u64 = HOUR;
const MOST: usize = 50;

fn open_for(kind: AskKind) -> u64 {
    match kind {
        AskKind::Location => OPEN_LOCATION_MS,
        AskKind::Hang => OPEN_HANG_MS,
    }
}

fn again(kind: AskKind) -> u64 {
    match kind {
        AskKind::Location => AGAIN_LOCATION_MS,
        AskKind::Hang => AGAIN_HANG_MS,
    }
}

/// One asked, by us or of us. Kept until it could be asked again.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ask {
    pub who: Aci,
    pub kind: AskKind,
    pub mine: bool,
    pub id: u32,
    pub at: u64,
    /// The answer, and when.
    #[serde(default)]
    pub answer: Option<(Answer, u64)>,
}

impl Ask {
    fn shown(&self, now: u64) -> bool {
        match self.answer {
            Some((_, at)) => now.saturating_sub(at) < SHOWN_MS,
            None => now.saturating_sub(self.at) < open_for(self.kind),
        }
    }
}

/// An ask that came in, as a notification says it.
pub fn notice(kind: AskKind, name: &str) -> (String, String) {
    match kind {
        AskKind::Location => (tr!("{name} asks to see you on the map"), tr!("Nothing is shared unless you choose it").into()),
        AskKind::Hang => (tr!("{name} wants to hang out"), tr!("Around now, if you are", in "under: Ada wants to hang out").into()),
    }
}

pub fn answered_notice(kind: AskKind, yes: bool, name: &str) -> (String, String) {
    let title = match (kind, yes) {
        (AskKind::Hang, true) => tr!("{name} is in", in "a friend's answer: they want to hang out too"),
        (AskKind::Location, true) => tr!("{name} shares with you now", in "where they are, on the friend map"),
        (_, false) => tr!("{name}: maybe later", in "a friend's answer, when asked to hang out or where they are"),
    };
    (title, match kind {
        AskKind::Hang => tr!("You asked to hang out"),
        AskKind::Location => tr!("You asked to see them on the map"),
    }.into())
}

/// The buttons under an ask of theirs.
pub fn answers(kind: AskKind) -> Vec<AnswerButton> {
    let b = |id, label: &str, short| AnswerButton { id, label: label.into(), short };
    let later = b(Answer::Later, tr!("Maybe later", in "a button: answers a friend who asks something"), Some(tr!("Later", in "a small button: answers a friend who asks something with maybe later")));
    match kind {
        AskKind::Location => vec![
            b(Answer::Yes, tr!("Choose what to share…", in "a button: answers a friend who asks where you are"), Some(tr!("Share…", in "a small button: answers a friend who asks where you are"))),
            later,
            b(Answer::Never, tr!("Don't let them ask again", in "a button: answers a friend who asks where you are"), Some(tr!("Never", in "a small button: don't let a friend ask where you are again"))),
        ],
        AskKind::Hang => vec![b(Answer::Yes, tr!("I'm in", in "a button: answers a friend who wants to hang out"), None), later],
    }
}

/// What to say once ours has gone.
pub fn asked(kind: AskKind, name: &str) -> String {
    match kind {
        // They may not have a map to see it on, and we can't tell.
        AskKind::Location => tr!("Asked {name}. They'll see it if they use the friend map."),
        AskKind::Hang => tr!("Asked {name}", in "said once it's gone: whether a friend wants to hang out"),
    }
}

impl FriendMap {
    /// Whether we may ask `who` now; why not, if not. For a location, the
    /// caller has checked that we've a 1:1 chat.
    pub fn may_ask(&self, who: &Aci, kind: AskKind, now: u64) -> Result<(), String> {
        if !self.state.enabled {
            return Err(tr!("Turn the map on first.").into());
        }
        match kind {
            AskKind::Location if self.state.heard.contains_key(who) => return Err(tr!("They share with you already.").into()),
            AskKind::Hang if !self.is_friend(who, now) => return Err(tr!("That's for friends on your map.").into()),
            _ => {}
        }
        let mine = || self.state.asks.iter().filter(|a| a.mine && a.kind == kind);
        if mine().any(|a| &a.who == who && now.saturating_sub(a.at) < again(kind)) {
            return Err(match kind {
                AskKind::Location => tr!("You've asked them lately: once a week is plenty."),
                AskKind::Hang => tr!("You've asked them lately: give it three hours."),
            }
            .into());
        }
        if kind == AskKind::Location && mine().filter(|a| now.saturating_sub(a.at) < 24 * HOUR).count() >= A_DAY {
            return Err(tr!("That's enough asking for today.").into());
        }
        Ok(())
    }

    pub fn ask(&mut self, who: &Aci, kind: AskKind, now: u64) -> Result<Vec<Out>, String> {
        self.may_ask(who, kind, now)?;
        if !self.limiter.allow_act(now, &self.timings.caps) {
            return Err(tr!("Too many updates to your friends just now: try again in a minute.").into());
        }
        self.state.next_id = self.state.next_id.wrapping_add(1);
        let id = self.state.next_id;
        self.state.asks.retain(|a| !(a.mine && &a.who == who && a.kind == kind));
        self.state.asks.push(Ask { who: who.clone(), kind, mine: true, id, at: now, answer: None });
        let mut out = vec![Out::Send { to: who.clone(), payload: Payload::Ask { k: kind, id }, carry: Carry::Urgent }];
        self.changed(&mut out);
        Ok(out)
    }

    /// Ours never went: it doesn't count.
    pub fn ask_failed(&mut self, who: &Aci, kind: AskKind, now: u64) {
        self.state.asks.retain(|a| !(a.mine && &a.who == who && a.kind == kind && a.at == now));
        self.dirty = true;
    }

    /// Our answer never went: it can be given again.
    pub fn answer_failed(&mut self, who: &Aci, kind: AskKind) {
        for a in self.state.asks.iter_mut().filter(|a| !a.mine && &a.who == who && a.kind == kind) {
            a.answer = None;
        }
        self.dirty = true;
    }

    /// Answer theirs. A yes to a location only opens the editor.
    pub fn answer(&mut self, who: &Aci, kind: AskKind, answer: Answer, name: &str, now: u64) -> Result<(Answered, Vec<Out>), String> {
        let mut out = vec![];
        let i = self.state.asks.iter().position(|a| !a.mine && &a.who == who && a.kind == kind && a.answer.is_none() && a.shown(now)).ok_or(tr!("That ask is over."))?;
        if kind == AskKind::Location && answer == Answer::Yes {
            return Ok((Answered { open_share: true, said: None }, out));
        }
        if answer == Answer::Never {
            if kind != AskKind::Location {
                return Err(tr!("That's for asks for your location.").into());
            }
            self.state.refused.insert(who.clone());
        }
        let yes = answer == Answer::Yes;
        let id = self.state.asks[i].id;
        self.state.asks[i].answer = Some((answer, now));
        self.limiter.note(who, now);
        out.push(Out::Send { to: who.clone(), payload: Payload::Answer { k: kind, id, y: yes }, carry: Carry::Urgent });
        self.changed(&mut out);
        let said = match answer {
            Answer::Yes => tr!("Told {name} you're in", in "said once it's gone: you want to hang out too"),
            Answer::Later => tr!("Told {name} maybe later", in "said once it's gone"),
            Answer::Never => tr!("{name} can't ask for your location any more. They were told maybe later."),
        };
        Ok((Answered { open_share: false, said: Some(said) }, out))
    }

    /// Someone refused may ask again.
    pub fn allow_asks(&mut self, who: &Aci) -> Vec<Out> {
        let mut out = vec![];
        if self.state.refused.remove(who) {
            self.changed(&mut out);
        }
        out
    }

    // Not translated: for the log.
    pub(super) fn receive_ask(&mut self, from: &Aci, kind: AskKind, id: u32, now: u64, out: &mut Vec<Out>) -> Result<(), &'static str> {
        if kind == AskKind::Hang && !self.is_friend(from, now) {
            return Err("not from a friend this device knows on the map");
        }
        if kind == AskKind::Location {
            if self.state.refused.contains(from) {
                return Err("refused for good");
            }
            if self.chosen_mode(from, now).is_some() {
                return Err("they have it already");
            }
        }
        let theirs = |a: &&Ask| !a.mine;
        if self.state.asks.iter().filter(theirs).any(|a| &a.who == from && a.kind == kind && now.saturating_sub(a.at) + SLACK_MS < again(kind)) {
            return Err("asked lately");
        }
        self.state.asks.retain(|a| a.mine || &a.who != from || a.kind != kind);
        if self.state.asks.iter().filter(theirs).count() >= MOST {
            return Err("too many open asks");
        }
        self.state.asks.push(Ask { who: from.clone(), kind, mine: false, id, at: now, answer: None });
        if !self.state.muted.contains(from) {
            out.push(Out::Event(MapEvent::Ask { from: from.clone(), kind }));
        }
        self.changed(out);
        Ok(())
    }

    // Not translated: for the log.
    pub(super) fn receive_answer(&mut self, from: &Aci, kind: AskKind, id: u32, yes: bool, now: u64, out: &mut Vec<Out>) -> Result<(), &'static str> {
        let Some(a) = self.state.asks.iter_mut().find(|a| a.mine && &a.who == from && a.kind == kind && a.id == id && a.answer.is_none()) else {
            return Err("to nothing we asked");
        };
        // A yes to a location is their location.
        if kind == AskKind::Location && yes {
            return Err("a location says yes by coming");
        }
        a.answer = Some((if yes { Answer::Yes } else { Answer::Later }, now));
        out.push(Out::Event(MapEvent::Answered { by: from.clone(), kind, yes }));
        self.changed(out);
        Ok(())
    }

    /// Someone began to share with us: if we'd asked, that's the yes.
    pub(super) fn asked_and_came(&mut self, from: &Aci, now: u64, out: &mut Vec<Out>) {
        let ours = |a: &&mut Ask| a.mine && &a.who == from && a.kind == AskKind::Location && a.answer.is_none() && a.shown(now);
        if let Some(a) = self.state.asks.iter_mut().find(ours) {
            a.answer = Some((Answer::Yes, now));
            out.push(Out::Event(MapEvent::Answered { by: from.clone(), kind: AskKind::Location, yes: true }));
        }
    }

    /// We chose to share with someone: if they'd asked, that's the yes.
    pub(super) fn shared_as_asked(&mut self, with: &Aci, now: u64) {
        for a in self.state.asks.iter_mut().filter(|a| !a.mine && &a.who == with && a.kind == AskKind::Location && a.answer.is_none()) {
            a.answer = Some((Answer::Yes, now));
        }
    }

    /// Forget those that count for nothing any more.
    pub(super) fn asks_due(&mut self, now: u64, out: &mut Vec<Out>) {
        let before = self.state.asks.len();
        self.state.asks.retain(|a| now.saturating_sub(a.at) < again(a.kind).max(open_for(a.kind)));
        if self.state.asks.len() != before {
            self.changed(out);
        }
    }

    pub(super) fn ask_views(&self, now: u64, name: &dyn Fn(&Aci) -> String) -> Vec<AskView> {
        let mut v: Vec<AskView> = self
            .state
            .asks
            .iter()
            .filter(|a| a.shown(now))
            .map(|a| {
                let n = name(&a.who);
                let answer = a.answer.map(|(x, _)| x);
                let (title, body) = match (a.mine, answer) {
                    (false, _) => notice(a.kind, &n),
                    (true, Some(x)) => answered_notice(a.kind, x == Answer::Yes, &n),
                    (true, None) => (if a.kind == AskKind::Hang { tr!("You asked {name} to hang out", name = n) } else { tr!("You asked to see {name} on the map", name = n) }, tr!("No answer yet").into()),
                };
                AskView { aci: a.who.clone(), name: n, kind: a.kind, mine: a.mine, at: a.at, title, body, answers: if a.mine || answer.is_some() { vec![] } else { answers(a.kind) }, answer }
            })
            .collect();
        // To answer first, then the newest.
        v.sort_by(|a, b| a.answers.is_empty().cmp(&b.answers.is_empty()).then(b.at.cmp(&a.at)).then(a.aci.cmp(&b.aci)));
        v
    }
}

#[cfg(test)]
mod tests {
    use super::super::{MapState, Share, ShareMode, Timings};
    use super::*;

    const T0: u64 = 1_765_000_000_000;

    fn pair() -> (FriendMap, FriendMap, Aci, Aci) {
        let map = || {
            let mut m = FriendMap::new(MapState::default(), Timings::default());
            m.set_enabled(true, T0);
            m
        };
        (map(), map(), Aci("ada".into()), Aci("bea".into()))
    }
    fn sent(out: &[Out]) -> Vec<Payload> {
        out.iter().filter_map(|o| if let Out::Send { payload, .. } = o { Some(payload.clone()) } else { None }).collect()
    }
    fn events(out: &[Out]) -> Vec<MapEvent> {
        out.iter().filter_map(|o| if let Out::Event(e) = o { Some(e.clone()) } else { None }).filter(|e| *e != MapEvent::Changed).collect()
    }
    fn pass(out: &[Out], to: &mut FriendMap, from: &Aci, now: u64) -> Vec<MapEvent> {
        sent(out).into_iter().flat_map(|p| events(&to.take_in(from, 1, p, now, true).unwrap_or_default())).collect()
    }

    #[test]
    fn a_location_is_asked_for_and_given() {
        let (mut a, mut b, ada, bea) = pair();
        let out = a.ask(&bea, AskKind::Location, T0).unwrap();
        assert_eq!(pass(&out, &mut b, &ada, T0), [MapEvent::Ask { from: ada.clone(), kind: AskKind::Location }]);
        let v = b.view(T0, &|_| "Ada".into()).asks;
        assert_eq!((v[0].title.as_str(), v[0].answers.len()), ("Ada asks to see you on the map", 3));
        // Yes only opens the editor: nothing's sent till something's chosen.
        let (done, out) = b.answer(&ada, AskKind::Location, Answer::Yes, "Ada", T0).unwrap();
        assert!(done.open_share && sent(&out).is_empty() && b.state.shares.is_empty());
        let out = b.set_share(&ada, Share { mode: Some(ShareMode::Ghost), ..Default::default() }, T0).unwrap();
        assert_eq!(pass(&out, &mut a, &bea, T0), [MapEvent::Answered { by: bea.clone(), kind: AskKind::Location, yes: true }]);
        assert!(b.view(T0, &|_| "Ada".into()).asks[0].answers.is_empty());
        assert_eq!(a.view(T0, &|_| "Bea".into()).asks[0].title, "Bea shares with you now");
        assert!(a.ask(&bea, AskKind::Location, T0 + AGAIN_LOCATION_MS).is_err(), "she shares already");
    }

    /// Rarely, whoever's app is asking, and never again if refused: which
    /// sounds like any other "maybe later".
    #[test]
    fn asking_for_a_location_has_limits() {
        let (mut a, mut b, ada, bea) = pair();
        let ask = Payload::Ask { k: AskKind::Location, id: 1 };
        assert!(a.ask(&bea, AskKind::Location, T0).is_ok());
        assert!(a.ask(&bea, AskKind::Location, T0 + 6 * 24 * HOUR).is_err());
        assert!(a.ask(&bea, AskKind::Location, T0 + 7 * 24 * HOUR).is_ok());
        let day = T0 + 30 * 24 * HOUR;
        assert_eq!((0..9).filter(|i| a.ask(&Aci(format!("f{i}")), AskKind::Location, day).is_ok()).count(), A_DAY);

        assert!(b.take_in(&ada, 1, ask.clone(), T0, true).is_ok());
        assert!(b.take_in(&ada, 1, ask.clone(), T0 + HOUR, true).is_err());
        assert!(b.take_in(&ada, 1, ask.clone(), T0, false).is_err(), "a stranger, or blocked");
        let (_, later) = b.answer(&ada, AskKind::Location, Answer::Later, "Ada", T0).unwrap();
        let week = T0 + 8 * 24 * HOUR;
        b.take_in(&ada, 1, ask.clone(), week, true).unwrap();
        let (_, never) = b.answer(&ada, AskKind::Location, Answer::Never, "Ada", week).unwrap();
        assert_eq!(sent(&never), sent(&later), "they can't tell");
        assert!(b.take_in(&ada, 1, ask.clone(), week + 30 * 24 * HOUR, true).is_err());
        assert_eq!(b.view(week, &|_| "Ada".into()).refused.len(), 1);
        b.allow_asks(&ada);
        assert!(b.take_in(&ada, 1, ask, week + 31 * 24 * HOUR, true).is_ok());
    }

    #[test]
    fn hanging_out() {
        let (mut a, mut b, ada, bea) = pair();
        assert!(a.ask(&bea, AskKind::Hang, T0).is_err(), "not on the map");
        let ghost = Share { mode: Some(ShareMode::Ghost), ..Default::default() };
        pass(&a.set_share(&bea, ghost, T0).unwrap(), &mut b, &ada, T0);
        let out = a.ask(&bea, AskKind::Hang, T0).unwrap();
        assert_eq!([T0 + 5, T0 + 90_000].map(|t| a.view(t, &|_| "Bea".into()).asks[0].at), [T0; 2], "when it was asked, however often it's read");
        // Muted: it's there to answer, without a notice.
        b.mute(&ada, true);
        assert!(pass(&out, &mut b, &ada, T0).is_empty());
        let (done, out) = b.answer(&ada, AskKind::Hang, Answer::Yes, "Ada", T0 + 1).unwrap();
        assert_eq!(done.said.unwrap(), "Told Ada you're in");
        assert_eq!(pass(&out, &mut a, &bea, T0 + 1), [MapEvent::Answered { by: bea.clone(), kind: AskKind::Hang, yes: true }]);
        assert!(pass(&out, &mut a, &bea, T0 + 2).is_empty(), "once");
        assert!(b.answer(&ada, AskKind::Hang, Answer::Later, "Ada", T0 + 2).is_err(), "answered");
        assert!(a.ask(&bea, AskKind::Hang, T0 + 60_000).is_err());
        assert!(a.ask(&bea, AskKind::Hang, T0 + 3 * HOUR).is_ok());
        a.ask_failed(&bea, AskKind::Hang, T0 + 3 * HOUR);
        assert!(a.ask(&bea, AskKind::Hang, T0 + 3 * HOUR + 1).is_ok(), "one that never went doesn't count");
        a.tick(T0 + 7 * HOUR);
        assert!(a.state.asks.is_empty());
    }
}
