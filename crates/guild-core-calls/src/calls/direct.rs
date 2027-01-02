//! A 1:1 call, as every app holds it: one we're placing, one ringing us,
//! how it's going, our mute, what the other side sends, and why it ended,
//! said for a moment. It's part of [`GroupCallState`](super::GroupCallState),
//! the calls we're in, which hands it the engine's 1:1 events and the
//! user's presses, so what a 1:1 ring does during a group call (and a
//! group's ring during a 1:1 call) is decided in one place (see
//! docs/design/calls.md, One call state).

use serde::{Deserialize, Serialize};

use super::words::{self, ALREADY_IN_CALL};
use super::{CallAction, CallEvent, CallPhase, MuteState};
use crate::ids::Aci;
use crate::tr;

/// How long why a call ended stays up: a moment for an ordinary end,
/// longer for bad news (missed, no answer, busy, failed), so it's read.
pub const ENDED_FOR_MS: u64 = 2_000;
pub const BAD_ENDED_FOR_MS: u64 = 5_000;
/// How long a 1:1 call rings us at most. RingRTC lets an unanswered call
/// go after a minute and says so; this is in case its word never comes
/// (a phone once lost it, and the call rang on for hours).
pub const DIRECT_RING_FOR_MS: u64 = 65_000;

/// Where a 1:1 call is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DirectPhase {
    /// We asked to call; the engine hasn't named the call yet (it's
    /// fetching keys and relays).
    Starting,
    /// They're calling us: Accept or Decline.
    Incoming,
    /// We're calling them.
    Outgoing,
    /// Their phone rings.
    Ringing,
    Connecting,
    Connected,
}

impl DirectPhase {
    pub fn name(&self) -> &'static str {
        match self {
            DirectPhase::Starting => "starting",
            DirectPhase::Incoming => "incoming",
            DirectPhase::Outgoing => "outgoing",
            DirectPhase::Ringing => "ringing",
            DirectPhase::Connecting => "connecting",
            DirectPhase::Connected => "connected",
        }
    }
}

/// Call ids as strings in JSON: they're 64-bit, more than JSON's numbers
/// carry everywhere (the bridge sends them so too).
pub(super) mod id_text {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(id: &u64, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&id.to_string())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Id {
            Text(String),
            Number(u64),
        }
        match Id::deserialize(d)? {
            Id::Text(t) => t.parse().map_err(serde::de::Error::custom),
            Id::Number(n) => Ok(n),
        }
    }
}

/// The 1:1 call on now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirectLive {
    pub peer: Aci,
    /// The engine's id for it (0 while it's starting).
    #[serde(with = "id_text")]
    pub call: u64,
    /// They called us.
    pub incoming: bool,
    #[serde(default)]
    pub video: bool,
    pub phase: DirectPhase,
    /// We answered it (it may still be connecting).
    #[serde(default)]
    pub accepted: bool,
    /// When it connected (ms): the timer counts from here.
    #[serde(default)]
    pub connected_at: Option<u64>,
    /// Our microphone, and whether we've deafened.
    #[serde(default)]
    pub mute: MuteState,
    /// Theirs is off.
    #[serde(default)]
    pub remote_muted: bool,
    /// They send video; it's their screen.
    #[serde(default)]
    pub remote_video: bool,
    #[serde(default)]
    pub remote_screen: bool,
    /// It rang out loud (not on Do Not Disturb), so the ringtone's going.
    #[serde(default)]
    pub loud: bool,
    /// When it began (ms): it rang us, or we placed it.
    #[serde(default)]
    pub since: u64,
}

impl DirectLive {
    /// Ringing us, not answered yet: the card with Accept and Decline.
    pub fn ringing_us(&self) -> bool {
        self.incoming && !self.accepted && self.phase == DirectPhase::Incoming
    }

    /// Placed or answered: it has our microphone, Mute and Deafen.
    pub fn ours(&self) -> bool {
        !self.incoming || self.accepted
    }

    /// How it's going, in words (`words::direct_status`).
    pub fn status(&self, now: u64) -> String {
        words::direct_status(self.phase.name(), self.video, self.connected_at.map_or(0, |at| now.saturating_sub(at)))
    }
}

/// A 1:1 call just over, and why: shown for a moment
/// ([`ENDED_FOR_MS`]). Kept only when there's something to say.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirectEnded {
    pub peer: Aci,
    /// "ended" or "rejected", with the engine's reason: the words are
    /// `words::end_words_named`'s, with the other person's name.
    pub phase: String,
    pub reason: String,
    pub incoming: bool,
    pub answered: bool,
    /// Bad news (drawn as a warning, and up for longer).
    pub bad: bool,
    pub at: u64,
}

impl DirectEnded {
    /// Its words, with the other person's name.
    pub fn words(&self, name: &str) -> words::EndWords {
        words::end_words_named(&self.phase, &self.reason, self.incoming, self.answered, name).unwrap_or_else(|| words::EndWords { text: words::CALL_ENDED.text().into(), bad: self.bad })
    }
}

