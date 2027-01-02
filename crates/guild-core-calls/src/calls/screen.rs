//! The call over a phone's lock screen (docs/design/calls.md, The call
//! over the lock screen). Android shows it, as Signal's own app does, in a
//! screen of its own that has the call and nothing else: who's calling,
//! Decline and Accept, then the call's own buttons, then why it ended. What
//! it says and which buttons it has are decided here; the phone only draws
//! them, and hands the presses back to the call state.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use super::session::{call_key, ring_key, Card, GroupCallState};
use super::words::{self, Ring};
use super::{DirectPhase, GroupCallPhase};
use crate::ids::Aci;
use crate::tr;

/// The call screen: who or where, how it's going, and its buttons.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CallScreen {
    /// Which ring or call it's for. A ring's is its notification's key
    /// ([`RingNotice::key`](super::session::RingNotice)), and a 1:1 call
    /// keeps it once answered.
    pub key: String,
    pub title: String,
    pub status: String,
    /// Bad news (missed, failed): drawn as a warning.
    pub bad: bool,
    /// It rings us: Decline, and Accept or Join.
    pub ringing: bool,
    pub buttons: Vec<Button>,
    /// The words change with the clock (a connected 1:1 call's timer): the
    /// app asks again each second.
    pub tick: bool,
}

/// One of the screen's buttons.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Button {
    pub id: Press,
    pub label: &'static str,
    /// Lit: Mute while we're muted, Speaker while it's on.
    pub on: bool,
}

/// What a button does, as the app hands it back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Press {
    /// Turn the ring down (a 1:1 call's, or a group's).
    Decline,
    /// Answer the 1:1 call ringing us.
    Accept,
    /// Join the group call ringing us.
    Join,
    Mute,
    /// The loudspeaker, or the earpiece.
    Speaker,
    /// End the 1:1 call, or leave the group call.
    Hangup,
}

/// The names the app knows people and places by (core has only ids).
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Names {
    /// People, by ACI.
    #[serde(default)]
    pub people: HashMap<String, String>,
    /// Groups' calls, by group (base64): where, as
    /// [`words::place_label`] puts it.
    #[serde(default)]
    pub places: HashMap<String, Place>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Place {
    #[serde(default)]
    pub place: String,
    #[serde(default)]
    pub server: Option<String>,
}

impl Names {
    fn of(&self, aci: &Aci) -> String {
        self.people.get(&aci.0).cloned().unwrap_or_default()
    }

    fn place(&self, group: &crate::ids::GroupId) -> Place {
        self.places.get(&group.to_base64()).cloned().unwrap_or_default()
    }

    /// A 1:1 call's title: their name ("Someone" when it's not known).
    fn person(&self, aci: &Aci) -> String {
        words::ring_words(&Ring::Direct { name: self.of(aci), video: false }).title
    }
}

fn button(id: Press, label: &'static str, on: bool) -> Button {
    Button { id, label, on }
}

/// A group call's state in a few words, for the call screen.
pub fn group_status(phase: &GroupCallPhase) -> &'static str {
    match phase {
        GroupCallPhase::Connecting => super::words::CONNECTING.text(),
        GroupCallPhase::Joining => tr!("Joining…", in "a call you're about to be in"),
        GroupCallPhase::Waiting => tr!("Waiting to be let in…", in "a call"),
        GroupCallPhase::Joined => tr!("Voice connected", in "a call in a group or a channel: you're in it"),
        GroupCallPhase::Reconnecting => tr!("Reconnecting…", in "a call"),
        GroupCallPhase::Left | GroupCallPhase::Ended(_) => super::words::CALL_ENDED.text(),
    }
}

