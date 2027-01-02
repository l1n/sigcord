//! The calls we're in, as every app holds them: the group call (who's in
//! it, our mute, hands, who's talking, a stage's rules), the rings coming
//! in, and a 1:1 call (`direct`, in direct.rs). The apps feed it the
//! engine's events and what the user pressed, do what it says back
//! ([`CallAction`]), and draw it, so the desktop and the phone decide each
//! of these once (see docs/design/calls.md, One call state).
//!
//! It holds no clock and no engine: `now` is milliseconds since the epoch,
//! and the phone keeps it as JSON between calls (guild-ffi's call_state).

use serde::{Deserialize, Serialize};

use super::direct::{DirectCall, DIRECT_RING_FOR_MS};
use super::{CallEvent, CallPerson, GroupCallPhase, MuteState, RingUpdate};
use crate::ids::{Aci, GroupId};
use crate::lang::Word;
use crate::word;

/// How long a group call's ring shows before it's let go.
pub const RING_FOR_MS: u64 = 60_000;
/// How many rings are remembered once they've rung (see
/// [`GroupCallState::rung`]).
pub const RUNG_KEPT: usize = 32;
/// How long a switch waits for the old call to let go.
pub const SWITCH_WAIT_MS: u64 = 3_000;
/// How often a moderator's app asks a listener who's still talking to mute.
pub const ASK_AGAIN_MS: u64 = 5_000;
/// How long Join waits after the call server turned a group's join down,
/// the first time; twice as long after each refusal in a row, up to
/// [`JOIN_WAIT_MAX_MS`]. Pressing Join again sooner says why and how long
/// is left, and asks nothing of the engine (no new RingRTC client).
pub const JOIN_WAIT_MS: u64 = 5_000;
pub const JOIN_WAIT_MAX_MS: u64 = 120_000;
/// A refusal this long past its wait is forgotten: the next waits from
/// the start again.
pub const REFUSAL_FORGET_MS: u64 = 600_000;

/// What a stage listener hears on pressing Mute.
pub const LISTENER_TALK: Word = word!("Only speakers can talk on a stage. Raise your hand to ask.");
/// And on pressing Camera, or Share Screen.
pub const LISTENER_CAMERA: Word = word!("Only speakers share video on a stage.");
pub const LISTENER_SCREEN: Word = word!("Only speakers share their screen on a stage.");
/// Joining a group's call while a 1:1 call holds the microphone.
pub const HANG_UP_FIRST: Word = word!("You're in a call. Hang up first.");

/// Joining a call link from a group call (it doesn't switch: a link opens
/// its own screen first).
pub const LEAVE_FIRST: Word = word!("Leave the call you're in first.");

/// A stage, as the call's group's channel has it now.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stage {
    /// Who's on it (only they talk).
    pub speakers: Vec<Aci>,
    /// We may bring people up and take them down.
    #[serde(default)]
    pub moderator: bool,
}

impl Stage {
    /// A channel's stage, if it's a stage channel.
    pub fn of(ch: &crate::views::ChannelView) -> Option<Stage> {
        (ch.kind == "stage").then(|| Stage { speakers: ch.speakers.iter().map(|a| Aci(a.clone())).collect(), moderator: ch.stage_moderator })
    }
}

/// The group call we're in, or joining.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupLive {
    pub group: GroupId,
    pub phase: GroupCallPhase,
    /// Everyone else in it.
    pub people: Vec<CallPerson>,
    /// Our microphone, and whether we've deafened.
    pub mute: MuteState,
}

/// A group call ringing us, with Join and Decline.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupRinging {
    pub group: GroupId,
    pub ring: i64,
    pub from: Aci,
    /// When it came (ms).
    pub at: u64,
}

/// A switch to another group's call, waiting for ours to end.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Switch {
    pub group: GroupId,
    pub stage: Option<Stage>,
    pub ring: bool,
    /// When it was asked for (ms).
    pub at: u64,
}

/// A group whose join the call server turned down: joining again waits.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Refused {
    pub group: GroupId,
    /// Refusals in a row.
    pub times: u32,
    /// Join waits until then (ms).
    pub until: u64,
    /// Why, in words.
    pub why: String,
}

/// How long Join waits after `times` refusals in a row.
pub fn join_wait_ms(times: u32) -> u64 {
    JOIN_WAIT_MS.saturating_mul(1 << times.saturating_sub(1).min(10)).min(JOIN_WAIT_MAX_MS)
}

/// What's around the call that the app knows and the call doesn't.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Around {
    /// Whom we've blocked: their rings don't show.
    #[serde(default)]
    pub blocked: Vec<Aci>,
    /// Do Not Disturb (`MyPresence::do_not_disturb`): rings show, silently.
    #[serde(default)]
    pub dnd: bool,
    /// The notification profile that's on holds back calls from the chat
    /// this is about (`Client::call_rings`): a ring doesn't show at all, as
    /// in Signal.
    #[serde(default)]
    pub held: bool,
    /// A 1:1 call the app holds itself has the microphone (the state's
    /// own, `GroupCallState::direct`, counts as well).
    #[serde(default)]
    pub direct: bool,
}

/// What the user did, or the app's clock.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "input", rename_all = "snake_case")]
pub enum CallInput {
    /// Join this group's call: a voice channel clicked, Join or a ring's
    /// Join pressed. `stage`: its stage, if it's one. `ring`: ring the
    /// group once we're in (a call we're starting in a small group chat).
    Join {
        group: GroupId,
        #[serde(default)]
        stage: Option<Stage>,
        #[serde(default)]
        ring: bool,
    },
    /// Join a call link's call, asked for before its room is known. A
    /// `Note` says why not; otherwise the app joins it, and says
    /// `Joining` once it knows the room.
    JoinLink,
    /// A call the app joins itself (a call link's, under its room): in
    /// it, connecting, with the microphone on.
    Joining { group: GroupId },
    /// The engine couldn't join (the app says why).
    JoinFailed { group: GroupId },
    Leave,
    /// Call someone (a 1:1 chat's call button).
    Place { peer: Aci },
    /// The app couldn't place it (no keys, no microphone): why.
    PlaceFailed { peer: Aci, why: String },
    /// Answer the 1:1 call ringing us.
    Accept,
    /// The app couldn't answer it: why.
    AcceptFailed { why: String },
    /// Hang up the 1:1 call (or decline it), else leave the group call.
    Hangup,
    ToggleMute,
    ToggleDeafen,
    ToggleHand,
    /// The call's group's stage changed (who's on it, our moderating), or
    /// it's no longer one.
    StageChanged {
        #[serde(default)]
        stage: Option<Stage>,
    },
    DeclineRing { group: GroupId },
    /// Let these people into the call on our link, or refuse them: those
    /// the button was drawn for, so nobody who asked since comes along.
    AnswerRequests { who: Vec<Aci>, let_in: bool },
    /// Put someone out of the call on our link.
    RemoveFromCall {
        who: Aci,
        #[serde(default)]
        block: bool,
    },
    /// Each second: rings run out, a switch stops waiting, a listener
    /// who's still talking is asked again.
    Tick,
}

/// What the app does: tell the engine, ring, or say something. Call ids
/// travel as text in JSON (they're 64-bit).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum CallAction {
    /// Join the group's call with the microphone off (`muted`) or on. A
    /// stage's audience joins muted, so it never sends a moment of sound.
    Join { group: GroupId, muted: bool },
    Leave,
    SetMuted { muted: bool },
    SetDeafened { deafened: bool },
    /// Ask someone in the call to mute (a moderator, of a listener).
    RemoteMute { who: Aci },
    RaiseHand { raise: bool },
    /// Ring the group's members (we started its call).
    RingGroup,
    DeclineRing { group: GroupId, ring: i64 },
    /// Let someone who asked into the call, or refuse them.
    AnswerRequest { who: Aci, let_in: bool },
    RemoveFromCall { who: Aci, block: bool },
    /// Stop sending video: we may no longer (moved to a stage's audience).
    StopVideo,
    /// A group call rings us: the ringtone and a notification.
    Ringing { group: GroupId, from: Aci },
    /// No ring left: stop the ringtone, take the notification down.
    StopRinging,
    /// Someone asked us to mute, and we did.
    MutedBy { by: Aci },
    /// A word for the user ("Only speakers can talk…").
    Note { text: String },
    /// Our group call is over (left, or ended: `words` say why).
    Over { group: GroupId, words: Option<String> },
    /// Call `peer` (the engine names the call in its `Outgoing`).
    Place { peer: Aci },
    /// Answer the 1:1 call ringing us.
    Accept {
        #[serde(with = "super::direct::id_text")]
        call: u64,
    },
    /// Hang up the 1:1 call, or decline it.
    Hangup,
    /// Turn this 1:1 call away as busy: we're in another (Signal has no
    /// call waiting). It never rings here.
    Busy {
        peer: Aci,
        #[serde(with = "super::direct::id_text")]
        call: u64,
    },
    /// A 1:1 call rings us: the ringtone and a notification.
    IncomingCall { peer: Aci, video: bool },
    /// Our 1:1 call is over: our video goes off.
    DirectOver { peer: Aci },
}

