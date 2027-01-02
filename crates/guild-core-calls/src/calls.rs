//! Calls as the apps see them, whatever places them: RingRTC (the
//! guild-calls crate) with real Signal, or [`DemoCalls`] acting them out.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use tokio::sync::mpsc::UnboundedReceiver;

use crate::ids::{Aci, GroupId};
use crate::lang::Word;
use crate::word;

pub mod call_log;
pub mod direct;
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

/// What an app that can't do it says (the Windows desktop, signal-cli).
const GROUPS_NOT_HERE: Word = word!("Group calls aren't supported here.");
const LINKS_NOT_HERE: Word = word!("Call links aren't supported here.");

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

pub use crate::limits::RING_MAX_MEMBERS;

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
    /// What happens in calls, from now on. None is lost, however far behind
    /// the listener is (`feed`): a missed end would leave a call up.
    fn events(&self) -> UnboundedReceiver<CallEvent>;
    /// A call of ours begins (`CallAction::begins`), before `place`,
    /// `accept` or a join: it starts heard, with the microphone off
    /// (`muted`) or on, whatever the last one left. The engine keeps that,
    /// and each `set_muted` and `set_deafened` since, until it has the
    /// call, which then starts so: no sound goes out while the app says
    /// muted.
    fn begin(&self, muted: bool);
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
    /// their [`MuteState`] says.
    fn set_deafened(&self, _deafened: bool) {}
    /// Join `group`'s call, starting one if nobody's in it.
    async fn join_group(&self, _group: &GroupId) -> Result<(), String> {
        Err(GROUPS_NOT_HERE.text().into())
    }
    /// Leave the group call we're in.
    fn leave_group(&self) {}
    /// Who's in `group`'s call now, without joining it (nobody: empty).
    async fn peek_group(&self, _group: &GroupId) -> Result<Vec<Aci>, String> {
        Err(GROUPS_NOT_HERE.text().into())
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
        Err(links::LinkFail::Other(LINKS_NOT_HERE.text().into()))
    }
    /// Ask the call server to change a link, as its admin: how it is now,
    /// or None once it's deleted. `Client::change_call_link` is what the
    /// apps press.
    async fn change_call_link(&self, _link: &str, _passkey: &[u8], _change: &links::LinkChange) -> Result<Option<CallLinkInfo>, links::LinkFail> {
        Err(links::LinkFail::Other(LINKS_NOT_HERE.text().into()))
    }
    /// Let someone who asked into the call on our link, or refuse them.
    fn answer_request(&self, _who: &Aci, _let_in: bool) {}
    /// Put someone out of the call on our link (all their devices);
    /// `block`: they can't come back to it.
    fn remove_from_call(&self, _who: &Aci, _block: bool) {}
    /// Make a call link (we're its admin, on this device).
    async fn create_call_link(&self, _name: &str) -> Result<CallLinkInfo, String> {
        Err(LINKS_NOT_HERE.text().into())
    }
    /// Join a call link's call. Its events come as a group call's, under
    /// the link's `room`; `leave_group` leaves.
    async fn join_call_link(&self, _link: &str) -> Result<GroupId, String> {
        Err(LINKS_NOT_HERE.text().into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_a_group_call_rings() {
        assert!(!rings_members(1) && rings_members(2) && rings_members(16) && !rings_members(17));
    }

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
