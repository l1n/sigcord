//! Calls acted out, for the demo and screenshots (demo_links.rs: its call
//! links).

use super::*;
use crate::client::Client;
use crate::feed::Feed;
use crate::ids;
use std::sync::Mutex;

#[path = "demo_links.rs"]
mod demo_links;
pub use demo_links::their_demo_link;

/// Calls acted out, for the demo and screenshots: an outgoing call rings,
/// then they pick up; [`DemoCalls::ring`] has someone call us.
pub struct DemoCalls {
    client: Client,
    rt: tokio::runtime::Handle,
    events: Feed<CallEvent>,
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
    /// Our microphone is off (there's none: only the flag, for tests).
    muted: Arc<std::sync::atomic::AtomicBool>,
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
            events: Feed::default(),
            now: Arc::default(),
            group: Arc::default(),
            seats: Arc::default(),
            sink: Arc::default(),
            playing: Arc::default(),
            links: Arc::default(),
            hands: Arc::default(),
            speaking: Arc::default(),
            deafened: Arc::default(),
            muted: Arc::default(),
            answer_after: Duration::from_secs(3),
        }
    }

    fn phase(&self, peer: &Aci, call: u64, phase: CallPhase) {
        self.events.send(CallEvent::Phase { peer: peer.clone(), call, phase });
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
        self.events.send(CallEvent::GroupPeople { group: group.clone(), people: people.clone() });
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
            self.events.send(CallEvent::GroupPeople { group: group.clone(), people: people.clone() });
            demux
        };
        self.play(VideoFrom::Device(demux), video, presenting);
    }

    /// Someone in the group call we're in reacts.
    pub fn group_react_by(&self, who: &Aci, value: &str) {
        if let Some((group, _)) = self.group.lock().unwrap().as_ref() {
            self.events.send(CallEvent::Reactions { group: group.clone(), reactions: vec![(who.clone(), value.into())] });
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
        self.events.send(CallEvent::RaisedHands { group, hands });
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
        self.events.send(CallEvent::Speaking { group, who });
    }

    /// `from` starts `group`'s call (so is in it) and rings us.
    pub fn ring_from(&self, group: &GroupId, from: &Aci) -> i64 {
        self.seat(group, from);
        let ring = (uuid::Uuid::new_v4().as_u64_pair().0 >> 1) as i64;
        self.events.send(CallEvent::GroupRing { group: group.clone(), ring, from: from.clone(), update: RingUpdate::Requested });
        ring
    }

    /// Someone in the group call we're in asks us to mute.
    pub fn group_mute_me_by(&self, by: &Aci) {
        if let Some((group, _)) = self.group.lock().unwrap().as_ref() {
            self.events.send(CallEvent::MutedBy { group: group.clone(), by: by.clone() });
        }
    }

    /// Whom we're calling turns their camera (or screen share) on or off.
    pub fn remote_video(&self, on: bool, screen: bool) {
        let Some(c) = self.now.lock().unwrap().clone() else { return };
        self.events.send(CallEvent::RemoteVideo { peer: c.peer.clone(), on });
        self.events.send(CallEvent::RemoteSharingScreen { peer: c.peer.clone(), on: on && screen });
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
    fn enter(&self, group: &GroupId, waiting: bool) {
        // Whoever's sitting in it (see `seat`) is there when we arrive.
        let me = self.client.me();
        let people: Vec<CallPerson> = self.seats.lock().unwrap().get(group).into_iter().flatten()
            .filter(|a| **a != me)
            .map(|a| CallPerson { who: a.clone(), demux: demo_demux(a), ..Default::default() })
            .collect();
        *self.group.lock().unwrap() = Some((group.clone(), people.clone()));
        let send = |phase| {
            self.events.send(CallEvent::Group { group: group.clone(), phase });
        };
        send(GroupCallPhase::Connecting);
        send(GroupCallPhase::Joining);
        if waiting {
            send(GroupCallPhase::Waiting);
            return;
        }
        send(GroupCallPhase::Joined);
        self.events.send(CallEvent::GroupPeople { group: group.clone(), people });
    }

    /// Whether we're deafened in the call we're in.
    pub fn deafened(&self) -> bool {
        let live = self.now.lock().unwrap().is_some() || self.group.lock().unwrap().is_some();
        live && self.deafened.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Whether our microphone would be on in the group call we're in.
    pub fn mic_on(&self) -> bool {
        self.group.lock().unwrap().is_some() && !self.muted.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// They mute or unmute.
    pub fn remote_muted(&self, muted: bool) {
        if let Some(c) = self.now.lock().unwrap().clone() {
            self.events.send(CallEvent::RemoteAudio { peer: c.peer, on: !muted });
        }
    }
}

#[async_trait]
impl CallControl for DemoCalls {
    fn events(&self) -> UnboundedReceiver<CallEvent> {
        self.events.subscribe()
    }

    fn begin(&self, muted: bool) {
        self.set_muted(muted);
        self.set_deafened(false);
    }

    async fn place(&self, peer: &Aci) -> Result<u64, String> {
        if self.now.lock().unwrap().is_some() || self.group.lock().unwrap().is_some() {
            return Err(words::ALREADY_IN_CALL.text().into());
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
            events.send(CallEvent::Phase { peer: peer.clone(), call: id, phase: CallPhase::Ringing });
            tokio::time::sleep(wait).await;
            let mut g = now.lock().unwrap();
            if let Some(c) = g.as_mut().filter(|c| c.id == id) {
                c.connected = true;
                events.send(CallEvent::Phase { peer, call: id, phase: CallPhase::Connected });
            }
        });
        Ok(id)
    }

    fn accept(&self, call: u64) {
        let mut g = self.now.lock().unwrap();
        if let Some(c) = g.as_mut().filter(|c| c.id == call && !c.outgoing) {
            c.connected = true;
            self.events.send(CallEvent::Phase { peer: c.peer.clone(), call, phase: CallPhase::Connected });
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
        self.phase(&c.peer, c.id, CallPhase::Ended("LocalHangup".into()));
        self.phase(&c.peer, c.id, CallPhase::Concluded);
        let client = self.client.clone();
        self.rt.spawn(async move {
            log_call(&client, &c.peer, c.id, c.at, c.outgoing, c.connected, "LocalHangup").await;
        });
    }

    fn set_muted(&self, muted: bool) {
        self.muted.store(muted, std::sync::atomic::Ordering::Relaxed);
    }

    /// The demo plays no call audio, so there's nothing to silence; the
    /// people in it still show talking (`group_speaking_by`), as a real
    /// call's do from their audio levels.
    fn can_deafen(&self) -> bool {
        true
    }

    fn set_deafened(&self, deafened: bool) {
        self.deafened.store(deafened, std::sync::atomic::Ordering::Relaxed);
    }

    async fn join_group(&self, group: &GroupId) -> Result<(), String> {
        if self.taken() {
            return Err(words::ALREADY_IN_CALL.text().into());
        }
        self.enter(group, false);
        Ok(())
    }

    fn leave_group(&self) {
        if let Some((group, _)) = self.group.lock().unwrap().take() {
            self.playing.lock().unwrap().retain(|f| !matches!(f, VideoFrom::Device(_)));
            self.hands.lock().unwrap().clear();
            self.speaking.lock().unwrap().clear();
            self.links.lock().unwrap().asking.clear();
            self.events.send(CallEvent::Group { group, phase: GroupCallPhase::Left });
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
        self.events.send(CallEvent::GroupRing { group: group.clone(), ring, from: me, update: RingUpdate::DeclinedElsewhere });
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
            self.events.send(CallEvent::GroupPeople { group: group.clone(), people: people.clone() });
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