impl GroupCallState {
    /// The call screen, if there's a call to show: the ring on top (the
    /// call state's [`card`](GroupCallState::card)), else the 1:1 call
    /// that's ours, else the group call we're in, else why the 1:1 call
    /// just ended (for as long as that's said). None: it goes. `speaker`:
    /// the phone's loudspeaker is on (the phone holds that, not the call).
    pub fn call_screen(&self, names: &Names, speaker: bool, now: u64) -> Option<CallScreen> {
        let mute = |muted: bool| button(Press::Mute, if muted { tr!("Unmute", in "a button in a call: your microphone is on again") } else { tr!("Mute", in "a button in a call: turns your microphone off") }, muted);
        let loud = button(Press::Speaker, tr!("Speaker", in "a button in a call: the phone's loudspeaker"), speaker);
        let decline = tr!("Decline", in "a button: turns a ringing call down");
        match self.card() {
            Some(Card::Incoming) => {
                let l = self.direct.live.as_ref()?;
                return Some(CallScreen {
                    key: call_key(l.call),
                    title: names.person(&l.peer),
                    status: l.status(now),
                    bad: false,
                    ringing: true,
                    buttons: vec![button(Press::Decline, decline, false), button(Press::Accept, tr!("Accept", in "a button: answers a ringing call"), false)],
                    tick: false,
                });
            }
            Some(Card::Ring) => {
                let r = self.ring_card()?;
                let p = names.place(&r.group);
                let w = words::ring_words(&Ring::Group { from: names.of(&r.from), place: p.place, server: p.server });
                return Some(CallScreen {
                    key: ring_key(&r.group, r.ring),
                    title: w.title,
                    status: w.body,
                    bad: false,
                    ringing: true,
                    buttons: vec![button(Press::Decline, decline, false), button(Press::Join, tr!("Join", in "a button: joins a group's call that's ringing"), false)],
                    tick: false,
                });
            }
            None => {}
        }
        if let Some(l) = self.direct.live.as_ref().filter(|l| l.ours()) {
            return Some(CallScreen {
                key: call_key(l.call),
                title: names.person(&l.peer),
                status: l.status(now),
                bad: false,
                ringing: false,
                buttons: vec![mute(l.mute.mic_off()), loud, button(Press::Hangup, tr!("End", in "a button: hangs up a call"), false)],
                tick: l.phase == DirectPhase::Connected,
            });
        }
        if let Some(g) = &self.live {
            let p = names.place(&g.group);
            // A stage's audience can't talk: no Mute to press.
            let mut buttons = if self.listener() { vec![] } else { vec![mute(g.mute.mic_off())] };
            buttons.extend([loud, button(Press::Hangup, tr!("Leave", in "a button: leaves a group's call, which goes on without you"), false)]);
            return Some(CallScreen {
                key: format!("group-{}", g.group.to_base64()),
                title: words::place_label(&p.place, p.server.as_deref()),
                status: group_status(&g.phase).into(),
                bad: false,
                ringing: false,
                buttons,
                tick: false,
            });
        }
        let e = self.direct.ended.as_ref()?;
        let w = e.words(&names.of(&e.peer));
        Some(CallScreen { key: format!("ended-{}", e.peer.0), title: names.person(&e.peer), status: w.text, bad: w.bad, ringing: false, buttons: vec![], tick: false })
    }
}

#[cfg(test)]
mod tests {
    use super::super::session::{Around, CallInput, RING_FOR_MS};
    use super::super::{CallEvent, CallPhase, RingUpdate};
    use super::*;
    use crate::ids::GroupId;

    fn aci(s: &str) -> Aci {
        Aci(s.into())
    }
    fn names() -> Names {
        let g = GroupId([1; 32]).to_base64();
        Names {
            people: [("ada", "Ada"), ("bo", "Bo")].map(|(a, n)| (a.to_string(), n.to_string())).into(),
            places: [(g, Place { place: "Family".into(), server: None })].into(),
        }
    }
    fn ids(s: &CallScreen) -> Vec<Press> {
        s.buttons.iter().map(|b| b.id).collect()
    }

    /// A 1:1 call: its ring, answered, connected and timed, then why it
    /// ended, then nothing. The key stays the ring's throughout the call.
    #[test]
    fn a_direct_call_from_ring_to_end() {
        let n = names();
        let mut s = GroupCallState::new(aci("me"));
        assert_eq!(s.call_screen(&n, false, 0), None);
        let phase = |s: &mut GroupCallState, p: CallPhase, now| s.on_event(&CallEvent::Phase { peer: aci("ada"), call: 7, phase: p }, &Around::default(), now);
        phase(&mut s, CallPhase::Incoming { video: false }, 1_000);
        let ring = s.call_screen(&n, false, 1_000).unwrap();
        assert_eq!((ring.key.as_str(), ring.title.as_str(), ring.status.as_str(), ring.ringing), ("call-7", "Ada", "Incoming voice call", true));
        assert_eq!(ids(&ring), vec![Press::Decline, Press::Accept]);
        assert_eq!(s.ring_notice().map(|r| r.key), Some(ring.key.clone()), "the ring's notification's key");
        s.on_input(CallInput::Accept, &Around::default(), 2_000);
        let on = s.call_screen(&n, true, 2_000).unwrap();
        assert_eq!((on.key.as_str(), on.status.as_str(), on.ringing, on.tick), ("call-7", "Connecting…", false, false));
        assert_eq!(ids(&on), vec![Press::Mute, Press::Speaker, Press::Hangup]);
        assert!(on.buttons[1].on, "the speaker's on");
        phase(&mut s, CallPhase::Connected, 3_000);
        s.on_input(CallInput::ToggleMute, &Around::default(), 3_000);
        let talking = s.call_screen(&n, false, 45_000).unwrap();
        assert_eq!((talking.status.as_str(), talking.tick), ("Connected · 0:42", true));
        assert_eq!((talking.buttons[0].label, talking.buttons[0].on, talking.buttons[2].label), ("Unmute", true, "End"));
        phase(&mut s, CallPhase::Ended("ConnectionFailure".into()), 50_000);
        let gone = s.call_screen(&n, false, 50_000).unwrap();
        assert_eq!((gone.title.as_str(), gone.status.as_str(), gone.bad, gone.buttons.len()), ("Ada", "Connection lost", true, 0));
        s.on_input(CallInput::Tick, &Around::default(), 60_000);
        assert_eq!(s.call_screen(&n, false, 60_000), None, "said for a while, then gone");
    }