impl CallAction {
    /// This starts a call of ours: whether its microphone starts off. The
    /// app tells the engine (`CallControl::begin`) before anything else,
    /// so a Mute or Deafen pressed while the call is being set up comes
    /// after, and holds.
    pub fn begins(&self) -> Option<bool> {
        match self {
            CallAction::Join { muted, .. } => Some(*muted),
            CallAction::Place { .. } | CallAction::Accept { .. } => Some(false),
            _ => None,
        }
    }
}

/// The card on top: a 1:1 call ringing us goes before a group's ring.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Card {
    /// A 1:1 call: who, Decline and Accept.
    Incoming,
    /// A group's call ([`GroupCallState::ring_card`]): Decline and Join.
    Ring,
}

/// The ring's system notification, as the apps draw it: one for each
/// ring (`key`), changed in place while it rings, gone once it's over.
/// Each ring alerts once (full screen, heads-up) however often it's drawn
/// again: the apps take it down while they're in front, and put it back
/// quietly when they're not.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RingNotice {
    /// Whose ring: a 1:1 call's (`incoming`) or a group's (`ring`).
    pub card: Card,
    /// The same for as long as this ring rings, and never another's.
    pub key: String,
    /// When it began ringing, and when it's let go at the latest (ms).
    pub since: u64,
    pub until: u64,
}

/// A ring's [`RingNotice::key`]: a 1:1 call's by its id, a group's by its
/// group and ring.
pub fn call_key(call: u64) -> String {
    format!("call-{call}")
}
pub fn ring_key(group: &GroupId, ring: i64) -> String {
    format!("ring-{}-{ring}", group.to_base64())
}

/// The group call we're in and the rings coming in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupCallState {
    /// Us.
    pub me: Aci,
    #[serde(default)]
    pub live: Option<GroupLive>,
    /// Whose hands are up, in the order they went up.
    #[serde(default)]
    pub hands: Vec<Aci>,
    /// Who the engine hears talking (see [`GroupCallState::speaking_now`]).
    #[serde(default)]
    pub speaking: Vec<Aci>,
    /// The call's group is a stage: who's on it.
    #[serde(default)]
    pub stage: Option<Stage>,
    /// Group calls ringing us, oldest first.
    #[serde(default)]
    pub rings: Vec<GroupRinging>,
    /// Ring the group once we're in its call.
    #[serde(default)]
    pub ring_on_join: Option<GroupId>,
    #[serde(default)]
    pub switch_to: Option<Switch>,
    /// The ringtone is going.
    #[serde(default)]
    pub alerting: bool,
    /// Listeners a moderator's app asked to mute, and when (ms).
    #[serde(default)]
    pub asked: Vec<(Aci, u64)>,
    /// The 1:1 call, on or just over.
    #[serde(default, skip_serializing_if = "DirectCall::idle")]
    pub direct: DirectCall,
    /// Groups whose joins the call server turned down lately.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refused: Vec<Refused>,
    /// The rings that have rung us (their [`RingNotice::key`]s), the last
    /// [`RUNG_KEPT`]: a ring rings once. The same 1:1 call or group ring
    /// coming again (a message delivered twice, the engine saying it
    /// again) never rings again, over or not.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rung: Vec<String>,
    /// The call is on our own link, joined as its admin: who's asking to
    /// be let in, in the order they asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requests: Option<Vec<Aci>>,
}

impl GroupCallState {
    pub fn new(me: Aci) -> GroupCallState {
        GroupCallState {
            me,
            live: None,
            hands: vec![],
            speaking: vec![],
            stage: None,
            rings: vec![],
            ring_on_join: None,
            switch_to: None,
            alerting: false,
            asked: vec![],
            direct: DirectCall::default(),
            refused: vec![],
            rung: vec![],
            requests: None,
        }
    }

    /// How long Join on `group` still waits after a refusal (ms), if it does.
    pub fn join_wait(&self, group: &GroupId, now: u64) -> Option<u64> {
        self.refused.iter().find(|r| r.group == *group && now < r.until).map(|r| r.until - now)
    }

    /// A call has us: a group call, a switch to one, or a 1:1 call placed
    /// or answered.
    pub fn busy(&self) -> bool {
        self.live.is_some() || self.switch_to.is_some() || self.direct.holds_mic()
    }

    /// The card on top, if any. A group's ring waits while a 1:1 call has
    /// us (it's busy there).
    pub fn card(&self) -> Option<Card> {
        if self.direct.live.as_ref().is_some_and(|l| l.ringing_us()) {
            Some(Card::Incoming)
        } else if self.ring_card().is_some() && !self.direct.holds_mic() {
            Some(Card::Ring)
        } else {
            None
        }
    }

    /// What the system notification is for: the ring that sounds.
    pub fn notice(&self) -> Option<Card> {
        if self.direct.ringing_loud() {
            Some(Card::Incoming)
        } else {
            self.card().filter(|c| *c == Card::Ring && self.alerting)
        }
    }

    /// The ring's system notification, if one's wanted: [`notice`]'s, with
    /// what keeps it one notification for each ring.
    ///
    /// [`notice`]: GroupCallState::notice
    pub fn ring_notice(&self) -> Option<RingNotice> {
        match self.notice()? {
            Card::Incoming => {
                let l = self.direct.live.as_ref()?;
                Some(RingNotice { card: Card::Incoming, key: call_key(l.call), since: l.since, until: l.since.saturating_add(DIRECT_RING_FOR_MS) })
            }
            Card::Ring => {
                let r = self.ring_card()?;
                Some(RingNotice { card: Card::Ring, key: ring_key(&r.group, r.ring), since: r.at, until: r.at.saturating_add(RING_FOR_MS) })
            }
        }
    }

    /// The rings ringing us now, by their [`RingNotice::key`]: a 1:1
    /// call's, then each group's. A ring's notification (the desktop posts
    /// one for each ring) stays while its key is here, and only then: its
    /// ring was answered, declined, cancelled, taken elsewhere or let go.
    pub fn ringing_keys(&self) -> Vec<String> {
        let direct = self.direct.live.as_ref().filter(|l| l.ringing_us()).map(|l| call_key(l.call));
        direct.into_iter().chain(self.rings.iter().map(|r| ring_key(&r.group, r.ring))).collect()
    }

    /// The app's second's tick is wanted: rings run out (a 1:1 call's
    /// too, should the engine never say), a switch waits, a stage is
    /// kept, why a 1:1 call ended goes.
    pub fn wants_tick(&self) -> bool {
        self.live.is_some() || !self.rings.is_empty() || self.switch_to.is_some() || self.direct.ended.is_some() || self.direct.ringing_until().is_some()
    }

    /// `key` has rung us: it never rings again.
    fn rang(&mut self, key: String) {
        if !self.rung.contains(&key) {
            self.rung.push(key);
        }
        let over = self.rung.len().saturating_sub(RUNG_KEPT);
        self.rung.drain(..over);
    }

    /// We're in a group call (or joining one).
    pub fn in_call(&self) -> bool {
        self.live.is_some()
    }

    /// In `group`'s call.
    pub fn in_group(&self, group: &GroupId) -> bool {
        self.live.as_ref().is_some_and(|l| l.group == *group)
    }

    /// In a stage's audience (on a stage's call, not on the stage).
    pub fn listener(&self) -> bool {
        self.live.is_some() && self.stage.as_ref().is_some_and(|s| !s.speakers.contains(&self.me))
    }

    /// A moderator of the stage whose call we're in.
    pub fn moderator(&self) -> bool {
        self.live.is_some() && self.stage.as_ref().is_some_and(|s| s.moderator)
    }

    /// Whether we may send video (camera or screen): a stage's audience
    /// doesn't, as on Discord.
    pub fn can_send_video(&self) -> bool {
        !self.listener()
    }