/// The 1:1 call: on now, or just over.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirectCall {
    #[serde(default)]
    pub live: Option<DirectLive>,
    #[serde(default)]
    pub ended: Option<DirectEnded>,
}

impl DirectCall {
    /// Nothing on and nothing to say (left out of the state's JSON).
    pub fn idle(&self) -> bool {
        self.live.is_none() && self.ended.is_none()
    }

    /// A 1:1 call has the microphone: placed or answered.
    pub fn holds_mic(&self) -> bool {
        self.live.as_ref().is_some_and(DirectLive::ours)
    }

    /// Ringing us out loud: the ringtone's for it.
    pub fn ringing_loud(&self) -> bool {
        self.live.as_ref().is_some_and(|l| l.ringing_us() && l.loud)
    }

    /// Call `peer`. Not while another call has us (`busy`).
    pub fn place(&mut self, peer: Aci, busy: bool, now: u64, out: &mut Vec<CallAction>) {
        if self.live.is_some() || busy {
            out.push(CallAction::Note { text: ALREADY_IN_CALL.text().into() });
            return;
        }
        self.ended = None;
        self.live = Some(DirectLive {
            peer: peer.clone(),
            call: 0,
            incoming: false,
            video: false,
            phase: DirectPhase::Starting,
            accepted: false,
            connected_at: None,
            mute: MuteState::default(),
            remote_muted: false,
            remote_video: false,
            remote_screen: false,
            loud: false,
            since: now,
        });
        out.push(CallAction::Place { peer });
    }

    /// Placing the call failed before the engine had it: why, on the card.
    pub(super) fn place_failed(&mut self, peer: &Aci, why: &str, now: u64, out: &mut Vec<CallAction>) {
        let Some(l) = self.live.take_if(|l| l.peer == *peer && !l.incoming && l.phase == DirectPhase::Starting) else { return };
        self.end(l, CallPhase::Ended(tr!("Couldn't call: {why}")), now, out);
    }

    pub fn accept(&mut self, out: &mut Vec<CallAction>) {
        let Some(l) = self.live.as_mut().filter(|l| l.ringing_us()) else { return };
        l.accepted = true;
        l.loud = false;
        l.phase = DirectPhase::Connecting;
        out.push(CallAction::Accept { call: l.call });
    }

    /// Answering failed (the app couldn't: no microphone): hung up, and why.
    pub(super) fn accept_failed(&mut self, why: &str, now: u64, out: &mut Vec<CallAction>) {
        let Some(l) = self.live.take_if(|l| l.incoming && l.accepted && l.connected_at.is_none()) else { return };
        out.push(CallAction::Hangup);
        self.end(l, CallPhase::Ended(why.to_string()), now, out);
    }

    /// Hang up, or decline a call ringing us. One still starting is let go
    /// at once (the engine never had it; if it comes, it's hung up), and so
    /// is one declined: its ring stops now, whether or not the engine's
    /// word that it ended ever comes.
    pub fn hangup(&mut self, now: u64, out: &mut Vec<CallAction>) {
        let Some(l) = &self.live else { return };
        if l.phase == DirectPhase::Starting {
            self.live = None;
        }
        out.push(CallAction::Hangup);
        if let Some(l) = self.live.take_if(|l| l.ringing_us()) {
            self.end(l, CallPhase::Ended("LocalHangup".into()), now, out);
        }
    }

    /// We're in a group call already, by the engine's word: a call ringing
    /// us is turned away busy. Not `hangup`, which on the phones would
    /// leave the group call.
    pub(super) fn give_way(&mut self, now: u64, out: &mut Vec<CallAction>) {
        let Some(l) = self.live.take_if(|l| l.ringing_us()) else { return };
        out.push(CallAction::Busy { peer: l.peer.clone(), call: l.call });
        self.end(l, CallPhase::Ended("LocalHangup".into()), now, out);
    }

    /// Mute or Deafen, on a call that's ours (placed or answered).
    pub(super) fn change_mute(&mut self, f: impl FnOnce(&mut MuteState), out: &mut Vec<CallAction>) {
        let Some(l) = self.live.as_mut().filter(|l| l.ours()) else { return };
        let before = l.mute;
        f(&mut l.mute);
        let (mic, ears) = before.changes(&l.mute);
        if let Some(muted) = mic {
            out.push(CallAction::SetMuted { muted });
        }
        if let Some(deafened) = ears {
            out.push(CallAction::SetDeafened { deafened });
        }
    }

