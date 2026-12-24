//! Calls as the apps see them, whatever places them: RingRTC (the
//! guild-calls crate) with real Signal, or [`DemoCalls`] acting them out.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use tokio::sync::broadcast;

use crate::backend::{BackendEvent, CallUpdate};
use crate::client::Client;
use crate::ids::{self, Aci, GroupId};

pub mod call_log;
pub mod direct;
mod demo_links;
pub use demo_links::their_demo_link;
pub mod door;
pub mod links;
mod mute;
pub mod screen;
pub mod session;
pub mod words;
pub use call_log::CallLog;
pub use mute::MuteState;
pub use direct::{DirectCall, DirectEnded, DirectLive, DirectPhase};
pub use session::{people_of, Around, CallAction, CallInput, Card, GroupCallState, Stage};

/// Where a call is.
/// Signal's call server (SFU), where group calls happen.
pub const SIGNAL_SFU: &str = "https://sfu.voip.signal.org";

/// How often a group's call is looked into while the call server answers
/// (each look is a request to it).
pub const PEEK_EVERY_MS: u64 = 30_000;
/// The longest wait between looks at a group's call that keep failing.
pub const PEEK_WAIT_MAX_MS: u64 = 600_000;

/// How long to wait before looking into a group's call again, after
/// `failures` looks in a row failed: twice as long after each, so a call
/// server that turns us away isn't asked every 30 s for ever.
pub fn peek_wait_ms(failures: u32) -> u64 {
    PEEK_EVERY_MS.saturating_mul(1 << failures.min(10)).min(PEEK_WAIT_MAX_MS)
}

/// Signal rings a group chat's members when its call starts, for groups
/// this big or smaller (us included); never a server's channel.
pub const RING_MAX_MEMBERS: usize = 16;

/// Whether starting a group chat's call with `members` (us included)
/// rings them: 2 to [`RING_MAX_MEMBERS`], as Signal's apps ring.
pub fn rings_members(members: usize) -> bool {
    (2..=RING_MAX_MEMBERS).contains(&members)
}

/// RingRTC's reason when the call server didn't let us join.
pub const JOIN_FAILED: &str = "SfuClientFailedToJoin";

/// The reason for a join the call server answered with `status` (an HTTP
/// error): RingRTC's own reason doesn't carry it, so the engine adds the
/// status it saw ("SfuClientFailedToJoin/400").
pub fn refused_reason(status: u16) -> String {
    format!("{JOIN_FAILED}/{status}")
}

/// The call server's status in such a reason.
pub fn refused_status(reason: &str) -> Option<u16> {
    reason.strip_prefix(JOIN_FAILED)?.strip_prefix('/')?.parse().ok()
}

/// A join the call server turned down (or never answered), with or
/// without its status: joining again waits (see `GroupCallState`).
pub fn join_refused(reason: &str) -> bool {
    reason == JOIN_FAILED || refused_status(reason).is_some()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallPhase {
    /// Someone is calling us: accept or hang up.
    Incoming { video: bool },
    /// We're calling them.
    Outgoing { video: bool },
    /// Connected and ringing: nobody has answered yet.
    Ringing,
    Connecting,
    /// Answered: talking.
    Connected,
    /// Over, with the engine's reason (`LocalHangup`, `RemoteHangup`,
    /// `Timeout`, `RemoteHangupAccepted` when another of our devices took
    /// it, and so on).
    Ended(String),
    /// An offer turned away (too old, both calling at once, or busy).
    Rejected(String),
    /// The engine is done with the call.
    Concluded,
}

impl CallPhase {
    /// Over, one way or another.
    pub fn is_over(&self) -> bool {
        matches!(self, CallPhase::Ended(_) | CallPhase::Rejected(_) | CallPhase::Concluded)
    }
}

/// Where our part in a group's call is.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupCallPhase {
    Connecting,
    Joining,
    /// A call link's admin has yet to let us in.
    Waiting,
    /// In the call.
    Joined,
    /// The connection dropped; trying again.
    Reconnecting,
    /// We left (or were never let in).
    Left,
    /// Over, with the engine's reason.
    Ended(String),
}

/// Someone in a group call.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CallPerson {
    #[serde(rename = "aci")]
    pub who: Aci,
    pub muted: bool,
    /// Their device in the call: whose frames `VideoFrom::Device` are.
    pub demux: u32,
    /// Sending video (camera or screen).
    pub video: bool,
    /// Sharing their screen.
    pub presenting: bool,
}

/// A decoded video frame: RGBA, upright, for the apps to draw.
#[derive(Clone)]
pub struct VideoFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<Vec<u8>>,
}