    /// What a listener hears on pressing Camera (or Share Screen), if
    /// they may not.
    pub fn video_refusal(&self, screen: bool) -> Option<&'static str> {
        (!self.can_send_video()).then(|| if screen { LISTENER_SCREEN } else { LISTENER_CAMERA }.text())
    }

    /// Whether we may put `who` out of the call: it's on our link, and
    /// they're in it.
    pub fn can_remove(&self, who: &Aci) -> bool {
        self.requests.is_some() && self.live.as_ref().is_some_and(|l| l.people.iter().any(|p| p.who == *who))
    }

    /// The ring to show: the newest.
    pub fn ring_card(&self) -> Option<&GroupRinging> {
        self.rings.last()
    }

    /// Who's talking now: whom the engine hears, less anyone muted (their
    /// last sound lingers, and a muted ring would say they're heard).
    pub fn speaking_now(&self) -> Vec<Aci> {
        let Some(l) = &self.live else { return vec![] };
        self.speaking
            .iter()
            .filter(|a| if **a == self.me { !l.mute.mic_off() } else { !l.people.iter().any(|p| p.who == **a && p.muted) })
            .cloned()
            .collect()
    }

    /// A stage's call, as its view lists it: the speakers, then the
    /// audience with raised hands first, in the order they went up. Us
    /// included.
    pub fn stage_order(&self) -> (Vec<Aci>, Vec<Aci>) {
        let Some(l) = &self.live else { return (vec![], vec![]) };
        let everyone = std::iter::once(&self.me).chain(l.people.iter().map(|p| &p.who).filter(|a| **a != self.me));
        let on = |a: &Aci| self.stage.as_ref().is_some_and(|s| s.speakers.contains(a));
        let (speakers, mut audience): (Vec<Aci>, Vec<Aci>) = everyone.cloned().partition(|a| on(a));
        audience.sort_by_key(|a| self.hands.iter().position(|h| h == a).unwrap_or(usize::MAX));
        (speakers, audience)
    }

    /// What the user did, or the clock.
    pub fn on_input(&mut self, input: CallInput, around: &Around, now: u64) -> Vec<CallAction> {
        let mut out = vec![];
        match input {
            CallInput::Join { group, stage, ring } => self.join(group, stage, ring, around, now, &mut out),
            CallInput::JoinLink => {
                if around.direct || self.direct.holds_mic() {
                    out.push(CallAction::Note { text: HANG_UP_FIRST.text().into() });
                } else if self.live.is_some() || self.switch_to.is_some() {
                    out.push(CallAction::Note { text: LEAVE_FIRST.text().into() });
                } else {
                    self.decline_direct(now, &mut out);
                }
            }
            CallInput::Joining { group } => {
                if self.live.is_none() && !around.direct && !self.direct.holds_mic() {
                    self.clear();
                    self.decline_direct(now, &mut out);
                    self.live = Some(GroupLive { group, phase: GroupCallPhase::Connecting, people: vec![], mute: MuteState::default() });
                }
            }
            CallInput::JoinFailed { group } => {
                if self.live.as_ref().is_some_and(|l| l.group == group && l.phase == GroupCallPhase::Connecting) {
                    self.clear();
                }
                if self.ring_on_join.as_ref() == Some(&group) {
                    self.ring_on_join = None;
                }
            }
            CallInput::Leave => {
                self.switch_to = None;
                if self.live.is_some() {
                    out.push(CallAction::Leave);
                }
            }
            CallInput::Place { peer } => {
                let busy = self.busy() || around.direct;
                self.direct.place(peer, busy, now, &mut out);
                if self.direct.holds_mic() {
                    // Taken: group rings would be busy now.
                    self.rings.clear();
                }
                self.quiet_if_done(&mut out);
            }
            CallInput::PlaceFailed { peer, why } => self.direct.place_failed(&peer, &why, now, &mut out),
            CallInput::Accept => {
                self.direct.accept(&mut out);
                if self.direct.holds_mic() {
                    self.rings.clear();
                }
                self.quiet_if_done(&mut out);
            }
            CallInput::AcceptFailed { why } => {
                self.direct.accept_failed(&why, now, &mut out);
                self.quiet_if_done(&mut out);
            }
            CallInput::Hangup => {
                if self.direct.live.is_some() {
                    self.direct.hangup(now, &mut out);
                    self.quiet_if_done(&mut out);
                } else {
                    return self.on_input(CallInput::Leave, around, now);
                }
            }
            // Mute and Deafen: the 1:1 call's, once it's ours, else the
            // group call's.
            CallInput::ToggleMute | CallInput::ToggleDeafen if self.direct.holds_mic() => {
                let f: fn(&mut MuteState) = if input == CallInput::ToggleMute { MuteState::toggle_mute } else { MuteState::toggle_deafen };
                self.direct.change_mute(f, &mut out);
            }
            CallInput::ToggleMute => {
                let Some(l) = &self.live else { return out };
                if self.listener() && l.mute.mic_off() {
                    out.push(CallAction::Note { text: LISTENER_TALK.text().into() });
                } else {
                    self.change_mute(MuteState::toggle_mute, &mut out);
                }
            }
            CallInput::ToggleDeafen => self.change_mute(MuteState::toggle_deafen, &mut out),
            CallInput::ToggleHand => {
                if self.live.is_some() {
                    out.push(CallAction::RaiseHand { raise: !self.hands.contains(&self.me) });
                }
            }
            CallInput::StageChanged { stage } => {
                let before: Vec<Aci> = self.stage.as_ref().map(|s| s.speakers.clone()).unwrap_or_default();
                let could = self.can_send_video();
                self.stage = stage;
                if self.live.is_none() {
                    return out;
                }
                if could && !self.can_send_video() {
                    out.push(CallAction::StopVideo);
                }
                // Whom a moderator just took down: asked at once.
                if self.moderator() {
                    let speakers = self.stage.as_ref().map(|s| s.speakers.clone()).unwrap_or_default();
                    let down: Vec<Aci> = before.into_iter().filter(|a| !speakers.contains(a) && *a != self.me).collect();
                    self.asked.retain(|(a, _)| !down.contains(a));
                }
                self.keep_stage(now, &mut out);
            }
            CallInput::DeclineRing { group } => {
                if let Some(i) = self.rings.iter().position(|r| r.group == group) {
                    let r = self.rings.remove(i);
                    out.push(CallAction::DeclineRing { group: r.group, ring: r.ring });
                }
                self.quiet_if_done(&mut out);
            }
            CallInput::AnswerRequests { who, let_in } => {
                let Some(asking) = self.requests.as_mut() else { return out };
                for a in who {
                    // Answered: gone from the list now, not when the call
                    // server next says who's waiting.
                    if let Some(i) = asking.iter().position(|b| *b == a) {
                        asking.remove(i);
                        out.push(CallAction::AnswerRequest { who: a, let_in });
                    }
                }
            }
            CallInput::RemoveFromCall { who, block } => {
                if self.can_remove(&who) {
                    out.push(CallAction::RemoveFromCall { who, block });
                }
            }
            CallInput::Tick => {
                self.direct.tick(now, &mut out);
                self.rings.retain(|r| now.saturating_sub(r.at) < RING_FOR_MS && !around.blocked.contains(&r.from));
                self.quiet_if_done(&mut out);
                if self.switch_to.as_ref().is_some_and(|s| now.saturating_sub(s.at) >= SWITCH_WAIT_MS) {
                    // The old call never let go: on anyway.
                    let s = self.switch_to.take().unwrap();
                    self.clear();
                    self.join(s.group, s.stage, s.ring, around, now, &mut out);
                }
                self.keep_stage(now, &mut out);
            }
        }
        out
    }

    /// What the call engine said.
    pub fn on_event(&mut self, event: &CallEvent, around: &Around, now: u64) -> Vec<CallAction> {
        let mut out = vec![];
        match event {
            CallEvent::Group { group, phase } => match phase {
                GroupCallPhase::Left | GroupCallPhase::Ended(_) => {
                    let ours = self.in_group(group);
                    if let GroupCallPhase::Ended(reason) = phase {
                        if super::join_refused(reason) {
                            self.note_refusal(*group, reason, now);
                        }
                    }
                    if ours {
                        self.clear();
                        let words = match phase {
                            GroupCallPhase::Ended(reason) => super::words::group_end_words(reason),
                            _ => None,
                        };
                        out.push(CallAction::Over { group: *group, words });
                    }
                    // The call we were starting never got going: no ring.
                    if self.ring_on_join.as_ref() == Some(group) {
                        self.ring_on_join = None;
                    }
                    // Switching: on to the next one.
                    if self.live.is_none() {
                        if let Some(s) = self.switch_to.take() {
                            self.join(s.group, s.stage, s.ring, around, now, &mut out);
                        }
                    }
                }
                phase => {
                    match self.live.as_mut() {
                        Some(l) if l.group == *group => l.phase = phase.clone(),
                        Some(_) => return out,
                        // Joined from elsewhere (a call link's room): as the stage says.
                        None => {
                            self.direct.give_way(now, &mut out);
                            self.quiet_if_done(&mut out);
                            let muted = self.stage.as_ref().is_some_and(|s| !s.speakers.contains(&self.me));
                            self.live = Some(GroupLive { group: *group, phase: phase.clone(), people: vec![], mute: MuteState::new(muted) })
                        }
                    }
                    if *phase == GroupCallPhase::Joined {
                        // Let in: refusals before are forgotten.
                        self.refused.retain(|r| r.group != *group);
                        if self.ring_on_join.as_ref() == Some(group) {
                            self.ring_on_join = None;
                            out.push(CallAction::RingGroup);
                        }
                        self.keep_stage(now, &mut out);
                    }
                }
            },
            CallEvent::GroupPeople { group, people } => {
                let Some(l) = self.live.as_mut().filter(|l| l.group == *group) else { return out };
                l.people = people.iter().filter(|p| p.who != self.me).cloned().collect();
                self.keep_stage(now, &mut out);
            }
            CallEvent::RaisedHands { group, hands } => {
                if self.in_group(group) {
                    self.hands = hands.clone();
                    self.keep_stage(now, &mut out);
                }
            }
            CallEvent::MutedBy { group, by } => {
                // The engine has muted us already; told again, in case.
                if self.in_group(group) {
                    self.change_mute(|m| m.set_muted(true), &mut out);
                    out.push(CallAction::MutedBy { by: by.clone() });
                }
            }
            CallEvent::Speaking { group, who } => {
                if self.in_group(group) {
                    self.speaking = who.clone();
                }
            }
            CallEvent::JoinRequests { group, who } => {
                if self.in_group(group) {
                    let mut asking = self.requests.take().unwrap_or_default();
                    asking.retain(|a| who.contains(a));
                    for a in who {
                        if *a != self.me && !asking.contains(a) {
                            asking.push(a.clone());
                        }
                    }
                    self.requests = Some(asking);
                }
            }
            CallEvent::GroupRing { group, ring, from, update } => match update {
                RingUpdate::Requested => {
                    // Not our own (another of our devices started it), not
                    // someone we've blocked, not a call we're in. One
                    // we're in another group call for still shows, as
                    // Discord's do: joining it switches. Not during a 1:1
                    // call: RingRTC answers those busy itself. Nor one that
                    // a notification profile holds back.
                    if around.held || *from == self.me || around.blocked.contains(from) || self.in_group(group) || around.direct || self.direct.holds_mic() {
                        return out;
                    }
                    // This ring again (said twice, or once it's over): it
                    // has rung.
                    let key = ring_key(group, *ring);
                    if self.rung.contains(&key) {
                        return out;
                    }
                    self.rang(key);
                    self.rings.retain(|r| r.group != *group);
                    self.rings.push(GroupRinging { group: *group, ring: *ring, from: from.clone(), at: now });
                    // Do Not Disturb: the card, silently.
                    if !around.dnd {
                        self.alerting = true;
                        out.push(CallAction::Ringing { group: *group, from: from.clone() });
                    }
                }
                _ => {
                    self.rings.retain(|r| !(r.group == *group && r.ring == *ring));
                    self.quiet_if_done(&mut out);
                }
            },
            // A 1:1 call's: direct.rs. While a group call has us, a 1:1
            // ring is turned away busy.
            CallEvent::Phase { call, phase: super::CallPhase::Incoming { .. }, .. }
                if self.rung.contains(&call_key(*call)) && !self.direct.live.as_ref().is_some_and(|l| l.incoming && l.call == *call) =>
            {
                // A call that has rung us, said again once it's over: it
                // doesn't ring again (nor is it turned away busy).
            }
            CallEvent::Phase { .. } | CallEvent::RemoteAudio { .. } | CallEvent::RemoteVideo { .. } | CallEvent::RemoteSharingScreen { .. } => {
                let busy = self.live.is_some() || self.switch_to.is_some();
                self.direct.on_event(event, busy, &around.blocked, around.dnd, now, &mut out);
                if let Some(l) = self.direct.live.as_ref().filter(|l| l.ringing_us()) {
                    let key = call_key(l.call);
                    self.rang(key);
                }
                if out.iter().any(|a| matches!(a, CallAction::IncomingCall { .. })) {
                    self.alerting = true;
                }
                self.quiet_if_done(&mut out);
            }
            CallEvent::Reactions { .. } => {}
        }
        out
    }

    fn join(&mut self, group: GroupId, stage: Option<Stage>, ring: bool, around: &Around, now: u64, out: &mut Vec<CallAction>) {
        if around.direct || self.direct.holds_mic() {
            out.push(CallAction::Note { text: HANG_UP_FIRST.text().into() });
            return;
        }
        // The call server just turned this join down: say why and wait,
        // rather than ask again at once (each try is a new RingRTC client
        // and requests to Signal). A call we're in already isn't asked.
        if !self.in_group(&group) {
            if let Some(wait) = self.join_wait(&group, now) {
                let why = self.refused.iter().find(|r| r.group == group).map(|r| r.why.clone()).unwrap_or_default();
                out.push(CallAction::Note { text: super::words::join_wait_words(&why, wait) });
                return;
            }
        }
        // A 1:1 call ringing us: joining instead declines it.
        self.decline_direct(now, out);
        self.rings.retain(|r| r.group != group);
        self.quiet_if_done(out);
        match &self.live {
            Some(l) if l.group == group => {}
            // Discord's switch: leave, then join once it's let go.
            Some(_) => {
                self.switch_to = Some(Switch { group, stage, ring, at: now });
                out.push(CallAction::Leave);
            }
            None => {
                self.stage = stage;
                let muted = self.listener_of_stage();
                self.hands.clear();
                self.speaking.clear();
                self.asked.clear();
                self.requests = None;
                self.live = Some(GroupLive { group, phase: GroupCallPhase::Connecting, people: vec![], mute: MuteState::new(muted) });
                self.ring_on_join = ring.then_some(group);
                out.push(CallAction::Join { group, muted });
            }
        }
    }

    /// A 1:1 call ringing us gives way to the call we're joining.
    fn decline_direct(&mut self, now: u64, out: &mut Vec<CallAction>) {
        if self.direct.live.as_ref().is_some_and(|l| l.ringing_us()) {
            self.direct.hangup(now, out);
            self.quiet_if_done(out);
        }
    }

    /// The call server turned `group`'s join down: Join waits, longer
    /// after each refusal in a row (an old one is forgotten).
    fn note_refusal(&mut self, group: GroupId, reason: &str, now: u64) {
        self.refused.retain(|r| now < r.until.saturating_add(REFUSAL_FORGET_MS));
        let why = super::words::group_end_words(reason).unwrap_or_default();
        let times = self.refused.iter().find(|r| r.group == group).map_or(0, |r| r.times) + 1;
        self.refused.retain(|r| r.group != group);
        self.refused.push(Refused { group, times, until: now.saturating_add(join_wait_ms(times)), why });
    }

    /// The stage we hold says we're in its audience (with or without a call).
    fn listener_of_stage(&self) -> bool {
        self.stage.as_ref().is_some_and(|s| !s.speakers.contains(&self.me))
    }

    fn clear(&mut self) {
        self.live = None;
        self.hands.clear();
        self.speaking.clear();
        self.asked.clear();
        self.stage = None;
        self.requests = None;
    }

    /// The ringtone stops once nothing rings out loud: no group ring, and
    /// no 1:1 call ringing us.
    fn quiet_if_done(&mut self, out: &mut Vec<CallAction>) {
        if self.rings.is_empty() && !self.direct.ringing_loud() && self.alerting {
            self.alerting = false;
            out.push(CallAction::StopRinging);
        }
    }

    fn change_mute(&mut self, f: impl FnOnce(&mut MuteState), out: &mut Vec<CallAction>) {
        let Some(l) = self.live.as_mut() else { return };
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

    /// A stage's rules, each time something changes: a listener's
    /// microphone stays off, a speaker's hand comes down, and a
    /// moderator's app asks each listener who's talking to mute (again
    /// every [`ASK_AGAIN_MS`] while they still are).
    fn keep_stage(&mut self, now: u64, out: &mut Vec<CallAction>) {
        let Some(l) = &self.live else { return };
        let Some(stage) = self.stage.clone() else { return };
        if !stage.speakers.contains(&self.me) {
            if !l.mute.muted() {
                self.change_mute(|m| m.set_muted(true), out);
            }
        } else if self.hands.contains(&self.me) && !out.contains(&CallAction::RaiseHand { raise: false }) {
            // Until the hands we hear back say it's down.
            out.push(CallAction::RaiseHand { raise: false });
        }
        if !stage.moderator {
            return;
        }
        let Some(l) = &self.live else { return };
        let talking = super::stage_to_mute(&stage.speakers.iter().map(|a| a.0.clone()).collect::<Vec<_>>(), &l.people);
        self.asked.retain(|(a, _)| talking.contains(a));
        for who in talking {
            match self.asked.iter_mut().find(|(a, _)| *a == who) {
                Some((_, at)) if now.saturating_sub(*at) < ASK_AGAIN_MS => {}
                Some((_, at)) => {
                    *at = now;
                    out.push(CallAction::RemoteMute { who });
                }
                None => {
                    self.asked.push((who.clone(), now));
                    out.push(CallAction::RemoteMute { who });
                }
            }
        }
    }
}