    /// Each second: why it ended goes, after a while; a call that has
    /// rung us too long with no word from the engine is missed.
    pub fn tick(&mut self, now: u64, out: &mut Vec<CallAction>) {
        if self.ended.as_ref().is_some_and(|e| now.saturating_sub(e.at) >= if e.bad { BAD_ENDED_FOR_MS } else { ENDED_FOR_MS }) {
            self.ended = None;
        }
        // RingRTC has let it go by now: nothing to tell it (a hangup could
        // end some other call of the engine's).
        if let Some(l) = self.live.take_if(|l| l.ringing_us() && now.saturating_sub(l.since) >= DIRECT_RING_FOR_MS) {
            self.end(l, CallPhase::Ended(words::TIMEOUT.into()), now, out);
        }
    }

    /// The call ringing us, until when it rings at the most (ms).
    pub fn ringing_until(&self) -> Option<u64> {
        self.live.as_ref().filter(|l| l.ringing_us()).map(|l| l.since.saturating_add(DIRECT_RING_FOR_MS))
    }

    /// The engine's word on a 1:1 call. `busy`: a group call has us;
    /// `blocked`: whom we've blocked; `dnd`: Do Not Disturb.
    pub(super) fn on_event(&mut self, event: &CallEvent, busy: bool, blocked: &[Aci], dnd: bool, now: u64, out: &mut Vec<CallAction>) {
        match event {
            CallEvent::Phase { peer, call, phase } => self.on_phase(peer, *call, phase, busy, blocked, dnd, now, out),
            CallEvent::RemoteAudio { peer, on } => {
                if let Some(l) = self.live.as_mut().filter(|l| l.peer == *peer) {
                    l.remote_muted = !on;
                }
            }
            CallEvent::RemoteVideo { peer, on } => {
                if let Some(l) = self.live.as_mut().filter(|l| l.peer == *peer) {
                    l.remote_video = *on;
                    // Their video off: no screen either.
                    l.remote_screen &= *on;
                }
            }
            CallEvent::RemoteSharingScreen { peer, on } => {
                if let Some(l) = self.live.as_mut().filter(|l| l.peer == *peer) {
                    l.remote_screen = *on;
                }
            }
            _ => {}
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn on_phase(&mut self, peer: &Aci, call: u64, phase: &CallPhase, busy: bool, blocked: &[Aci], dnd: bool, now: u64, out: &mut Vec<CallAction>) {
        // Ours: by its id, or the peer's when the engine had none to give.
        let ours = self.live.as_ref().is_some_and(|l| (l.call != 0 && l.call == call) || (call == 0 && l.peer == *peer && phase.is_over()));
        match phase {
            CallPhase::Incoming { video } => {
                if let Some(l) = self.live.as_mut().filter(|l| l.call == call && l.incoming) {
                    l.video = *video;
                    return;
                }
                // Core drops their call signals; in case one gets through.
                if blocked.contains(peer) {
                    return;
                }
                // One call at a time, as Signal's apps: whoever calls while
                // we're in one hears we're busy (RingRTC does so itself for
                // a second 1:1 call), and it never rings here.
                if self.live.is_some() || busy {
                    out.push(CallAction::Busy { peer: peer.clone(), call });
                    return;
                }
                self.ended = None;
                self.live = Some(DirectLive {
                    peer: peer.clone(),
                    call,
                    incoming: true,
                    video: *video,
                    phase: DirectPhase::Incoming,
                    accepted: false,
                    connected_at: None,
                    mute: MuteState::default(),
                    remote_muted: false,
                    remote_video: false,
                    remote_screen: false,
                    // Do Not Disturb: the card, silently.
                    loud: !dnd,
                    since: now,
                });
                if !dnd {
                    out.push(CallAction::IncomingCall { peer: peer.clone(), video: *video });
                }
            }
            CallPhase::Outgoing { video } => match self.live.as_mut() {
                Some(l) if !l.incoming && l.peer == *peer && (l.phase == DirectPhase::Starting || l.call == call) => {
                    l.call = call;
                    l.video = *video;
                    if l.phase == DirectPhase::Starting {
                        l.phase = DirectPhase::Outgoing;
                    }
                }
                // Hung up while it was starting: now the engine has it, so
                // it's let go.
                None => out.push(CallAction::Hangup),
                _ => {}
            },
            // An offer turned away (too old, busy, both calling at once)
            // never began, so it never ends the call we have, even one
            // naming it: an old copy of that call's own offer, turned away
            // as expired, leaves the call ringing in the engine. Only a call
            // the engine couldn't place ends so, and it has no id yet (see
            // docs/design/calls.md, Offers turned away).
            CallPhase::Rejected(_) if call != 0 => {}
            _ if !ours => {}
            // For a call to us, "ringing" is our own phone ringing: still
            // incoming.
            CallPhase::Ringing => {
                if let Some(l) = self.live.as_mut().filter(|l| !l.incoming && l.phase == DirectPhase::Outgoing) {
                    l.phase = DirectPhase::Ringing;
                }
            }
            CallPhase::Connecting => {
                if let Some(l) = self.live.as_mut().filter(|l| l.ours()) {
                    l.phase = DirectPhase::Connecting;
                }
            }
            CallPhase::Connected => {
                if let Some(l) = self.live.as_mut() {
                    l.phase = DirectPhase::Connected;
                    l.accepted |= l.incoming;
                    l.loud = false;
                    l.connected_at.get_or_insert(now);
                }
            }
            CallPhase::Ended(_) | CallPhase::Rejected(_) => {
                if let Some(l) = self.live.take() {
                    self.end(l, phase.clone(), now, out);
                }
            }
            CallPhase::Concluded => {}
        }
    }

    /// Over: our video goes off, and why it ended shows, if there's
    /// something to say (`words::end_words`).
    fn end(&mut self, l: DirectLive, phase: CallPhase, now: u64, out: &mut Vec<CallAction>) {
        let answered = l.connected_at.is_some();
        let (name, reason) = match &phase {
            CallPhase::Rejected(r) => ("rejected", r.clone()),
            CallPhase::Ended(r) => ("ended", r.clone()),
            _ => ("ended", String::new()),
        };
        self.ended = words::end_words(&phase, l.incoming, answered, "").map(|w| DirectEnded {
            peer: l.peer.clone(),
            phase: name.into(),
            reason,
            incoming: l.incoming,
            answered,
            bad: w.bad,
            at: now,
        });
        out.push(CallAction::DirectOver { peer: l.peer });
    }
}

#[cfg(test)]
mod tests {
    use super::super::session::{Around, CallInput, Card, GroupCallState, HANG_UP_FIRST};
    use super::super::{CallEvent, CallPhase, GroupCallPhase, RingUpdate};
    use super::*;
    use crate::ids::GroupId;

    fn aci(s: &str) -> Aci {
        Aci(s.into())
    }
    fn none() -> Around {
        Around::default()
    }
    fn phase(s: &mut GroupCallState, peer: &str, call: u64, p: CallPhase, now: u64) -> Vec<CallAction> {
        s.on_event(&CallEvent::Phase { peer: aci(peer), call, phase: p }, &none(), now)
    }
    fn live(s: &GroupCallState) -> &DirectLive {
        s.direct.live.as_ref().unwrap()
    }

    #[test]
    fn a_call_we_place_rings_connects_and_ends() {
        let mut s = GroupCallState::new(aci("me"));
        assert_eq!(s.on_input(CallInput::Place { peer: aci("ada") }, &none(), 0), vec![CallAction::Place { peer: aci("ada") }]);
        assert_eq!(live(&s).status(0), "Calling…");
        assert!(s.busy() && s.card().is_none());
        assert!(phase(&mut s, "ada", 7, CallPhase::Outgoing { video: false }, 10).is_empty());
        assert_eq!((live(&s).call, live(&s).phase), (7, DirectPhase::Outgoing));
        phase(&mut s, "ada", 7, CallPhase::Ringing, 600);
        assert_eq!(live(&s).status(600), "Ringing…");
        phase(&mut s, "ada", 7, CallPhase::Connected, 3_000);
        assert_eq!(live(&s).status(65_000), "Connected · 1:02");
        // Mute and Deafen are the 1:1 call's now.
        assert_eq!(s.on_input(CallInput::ToggleMute, &none(), 4_000), vec![CallAction::SetMuted { muted: true }]);
        assert_eq!(s.on_input(CallInput::ToggleDeafen, &none(), 4_000), vec![CallAction::SetDeafened { deafened: true }]);
        assert_eq!(s.on_input(CallInput::ToggleMute, &none(), 4_000), vec![CallAction::SetMuted { muted: false }, CallAction::SetDeafened { deafened: false }]);
        assert_eq!(s.on_input(CallInput::Hangup, &none(), 5_000), vec![CallAction::Hangup]);
        let out = phase(&mut s, "ada", 7, CallPhase::Ended("LocalHangup".into()), 5_100);
        assert_eq!(out, vec![CallAction::DirectOver { peer: aci("ada") }]);
        let e = s.direct.ended.clone().unwrap();
        assert_eq!(e.words("Ada").text, "Call ended");
        assert!(!e.bad && !s.busy() && s.wants_tick());
        // Its words go after a moment.
        s.on_input(CallInput::Tick, &none(), 5_100 + ENDED_FOR_MS - 1);
        assert!(s.direct.ended.is_some());
        s.on_input(CallInput::Tick, &none(), 5_100 + ENDED_FOR_MS);
        assert!(s.direct.idle() && !s.wants_tick());
        // Concluded after it: nothing.
        assert!(phase(&mut s, "ada", 7, CallPhase::Concluded, 5_200).is_empty());
    }

    #[test]
    fn bad_news_stays_longer() {
        let mut s = GroupCallState::new(aci("me"));
        s.on_input(CallInput::Place { peer: aci("ada") }, &none(), 0);
        phase(&mut s, "ada", 7, CallPhase::Outgoing { video: false }, 10);
        phase(&mut s, "ada", 7, CallPhase::Ended("RemoteBusy".into()), 100);
        assert_eq!(s.direct.ended.as_ref().unwrap().words("Ada").text, "Ada is on another call");
        s.on_input(CallInput::Tick, &none(), 100 + ENDED_FOR_MS);
        assert!(s.direct.ended.is_some());
        s.on_input(CallInput::Tick, &none(), 100 + BAD_ENDED_FOR_MS);
        assert!(s.direct.ended.is_none());
    }

    #[test]
    fn placing_fails_or_is_cancelled() {
        let mut s = GroupCallState::new(aci("me"));
        s.on_input(CallInput::Place { peer: aci("ada") }, &none(), 0);
        assert!(s.on_input(CallInput::PlaceFailed { peer: aci("ada"), why: "no keys for them".into() }, &none(), 5).contains(&CallAction::DirectOver { peer: aci("ada") }));
        let w = s.direct.ended.as_ref().unwrap().words("Ada");
        assert_eq!((w.text.as_str(), w.bad), ("Couldn't call: no keys for them", true));
        // Hung up while still starting: gone at once, and when the engine
        // names the call after all, it's hung up.
        s.on_input(CallInput::Place { peer: aci("ada") }, &none(), 10);
        assert_eq!(s.on_input(CallInput::Hangup, &none(), 11), vec![CallAction::Hangup]);
        assert!(s.direct.live.is_none() && !s.busy());
        assert_eq!(phase(&mut s, "ada", 9, CallPhase::Outgoing { video: false }, 12), vec![CallAction::Hangup]);
    }

    #[test]
    fn one_call_at_a_time() {
        let mut s = GroupCallState::new(aci("me"));
        s.on_input(CallInput::Place { peer: aci("ada") }, &none(), 0);
        assert_eq!(s.on_input(CallInput::Place { peer: aci("bo") }, &none(), 1), vec![CallAction::Note { text: words::ALREADY_IN_CALL.text().into() }]);
        // In a group call.
        let mut g = GroupCallState::new(aci("me"));
        g.on_input(CallInput::Join { group: GroupId([1; 32]), stage: None, ring: false }, &none(), 0);
        assert_eq!(g.on_input(CallInput::Place { peer: aci("ada") }, &none(), 1), vec![CallAction::Note { text: words::ALREADY_IN_CALL.text().into() }]);
        assert!(g.direct.idle());
        // And a group call while a 1:1 call has us.
        assert_eq!(s.on_input(CallInput::Join { group: GroupId([1; 32]), stage: None, ring: false }, &none(), 2), vec![CallAction::Note { text: HANG_UP_FIRST.text().into() }]);
        assert!(s.on_input(CallInput::Joining { group: GroupId([1; 32]) }, &none(), 2).is_empty() && !s.in_call());
    }

    #[test]
    fn a_call_links_call_as_a_groups() {
        let g = GroupId([1; 32]);
        let note = |t: &str| vec![CallAction::Note { text: t.into() }];
        // Only ringing us: declined, before the room is known or once it is.
        for joining in [CallInput::JoinLink, CallInput::Joining { group: g }] {
            let mut s = GroupCallState::new(aci("me"));
            phase(&mut s, "ada", 5, CallPhase::Incoming { video: false }, 0);
            let out = s.on_input(joining, &none(), 10);
            assert_eq!(out, vec![CallAction::Hangup, CallAction::DirectOver { peer: aci("ada") }, CallAction::StopRinging]);
            assert!(s.direct.live.is_none());
        }
        // Or by the engine's word that we're in it, however that came first.
        let mut s = GroupCallState::new(aci("me"));
        phase(&mut s, "ada", 5, CallPhase::Incoming { video: false }, 0);
        let out = s.on_event(&CallEvent::Group { group: g, phase: GroupCallPhase::Connecting }, &none(), 10);
        assert_eq!(out, vec![CallAction::Busy { peer: aci("ada"), call: 5 }, CallAction::DirectOver { peer: aci("ada") }, CallAction::StopRinging]);
        assert!(s.in_group(&g) && s.direct.live.is_none());
        assert_eq!(s.on_input(CallInput::JoinLink, &none(), 20), note(super::super::session::LEAVE_FIRST.text()));
        // Ours: it stays.
        let mut s = GroupCallState::new(aci("me"));
        s.on_input(CallInput::Place { peer: aci("ada") }, &none(), 0);
        assert_eq!(s.on_input(CallInput::JoinLink, &none(), 10), note(HANG_UP_FIRST.text()));
        assert!(s.direct.holds_mic());
    }

    #[test]
    fn a_call_rings_us_and_we_answer() {
        let mut s = GroupCallState::new(aci("me"));
        let out = phase(&mut s, "ada", 5, CallPhase::Incoming { video: true }, 100);
        assert_eq!(out, vec![CallAction::IncomingCall { peer: aci("ada"), video: true }]);
        assert!(s.alerting && s.direct.ringing_loud());
        assert_eq!((s.card(), s.notice()), (Some(Card::Incoming), Some(Card::Incoming)));
        assert_eq!(live(&s).status(100), "Incoming video call · you'll answer with voice");
        // Our own phone ringing: still incoming. No Mute before answering.
        assert!(phase(&mut s, "ada", 5, CallPhase::Ringing, 110).is_empty());
        assert_eq!(live(&s).phase, DirectPhase::Incoming);
        assert!(s.on_input(CallInput::ToggleMute, &none(), 120).is_empty());
        assert!(!s.busy(), "ringing doesn't have us yet");
        assert_eq!(s.on_input(CallInput::Accept, &none(), 200), vec![CallAction::Accept { call: 5 }, CallAction::StopRinging]);
        assert!(!s.alerting && s.busy() && s.card().is_none());
        assert_eq!(live(&s).status(200), "Connecting…");
        phase(&mut s, "ada", 5, CallPhase::Connected, 300);
        assert_eq!(live(&s).connected_at, Some(300));
        assert_eq!(s.on_input(CallInput::ToggleMute, &none(), 400), vec![CallAction::SetMuted { muted: true }]);
    }

    #[test]
    fn declined_or_missed() {
        let mut s = GroupCallState::new(aci("me"));
        phase(&mut s, "ada", 5, CallPhase::Incoming { video: false }, 100);
        // Declined: the card just goes, and so does the ringtone, at once
        // (not when the engine says: its word may never come).
        let out = s.on_input(CallInput::Hangup, &none(), 200);
        assert_eq!(out, vec![CallAction::Hangup, CallAction::DirectOver { peer: aci("ada") }, CallAction::StopRinging]);
        assert!(s.direct.idle() && !s.alerting && s.notice().is_none());
        // The engine's word, when it comes, changes nothing.
        assert!(phase(&mut s, "ada", 5, CallPhase::Ended("LocalHangup".into()), 210).is_empty());
        // They gave up: missed.
        phase(&mut s, "bo", 6, CallPhase::Incoming { video: false }, 300);
        phase(&mut s, "bo", 6, CallPhase::Ended("RemoteHangup".into()), 400);
        assert_eq!(s.direct.ended.as_ref().unwrap().words("Bo").text, "Missed call");
        // Another of our devices took it: quietly.
        phase(&mut s, "cy", 7, CallPhase::Incoming { video: false }, 500);
        phase(&mut s, "cy", 7, CallPhase::Ended("RemoteHangupAccepted".into()), 600);
        assert!(s.direct.idle());
    }

    /// The engine's word that a call ended never came (the phone once
    /// dropped it): the ring runs out on its own, as missed, and asks the
    /// engine for nothing (a hangup could end another call of its).
    #[test]
    fn a_ring_the_engine_never_ends_runs_out() {
        let mut s = GroupCallState::new(aci("me"));
        phase(&mut s, "ada", 5, CallPhase::Incoming { video: false }, 100);
        assert!(s.wants_tick(), "the clock runs while it rings");
        assert!(s.on_input(CallInput::Tick, &none(), 100 + DIRECT_RING_FOR_MS - 1).is_empty());
        assert_eq!(s.direct.ringing_until(), Some(100 + DIRECT_RING_FOR_MS));
        let out = s.on_input(CallInput::Tick, &none(), 100 + DIRECT_RING_FOR_MS);
        assert_eq!(out, vec![CallAction::DirectOver { peer: aci("ada") }, CallAction::StopRinging]);
        assert!(s.direct.live.is_none() && s.card().is_none() && s.notice().is_none() && !s.alerting);
        assert_eq!(s.direct.ended.as_ref().unwrap().words("Ada").text, "Missed call");
        // A call we answered, or placed, isn't limited.
        let mut t = GroupCallState::new(aci("me"));
        phase(&mut t, "ada", 6, CallPhase::Incoming { video: false }, 0);
        t.on_input(CallInput::Accept, &none(), 1);
        assert!(t.on_input(CallInput::Tick, &none(), 10 * DIRECT_RING_FOR_MS).is_empty());
        assert_eq!(live(&t).call, 6);
    }

    /// A ring rings once: the same call said again, while it rings or
    /// once it's over (declined, missed, run out), never rings again.
    #[test]
    fn a_call_that_rang_never_rings_again() {
        let mut s = GroupCallState::new(aci("me"));
        let incoming = CallPhase::Incoming { video: false };
        assert_eq!(phase(&mut s, "ada", 5, incoming.clone(), 0), vec![CallAction::IncomingCall { peer: aci("ada"), video: false }]);
        assert!(phase(&mut s, "ada", 5, incoming.clone(), 10).is_empty(), "said twice while ringing");
        s.on_input(CallInput::Hangup, &none(), 20);
        assert!(phase(&mut s, "ada", 5, incoming.clone(), 30).is_empty(), "declined");
        assert!(s.direct.live.is_none() && s.card().is_none());
        phase(&mut s, "ada", 6, incoming.clone(), 40);
        phase(&mut s, "ada", 6, CallPhase::Ended("RemoteHangup".into()), 50);
        assert!(phase(&mut s, "ada", 6, incoming.clone(), 60).is_empty(), "missed");
        phase(&mut s, "ada", 7, incoming.clone(), 100);
        s.on_input(CallInput::Tick, &none(), 100 + DIRECT_RING_FOR_MS);
        assert!(phase(&mut s, "ada", 7, incoming.clone(), 100 + DIRECT_RING_FOR_MS + 1).is_empty(), "run out");
        assert!(s.card().is_none());
        // Another call is another ring.
        assert_eq!(phase(&mut s, "ada", 8, incoming, 200_000), vec![CallAction::IncomingCall { peer: aci("ada"), video: false }]);
    }

    /// An offer turned away never ends the call we have: not another of
    /// theirs (an expired re-send, by its own id), nor an old copy of this
    /// call's own offer (by this call's id), ringing or connected. The
    /// engine's refusal to place one (no id yet) does.
    #[test]
    fn an_offer_turned_away_leaves_the_call() {
        let mut s = GroupCallState::new(aci("me"));
        phase(&mut s, "ada", 5, CallPhase::Incoming { video: false }, 100);
        for (call, why) in [(4, "ReceivedOfferExpired"), (5, "ReceivedOfferExpired"), (9, "ReceivedOfferWithGlare")] {
            assert!(phase(&mut s, "ada", call, CallPhase::Rejected(why.into()), 200).is_empty(), "{call} {why}");
            assert!(live(&s).ringing_us() && s.alerting && s.ring_notice().is_some(), "{call} {why}: still ringing");
        }
        s.on_input(CallInput::Accept, &none(), 300);
        phase(&mut s, "ada", 5, CallPhase::Connected, 400);
        assert!(phase(&mut s, "ada", 5, CallPhase::Rejected("ReceivedOfferExpired".into()), 500).is_empty());
        assert_eq!(live(&s).phase, DirectPhase::Connected);
        // Placing: the engine turned it down before it had an id.
        let mut t = GroupCallState::new(aci("me"));
        t.on_input(CallInput::Place { peer: aci("bo") }, &none(), 0);
        assert_eq!(phase(&mut t, "bo", 0, CallPhase::Rejected("NotStarted".into()), 10), vec![CallAction::DirectOver { peer: aci("bo") }]);
        assert_eq!(t.direct.ended.as_ref().unwrap().words("Bo").text, "Call failed");
    }

    #[test]
    fn answering_fails() {
        let mut s = GroupCallState::new(aci("me"));
        phase(&mut s, "ada", 5, CallPhase::Incoming { video: false }, 100);
        s.on_input(CallInput::Accept, &none(), 200);
        let out = s.on_input(CallInput::AcceptFailed { why: "Calls need the microphone.".into() }, &none(), 210);
        assert_eq!(out, vec![CallAction::Hangup, CallAction::DirectOver { peer: aci("ada") }]);
        assert_eq!(s.direct.ended.as_ref().unwrap().words("Ada").text, "Calls need the microphone.");
    }

    #[test]
    fn do_not_disturb_and_blocked() {
        let mut s = GroupCallState::new(aci("me"));
        let dnd = Around { dnd: true, ..Default::default() };
        assert!(s.on_event(&CallEvent::Phase { peer: aci("ada"), call: 5, phase: CallPhase::Incoming { video: false } }, &dnd, 0).is_empty(), "silent");
        assert_eq!((s.card(), s.notice()), (Some(Card::Incoming), None), "the card, with no notification");
        assert!(s.on_input(CallInput::Accept, &dnd, 1).contains(&CallAction::Accept { call: 5 }));
        let mut b = GroupCallState::new(aci("me"));
        let blocked = Around { blocked: vec![aci("eve")], ..Default::default() };
        assert!(b.on_event(&CallEvent::Phase { peer: aci("eve"), call: 5, phase: CallPhase::Incoming { video: false } }, &blocked, 0).is_empty());
        assert!(b.direct.idle() && b.card().is_none());
    }

    #[test]
    fn a_second_call_or_one_during_a_group_call_is_busy() {
        let mut s = GroupCallState::new(aci("me"));
        s.on_input(CallInput::Place { peer: aci("ada") }, &none(), 0);
        phase(&mut s, "ada", 7, CallPhase::Outgoing { video: false }, 10);
        assert_eq!(phase(&mut s, "bo", 8, CallPhase::Incoming { video: false }, 20), vec![CallAction::Busy { peer: aci("bo"), call: 8 }]);
        assert_eq!(live(&s).peer, aci("ada"));
        // Its end (the engine let it go) isn't ours.
        assert!(phase(&mut s, "bo", 8, CallPhase::Ended("AppDroppedCall".into()), 30).is_empty());
        assert_eq!(live(&s).call, 7);
        // In a group call: busy, no card, no ringtone.
        let mut g = GroupCallState::new(aci("me"));
        let group = GroupId([1; 32]);
        g.on_input(CallInput::Join { group, stage: None, ring: false }, &none(), 0);
        g.on_event(&CallEvent::Group { group, phase: GroupCallPhase::Joined }, &none(), 0);
        assert_eq!(phase(&mut g, "bo", 8, CallPhase::Incoming { video: false }, 20), vec![CallAction::Busy { peer: aci("bo"), call: 8 }]);
        assert!(g.direct.idle() && !g.alerting && g.in_group(&group));
    }

    #[test]
    fn group_rings_and_a_direct_call() {
        let group = GroupId([2; 32]);
        let ring = |n: i64, u: RingUpdate| CallEvent::GroupRing { group, ring: n, from: aci("bo"), update: u };
        // A group's ring during a 1:1 call doesn't show (RingRTC says busy).
        let mut s = GroupCallState::new(aci("me"));
        s.on_input(CallInput::Place { peer: aci("ada") }, &none(), 0);
        assert!(s.on_event(&ring(1, RingUpdate::Requested), &none(), 10).is_empty());
        assert!(s.rings.is_empty() && s.card().is_none());
        // A group's ring, then a 1:1 call rings over it: the 1:1 card goes
        // first; declined, the group's ring is back, still sounding.
        let mut t = GroupCallState::new(aci("me"));
        t.on_event(&ring(2, RingUpdate::Requested), &none(), 0);
        phase(&mut t, "ada", 5, CallPhase::Incoming { video: false }, 10);
        assert_eq!(t.card(), Some(Card::Incoming));
        t.on_input(CallInput::Hangup, &none(), 20);
        assert!(phase(&mut t, "ada", 5, CallPhase::Ended("LocalHangup".into()), 30).iter().all(|a| *a != CallAction::StopRinging));
        assert_eq!((t.card(), t.notice()), (Some(Card::Ring), Some(Card::Ring)));
        // Answering a 1:1 call lets the group's rings go.
        phase(&mut t, "ada", 6, CallPhase::Incoming { video: false }, 40);
        assert_eq!(t.on_input(CallInput::Accept, &none(), 50), vec![CallAction::Accept { call: 6 }, CallAction::StopRinging]);
        assert!(t.rings.is_empty());
    }

    #[test]
    fn joining_a_group_call_declines_a_ringing_one() {
        let group = GroupId([3; 32]);
        let mut s = GroupCallState::new(aci("me"));
        phase(&mut s, "ada", 5, CallPhase::Incoming { video: false }, 0);
        let out = s.on_input(CallInput::Join { group, stage: None, ring: false }, &none(), 10);
        assert_eq!(out, vec![CallAction::Hangup, CallAction::DirectOver { peer: aci("ada") }, CallAction::StopRinging, CallAction::Join { group, muted: false }]);
        assert!(phase(&mut s, "ada", 5, CallPhase::Ended("LocalHangup".into()), 20).is_empty());
        // With no 1:1 call, Hang up leaves the group call.
        assert_eq!(s.on_input(CallInput::Hangup, &none(), 30), vec![CallAction::Leave]);
    }

    #[test]
    fn what_they_send() {
        let mut s = GroupCallState::new(aci("me"));
        phase(&mut s, "ada", 5, CallPhase::Incoming { video: false }, 0);
        let ev = |e: CallEvent, s: &mut GroupCallState| s.on_event(&e, &none(), 0);
        ev(CallEvent::RemoteAudio { peer: aci("ada"), on: false }, &mut s);
        ev(CallEvent::RemoteVideo { peer: aci("ada"), on: true }, &mut s);
        ev(CallEvent::RemoteSharingScreen { peer: aci("ada"), on: true }, &mut s);
        ev(CallEvent::RemoteVideo { peer: aci("bo"), on: false }, &mut s);
        assert!(live(&s).remote_muted && live(&s).remote_video && live(&s).remote_screen);
        ev(CallEvent::RemoteVideo { peer: aci("ada"), on: false }, &mut s);
        assert!(!live(&s).remote_video && !live(&s).remote_screen, "no video, no screen");
    }

    #[test]
    fn the_state_round_trips_with_ids_as_text() {
        let mut s = GroupCallState::new(aci("me"));
        phase(&mut s, "ada", u64::MAX - 1, CallPhase::Incoming { video: false }, 0);
        let json = serde_json::to_value(&s).unwrap();
        assert_eq!(json["direct"]["live"]["call"], serde_json::json!((u64::MAX - 1).to_string()));
        assert_eq!(serde_json::from_value::<GroupCallState>(json).unwrap(), s);
        // Idle, it's left out: the group call's JSON as it was.
        let idle = serde_json::to_value(GroupCallState::new(aci("me"))).unwrap();
        assert!(idle.get("direct").is_none());
    }
}