impl std::fmt::Debug for VideoFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "VideoFrame({}x{})", self.width, self.height)
    }
}

/// Whose video a frame is.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum VideoFrom {
    /// Whom we're in a 1:1 call with.
    Peer(Aci),
    /// A device in the group call we're in (`CallPerson::demux`).
    Device(u32),
}

/// How a captured frame's pixels are laid out (`CallControl::push_frame`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelFormat {
    Rgba,
    /// macOS's screen and camera capture.
    Bgra,
    I420,
    Nv12,
}

/// A call link's details, as its creator set them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallLinkInfo {
    /// The link to share: `https://signal.link/call/#key=…`.
    pub link: String,
    pub name: String,
    /// An admin must let each person in.
    pub approval: bool,
    pub revoked: bool,
    /// When it lapses unless used (ms).
    pub expires_at: u64,
    /// The id its call goes by in `CallEvent::Group` (from the link's room).
    pub room: GroupId,
}

/// Where remote video goes, called from the call engine's threads: copy
/// what's needed and return quickly.
pub type VideoSink = Arc<dyn Fn(VideoFrom, VideoFrame) + Send + Sync>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallEvent {
    Phase { peer: Aci, call: u64, phase: CallPhase },
    Group { group: GroupId, phase: GroupCallPhase },
    /// Who's in the group call with us (us not included), as it changes.
    GroupPeople { group: GroupId, people: Vec<CallPerson> },
    RemoteAudio { peer: Aci, on: bool },
    RemoteVideo { peer: Aci, on: bool },
    RemoteSharingScreen { peer: Aci, on: bool },
    /// Emoji reactions in the group call we're in (ours come back too).
    Reactions { group: GroupId, reactions: Vec<(Aci, String)> },
    /// Whose hands are up in the group call, in the order they went up.
    RaisedHands { group: GroupId, hands: Vec<Aci> },
    /// Someone in the group call asked us to mute (a stage moderator's
    /// app, or anyone from Signal's), and we did.
    MutedBy { group: GroupId, by: Aci },
    /// Who's asking to join the call on our own call link, in the order
    /// they asked. Sent only when we joined as the link's admin, once in
    /// the call (nobody: empty) and as it changes.
    JoinRequests { group: GroupId, who: Vec<Aci> },
    /// Who's talking in the group call now (us too), sent when that
    /// changes. Someone stays talking for [`SPEAKING_LINGER`] after their
    /// last sound, so the ring doesn't flicker between words.
    Speaking { group: GroupId, who: Vec<Aci> },
    /// Someone started the group's call and rang us (Signal rings small
    /// groups), or what became of that ring.
    GroupRing { group: GroupId, ring: i64, from: Aci, update: RingUpdate },
}

/// What became of a group call's ring.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RingUpdate {
    /// Ringing: show it, with Join and Decline.
    Requested,
    /// Too old by the time it came.
    Expired,
    /// We joined, or declined, on another device.
    AcceptedElsewhere,
    DeclinedElsewhere,
    /// We were already in a call (here or on another device).
    Busy,
    /// They stopped ringing.
    Cancelled,
}

/// An audio level (RingRTC's, 0 to 32767) that counts as talking.
pub const SPEAKING_LEVEL: u16 = 1000;
/// How long someone counts as talking after their last sound.
pub const SPEAKING_LINGER: Duration = Duration::from_millis(600);
/// How often the call engine reports audio levels.
pub const AUDIO_LEVELS_EVERY: Duration = Duration::from_millis(200);

/// Who's talking, from when each was last heard (sorted, for comparing).
pub fn speaking_now(heard: &std::collections::HashMap<Aci, std::time::Instant>, now: std::time::Instant) -> Vec<Aci> {
    let mut who: Vec<Aci> = heard.iter().filter(|(_, t)| now.duration_since(**t) < SPEAKING_LINGER).map(|(a, _)| a.clone()).collect();
    who.sort();
    who
}

/// On a stage: who in its call talks without being on it (unmuted
/// listeners). A moderator's app asks each to mute (`remote_mute`).
pub fn stage_to_mute(speakers: &[String], people: &[CallPerson]) -> Vec<Aci> {
    let mut out: Vec<Aci> = people.iter().filter(|p| !p.muted && !speakers.contains(&p.who.0)).map(|p| p.who.clone()).collect();
    out.dedup();
    out
}