    /// Declined: nothing to say, so it goes at once. Missed: said, in bad
    /// news's colour. Someone we don't know the name of is "Someone".
    #[test]
    fn declined_and_missed() {
        let n = Names::default();
        let mut s = GroupCallState::new(aci("me"));
        s.on_event(&CallEvent::Phase { peer: aci("cy"), call: 9, phase: CallPhase::Incoming { video: true } }, &Around::default(), 0);
        let ring = s.call_screen(&n, false, 0).unwrap();
        assert_eq!((ring.title.as_str(), ring.status.as_str()), ("Someone", "Incoming video call · you'll answer with voice"));
        s.on_input(CallInput::Hangup, &Around::default(), 1);
        assert_eq!(s.call_screen(&n, false, 1), None);
        s.on_event(&CallEvent::Phase { peer: aci("cy"), call: 10, phase: CallPhase::Incoming { video: false } }, &Around::default(), 2);
        s.on_event(&CallEvent::Phase { peer: aci("cy"), call: 10, phase: CallPhase::Ended("RemoteHangup".into()) }, &Around::default(), 3);
        let missed = s.call_screen(&n, false, 3).unwrap();
        assert_eq!((missed.status.as_str(), missed.bad), ("Missed call", true));
    }

    /// A group's ring: where, and who; Join takes us into its call, where
    /// a stage's audience has no Mute; the ring runs out by itself.
    #[test]
    fn a_groups_ring_and_call() {
        let n = names();
        let g = GroupId([1; 32]);
        let mut s = GroupCallState::new(aci("me"));
        s.on_event(&CallEvent::GroupRing { group: g, ring: 5, from: aci("bo"), update: RingUpdate::Requested }, &Around::default(), 0);
        let ring = s.call_screen(&n, false, 0).unwrap();
        assert_eq!((ring.title.as_str(), ring.status.as_str(), ring.key.clone()), ("Family", "Bo is calling you", ring_key(&g, 5)));
        assert_eq!(ids(&ring), vec![Press::Decline, Press::Join]);
        s.on_input(CallInput::Join { group: g, stage: None, ring: false }, &Around::default(), 1);
        let on = s.call_screen(&n, false, 1).unwrap();
        assert_eq!((on.title.as_str(), on.status.as_str(), on.ringing), ("Family", "Connecting…", false));
        assert_eq!((ids(&on), on.buttons[2].label), (vec![Press::Mute, Press::Speaker, Press::Hangup], "Leave"));
        s.on_event(&CallEvent::Group { group: g, phase: GroupCallPhase::Joined }, &Around::default(), 2);
        assert_eq!(s.call_screen(&n, false, 2).unwrap().status, "Voice connected");
        s.on_input(CallInput::StageChanged { stage: Some(super::super::Stage { speakers: vec![aci("bo")], moderator: false }) }, &Around::default(), 3);
        assert_eq!(ids(&s.call_screen(&n, false, 3).unwrap()), vec![Press::Speaker, Press::Hangup], "the audience");
        s.on_event(&CallEvent::Group { group: g, phase: GroupCallPhase::Left }, &Around::default(), 4);
        assert_eq!(s.call_screen(&n, false, 4), None);
        // Another ring, never answered: gone with it.
        s.on_event(&CallEvent::GroupRing { group: g, ring: 6, from: aci("bo"), update: RingUpdate::Requested }, &Around::default(), 10);
        assert!(s.call_screen(&n, false, 10).is_some());
        s.on_input(CallInput::Tick, &Around::default(), 10 + RING_FOR_MS);
        assert_eq!(s.call_screen(&n, false, 10 + RING_FOR_MS), None);
    }

    /// A 1:1 call ringing over a group's ring goes on top; declined, the
    /// group's ring is back.
    #[test]
    fn the_ring_on_top() {
        let n = names();
        let g = GroupId([1; 32]);
        let mut s = GroupCallState::new(aci("me"));
        s.on_event(&CallEvent::GroupRing { group: g, ring: 5, from: aci("bo"), update: RingUpdate::Requested }, &Around::default(), 0);
        s.on_event(&CallEvent::Phase { peer: aci("ada"), call: 3, phase: CallPhase::Incoming { video: false } }, &Around::default(), 1);
        assert_eq!(s.call_screen(&n, false, 1).unwrap().key, "call-3");
        s.on_input(CallInput::Hangup, &Around::default(), 2);
        assert_eq!(s.call_screen(&n, false, 2).unwrap().key, ring_key(&g, 5));
    }
}