/// One entry per person, from the call's devices (someone may be in it
/// on two): muted only if every device of theirs is, their video from the
/// device presenting, else one with its camera on, else the first. Us
/// left out.
pub fn people_of(devices: &[CallPerson], me: &Aci) -> Vec<CallPerson> {
    let rank = |p: &CallPerson| if p.presenting { 2 } else if p.video { 1 } else { 0 };
    let mut out: Vec<CallPerson> = vec![];
    for d in devices.iter().filter(|d| d.who != *me && !d.who.0.is_empty()) {
        match out.iter_mut().find(|p| p.who == d.who) {
            None => out.push(d.clone()),
            Some(p) => {
                let muted = p.muted && d.muted;
                if rank(d) > rank(p) {
                    *p = d.clone();
                }
                p.muted = muted;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn aci(s: &str) -> Aci {
        Aci(s.into())
    }
    fn g(n: u8) -> GroupId {
        GroupId([n; 32])
    }
    fn person(who: &str, muted: bool) -> CallPerson {
        CallPerson { who: aci(who), muted, demux: who.len() as u32, ..Default::default() }
    }
    fn stage(speakers: &[&str], moderator: bool) -> Option<Stage> {
        Some(Stage { speakers: speakers.iter().map(|s| aci(s)).collect(), moderator })
    }
    fn none() -> Around {
        Around::default()
    }
    /// In `group`'s call, joined.
    fn joined(s: &mut GroupCallState, group: GroupId, st: Option<Stage>) -> Vec<CallAction> {
        let mut out = s.on_input(CallInput::Join { group, stage: st, ring: false }, &none(), 0);
        out.extend(s.on_event(&CallEvent::Group { group, phase: GroupCallPhase::Joined }, &none(), 0));
        out
    }

    /// Which actions start a call of ours, and with the microphone off.
    #[test]
    fn what_begins_a_call() {
        let call = 7;
        assert_eq!(CallAction::Join { group: g(1), muted: true }.begins(), Some(true));
        assert_eq!(CallAction::Join { group: g(1), muted: false }.begins(), Some(false));
        assert_eq!(CallAction::Accept { call }.begins(), Some(false));
        assert_eq!(CallAction::SetMuted { muted: true }.begins(), None);
        assert_eq!(CallAction::Hangup.begins(), None);
    }

    #[test]
    fn a_stage_listener_joins_muted_and_may_not_talk_or_send_video() {
        let mut s = GroupCallState::new(aci("me"));
        let out = s.on_input(CallInput::Join { group: g(1), stage: stage(&["ada"], false), ring: false }, &none(), 0);
        assert_eq!(out, vec![CallAction::Join { group: g(1), muted: true }], "the microphone is never on, not for a moment");
        assert!(s.listener() && !s.can_send_video());
        assert_eq!(s.video_refusal(false), Some(LISTENER_CAMERA.text()));
        assert_eq!(s.video_refusal(true), Some(LISTENER_SCREEN.text()));
        assert!(s.on_event(&CallEvent::Group { group: g(1), phase: GroupCallPhase::Joined }, &none(), 0).is_empty());
        assert_eq!(s.on_input(CallInput::ToggleMute, &none(), 0), vec![CallAction::Note { text: LISTENER_TALK.text().into() }]);
        assert!(s.live.as_ref().unwrap().mute.mic_off());
        // Deafening and back leaves the microphone off.
        s.on_input(CallInput::ToggleDeafen, &none(), 0);
        assert_eq!(s.on_input(CallInput::ToggleDeafen, &none(), 0), vec![CallAction::SetDeafened { deafened: false }]);
        assert!(s.live.as_ref().unwrap().mute.mic_off());
    }

    #[test]
    fn a_speaker_talks_and_a_plain_voice_channel_joins_unmuted() {
        let mut s = GroupCallState::new(aci("me"));
        assert_eq!(joined(&mut s, g(1), stage(&["me"], false)), vec![CallAction::Join { group: g(1), muted: false }]);
        assert!(s.can_send_video() && s.video_refusal(false).is_none());
        let mut v = GroupCallState::new(aci("me"));
        assert_eq!(joined(&mut v, g(2), None), vec![CallAction::Join { group: g(2), muted: false }]);
        assert_eq!(v.on_input(CallInput::ToggleMute, &none(), 0), vec![CallAction::SetMuted { muted: true }]);
    }

    #[test]
    fn a_demoted_speaker_is_muted_at_once_and_stops_video() {
        let mut s = GroupCallState::new(aci("me"));
        joined(&mut s, g(1), stage(&["me"], false));
        let out = s.on_input(CallInput::StageChanged { stage: stage(&["ada"], false) }, &none(), 1);
        assert_eq!(out, vec![CallAction::StopVideo, CallAction::SetMuted { muted: true }]);
        assert!(s.live.as_ref().unwrap().mute.mic_off() && !s.can_send_video());
        // Brought back up: may talk again, but stays muted till they unmute.
        assert!(s.on_input(CallInput::StageChanged { stage: stage(&["ada", "me"], false) }, &none(), 2).is_empty());
        assert_eq!(s.on_input(CallInput::ToggleMute, &none(), 3), vec![CallAction::SetMuted { muted: false }]);
    }

    #[test]
    fn a_speakers_hand_comes_down() {
        let mut s = GroupCallState::new(aci("me"));
        joined(&mut s, g(1), stage(&["ada"], false));
        assert_eq!(s.on_input(CallInput::ToggleHand, &none(), 0), vec![CallAction::RaiseHand { raise: true }]);
        s.on_event(&CallEvent::RaisedHands { group: g(1), hands: vec![aci("me")] }, &none(), 0);
        assert_eq!(s.on_input(CallInput::ToggleHand, &none(), 0), vec![CallAction::RaiseHand { raise: false }]);
        let out = s.on_input(CallInput::StageChanged { stage: stage(&["ada", "me"], false) }, &none(), 0);
        assert_eq!(out, vec![CallAction::RaiseHand { raise: false }]);
    }

    #[test]
    fn a_moderator_asks_talking_listeners_to_mute_and_again_later() {
        let mut s = GroupCallState::new(aci("me"));
        joined(&mut s, g(1), stage(&["me", "ada"], true));
        let people = vec![person("ada", false), person("bo", false), person("cy", true)];
        let out = s.on_event(&CallEvent::GroupPeople { group: g(1), people: people.clone() }, &none(), 1000);
        assert_eq!(out, vec![CallAction::RemoteMute { who: aci("bo") }]);
        // Not again at once…
        assert!(s.on_event(&CallEvent::GroupPeople { group: g(1), people: people.clone() }, &none(), 2000).is_empty());
        assert!(s.on_input(CallInput::Tick, &none(), 5999).is_empty());
        // …but after a while, if they're still talking.
        assert_eq!(s.on_input(CallInput::Tick, &none(), 6000), vec![CallAction::RemoteMute { who: aci("bo") }]);
        // Ada taken down: asked at once.
        let out = s.on_input(CallInput::StageChanged { stage: stage(&["me"], true) }, &none(), 6100);
        assert_eq!(out, vec![CallAction::RemoteMute { who: aci("ada") }]);
        // Bo mutes: forgotten, so talking again asks at once.
        let quiet = vec![person("ada", true), person("bo", true)];
        assert!(s.on_event(&CallEvent::GroupPeople { group: g(1), people: quiet }, &none(), 6200).is_empty());
        let loud = vec![person("ada", true), person("bo", false)];
        assert_eq!(s.on_event(&CallEvent::GroupPeople { group: g(1), people: loud }, &none(), 6300), vec![CallAction::RemoteMute { who: aci("bo") }]);
    }

    #[test]
    fn not_a_moderator_asks_nobody() {
        let mut s = GroupCallState::new(aci("me"));
        joined(&mut s, g(1), stage(&["me"], false));
        assert!(s.on_event(&CallEvent::GroupPeople { group: g(1), people: vec![person("bo", false)] }, &none(), 0).is_empty());
    }

    #[test]
    fn muted_by_someone() {
        let mut s = GroupCallState::new(aci("me"));
        joined(&mut s, g(1), None);
        let out = s.on_event(&CallEvent::MutedBy { group: g(1), by: aci("ada") }, &none(), 0);
        assert_eq!(out, vec![CallAction::SetMuted { muted: true }, CallAction::MutedBy { by: aci("ada") }]);
        assert!(s.live.as_ref().unwrap().mute.muted());
        // Another call's: not ours.
        assert!(s.on_event(&CallEvent::MutedBy { group: g(2), by: aci("ada") }, &none(), 0).is_empty());
    }

    #[test]
    fn speaking_leaves_out_the_muted() {
        let mut s = GroupCallState::new(aci("me"));
        joined(&mut s, g(1), None);
        s.on_event(&CallEvent::GroupPeople { group: g(1), people: vec![person("ada", false), person("bo", true)] }, &none(), 0);
        s.on_event(&CallEvent::Speaking { group: g(1), who: vec![aci("ada"), aci("bo"), aci("me")] }, &none(), 0);
        assert_eq!(s.speaking_now(), vec![aci("ada"), aci("me")]);
        s.on_input(CallInput::ToggleMute, &none(), 0);
        assert_eq!(s.speaking_now(), vec![aci("ada")]);
    }

    #[test]
    fn the_stage_in_order() {
        let mut s = GroupCallState::new(aci("me"));
        joined(&mut s, g(1), stage(&["ada"], false));
        s.on_event(&CallEvent::GroupPeople { group: g(1), people: vec![person("ada", false), person("bo", true), person("cy", true)] }, &none(), 0);
        s.on_event(&CallEvent::RaisedHands { group: g(1), hands: vec![aci("cy"), aci("me")] }, &none(), 0);
        assert_eq!(s.stage_order(), (vec![aci("ada")], vec![aci("cy"), aci("me"), aci("bo")]));
    }

    #[test]
    fn switching_leaves_then_joins() {
        let mut s = GroupCallState::new(aci("me"));
        joined(&mut s, g(1), None);
        let out = s.on_input(CallInput::Join { group: g(2), stage: stage(&["ada"], false), ring: false }, &none(), 10);
        assert_eq!(out, vec![CallAction::Leave]);
        let out = s.on_event(&CallEvent::Group { group: g(1), phase: GroupCallPhase::Left }, &none(), 20);
        assert_eq!(out, vec![CallAction::Over { group: g(1), words: None }, CallAction::Join { group: g(2), muted: true }]);
        assert!(s.in_group(&g(2)) && s.listener());
        // Leaving cancels a switch; a stuck one goes ahead after a while.
        s.on_event(&CallEvent::Group { group: g(2), phase: GroupCallPhase::Joined }, &none(), 30);
        s.on_input(CallInput::Join { group: g(3), stage: None, ring: false }, &none(), 40);
        assert!(s.on_input(CallInput::Tick, &none(), 40 + SWITCH_WAIT_MS - 1).is_empty());
        assert_eq!(s.on_input(CallInput::Tick, &none(), 40 + SWITCH_WAIT_MS), vec![CallAction::Join { group: g(3), muted: false }]);
        s.on_input(CallInput::Join { group: g(4), stage: None, ring: false }, &none(), 50);
        s.on_input(CallInput::Leave, &none(), 51);
        assert!(s.switch_to.is_none());
    }

    #[test]
    fn a_one_to_one_call_comes_first() {
        let mut s = GroupCallState::new(aci("me"));
        let busy = Around { direct: true, ..Default::default() };
        let out = s.on_input(CallInput::Join { group: g(1), stage: None, ring: false }, &busy, 0);
        assert_eq!(out, vec![CallAction::Note { text: HANG_UP_FIRST.text().into() }]);
        assert!(!s.in_call());
    }

    #[test]
    fn a_call_we_start_rings_once_joined() {
        let mut s = GroupCallState::new(aci("me"));
        s.on_input(CallInput::Join { group: g(1), stage: None, ring: true }, &none(), 0);
        assert!(s.on_event(&CallEvent::Group { group: g(1), phase: GroupCallPhase::Joining }, &none(), 0).is_empty());
        assert_eq!(s.on_event(&CallEvent::Group { group: g(1), phase: GroupCallPhase::Joined }, &none(), 0), vec![CallAction::RingGroup]);
        assert!(s.on_event(&CallEvent::Group { group: g(1), phase: GroupCallPhase::Joined }, &none(), 0).is_empty());
        // A call link's, joined by the app.
        let mut l = GroupCallState::new(aci("me"));
        assert!(l.on_input(CallInput::Joining { group: g(9) }, &none(), 0).is_empty());
        assert!(l.in_group(&g(9)) && l.can_send_video());
        l.on_input(CallInput::JoinFailed { group: g(9) }, &none(), 0);
        assert!(!l.in_call());
        // Failing to join: no ring later.
        let mut t = GroupCallState::new(aci("me"));
        t.on_input(CallInput::Join { group: g(1), stage: None, ring: true }, &none(), 0);
        t.on_input(CallInput::JoinFailed { group: g(1) }, &none(), 0);
        assert!(!t.in_call() && t.ring_on_join.is_none());
    }

    #[test]
    fn an_ended_call_says_why() {
        let mut s = GroupCallState::new(aci("me"));
        joined(&mut s, g(1), None);
        let out = s.on_event(&CallEvent::Group { group: g(1), phase: GroupCallPhase::Ended("Timeout".into()) }, &none(), 0);
        assert!(matches!(&out[..], [CallAction::Over { words: Some(_), .. }]), "{out:?}");
        assert!(!s.in_call());
    }

    fn ended(group: GroupId, reason: &str) -> CallEvent {
        CallEvent::Group { group, phase: GroupCallPhase::Ended(reason.into()) }
    }
    fn join(group: GroupId) -> CallInput {
        CallInput::Join { group, stage: None, ring: false }
    }

    /// The call server turns a join down (a 400, as the desktop saw): we're
    /// told why, and Join waits, longer each time, with no new attempt
    /// asked of the engine meanwhile. Once let in, it's forgotten.
    #[test]
    fn a_refused_join_waits_before_trying_again() {
        let mut s = GroupCallState::new(aci("me"));
        assert_eq!(s.on_input(join(g(1)), &none(), 0), vec![CallAction::Join { group: g(1), muted: false }]);
        let out = s.on_event(&ended(g(1), "SfuClientFailedToJoin/400"), &none(), 1_000);
        let why = "Couldn't join: Signal's call server refused the request (400)";
        assert_eq!(out, vec![CallAction::Over { group: g(1), words: Some(why.into()) }]);
        assert!(!s.in_call());
        // Pressed again at once (the retry storm): words, and nothing for the engine.
        for at in [1_001, 3_000, 5_999] {
            let out = s.on_input(join(g(1)), &none(), at);
            assert_eq!(out, vec![CallAction::Note { text: crate::calls::words::join_wait_words(why, 6_000 - at) }], "at {at}");
            assert!(!s.in_call() && !s.busy());
        }
        assert_eq!(s.join_wait(&g(1), 5_000), Some(1_000));
        // Another group's call isn't held up.
        let mut s2 = GroupCallState::new(aci("me"));
        s2.on_event(&ended(g(1), "SfuClientFailedToJoin/400"), &none(), 0);
        assert_eq!(s2.on_input(join(g(2)), &none(), 1), vec![CallAction::Join { group: g(2), muted: false }]);
        // Nor is switching away from a call to a refused one: it stays put.
        assert!(matches!(&s2.on_input(join(g(1)), &none(), 2)[..], [CallAction::Note { .. }]));
        assert!(s2.in_group(&g(2)) && s2.switch_to.is_none());
        // After the wait: one try. Refused again: twice as long.
        assert_eq!(s.on_input(join(g(1)), &none(), 6_000), vec![CallAction::Join { group: g(1), muted: false }]);
        s.on_event(&ended(g(1), "SfuClientFailedToJoin/400"), &none(), 7_000);
        assert_eq!(s.join_wait(&g(1), 7_000), Some(10_000));
        assert!(matches!(&s.on_input(join(g(1)), &none(), 16_999)[..], [CallAction::Note { .. }]));
        assert_eq!(s.on_input(join(g(1)), &none(), 17_000), vec![CallAction::Join { group: g(1), muted: false }]);
        // Let in: forgotten, so the next refusal waits from the start.
        s.on_event(&CallEvent::Group { group: g(1), phase: GroupCallPhase::Joined }, &none(), 18_000);
        assert!(s.refused.is_empty());
        s.on_event(&ended(g(1), "SfuClientFailedToJoin/403"), &none(), 20_000);
        assert_eq!(s.join_wait(&g(1), 20_000), Some(JOIN_WAIT_MS));
        assert_eq!(s.refused[0].why, "Couldn't join: Signal's call server didn't let you in (403)");
    }

    #[test]
    fn join_waits_grow_and_old_refusals_are_forgotten() {
        assert_eq!((1..=7).map(join_wait_ms).collect::<Vec<_>>(), [5_000, 10_000, 20_000, 40_000, 80_000, 120_000, 120_000]);
        assert_eq!(join_wait_ms(u32::MAX), JOIN_WAIT_MAX_MS);
        let mut s = GroupCallState::new(aci("me"));
        s.on_event(&ended(g(1), "SfuClientFailedToJoin"), &none(), 0);
        s.on_event(&ended(g(1), "SfuClientFailedToJoin"), &none(), 10_000);
        assert_eq!(s.refused[0].times, 2);
        // Long after its wait: the next refusal starts over.
        s.on_event(&ended(g(1), "SfuClientFailedToJoin"), &none(), 10_000 + 10_000 + REFUSAL_FORGET_MS);
        assert_eq!(s.refused[0].times, 1);
        assert_eq!(s.refused.len(), 1);
    }

    /// The phones' engines say only RingRTC's reason; the desktop's engine
    /// used to say Left before Ended. Both still wait. Calls that end for
    /// other reasons don't.
    #[test]
    fn refusals_however_they_come() {
        let mut s = GroupCallState::new(aci("me"));
        s.on_input(join(g(1)), &none(), 0);
        let out = s.on_event(&ended(g(1), "SfuClientFailedToJoin"), &none(), 10);
        assert_eq!(out, vec![CallAction::Over { group: g(1), words: Some("Couldn't connect to the call".into()) }]);
        assert!(s.join_wait(&g(1), 10).is_some());
        let mut t = GroupCallState::new(aci("me"));
        t.on_input(join(g(1)), &none(), 0);
        t.on_event(&CallEvent::Group { group: g(1), phase: GroupCallPhase::Left }, &none(), 10);
        assert!(t.on_event(&ended(g(1), "SfuClientFailedToJoin/400"), &none(), 11).is_empty(), "not ours any more");
        assert!(matches!(&t.on_input(join(g(1)), &none(), 12)[..], [CallAction::Note { .. }]));
        for reason in ["IceFailedAfterConnected", "Timeout", "DeviceExplicitlyDisconnected", "HasMaxDevices"] {
            let mut u = GroupCallState::new(aci("me"));
            joined(&mut u, g(1), None);
            u.on_event(&ended(g(1), reason), &none(), 10);
            assert_eq!(u.on_input(join(g(1)), &none(), 11), vec![CallAction::Join { group: g(1), muted: false }], "{reason}");
        }
    }

    fn ring(group: GroupId, ring: i64, from: &str, update: RingUpdate) -> CallEvent {
        CallEvent::GroupRing { group, ring, from: aci(from), update }
    }

    #[test]
    fn rings_show_and_go() {
        let mut s = GroupCallState::new(aci("me"));
        let out = s.on_event(&ring(g(1), 7, "ada", RingUpdate::Requested), &none(), 100);
        assert_eq!(out, vec![CallAction::Ringing { group: g(1), from: aci("ada") }]);
        assert_eq!(s.ring_card().map(|r| r.ring), Some(7));
        // Cancelled: gone, the ringtone stops.
        assert_eq!(s.on_event(&ring(g(1), 7, "ada", RingUpdate::Cancelled), &none(), 200), vec![CallAction::StopRinging]);
        assert!(s.ring_card().is_none());
        // Declined.
        s.on_event(&ring(g(1), 8, "ada", RingUpdate::Requested), &none(), 300);
        assert_eq!(s.on_input(CallInput::DeclineRing { group: g(1) }, &none(), 400), vec![CallAction::DeclineRing { group: g(1), ring: 8 }, CallAction::StopRinging]);
        // Unanswered: let go after a minute.
        s.on_event(&ring(g(1), 9, "ada", RingUpdate::Requested), &none(), 1000);
        assert!(s.on_input(CallInput::Tick, &none(), 1000 + RING_FOR_MS - 1).is_empty());
        assert_eq!(s.on_input(CallInput::Tick, &none(), 1000 + RING_FOR_MS), vec![CallAction::StopRinging]);
        // Answered: joins, and stops ringing.
        s.on_event(&ring(g(2), 10, "bo", RingUpdate::Requested), &none(), 2000);
        let out = s.on_input(CallInput::Join { group: g(2), stage: None, ring: false }, &none(), 2001);
        assert_eq!(out, vec![CallAction::StopRinging, CallAction::Join { group: g(2), muted: false }]);
    }

    /// A ring rings once: the same ring said again (a message delivered
    /// twice), while it shows or once it's over, neither rings nor shows.
    #[test]
    fn a_ring_rings_once() {
        let mut s = GroupCallState::new(aci("me"));
        assert_eq!(s.on_event(&ring(g(1), 7, "ada", RingUpdate::Requested), &none(), 100), vec![CallAction::Ringing { group: g(1), from: aci("ada") }]);
        assert!(s.on_event(&ring(g(1), 7, "ada", RingUpdate::Requested), &none(), 200).is_empty(), "said twice");
        assert_eq!(s.ring_card().map(|r| r.at), Some(100), "still the first, running out a minute after it");
        s.on_input(CallInput::DeclineRing { group: g(1) }, &none(), 300);
        assert!(s.on_event(&ring(g(1), 7, "ada", RingUpdate::Requested), &none(), 400).is_empty(), "declined");
        s.on_event(&ring(g(1), 8, "ada", RingUpdate::Requested), &none(), 500);
        s.on_input(CallInput::Tick, &none(), 500 + RING_FOR_MS);
        assert!(s.on_event(&ring(g(1), 8, "ada", RingUpdate::Requested), &none(), 500 + RING_FOR_MS).is_empty(), "run out");
        assert!(s.ring_card().is_none() && !s.alerting);
        // A new ring is another.
        assert_eq!(s.on_event(&ring(g(1), 9, "ada", RingUpdate::Requested), &none(), 70_000).len(), 1);
        // Remembered, the last few.
        for n in 0..2 * RUNG_KEPT as i64 {
            s.on_event(&ring(g(2), 100 + n, "bo", RingUpdate::Requested), &none(), 80_000);
        }
        assert_eq!(s.rung.len(), RUNG_KEPT);
        assert_eq!(s.rung.last(), Some(&ring_key(&g(2), 99 + 2 * RUNG_KEPT as i64)));
    }

    /// The ring's notification: one for each ring, its key the same for as
    /// long as it rings; none on Do Not Disturb.
    #[test]
    fn the_ring_notice_keeps_its_key() {
        let mut s = GroupCallState::new(aci("me"));
        assert!(s.ring_notice().is_none());
        s.on_event(&ring(g(1), -7, "ada", RingUpdate::Requested), &none(), 1_000);
        let n = s.ring_notice().unwrap();
        assert_eq!((n.card, n.key.as_str(), n.since, n.until), (Card::Ring, ring_key(&g(1), -7).as_str(), 1_000, 1_000 + RING_FOR_MS));
        s.on_input(CallInput::Tick, &none(), 2_000);
        assert_eq!(s.ring_notice(), Some(n.clone()), "the same as it rings");
        // A 1:1 call over it: its own, by its id; declined, the ring's back.
        s.on_event(&CallEvent::Phase { peer: aci("bo"), call: u64::MAX, phase: super::super::CallPhase::Incoming { video: false } }, &none(), 3_000);
        let d = s.ring_notice().unwrap();
        assert_eq!((d.card, d.key, d.since, d.until), (Card::Incoming, call_key(u64::MAX), 3_000, 3_000 + DIRECT_RING_FOR_MS));
        s.on_input(CallInput::Hangup, &none(), 4_000);
        assert_eq!(s.ring_notice(), Some(n));
        s.on_input(CallInput::DeclineRing { group: g(1) }, &none(), 5_000);
        assert!(s.ring_notice().is_none());
        let mut d = GroupCallState::new(aci("me"));
        d.on_event(&ring(g(1), 1, "ada", RingUpdate::Requested), &Around { dnd: true, ..Default::default() }, 0);
        assert!(d.ring_card().is_some() && d.ring_notice().is_none());
    }

    /// What rings now, each by its key: a notification stays while its
    /// ring's key is here, and goes with exactly that ring.
    #[test]
    fn what_rings_by_key() {
        use super::super::CallPhase;
        let mut s = GroupCallState::new(aci("me"));
        assert!(s.ringing_keys().is_empty());
        s.on_event(&ring(g(1), 7, "ada", RingUpdate::Requested), &none(), 1_000);
        s.on_event(&ring(g(2), 8, "bo", RingUpdate::Requested), &none(), 1_100);
        let incoming = |call| CallEvent::Phase { peer: aci("cy"), call, phase: CallPhase::Incoming { video: false } };
        s.on_event(&incoming(5), &none(), 1_200);
        assert_eq!(s.ringing_keys(), vec![call_key(5), ring_key(&g(1), 7), ring_key(&g(2), 8)]);
        // Taken on another of our devices: that ring alone goes.
        s.on_event(&ring(g(1), 7, "ada", RingUpdate::AcceptedElsewhere), &none(), 1_300);
        assert_eq!(s.ringing_keys(), vec![call_key(5), ring_key(&g(2), 8)]);
        // The 1:1 call answered on another device: no longer ringing us.
        s.on_event(&CallEvent::Phase { peer: aci("cy"), call: 5, phase: CallPhase::Ended("RemoteHangupAccepted".into()) }, &none(), 1_400);
        assert_eq!(s.ringing_keys(), vec![ring_key(&g(2), 8)]);
        // Answered here: joining it, nothing rings.
        s.on_input(CallInput::Join { group: g(2), stage: None, ring: false }, &none(), 1_500);
        assert!(s.ringing_keys().is_empty());
        // A 1:1 call answered here: no longer ringing us either.
        let mut t = GroupCallState::new(aci("me"));
        t.on_event(&incoming(6), &none(), 0);
        assert_eq!(t.ringing_keys(), vec![call_key(6)]);
        t.on_input(CallInput::Accept, &none(), 10);
        assert!(t.ringing_keys().is_empty());
    }

    #[test]
    fn rings_that_never_show() {
        let mut s = GroupCallState::new(aci("me"));
        let blocked = Around { blocked: vec![aci("eve")], ..Default::default() };
        assert!(s.on_event(&ring(g(1), 1, "eve", RingUpdate::Requested), &blocked, 0).is_empty());
        assert!(s.ring_card().is_none(), "someone we've blocked doesn't ring");
        let held = Around { held: true, ..Default::default() };
        assert!(s.on_event(&ring(g(1), 4, "ada", RingUpdate::Requested), &held, 0).is_empty());
        assert!(s.ring_card().is_none(), "a notification profile holds it back");
        assert!(s.on_event(&ring(g(1), 2, "me", RingUpdate::Requested), &none(), 0).is_empty());
        assert!(s.ring_card().is_none(), "our own ring, from another device");
        joined(&mut s, g(3), None);
        assert!(s.on_event(&ring(g(3), 3, "ada", RingUpdate::Requested), &none(), 0).is_empty());
        assert!(s.ring_card().is_none(), "a call we're in");
    }

    #[test]
    fn rings_while_in_a_call_or_under_do_not_disturb() {
        let mut s = GroupCallState::new(aci("me"));
        joined(&mut s, g(1), None);
        let out = s.on_event(&ring(g(2), 1, "ada", RingUpdate::Requested), &none(), 0);
        assert_eq!(out, vec![CallAction::Ringing { group: g(2), from: aci("ada") }], "shows, as Discord's do");
        // Joining it switches.
        assert_eq!(s.on_input(CallInput::Join { group: g(2), stage: None, ring: false }, &none(), 1), vec![CallAction::StopRinging, CallAction::Leave]);
        let mut d = GroupCallState::new(aci("me"));
        let dnd = Around { dnd: true, ..Default::default() };
        assert!(d.on_event(&ring(g(2), 1, "ada", RingUpdate::Requested), &dnd, 0).is_empty(), "silent");
        assert!(d.ring_card().is_some(), "but the card shows");
        assert!(d.on_event(&ring(g(2), 1, "ada", RingUpdate::Cancelled), &dnd, 0).is_empty(), "nothing to stop");
    }

    #[test]
    fn people_of_devices() {
        let d = |who: &str, muted: bool, demux: u32, video: bool, presenting: bool| CallPerson { who: aci(who), muted, demux, video, presenting };
        let devices = vec![d("ada", true, 1, false, false), d("me", false, 2, true, false), d("ada", false, 3, true, false), d("bo", true, 4, false, false), d("bo", true, 5, true, true), d("", false, 6, false, false)];
        assert_eq!(people_of(&devices, &aci("me")), vec![d("ada", false, 3, true, false), d("bo", true, 5, true, true)]);
    }

    #[test]
    fn state_round_trips_as_json() {
        let mut s = GroupCallState::new(aci("me"));
        joined(&mut s, g(1), stage(&["ada"], true));
        s.on_event(&ring(g(2), 1, "ada", RingUpdate::Requested), &none(), 0);
        s.on_event(&ended(g(3), "SfuClientFailedToJoin/400"), &none(), 0);
        let json = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<GroupCallState>(&json).unwrap(), s);
    }

    /// A call on our own link: who asks, in the order they asked, and only
    /// those the button was drawn for are answered.
    #[test]
    fn asking_to_join_our_links_call() {
        let (g, me) = (GroupId([9; 32]), Aci("me".into()));
        let a = |n: &str| Aci(n.into());
        let around = Around::default();
        let mut s = GroupCallState::new(me);
        let ask = |who: &[&str]| CallEvent::JoinRequests { group: g, who: who.iter().map(|w| a(w)).collect() };
        s.on_event(&ask(&["ada"]), &around, 0);
        assert_eq!(s.requests, None, "not in it");
        s.on_input(CallInput::Joining { group: g }, &around, 0);
        s.on_event(&CallEvent::Group { group: g, phase: GroupCallPhase::Waiting }, &around, 1);
        assert_eq!(s.live.as_ref().unwrap().phase, GroupCallPhase::Waiting);
        s.on_event(&CallEvent::Group { group: g, phase: GroupCallPhase::Joined }, &around, 2);
        assert!(s.on_input(CallInput::RemoveFromCall { who: a("ada"), block: false }, &around, 2).is_empty(), "not our link, that we know");
        s.on_event(&ask(&[]), &around, 2);
        s.on_event(&ask(&["cy", "ada", "me"]), &around, 3);
        s.on_event(&ask(&["ada", "bo", "cy"]), &around, 4);
        assert_eq!(s.requests, Some(vec![a("cy"), a("ada"), a("bo")]));
        // "All" was drawn for two, one of them gone since.
        let all = CallInput::AnswerRequests { who: vec![a("cy"), a("dee")], let_in: true };
        assert_eq!(s.on_input(all.clone(), &around, 5), [CallAction::AnswerRequest { who: a("cy"), let_in: true }]);
        assert!(s.on_input(all, &around, 5).is_empty(), "once");
        assert_eq!(s.on_input(CallInput::AnswerRequests { who: vec![a("bo")], let_in: false }, &around, 6), [CallAction::AnswerRequest { who: a("bo"), let_in: false }]);
        assert_eq!(s.requests, Some(vec![a("ada")]));
        // Out goes someone who's in it, nobody else.
        s.on_event(&CallEvent::GroupPeople { group: g, people: vec![CallPerson { who: a("cy"), ..Default::default() }] }, &around, 7);
        assert_eq!(s.on_input(CallInput::RemoveFromCall { who: a("cy"), block: true }, &around, 8), [CallAction::RemoveFromCall { who: a("cy"), block: true }]);
        assert!(!s.can_remove(&a("ada")));
        s.on_event(&CallEvent::Group { group: g, phase: GroupCallPhase::Left }, &around, 9);
        assert_eq!(s.requests, None);
    }
}