/// What the apps drive calls with. Its methods can be called from any
/// thread; the engines keep their own runtime handle.
#[async_trait]
pub trait CallControl: Send + Sync {
    fn events(&self) -> broadcast::Receiver<CallEvent>;
    /// Call `peer` (voice). Their phone and other devices ring.
    async fn place(&self, peer: &Aci) -> Result<u64, String>;
    /// Answer an incoming call.
    fn accept(&self, call: u64);
    /// Turn an incoming 1:1 call away as busy (core's call state says so
    /// while another call has us): the caller hears we're on another call,
    /// and it ends here without ringing.
    fn busy(&self, _peer: &Aci, _call: u64) {}
    /// Hang up, or decline a call that's ringing.
    fn hangup(&self);
    /// Mute or unmute our microphone (the other side is told).
    fn set_muted(&self, muted: bool);
    /// Whether `set_deafened` can silence the call here.
    fn can_deafen(&self) -> bool {
        false
    }
    /// Hear nothing of the call (everyone in it), or hear it again. Only
    /// what we hear: the apps turn the microphone off with `set_muted`, as
    /// their [`MuteState`] says. Each call starts heard.
    fn set_deafened(&self, _deafened: bool) {}
    /// Join `group`'s call, starting one if nobody's in it, with the
    /// microphone off (`muted`: a stage's audience) or on from the start.
    async fn join_group(&self, _group: &GroupId, _muted: bool) -> Result<(), String> {
        Err("Group calls aren't supported here.".into())
    }
    /// Leave the group call we're in.
    fn leave_group(&self) {}
    /// Who's in `group`'s call now, without joining it (nobody: empty).
    async fn peek_group(&self, _group: &GroupId) -> Result<Vec<Aci>, String> {
        Err("Group calls aren't supported here.".into())
    }
    /// Where remote video goes (`None`: nowhere).
    fn set_video_sink(&self, _sink: Option<VideoSink>) {}
    /// Send video, a screen share if `screen`, or stop (`on` false). The
    /// frames come from `push_frame`: the app captures them.
    fn set_video(&self, _on: bool, _screen: bool) {}
    /// One frame of our video, as captured.
    fn push_frame(&self, _width: u32, _height: u32, _format: PixelFormat, _data: &[u8]) {}
    /// An emoji reaction in the group call we're in.
    fn react(&self, _value: &str) {}
    /// Ring the members of the group whose call we're in (Signal rings
    /// groups of up to 16 when someone starts a call).
    fn ring_group(&self) {}
    /// Decline a group call's ring (our other devices stop ringing too).
    fn decline_ring(&self, _group: &GroupId, _ring: i64) {}
    /// Raise our hand in the group call we're in, or lower it.
    fn raise_hand(&self, _raise: bool) {}
    /// Ask someone in the group call we're in to mute (all their devices).
    fn remote_mute(&self, _who: &Aci) {}
    /// A call link's name and state, from Signal's call server.
    async fn read_call_link(&self, _link: &str) -> Result<CallLinkInfo, links::LinkFail> {
        Err(links::LinkFail::Other("Call links aren't supported here.".into()))
    }
    /// Ask the call server to change a link, as its admin: how it is now,
    /// or None once it's deleted. `Client::change_call_link` is what the
    /// apps press.
    async fn change_call_link(&self, _link: &str, _passkey: &[u8], _change: &links::LinkChange) -> Result<Option<CallLinkInfo>, links::LinkFail> {
        Err(links::LinkFail::Other("Call links aren't supported here.".into()))
    }
    /// Let someone who asked into the call on our link, or refuse them.
    fn answer_request(&self, _who: &Aci, _let_in: bool) {}
    /// Put someone out of the call on our link (all their devices);
    /// `block`: they can't come back to it.
    fn remove_from_call(&self, _who: &Aci, _block: bool) {}
    /// Make a call link (we're its admin, on this device).
    async fn create_call_link(&self, _name: &str) -> Result<CallLinkInfo, String> {
        Err("Call links aren't supported here.".into())
    }
    /// Join a call link's call. Its events come as a group call's, under
    /// the link's `room`; `leave_group` leaves.
    async fn join_call_link(&self, _link: &str) -> Result<GroupId, String> {
        Err("Call links aren't supported here.".into())
    }
}

/// The call's line in the chat, once it's over: the engine's own record
/// (another of our devices answering logs it there instead).
pub async fn log_call(client: &Client, peer: &Aci, call: u64, at: u64, outgoing: bool, accepted: bool, reason: &str) {
    if matches!(reason, "RemoteHangupAccepted" | "RemoteHangupDeclined" | "RemoteHangupBusy") {
        return;
    }
    let Some(group) = ids::dm_group(peer) else { return };
    let update = CallUpdate::Logged { video: false, outgoing, accepted };
    client.apply(BackendEvent::Call { group, peer: peer.clone(), at, id: call, update }).await;
}

/// A 1:1 call we turned away busy (another call has us): its line says
/// missed now, whichever engine turned it away, rather than when its
/// ringing line runs out a minute later (the caller sends us no hang-up:
/// see docs/design/calls.md, One call at a time). `at`: when, for a line
/// that isn't there yet.
pub async fn log_busy(client: &Client, peer: &Aci, call: u64, at: u64) {
    log_call(client, peer, call, at, false, false, "Busy").await;
}

/// Calls acted out, for the demo and screenshots: an outgoing call rings,
/// then they pick up; [`DemoCalls::ring`] has someone call us.
pub struct DemoCalls {
    client: Client,
    rt: tokio::runtime::Handle,
    events: broadcast::Sender<CallEvent>,
    /// The call now: who, its id, when, ours or theirs, answered.
    now: Arc<Mutex<Option<DemoCall>>>,
    /// The group call we're in, and who else is.
    group: Arc<Mutex<Option<(GroupId, Vec<CallPerson>)>>>,
    /// Who's sitting in each group's call (voice channels), for peeks.
    seats: Arc<Mutex<std::collections::HashMap<GroupId, Vec<Aci>>>>,
    sink: Arc<Mutex<Option<VideoSink>>>,
    /// Whose made-up video is playing.
    playing: Arc<Mutex<std::collections::HashSet<VideoFrom>>>,
    /// The made-up call server's call links (demo_links.rs).
    links: Arc<Mutex<demo_links::DemoLinks>>,
    /// Hands up in the group call we're in, in order.
    hands: Arc<Mutex<Vec<Aci>>>,
    /// Who's talking there.
    speaking: Arc<Mutex<Vec<Aci>>>,
    /// We've deafened (there's no sound to silence: only the flag).
    deafened: Arc<std::sync::atomic::AtomicBool>,
    /// Our microphone would be on in the group call (there's none: only
    /// the flag, for tests).
    mic: Arc<std::sync::atomic::AtomicBool>,
    /// How long they take to answer.
    pub answer_after: Duration,
}

#[derive(Clone)]
struct DemoCall {
    peer: Aci,
    id: u64,
    at: u64,
    outgoing: bool,
    connected: bool,
}

impl DemoCalls {
    /// Call from inside a Tokio runtime (it keeps a handle to it, so its
    /// methods work from any thread); panics outside one.
    pub fn new(client: Client) -> DemoCalls {
        let rt = tokio::runtime::Handle::current();
        DemoCalls {
            client,
            rt,
            events: broadcast::channel(64).0,
            now: Arc::default(),
            group: Arc::default(),
            seats: Arc::default(),
            sink: Arc::default(),
            playing: Arc::default(),
            links: Arc::default(),
            hands: Arc::default(),
            speaking: Arc::default(),
            deafened: Arc::default(),
            mic: Arc::default(),
            answer_after: Duration::from_secs(3),
        }
    }

    fn phase(&self, peer: &Aci, call: u64, phase: CallPhase) {
        let _ = self.events.send(CallEvent::Phase { peer: peer.clone(), call, phase });
    }

    fn fresh_id(&self) -> u64 {
        uuid::Uuid::new_v4().as_u64_pair().0
    }

    /// `peer` calls us. While a 1:1 call is on, it's turned away busy, as
    /// RingRTC does (Signal has no call waiting); during a group call the
    /// app turns it away (`busy`), as core's call state says.
    pub fn ring(&self, peer: &Aci) -> u64 {
        let id = self.fresh_id();
        let at = ids::now_ms();
        if self.now.lock().unwrap().is_some() {
            self.phase(peer, id, CallPhase::Rejected("ReceivedOfferWhileActive".into()));
            self.log_missed(peer, id, at);
            return id;
        }
        *self.now.lock().unwrap() = Some(DemoCall { peer: peer.clone(), id, at, outgoing: false, connected: false });
        self.phase(peer, id, CallPhase::Incoming { video: false });
        self.phase(peer, id, CallPhase::Ringing);
        id
    }

    /// A call we couldn't take: its line says missed at once, as a busy
    /// sent under Signal makes it (`log_busy`).
    fn log_missed(&self, peer: &Aci, id: u64, at: u64) {
        let (client, peer) = (self.client.clone(), peer.clone());
        self.rt.spawn(async move {
            log_busy(&client, &peer, id, at).await;
        });
    }

    /// The call ends from their side, or the network's, with an engine
    /// reason: `RemoteHangup`, `Timeout` (no answer), `RemoteBusy`,
    /// `RemoteHangupAccepted` (another of our devices answered), and so on.
    pub fn remote_end(&self, reason: &str) {
        let Some(c) = self.now.lock().unwrap().take() else { return };
        self.hear_again();
        self.phase(&c.peer, c.id, CallPhase::Ended(reason.into()));
        self.phase(&c.peer, c.id, CallPhase::Concluded);
        let (client, reason) = (self.client.clone(), reason.to_string());
        self.rt.spawn(async move {
            log_call(&client, &c.peer, c.id, c.at, c.outgoing, c.connected, &reason).await;
        });
    }

    /// Someone is in `group`'s call (as a peek sees it).
    /// Seat a couple of regulars in each voice or stage channel we know
    /// (members other than us, the same ones every run), so the demo shows
    /// voice channels in use. A stage's speakers sit first.
    pub fn seat_regulars(&self) {
        use crate::manifest::ChannelKind;
        let me = self.client.me();
        for s in self.client.servers() {
            let Some(m) = self.client.manifest(&crate::ids::ServerId(s.id.clone())) else { continue };
            let mut others: Vec<&Aci> = m.members.keys().filter(|a| **a != me).collect();
            others.sort();
            for ch in m.channels.iter().filter(|c| matches!(c.kind, ChannelKind::Voice | ChannelKind::Stage)) {
                let speakers = m.stages.get(&ch.id).into_iter().flatten().filter(|a| **a != me);
                let regulars = others.iter().copied().take(2);
                for who in speakers.chain(regulars).take(3) {
                    self.seat(&ch.group.id, who);
                }
            }
        }
    }

    pub fn seat(&self, group: &GroupId, who: &Aci) {
        let mut s = self.seats.lock().unwrap();
        let list = s.entry(group.clone()).or_default();
        if !list.contains(who) {
            list.push(who.clone());
        }
    }

    /// Someone joins the group call we're in (or changes their mute).
    pub fn group_join_by(&self, who: &Aci, muted: bool) {
        let mut g = self.group.lock().unwrap();
        let Some((group, people)) = g.as_mut() else { return };
        match people.iter_mut().find(|p| &p.who == who) {
            Some(p) => p.muted = muted,
            None => people.push(CallPerson { who: who.clone(), muted, demux: demo_demux(who), ..Default::default() }),
        }
        let _ = self.events.send(CallEvent::GroupPeople { group: group.clone(), people: people.clone() });
    }

    /// Someone in the group call we're in turns their camera (or, with
    /// `presenting`, a screen share) on or off: made-up frames play.
    pub fn group_video_by(&self, who: &Aci, video: bool, presenting: bool) {
        let demux = {
            let mut g = self.group.lock().unwrap();
            let Some((group, people)) = g.as_mut() else { return };
            let Some(p) = people.iter_mut().find(|p| &p.who == who) else { return };
            p.video = video;
            p.presenting = video && presenting;
            let demux = p.demux;
            let _ = self.events.send(CallEvent::GroupPeople { group: group.clone(), people: people.clone() });
            demux
        };
        self.play(VideoFrom::Device(demux), video, presenting);
    }

    /// Someone in the group call we're in reacts.
    pub fn group_react_by(&self, who: &Aci, value: &str) {
        if let Some((group, _)) = self.group.lock().unwrap().as_ref() {
            let _ = self.events.send(CallEvent::Reactions { group: group.clone(), reactions: vec![(who.clone(), value.into())] });
        }
    }

    /// Someone in the group call we're in (or we) raises a hand or lowers it.
    pub fn group_hand_by(&self, who: &Aci, raised: bool) {
        let Some(group) = self.group.lock().unwrap().as_ref().map(|(g, _)| g.clone()) else { return };
        let hands = {
            let mut h = self.hands.lock().unwrap();
            h.retain(|a| a != who);
            if raised {
                h.push(who.clone());
            }
            h.clone()
        };
        let _ = self.events.send(CallEvent::RaisedHands { group, hands });
    }

    /// Someone in the group call we're in (or we) starts or stops talking.
    pub fn group_speaking_by(&self, who: &Aci, on: bool) {
        let Some(group) = self.group.lock().unwrap().as_ref().map(|(g, _)| g.clone()) else { return };
        let who = {
            let mut s = self.speaking.lock().unwrap();
            s.retain(|a| a != who);
            if on {
                s.push(who.clone());
                s.sort();
            }
            s.clone()
        };
        let _ = self.events.send(CallEvent::Speaking { group, who });
    }

    /// `from` starts `group`'s call (so is in it) and rings us.
    pub fn ring_from(&self, group: &GroupId, from: &Aci) -> i64 {
        self.seat(group, from);
        let ring = (uuid::Uuid::new_v4().as_u64_pair().0 >> 1) as i64;
        let _ = self.events.send(CallEvent::GroupRing { group: group.clone(), ring, from: from.clone(), update: RingUpdate::Requested });
        ring
    }

    /// Someone in the group call we're in asks us to mute.
    pub fn group_mute_me_by(&self, by: &Aci) {
        if let Some((group, _)) = self.group.lock().unwrap().as_ref() {
            let _ = self.events.send(CallEvent::MutedBy { group: group.clone(), by: by.clone() });
        }
    }

    /// Whom we're calling turns their camera (or screen share) on or off.
    pub fn remote_video(&self, on: bool, screen: bool) {
        let Some(c) = self.now.lock().unwrap().clone() else { return };
        let _ = self.events.send(CallEvent::RemoteVideo { peer: c.peer.clone(), on });
        let _ = self.events.send(CallEvent::RemoteSharingScreen { peer: c.peer.clone(), on: on && screen });
        self.play(VideoFrom::Peer(c.peer), on, screen);
    }

    /// One made-up frame now (screenshots), as `play` would send.
    pub fn show_frame(&self, from: VideoFrom, screen: bool) {
        if let Some(sink) = self.sink.lock().unwrap().clone() {
            sink(from.clone(), demo_frame(&from, screen, 0));
        }
    }

    /// Made-up video from `from`, 15 frames a second, until turned off.
    fn play(&self, from: VideoFrom, on: bool, screen: bool) {
        let mut playing = self.playing.lock().unwrap();
        if !on {
            playing.remove(&from);
            return;
        }
        if !playing.insert(from.clone()) {
            return;
        }
        let (playing, sink) = (self.playing.clone(), self.sink.clone());
        self.rt.spawn(async move {
            let mut tick = 0u32;
            while playing.lock().unwrap().contains(&from) {
                if let Some(sink) = sink.lock().unwrap().clone() {
                    sink(from.clone(), demo_frame(&from, screen, tick));
                }
                tick = tick.wrapping_add(1);
                tokio::time::sleep(Duration::from_millis(66)).await;
            }
        });
    }

    /// Whether a call has us, so none can be joined. A 1:1 call only
    /// ringing us doesn't count, as in the real engine: one ringing just
    /// as we joined made the join fail, and rang on instead of hearing
    /// we're busy.
    fn taken(&self) -> bool {
        self.now.lock().unwrap().as_ref().is_some_and(|c| c.outgoing || c.connected) || self.group.lock().unwrap().is_some()
    }

    /// Into `group`'s call, or (`waiting`) to its door.
    fn enter(&self, group: &GroupId, muted: bool, waiting: bool) {
        self.mic.store(!muted, std::sync::atomic::Ordering::Relaxed);
        // Whoever's sitting in it (see `seat`) is there when we arrive.
        let me = self.client.me();
        let people: Vec<CallPerson> = self.seats.lock().unwrap().get(group).into_iter().flatten()
            .filter(|a| **a != me)
            .map(|a| CallPerson { who: a.clone(), demux: demo_demux(a), ..Default::default() })
            .collect();
        *self.group.lock().unwrap() = Some((group.clone(), people.clone()));
        let send = |phase| {
            let _ = self.events.send(CallEvent::Group { group: group.clone(), phase });
        };
        send(GroupCallPhase::Connecting);
        send(GroupCallPhase::Joining);
        if waiting {
            send(GroupCallPhase::Waiting);
            return;
        }
        send(GroupCallPhase::Joined);
        let _ = self.events.send(CallEvent::GroupPeople { group: group.clone(), people });
    }

    /// Whether we're deafened (the app said so last).
    pub fn deafened(&self) -> bool {
        self.deafened.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Whether our microphone would be on in the group call we're in.
    pub fn mic_on(&self) -> bool {
        self.mic.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// A call's over: the next one starts heard.
    fn hear_again(&self) {
        self.deafened.store(false, std::sync::atomic::Ordering::Relaxed);
    }

    /// They mute or unmute.
    pub fn remote_muted(&self, muted: bool) {
        if let Some(c) = self.now.lock().unwrap().clone() {
            let _ = self.events.send(CallEvent::RemoteAudio { peer: c.peer, on: !muted });
        }
    }
}

#[async_trait]
impl CallControl for DemoCalls {
    fn events(&self) -> broadcast::Receiver<CallEvent> {
        self.events.subscribe()
    }

    async fn place(&self, peer: &Aci) -> Result<u64, String> {
        if self.now.lock().unwrap().is_some() || self.group.lock().unwrap().is_some() {
            return Err(words::ALREADY_IN_CALL.into());
        }
        let id = self.fresh_id();
        let at = ids::now_ms();
        *self.now.lock().unwrap() = Some(DemoCall { peer: peer.clone(), id, at, outgoing: true, connected: false });
        self.phase(peer, id, CallPhase::Outgoing { video: false });
        let (now, events, wait, peer) = (self.now.clone(), self.events.clone(), self.answer_after, peer.clone());
        self.rt.spawn(async move {
            tokio::time::sleep(Duration::from_millis(600)).await;
            if now.lock().unwrap().as_ref().map(|c| c.id) != Some(id) {
                return;
            }
            let _ = events.send(CallEvent::Phase { peer: peer.clone(), call: id, phase: CallPhase::Ringing });
            tokio::time::sleep(wait).await;
            let mut g = now.lock().unwrap();
            if let Some(c) = g.as_mut().filter(|c| c.id == id) {
                c.connected = true;
                let _ = events.send(CallEvent::Phase { peer, call: id, phase: CallPhase::Connected });
            }
        });
        Ok(id)
    }

    fn accept(&self, call: u64) {
        let mut g = self.now.lock().unwrap();
        if let Some(c) = g.as_mut().filter(|c| c.id == call && !c.outgoing) {
            c.connected = true;
            let _ = self.events.send(CallEvent::Phase { peer: c.peer.clone(), call, phase: CallPhase::Connected });
        }
    }

    /// As RingRTC's dropped call: it ends here, and the caller hears busy.
    fn busy(&self, peer: &Aci, call: u64) {
        let Some(c) = self.now.lock().unwrap().take_if(|c| c.id == call && !c.outgoing && &c.peer == peer) else { return };
        self.phase(&c.peer, c.id, CallPhase::Ended("AppDroppedCall".into()));
        self.phase(&c.peer, c.id, CallPhase::Concluded);
        self.log_missed(&c.peer, c.id, c.at);
    }

    fn hangup(&self) {
        let Some(c) = self.now.lock().unwrap().take() else { return };
        self.hear_again();
        self.phase(&c.peer, c.id, CallPhase::Ended("LocalHangup".into()));
        self.phase(&c.peer, c.id, CallPhase::Concluded);
        let client = self.client.clone();
        self.rt.spawn(async move {
            log_call(&client, &c.peer, c.id, c.at, c.outgoing, c.connected, "LocalHangup").await;
        });
    }

    fn set_muted(&self, muted: bool) {
        let live = self.group.lock().unwrap().is_some();
        self.mic.store(!muted && live, std::sync::atomic::Ordering::Relaxed);
    }

    /// The demo plays no call audio, so there's nothing to silence; the
    /// people in it still show talking (`group_speaking_by`), as a real
    /// call's do from their audio levels.
    fn can_deafen(&self) -> bool {
        true
    }

    fn set_deafened(&self, deafened: bool) {
        let live = self.now.lock().unwrap().is_some() || self.group.lock().unwrap().is_some();
        self.deafened.store(deafened && live, std::sync::atomic::Ordering::Relaxed);
    }

    async fn join_group(&self, group: &GroupId, muted: bool) -> Result<(), String> {
        if self.taken() {
            return Err(words::ALREADY_IN_CALL.into());
        }
        self.enter(group, muted, false);
        Ok(())
    }

    fn leave_group(&self) {
        if let Some((group, _)) = self.group.lock().unwrap().take() {
            self.hear_again();
            self.mic.store(false, std::sync::atomic::Ordering::Relaxed);
            self.playing.lock().unwrap().retain(|f| !matches!(f, VideoFrom::Device(_)));
            self.hands.lock().unwrap().clear();
            self.speaking.lock().unwrap().clear();
            self.links.lock().unwrap().asking.clear();
            let _ = self.events.send(CallEvent::Group { group, phase: GroupCallPhase::Left });
        }
    }

    fn set_video_sink(&self, sink: Option<VideoSink>) {
        *self.sink.lock().unwrap() = sink;
    }

    fn react(&self, value: &str) {
        let me = self.client.me();
        self.group_react_by(&me, value);
    }

    /// The demo's people don't have phones to ring.
    fn ring_group(&self) {}

    fn decline_ring(&self, group: &GroupId, ring: i64) {
        let me = self.client.me();
        let _ = self.events.send(CallEvent::GroupRing { group: group.clone(), ring, from: me, update: RingUpdate::DeclinedElsewhere });
    }

    fn raise_hand(&self, raise: bool) {
        let me = self.client.me();
        self.group_hand_by(&me, raise);
    }

    /// The demo's people always do as they're asked.
    fn remote_mute(&self, who: &Aci) {
        let mut g = self.group.lock().unwrap();
        let Some((group, people)) = g.as_mut() else { return };
        let mut changed = false;
        for p in people.iter_mut().filter(|p| &p.who == who && !p.muted) {
            p.muted = true;
            changed = true;
        }
        if changed {
            let _ = self.events.send(CallEvent::GroupPeople { group: group.clone(), people: people.clone() });
        }
    }

    async fn create_call_link(&self, name: &str) -> Result<CallLinkInfo, String> {
        self.make_link(name)
    }

    async fn read_call_link(&self, link: &str) -> Result<CallLinkInfo, links::LinkFail> {
        self.read_link(link)
    }

    async fn change_call_link(&self, link: &str, passkey: &[u8], change: &links::LinkChange) -> Result<Option<CallLinkInfo>, links::LinkFail> {
        self.change_link(link, passkey, change)
    }

    /// Any well-formed link joins (one made in this run keeps its name);
    /// its call is a group call under the link's room.
    async fn join_call_link(&self, link: &str) -> Result<GroupId, String> {
        self.join_link(link)
    }

    fn answer_request(&self, who: &Aci, let_in: bool) {
        self.answer_asking(who, let_in);
    }

    fn remove_from_call(&self, who: &Aci, _block: bool) {
        self.put_out(who);
    }

    async fn peek_group(&self, group: &GroupId) -> Result<Vec<Aci>, String> {
        let mut people = self.seats.lock().unwrap().get(group).cloned().unwrap_or_default();
        if let Some((g, others)) = self.group.lock().unwrap().as_ref().filter(|(g, _)| g == group) {
            let _ = g;
            people.push(self.client.me());
            people.extend(others.iter().map(|p| p.who.clone()));
        }
        let mut seen = std::collections::HashSet::new();
        people.retain(|a| seen.insert(a.clone()));
        Ok(people)
    }
}

/// A made-up device id for someone in a demo call.
fn demo_demux(who: &Aci) -> u32 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    who.hash(&mut h);
    (h.finish() as u32) | 1
}

/// A made-up frame: a camera's soft gradient with a drifting light, or a
/// screen share's window and lines of text.
fn demo_frame(from: &VideoFrom, screen: bool, tick: u32) -> VideoFrame {
    use std::hash::{Hash, Hasher};
    let (w, h) = if screen { (640u32, 400u32) } else { (320u32, 240u32) };
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    from.hash(&mut hasher);
    let seed = hasher.finish();
    let base = [(seed & 0x7f) as i32 + 40, ((seed >> 8) & 0x7f) as i32 + 40, ((seed >> 16) & 0x7f) as i32 + 60];
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    let light_x = (tick as i32 * 3) % w as i32;
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let i = ((y as u32 * w + x as u32) * 4) as usize;
            let px = if screen {
                // A dark window with a title bar and rows of "text".
                let title = y < 24;
                let text = y > 40 && (y - 40) % 18 < 8 && x > 24 && x < 24 + ((y * 37 + seed as i32) % 360).abs() + 120;
                if title { [52, 54, 60] } else if text { [190, 196, 205] } else { [30, 31, 35] }
            } else {
                let d = (((x - light_x).pow(2) + (y - h as i32 / 2).pow(2)) as f32).sqrt();
                let glow = (90.0 - d.min(90.0)) as i32;
                let shade = y * 60 / h as i32;
                [(base[0] + glow - shade).clamp(0, 255), (base[1] + glow - shade).clamp(0, 255), (base[2] + glow - shade).clamp(0, 255)]
            };
            rgba[i] = px[0] as u8;
            rgba[i + 1] = px[1] as u8;
            rgba[i + 2] = px[2] as u8;
            rgba[i + 3] = 255;
        }
    }
    VideoFrame { width: w, height: h, rgba: Arc::new(rgba) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_back_off_while_they_fail() {
        let waits: Vec<u64> = (0..7).map(peek_wait_ms).collect();
        assert_eq!(waits, [30_000, 60_000, 120_000, 240_000, 480_000, 600_000, 600_000]);
        assert_eq!(peek_wait_ms(u32::MAX), PEEK_WAIT_MAX_MS);
    }

    #[test]
    fn a_refusal_carries_the_servers_status() {
        assert_eq!(refused_reason(400), "SfuClientFailedToJoin/400");
        assert_eq!(refused_status("SfuClientFailedToJoin/403"), Some(403));
        assert_eq!(refused_status("SfuClientFailedToJoin"), None);
        assert_eq!(refused_status("SfuClientFailedToJoinX/400"), None);
        assert!(join_refused("SfuClientFailedToJoin") && join_refused("SfuClientFailedToJoin/400"));
        assert!(!join_refused("IceFailedWhileConnecting") && !join_refused("SfuClientFailedToJoin/"));
    }
}
