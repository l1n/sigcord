//! Signal calls through RingRTC, driven by guild-core's call signaling: 1:1
//! calls, and group calls through Signal's call server (SFU).
//!
//! [`Calls`] runs RingRTC's call manager on its own thread. Signaling comes
//! in from [`Client::call_signals`] and goes out with
//! [`Client::send_call_signal`], in order; what happens to calls comes back
//! as [`CallEvent`]s. Media goes through Signal's relays unless
//! [`CallOptions::relay_only`] is off, so the other side never learns our
//! IP address.

mod call_links;
mod tls;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use guild_core::backend::{CallKeys, CallSignal, GroupCallAuth, HangupKind};
use guild_core::calls::links::{LinkChange, LinkFail};
use guild_core::calls::{CallLinkInfo, CallPerson, GroupCallPhase, PixelFormat, RingUpdate, VideoFrom, VideoSink};
use guild_core::client::{CallSignalEvent, Client};
use guild_core::feed::Feed;
use guild_core::ids::{Aci, GroupId};
use ringrtc::common::actor::{Actor, Stopper};
use ringrtc::common::{CallConfig, CallEndReason, CallId, CallMediaType, DeviceId, Result as RResult};
use ringrtc::core::call_manager::{CallManager, CreateGroupCallParams};
use ringrtc::core::endpoint::{IceConfig, LocalMedia};
use ringrtc::core::{group_call, signaling};
use ringrtc::lite::{http, sfu::GroupMember, sfu::UserId};
use ringrtc::native::{
    CallState, CallStateHandler, GroupUpdate, GroupUpdateHandler, NativeCallContext, NativePlatform, SignalingSender,
};
use ringrtc::webrtc::peer_connection::AudioLevel;
use ringrtc::webrtc::peer_connection_factory::{self as pcf, IceServer, IceServers, PeerConnectionFactory};
use ringrtc::webrtc::peer_connection_observer::NetworkRoute;
use tokio::runtime::Handle;
use tokio::sync::mpsc;

pub use call_links::CALL_LINK_PREFIX;
use call_links::{root_key_of, room_of};
pub use guild_core::calls::{CallControl, CallEvent, CallPhase};

#[derive(Clone, Debug)]
pub struct CallOptions {
    /// Media only through Signal's relays, so the other side never learns
    /// our IP address (as Signal's "Always relay calls").
    pub relay_only: bool,
    /// Use the system's default microphone and speaker.
    pub default_devices: bool,
    /// Signal's call server, for group calls.
    pub sfu_url: String,
}

/// Signal's call server (SFU).
pub use guild_core::calls::SIGNAL_SFU;
pub use tls::USER_AGENT;

impl Default for CallOptions {
    fn default() -> Self {
        CallOptions { relay_only: true, default_devices: true, sfu_url: SIGNAL_SFU.into() }
    }
}

/// Calls for one account.
pub struct Calls {
    glue: Glue,
    /// Kept, never used: RingRTC lives for the process (see `Drop`).
    _stopper: Stopper,
}

/// RingRTC's state, on its own thread.
struct Engine {
    cm: CallManager<NativePlatform>,
    media: LocalMedia,
    config: CallConfig,
    sfu_url: String,
    video_source: ringrtc::webrtc::media::VideoSource,
    /// The app's last word on Deafen, for the call we're starting: RingRTC
    /// makes the call (or group client) a moment later, and gets it then.
    deafened: bool,
    /// And on Mute.
    muted: bool,
}

impl Engine {
    /// The microphone off or on, for the call we're in or starting.
    fn mute(&mut self, muted: bool) {
        self.muted = muted;
        self.media.outgoing_audio_track.set_enabled(!muted);
    }

    /// Tell the other side of a 1:1 call, once it's connected.
    fn say_muted(&mut self) {
        if let Ok(mut c) = self.cm.active_connection() {
            let status = signaling::SenderStatus { audio_enabled: Some(!self.muted), ..Default::default() };
            if let Err(err) = c.update_sender_status(status) {
                tracing::warn!("could not tell them we're muted: {err}");
            }
        }
    }
}

/// What RingRTC calls back into (from its threads) and we drive it with.
#[derive(Clone)]
struct Glue {
    actor: Actor<Engine>,
    events: Feed<CallEvent>,
    client: Client,
    rt: Handle,
    out: mpsc::UnboundedSender<Outgoing>,
    relay_only: bool,
    /// Calls under way, for their lines in the chat when they end.
    live: Arc<Mutex<HashMap<u64, Live>>>,
    groups: Arc<Mutex<Groups>>,
    me: Aci,
    /// Each group's call token and members, reused for a few minutes.
    auth: Arc<Mutex<HashMap<GroupId, (std::time::Instant, GroupCallAuth)>>>,
    /// Peeks waiting on the call server, by request.
    peeks: Arc<Mutex<HashMap<u32, tokio::sync::oneshot::Sender<Result<Vec<Aci>, String>>>>>,
    /// Where remote video goes.
    sink: Arc<Mutex<Option<VideoSink>>>,
}

/// Group calls: RingRTC's clients by group, each group's members (whom its
/// call messages go to), and the call we're in.
#[derive(Default)]
struct Groups {
    by_client: HashMap<group_call::ClientId, GroupId>,
    members: HashMap<GroupId, Vec<Aci>>,
    current: Option<group_call::ClientId>,
    /// The group whose call we're in or joining (claimed as a join starts).
    in_call: Option<GroupId>,
    /// Whose each device in the call is (ours too, once joined).
    devices: HashMap<u32, Aci>,
    /// Call links' clients (no group token to refresh).
    link_clients: std::collections::HashSet<group_call::ClientId>,
    /// The one we joined as its link's admin.
    admin_of: Option<group_call::ClientId>,
    /// Who's waiting to be let into its call.
    asking: Vec<Aci>,
    /// When each person in the call was last heard, and who we last said
    /// was talking.
    heard: HashMap<Aci, std::time::Instant>,
    speaking: Vec<Aci>,
    /// What the call server answered our last join (its HTTP status): a
    /// refusal's reason carries it (`calls::refused_reason`), as RingRTC's
    /// own reason doesn't.
    join_status: Option<u16>,
}

struct Live {
    peer: Aci,
    at: u64,
    outgoing: bool,
    accepted: bool,
    connected: bool,
    /// RingRTC takes an answer only once the call rings: one that came
    /// sooner waits here.
    ringing: bool,
    accept_when_ringing: bool,
}

impl Live {
    /// Placed or answered, as core's `DirectLive::ours`: one only ringing
    /// us gives way to a call we start.
    fn ours(&self) -> bool {
        self.outgoing || self.accepted || self.connected
    }
}

struct Outgoing {
    peer: Aci,
    to_device: Option<u32>,
    /// A 1:1 call's (RingRTC hears whether it went).
    call: Option<CallId>,
    signal: CallSignal,
}

impl Calls {
    /// Start calls for `client`. Call from inside a tokio runtime.
    pub fn start(client: Client, opts: CallOptions) -> anyhow::Result<Calls> {
        let rt = Handle::current();
        let events = Feed::default();
        // Windows' sockets want starting once per program, which WebRTC leaves
        // to it: unstarted, it finds no network and a call never connects.
        // Rust does it at a program's first socket, so here's one.
        #[cfg(windows)]
        drop(std::net::UdpSocket::bind("127.0.0.1:0"));
        let (out, out_rx) = mpsc::unbounded_channel();
        let stopper = Stopper::new();
        let live: Arc<Mutex<HashMap<u64, Live>>> = Arc::default();
        let groups: Arc<Mutex<Groups>> = Arc::default();
        let me = client.me();
        // Not translated: ours: an account always has one.
        let my_uuid = uuid_bytes(&me).ok_or_else(|| anyhow::anyhow!("our ACI isn't a UUID"))?;
        let sfu_url = opts.sfu_url.clone();
        let peeks: Arc<Mutex<HashMap<u32, _>>> = Arc::default();
        let auth: Arc<Mutex<HashMap<GroupId, (std::time::Instant, GroupCallAuth)>>> = Arc::default();
        let sink: Arc<Mutex<Option<VideoSink>>> = Arc::default();
        let parts = (events.clone(), client.clone(), rt.clone(), out.clone(), opts.relay_only, live.clone(), groups.clone(), me.clone(), peeks.clone(), auth.clone(), sink.clone());
        let actor = Actor::start("guild-calls".to_string(), stopper.clone(), move |actor| {
            let (events, client, rt, out, relay_only, live, groups, me, peeks, auth_cache, sink) = parts;
            let glue = Glue { actor, events, client, rt, out, relay_only, live, groups, me, peeks, auth: auth_cache, sink };
            let http = Http { actor: glue.actor.clone(), rt: glue.rt.clone(), web: tls::other_client()?, signal: tls::signal_client()?, groups: glue.groups.clone() };
            let mut factory = PeerConnectionFactory::new(&pcf::AudioConfig::default(), false, "", None)?;
            if opts.default_devices {
                default_devices(&mut factory);
            }
            let outgoing_audio_track = factory.create_outgoing_audio_track()?;
            // A video track always, as Signal's apps (the offer lists its
            // codecs); off until there's a camera to send.
            let video_source = factory.create_outgoing_video_source()?;
            let outgoing_video_track = factory.create_outgoing_video_track(&video_source)?;
            outgoing_video_track.set_enabled(false);
            let platform = NativePlatform::new(Box::new(glue.clone()), false, Box::new(glue.clone()), Box::new(glue));
            let mut cm = CallManager::new(platform, http::DelegatingClient::new(http), factory, None)?;
            cm.set_self_uuid(my_uuid)?;
            Ok(Engine {
                cm,
                media: LocalMedia { outgoing_audio_track, outgoing_video_track: Some(outgoing_video_track) },
                video_source,
                config: CallConfig::default(),
                sfu_url,
                deafened: false,
                muted: false,
            })
        })?;
        let glue = Glue { actor, events, client, rt: rt.clone(), out, relay_only: opts.relay_only, live, groups, me, peeks, auth, sink };
        rt.spawn(send_in_order(glue.clone(), out_rx));
        rt.spawn(receive(glue.clone(), glue.client.call_signals()));
        Ok(Calls { glue, _stopper: stopper })
    }

}

#[async_trait::async_trait]
impl CallControl for Calls {
    fn events(&self) -> mpsc::UnboundedReceiver<CallEvent> {
        self.glue.events.subscribe()
    }

    fn begin(&self, muted: bool) {
        self.glue.actor.send(move |e| {
            e.deafened = false;
            e.mute(muted);
        });
    }

    /// Call `peer` (voice for now). Their phone and other devices ring.
    async fn place(&self, peer: &Aci) -> Result<u64, String> {
        // One call at a time.
        if self.glue.groups.lock().unwrap().in_call.is_some() {
            return Err(guild_core::calls::words::ALREADY_IN_CALL.text().into());
        }
        let keys = self.glue.client.call_keys(peer).await.map_err(|e| e.to_string())?;
        let call = CallId::random();
        let peer = peer.0.clone();
        // One that began ringing us meanwhile gives way (core says it's
        // busy), or RingRTC, with one 1:1 call at a time, refuses ours.
        let live = self.glue.live.clone();
        self.glue.actor.send(move |e| {
            let ringing: Vec<u64> = live.lock().unwrap().iter().filter(|(_, l)| !l.ours()).map(|(id, _)| *id).collect();
            for id in ringing {
                let _ = e.cm.drop_call(CallId::new(id));
            }
            e.cm.create_outgoing_call(peer, call, CallMediaType::Audio, keys.device)
        });
        Ok(call.as_u64())
    }

    fn accept(&self, call: u64) {
        {
            let mut live = self.glue.live.lock().unwrap();
            match live.get_mut(&call) {
                Some(l) => {
                    l.accepted = true;
                    if !l.ringing {
                        l.accept_when_ringing = true;
                        return;
                    }
                }
                None => {}
            }
        }
        self.glue.actor.send(move |e| e.cm.accept_call(CallId::new(call)));
    }

    fn hangup(&self) {
        self.glue.actor.send(|e| e.cm.hangup());
    }

    /// Turn a 1:1 call away as busy, as Signal's apps do while another
    /// call has us: they hear busy, and RingRTC lets it go without a
    /// hangup. (RingRTC sends busy itself for a second 1:1 call; a group
    /// call it doesn't know of, so core's call state says.)
    fn busy(&self, peer: &Aci, call: u64) {
        let signal = CallSignal::Busy { id: call };
        let _ = self.glue.out.send(Outgoing { peer: peer.clone(), to_device: None, call: None, signal });
        self.glue.actor.send(move |e| e.cm.drop_call(CallId::new(call)));
    }

    /// Deafen, through our RingRTC (`third_party/ringrtc`, see its
    /// SIGCORD-PATCH.md): playout stays off for the call while deafened. A
    /// 1:1 call keeps it with the call (`Call::set_deafened`), so answering
    /// doesn't turn it back on; a group call with its client
    /// (`set_deafened`), so people joining don't either. Upstream RingRTC
    /// has no way: playout is private to each connection, and group calls
    /// switch it back on themselves.
    fn can_deafen(&self) -> bool {
        true
    }

    fn set_deafened(&self, deafened: bool) {
        let groups = self.glue.groups.clone();
        self.glue.actor.send(move |e| {
            e.deafened = deafened;
            // Read here, not before: a join already queued sets it.
            if let Some(cid) = groups.lock().unwrap().current {
                e.cm.set_deafened(cid, deafened);
            }
            if let Ok(call) = e.cm.active_call() {
                if let Err(err) = call.set_deafened(deafened) {
                    tracing::warn!("could not deafen the call: {err}");
                }
            }
        });
    }

    fn set_muted(&self, muted: bool) {
        let groups = self.glue.groups.clone();
        self.glue.actor.send(move |e| {
            e.mute(muted);
            // Read here, not before: a join already queued sets it.
            let group = {
                let g = groups.lock().unwrap();
                g.current.filter(|cid| g.by_client.contains_key(cid))
            };
            if let Some(cid) = group {
                e.cm.set_outgoing_audio_muted(cid, muted);
            }
            e.say_muted();
        });
    }

    async fn join_group(&self, group: &GroupId) -> Result<(), String> {
        {
            let mut g = self.glue.groups.lock().unwrap();
            // One call at a time (a 1:1 call only ringing us doesn't count).
            let in_one = self.glue.live.lock().unwrap().values().any(Live::ours);
            if g.in_call.is_some() || in_one {
                return Err(guild_core::calls::words::ALREADY_IN_CALL.text().into());
            }
            g.in_call = Some(group.clone());
        }
        let auth = match self.glue.auth_for(group).await {
            Ok(a) => a,
            Err(e) => {
                self.glue.groups.lock().unwrap().in_call = None;
                return Err(e.to_string());
            }
        };
        self.glue.remember_members(group, &auth);
        self.glue.group_phase(group, GroupCallPhase::Connecting);
        let (glue, group) = (self.glue.clone(), group.clone());
        self.glue.actor.send(move |e| {
            let Some(video) = e.media.outgoing_video_track.clone() else { return };
            let params = CreateGroupCallParams {
                group_id: group.0.to_vec(),
                sfu_url: e.sfu_url.clone(),
                hkdf_extra_info: vec![],
                audio_levels_interval: Some(guild_core::calls::AUDIO_LEVELS_EVERY),
                dred_duration: 0,
                svc_config: None,
                outgoing_audio_track: e.media.outgoing_audio_track.clone(),
                outgoing_video_track: video,
                incoming_video_sink: Some(Box::new(Frames { sink: glue.sink.clone(), peer: None })),
            };
            match e.cm.create_group_call_client(params) {
                Ok(cid) => {
                    {
                        let mut g = glue.groups.lock().unwrap();
                        g.by_client.insert(cid, group);
                        g.current = Some(cid);
                        g.join_status = None;
                    }
                    // Muted already (a stage's audience, or Mute pressed
                    // meanwhile): the microphone is never on, and the
                    // others see us muted from the start.
                    e.cm.set_outgoing_audio_muted(cid, e.muted);
                    e.cm.set_deafened(cid, e.deafened);
                    e.cm.set_membership_proof(cid, auth.proof.clone());
                    e.cm.set_group_members(cid, group_members(&auth));
                    e.cm.connect(cid);
                    e.cm.join(cid);
                }
                Err(err) => {
                    tracing::warn!("could not start a group call: {err}");
                    glue.groups.lock().unwrap().in_call = None;
                    glue.group_phase(&group, GroupCallPhase::Ended("InternalFailure".into()));
                }
            }
        });
        Ok(())
    }

    fn set_video_sink(&self, sink: Option<VideoSink>) {
        *self.glue.sink.lock().unwrap() = sink;
    }

    fn set_video(&self, on: bool, screen: bool) {
        let group = self.glue.groups.lock().unwrap().current;
        let groups = self.glue.groups.clone();
        let screen = on && screen;
        self.glue.actor.send(move |e| {
            let Some(track) = e.media.outgoing_video_track.clone() else { return };
            track.set_enabled(on);
            track.set_content_hint(screen);
            if let Some(cid) = group.filter(|cid| groups.lock().unwrap().by_client.contains_key(cid)) {
                e.cm.set_outgoing_video_muted(cid, !on);
                e.cm.set_presenting(cid, screen);
                e.cm.set_sharing_screen(cid, screen);
                e.cm.reconfigure_video_encoder_for_screenshare(cid, track, screen);
            }
            if let Ok(mut c) = e.cm.active_connection() {
                let status = signaling::SenderStatus { video_enabled: Some(on), sharing_screen: Some(screen), audio_enabled: None };
                if let Err(err) = c.update_sender_status(status) {
                    tracing::warn!("could not tell them about our video: {err}");
                }
            }
        });
    }

    fn push_frame(&self, width: u32, height: u32, format: PixelFormat, data: &[u8]) {
        use ringrtc::webrtc::media::{VideoFrame, VideoPixelFormat};
        let (format, data) = match format {
            PixelFormat::Rgba => (VideoPixelFormat::Rgba, data.to_vec()),
            PixelFormat::I420 => (VideoPixelFormat::I420, data.to_vec()),
            PixelFormat::Nv12 => (VideoPixelFormat::Nv12, data.to_vec()),
            PixelFormat::Bgra => {
                let mut v = data.to_vec();
                for px in v.chunks_exact_mut(4) {
                    px.swap(0, 2);
                }
                (VideoPixelFormat::Rgba, v)
            }
        };
        let expected = match format {
            VideoPixelFormat::Rgba => width as usize * height as usize * 4,
            _ => width as usize * height as usize * 3 / 2,
        };
        if width == 0 || height == 0 || data.len() < expected {
            tracing::warn!("dropped a {width}x{height} frame of {} bytes", data.len());
            return;
        }
        self.glue.actor.send(move |e| e.video_source.push_frame(VideoFrame::copy_from_slice(width, height, format, &data)));
    }

    fn react(&self, value: &str) {
        let Some(cid) = self.glue.groups.lock().unwrap().current else { return };
        let value = value.to_string();
        self.glue.with_client(cid, move |e| e.cm.react(cid, value));
    }

    fn ring_group(&self) {
        let Some(cid) = self.glue.groups.lock().unwrap().current else { return };
        self.glue.with_client(cid, move |e| e.cm.group_ring(cid, None));
    }

    fn decline_ring(&self, group: &GroupId, ring: i64) {
        let (group, ring) = (group.0.to_vec(), group_call::RingId::from(ring));
        self.glue.actor.send(move |e| {
            if let Err(err) = e.cm.cancel_group_ring(group, ring, Some(group_call::RingCancelReason::DeclinedByUser)) {
                tracing::warn!("could not decline the ring: {err}");
            }
        });
    }

    fn raise_hand(&self, raise: bool) {
        let Some(cid) = self.glue.groups.lock().unwrap().current else { return };
        self.glue.with_client(cid, move |e| e.cm.raise_hand(cid, raise));
    }

    fn remote_mute(&self, who: &Aci) {
        let (cid, targets) = {
            let g = self.glue.groups.lock().unwrap();
            let Some(cid) = g.current else { return };
            (cid, g.devices.iter().filter(|(_, a)| *a == who).map(|(d, _)| *d).collect::<Vec<_>>())
        };
        self.glue.with_client(cid, move |e| {
            for d in targets {
                e.cm.send_remote_mute_request(cid, d);
            }
        });
    }

    async fn read_call_link(&self, link: &str) -> Result<CallLinkInfo, LinkFail> {
        self.glue.read_link(link).await
    }

    async fn change_call_link(&self, link: &str, passkey: &[u8], change: &LinkChange) -> Result<Option<CallLinkInfo>, LinkFail> {
        self.glue.change_link(link, passkey, change).await
    }

    async fn create_call_link(&self, name: &str) -> Result<CallLinkInfo, String> {
        self.glue.make_link(name).await
    }

    fn answer_request(&self, who: &Aci, let_in: bool) {
        self.glue.answer_asking(who, let_in);
    }

    fn remove_from_call(&self, who: &Aci, block: bool) {
        self.glue.put_out(who, block);
    }

    async fn join_call_link(&self, link: &str) -> Result<GroupId, String> {
        let key = root_key_of(link)?;
        let room = room_of(&key);
        {
            let mut g = self.glue.groups.lock().unwrap();
            let in_one = self.glue.live.lock().unwrap().values().any(Live::ours);
            if g.in_call.is_some() || in_one {
                return Err(guild_core::calls::words::ALREADY_IN_CALL.text().into());
            }
            g.in_call = Some(room.clone());
        }
        let auth = match self.glue.client.call_link_auth(key.as_slice()).await {
            Ok(a) => a,
            Err(e) => {
                self.glue.groups.lock().unwrap().in_call = None;
                return Err(e.to_string());
            }
        };
        let passkey = self.glue.client.link_passkey(&room).unwrap_or_else(|e| {
            tracing::warn!("joining a call link without its passkey: {e}");
            None
        });
        let admin = passkey.is_some();
        self.glue.group_phase(&room, GroupCallPhase::Connecting);
        let (glue, r) = (self.glue.clone(), room.clone());
        self.glue.actor.send(move |e| {
            let Some(video) = e.media.outgoing_video_track.clone() else { return };
            let params = ringrtc::core::call_manager::CreateCallLinkCallParams {
                sfu_url: e.sfu_url.clone(),
                endorsement_public_key: &auth.endorsement_public_key,
                auth_presentation: &auth.presentation,
                root_key: key,
                admin_passkey: passkey,
                hkdf_extra_info: vec![],
                audio_levels_interval: Some(guild_core::calls::AUDIO_LEVELS_EVERY),
                dred_duration: 0,
                svc_config: None,
                outgoing_audio_track: e.media.outgoing_audio_track.clone(),
                outgoing_video_track: video,
                incoming_video_sink: Some(Box::new(Frames { sink: glue.sink.clone(), peer: None })),
            };
            match e.cm.create_call_link_call_client(params) {
                Ok(cid) => {
                    {
                        let mut g = glue.groups.lock().unwrap();
                        g.by_client.insert(cid, r);
                        g.link_clients.insert(cid);
                        g.admin_of = admin.then_some(cid);
                        g.asking.clear();
                        g.current = Some(cid);
                        g.join_status = None;
                    }
                    e.cm.set_outgoing_audio_muted(cid, e.muted);
                    e.cm.set_deafened(cid, e.deafened);
                    e.cm.connect(cid);
                    e.cm.join(cid);
                }
                Err(err) => {
                    tracing::warn!("could not start a call link's call: {err}");
                    glue.groups.lock().unwrap().in_call = None;
                    glue.group_phase(&r, GroupCallPhase::Ended("InternalFailure".into()));
                }
            }
        });
        Ok(room)
    }

    async fn peek_group(&self, group: &GroupId) -> Result<Vec<Aci>, String> {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);
        let auth = self.glue.auth_for(group).await?;
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.glue.peeks.lock().unwrap().insert(id, tx);
        self.glue.actor.send(move |e| {
            let url = e.sfu_url.clone();
            e.cm.peek_group_call(id, url, auth.proof.clone(), group_members(&auth))
        });
        let got = tokio::time::timeout(Duration::from_secs(20), rx).await;
        self.glue.peeks.lock().unwrap().remove(&id);
        match got {
            Ok(Ok(r)) => r,
            // Not translated: for the log: a chat's call banner only waits and asks again.
            _ => Err("Signal's call server didn't answer.".into()),
        }
    }

    fn leave_group(&self) {
        let cid = {
            let mut g = self.glue.groups.lock().unwrap();
            g.in_call = None;
            g.current.take()
        };
        let Some(cid) = cid else { return };
        self.glue.with_client(cid, move |e| {
            e.cm.leave(cid);
            e.cm.disconnect(cid);
        });
    }
}

/// A UUID's 16 bytes, as RingRTC names users.
fn uuid_bytes(a: &Aci) -> Option<Vec<u8>> {
    uuid::Uuid::parse_str(&a.0).ok().map(|u| u.as_bytes().to_vec())
}

fn aci_of_bytes(b: &[u8]) -> Option<Aci> {
    uuid::Uuid::from_slice(b).ok().map(|u| Aci(u.to_string()))
}

fn group_members(auth: &GroupCallAuth) -> Vec<GroupMember> {
    auth.members
        .iter()
        .filter_map(|(a, id)| Some(GroupMember { user_id: uuid_bytes(a)?, member_id: id.clone() }))
        .collect()
}

impl Drop for Calls {
    /// Hang up and leave any group call. RingRTC itself lives on for the
    /// process, as in Signal's apps: a group call's own thread can still be
    /// using WebRTC after it's told to go, so closing under it crashes.
    fn drop(&mut self) {
        let clients: Vec<_> = {
            let mut g = self.glue.groups.lock().unwrap();
            g.current = None;
            g.in_call = None;
            g.by_client.drain().map(|(cid, _)| cid).collect()
        };
        self.glue.actor.send(move |e| {
            e.cm.hangup();
            for cid in clients {
                e.cm.leave(cid);
                e.cm.disconnect(cid);
            }
        });
    }
}

/// The system's default microphone and speaker (RingRTC finds devices a
/// moment after it starts).
fn default_devices(f: &mut PeerConnectionFactory) {
    for _ in 0..20 {
        let (Ok(play), Ok(rec)) = (f.get_audio_playout_devices(), f.get_audio_recording_devices()) else {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        let play = play.default.default_for_voip().or_else(|| play.list.first().cloned());
        let rec = rec.default.default_for_voip().or_else(|| rec.list.first().cloned());
        if let (Some(play), Some(rec)) = (play, rec) {
            if f.set_audio_playout_device_by_id(&play.unique_id, 0).is_err() {
                tracing::warn!("could not pick the speaker");
            }
            if f.set_audio_recording_device_by_id(&rec.unique_id, 0).is_err() {
                tracing::warn!("could not pick the microphone");
            }
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    tracing::warn!("no microphone or speaker found for calls");
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Signaling goes out one message at a time, in RingRTC's order, and
/// RingRTC hears whether each went.
async fn send_in_order(glue: Glue, mut rx: mpsc::UnboundedReceiver<Outgoing>) {
    while let Some(o) = rx.recv().await {
        let sent = glue.client.send_call_signal(&o.peer, o.to_device, o.signal).await;
        match (o.call, sent) {
            (Some(call), Ok(())) => glue.actor.send(move |e| e.cm.message_sent(call)),
            (Some(call), Err(err)) => {
                tracing::warn!("call signaling didn't send: {err}");
                glue.actor.send(move |e| e.cm.message_send_failure(call));
            }
            (None, Err(err)) => tracing::warn!("a group call message didn't send: {err}"),
            (None, Ok(())) => {}
        }
    }
}

/// Signaling coming in, to RingRTC with both identity keys.
async fn receive(glue: Glue, mut rx: mpsc::UnboundedReceiver<CallSignalEvent>) {
    let mut keys: HashMap<Aci, CallKeys> = HashMap::new();
    while let Some(ev) = rx.recv().await {
        // Fresh keys with each offer and answer (they could have changed).
        let fresh = matches!(ev.signal, CallSignal::Offer { .. } | CallSignal::Answer { .. });
        if fresh || !keys.contains_key(&ev.peer) {
            match glue.client.call_keys(&ev.peer).await {
                Ok(k) => {
                    keys.insert(ev.peer.clone(), k);
                }
                Err(err) => {
                    tracing::warn!("no keys for a call: {err}");
                    continue;
                }
            }
        }
        let k = keys[&ev.peer].clone();
        if ev.to_device.is_some_and(|d| d != k.device) {
            continue; // for another of our devices
        }
        glue.deliver(ev, k);
    }
}

impl Glue {
    fn deliver(&self, ev: CallSignalEvent, k: CallKeys) {
        let peer = ev.peer.0;
        let from: DeviceId = ev.device;
        let age = Duration::from_millis(now_ms().saturating_sub(ev.at));
        match ev.signal {
            CallSignal::Offer { id, video, opaque } => {
                let media = if video { CallMediaType::Video } else { CallMediaType::Audio };
                match signaling::Offer::new(media, opaque) {
                    Ok(offer) => self.actor.send(move |e| {
                        let received = signaling::ReceivedOffer {
                            offer,
                            age,
                            sender_device_id: from,
                            receiver_device_id: k.device,
                            sender_identity_key: k.theirs,
                            receiver_identity_key: k.ours,
                        };
                        e.cm.received_offer(peer, CallId::new(id), received)
                    }),
                    Err(err) => tracing::warn!("a call offer we can't read: {err}"),
                }
            }
            CallSignal::Answer { id, opaque } => match signaling::Answer::new(opaque) {
                Ok(answer) => self.actor.send(move |e| {
                    let received = signaling::ReceivedAnswer {
                        answer,
                        sender_device_id: from,
                        sender_identity_key: k.theirs,
                        receiver_identity_key: k.ours,
                    };
                    e.cm.received_answer(peer, CallId::new(id), received)
                }),
                Err(err) => tracing::warn!("a call answer we can't read: {err}"),
            },
            CallSignal::Ice { id, candidates } => {
                let ice = signaling::Ice { candidates: candidates.into_iter().map(signaling::IceCandidate::new).collect() };
                self.actor.send(move |e| {
                    e.cm.received_ice(peer, CallId::new(id), signaling::ReceivedIce { ice, sender_device_id: from })
                });
            }
            CallSignal::Hangup { id, kind, device } => {
                let hangup = hangup_of(kind, device);
                self.actor.send(move |e| {
                    e.cm.received_hangup(peer, CallId::new(id), signaling::ReceivedHangup { hangup, sender_device_id: from })
                });
            }
            CallSignal::Busy { id } => {
                self.actor.send(move |e| {
                    e.cm.received_busy(peer, CallId::new(id), signaling::ReceivedBusy { sender_device_id: from })
                });
            }
            // Group calls' messages (rings, media keys).
            CallSignal::Opaque { data, .. } => {
                let Some(sender) = uuid_bytes(&Aci(peer)) else { return };
                self.actor.send(move |e| e.cm.received_call_message(sender, from, k.device, data, age));
            }
        }
    }

    /// Note calls as they go; when one ends, its line in the chat.
    fn keep_track(&self, peer: &Aci, call: u64, phase: &CallPhase) {
        let mut live = self.live.lock().unwrap();
        match phase {
            CallPhase::Incoming { .. } | CallPhase::Outgoing { .. } => {
                let outgoing = matches!(phase, CallPhase::Outgoing { .. });
                live.insert(call, Live { peer: peer.clone(), at: now_ms(), outgoing, accepted: false, connected: false, ringing: false, accept_when_ringing: false });
            }
            CallPhase::Ringing => {
                if let Some(l) = live.get_mut(&call) {
                    l.ringing = true;
                    if std::mem::take(&mut l.accept_when_ringing) {
                        self.actor.send(move |e| e.cm.accept_call(CallId::new(call)));
                    }
                }
            }
            CallPhase::Connected => {
                if let Some(l) = live.get_mut(&call) {
                    l.connected = true;
                    // Muted before there was anyone to tell.
                    self.actor.send(|e| {
                        if e.muted {
                            e.say_muted();
                        }
                    });
                }
            }
            CallPhase::Ended(reason) => {
                if let Some(l) = live.remove(&call) {
                    let (client, reason) = (self.client.clone(), reason.clone());
                    self.rt.spawn(async move {
                        guild_core::calls::log_call(&client, &l.peer, call, l.at, l.outgoing, l.connected, &reason).await;
                    });
                }
            }
            _ => {}
        }
    }

    /// RingRTC is ready for media: fetch relays, then go on. A call we
    /// placed takes any Deafen from before RingRTC made it (one ringing us
    /// can't have one yet: the apps offer Deafen once it's answered).
    fn proceed(&self, call: CallId, peer: Aci, outgoing: bool) {
        let glue = self.clone();
        self.rt.spawn(async move {
            let relays = glue.client.call_relays().await.unwrap_or_else(|err| {
                tracing::warn!("no call relays: {err}");
                vec![]
            });
            // As Signal's apps: the IP-address URLs checked against the
            // hostname, and the plain ones.
            let mut servers = vec![];
            for r in relays {
                if !r.urls_with_ips.is_empty() {
                    let host = r.hostname.clone().unwrap_or_default();
                    servers.push(IceServer::new(r.username.clone(), r.password.clone(), host, r.urls_with_ips));
                }
                if !r.urls.is_empty() {
                    servers.push(IceServer::new(r.username, r.password, String::new(), r.urls));
                }
            }
            let ice = IceConfig { hide_ip: glue.relay_only, ice_servers: IceServers::new(servers) };
            glue.actor.send(move |e| {
                if outgoing && e.deafened {
                    if let Some(c) = e.cm.active_call().ok().filter(|c| c.call_id() == call) {
                        let _ = c.set_deafened(true);
                    }
                }
                let (config, media) = (e.config.clone(), e.media.clone());
                let frames = Frames { sink: glue.sink.clone(), peer: Some(peer) };
                e.cm.proceed(call, NativeCallContext, config, None, media, ice, Some(Box::new(frames)))
            });
        });
    }
}

pub fn hangup_of(kind: HangupKind, device: u32) -> signaling::Hangup {
    use signaling::Hangup;
    match kind {
        HangupKind::Normal => Hangup::Normal,
        HangupKind::Accepted => Hangup::AcceptedOnAnotherDevice(device),
        HangupKind::Declined => Hangup::DeclinedOnAnotherDevice(device),
        HangupKind::Busy => Hangup::BusyOnAnotherDevice(device),
        HangupKind::NeedPermission => Hangup::NeedPermission((device != 0).then_some(device)),
    }
}

/// RingRTC's signaling as ours.
pub fn signal_of(id: u64, m: &signaling::Message) -> CallSignal {
    use signaling::{Hangup, Message};
    match m {
        Message::Offer(o) => CallSignal::Offer { id, video: o.call_media_type == CallMediaType::Video, opaque: o.opaque.clone() },
        Message::Answer(a) => CallSignal::Answer { id, opaque: a.opaque.clone() },
        Message::Ice(i) => CallSignal::Ice { id, candidates: i.candidates.iter().map(|c| c.opaque.clone()).collect() },
        Message::Hangup(h) => {
            let (kind, device) = match *h {
                Hangup::Normal => (HangupKind::Normal, 0),
                Hangup::AcceptedOnAnotherDevice(d) => (HangupKind::Accepted, d),
                Hangup::DeclinedOnAnotherDevice(d) => (HangupKind::Declined, d),
                Hangup::BusyOnAnotherDevice(d) => (HangupKind::Busy, d),
                Hangup::NeedPermission(d) => (HangupKind::NeedPermission, d.unwrap_or(0)),
            };
            CallSignal::Hangup { id, kind, device }
        }
        Message::Busy => CallSignal::Busy { id },
    }
}

impl SignalingSender for Glue {
    // Not translated: for RingRTC.
    fn send_signaling(&self, recipient_id: &str, call_id: CallId, receiver_device_id: Option<DeviceId>, message: signaling::Message) -> RResult<()> {
        let signal = signal_of(call_id.as_u64(), &message);
        let o = Outgoing { peer: Aci(recipient_id.to_string()), to_device: receiver_device_id, call: Some(call_id), signal };
        self.out.send(o).map_err(|_| anyhow::anyhow!("calls have stopped"))
    }

    // Not translated: for RingRTC.
    fn send_call_message(&self, to: UserId, message: Vec<u8>, urgency: group_call::SignalingMessageUrgency) -> RResult<()> {
        let peer = aci_of_bytes(&to).ok_or_else(|| anyhow::anyhow!("not a user"))?;
        self.send_opaque(vec![peer], message, urgency)
    }

    /// To each member (or those named), one by one, as call messages.
    // Not translated: for RingRTC.
    fn send_call_message_to_group(
        &self,
        group: group_call::GroupId,
        message: Vec<u8>,
        urgency: group_call::SignalingMessageUrgency,
        recipients_override: std::collections::HashSet<UserId>,
    ) -> RResult<()> {
        let to: Vec<Aci> = if recipients_override.is_empty() {
            let gid = GroupId(group.as_slice().try_into().map_err(|_| anyhow::anyhow!("not a group id"))?);
            self.groups.lock().unwrap().members.get(&gid).cloned().unwrap_or_default()
        } else {
            recipients_override.iter().filter_map(|u| aci_of_bytes(u)).collect()
        };
        let to = to.into_iter().filter(|a| *a != self.me).collect();
        self.send_opaque(to, message, urgency)
    }

    fn send_call_message_to_adhoc_group(
        &self,
        message: Vec<u8>,
        urgency: group_call::SignalingMessageUrgency,
        _expiration: u64,
        recipients_to_endorsements: HashMap<UserId, Vec<u8>>,
    ) -> RResult<()> {
        // Our media key among them: unsent, nobody there could hear us. One
        // by one, as RingRTC itself sends them to people it has no
        // endorsement for (Signal's apps use those for one sealed send).
        let to = recipients_to_endorsements.keys().filter_map(|u| aci_of_bytes(u)).filter(|a| *a != self.me).collect();
        self.send_opaque(to, message, urgency)
    }
}

impl CallStateHandler for Glue {
    fn handle_call_state(&self, remote_peer_id: &str, call_id: CallId, state: CallState) -> RResult<()> {
        let phase = match state {
            CallState::Incoming(t) => {
                self.proceed(call_id, Aci(remote_peer_id.to_string()), false);
                CallPhase::Incoming { video: t == CallMediaType::Video }
            }
            CallState::Outgoing(t) => {
                self.proceed(call_id, Aci(remote_peer_id.to_string()), true);
                CallPhase::Outgoing { video: t == CallMediaType::Video }
            }
            CallState::Ringing => CallPhase::Ringing,
            CallState::Connecting => CallPhase::Connecting,
            CallState::Connected => CallPhase::Connected,
            CallState::Ended(reason, _) => CallPhase::Ended(format!("{reason:?}")),
            CallState::Rejected(reason) => CallPhase::Rejected(format!("{reason:?}")),
            CallState::Concluded => CallPhase::Concluded,
        };
        let peer = Aci(remote_peer_id.to_string());
        self.keep_track(&peer, call_id.as_u64(), &phase);
        self.events.send(CallEvent::Phase { peer, call: call_id.as_u64(), phase });
        Ok(())
    }

    fn handle_remote_audio_state(&self, remote_peer_id: &str, enabled: bool) -> RResult<()> {
        self.events.send(CallEvent::RemoteAudio { peer: Aci(remote_peer_id.to_string()), on: enabled });
        Ok(())
    }

    fn handle_remote_video_state(&self, remote_peer_id: &str, enabled: bool) -> RResult<()> {
        self.events.send(CallEvent::RemoteVideo { peer: Aci(remote_peer_id.to_string()), on: enabled });
        Ok(())
    }

    fn handle_remote_sharing_screen(&self, remote_peer_id: &str, enabled: bool) -> RResult<()> {
        self.events.send(CallEvent::RemoteSharingScreen { peer: Aci(remote_peer_id.to_string()), on: enabled });
        Ok(())
    }

    fn handle_network_route(&self, _peer: &str, _route: NetworkRoute) -> RResult<()> {
        Ok(())
    }

    fn handle_audio_levels(&self, _peer: &str, _captured: AudioLevel, _received: AudioLevel) -> RResult<()> {
        Ok(())
    }

    fn handle_low_bandwidth_for_video(&self, _peer: &str, _recovered: bool) -> RResult<()> {
        Ok(())
    }
}

impl Glue {
    // Not translated: for RingRTC.
    fn send_opaque(&self, to: Vec<Aci>, data: Vec<u8>, urgency: group_call::SignalingMessageUrgency) -> RResult<()> {
        let urgent = matches!(urgency, group_call::SignalingMessageUrgency::HandleImmediately);
        for peer in to {
            let signal = CallSignal::Opaque { data: data.clone(), urgent };
            self.out.send(Outgoing { peer, to_device: None, call: None, signal }).map_err(|_| anyhow::anyhow!("calls have stopped"))?;
        }
        Ok(())
    }

    /// A group's call token and members: from the last five minutes, or
    /// fresh from Signal's group server.
    async fn auth_for(&self, group: &GroupId) -> Result<GroupCallAuth, String> {
        if let Some((at, a)) = self.auth.lock().unwrap().get(group) {
            if at.elapsed() < Duration::from_secs(300) {
                return Ok(a.clone());
            }
        }
        let a = self.client.group_call_auth(group).await.map_err(|e| e.to_string())?;
        self.auth.lock().unwrap().insert(group.clone(), (std::time::Instant::now(), a.clone()));
        Ok(a)
    }

    fn remember_members(&self, group: &GroupId, auth: &GroupCallAuth) {
        let members = auth.members.iter().map(|(a, _)| a.clone()).collect();
        self.groups.lock().unwrap().members.insert(group.clone(), members);
    }

    fn group_phase(&self, group: &GroupId, phase: GroupCallPhase) {
        self.events.send(CallEvent::Group { group: group.clone(), phase });
    }

    fn group_of(&self, cid: group_call::ClientId) -> Option<GroupId> {
        self.groups.lock().unwrap().by_client.get(&cid).cloned()
    }

    /// Do `f` with RingRTC's group client `cid`, on its thread, unless the
    /// call has ended by then: an ended client is gone from `by_client`
    /// (see `GroupUpdate::Ended`), and calling it again only gets RingRTC's
    /// "Group Client not found".
    fn with_client(&self, cid: group_call::ClientId, f: impl FnOnce(&mut Engine) + Send + 'static) {
        let groups = self.groups.clone();
        self.actor.send(move |e| {
            if groups.lock().unwrap().by_client.contains_key(&cid) {
                f(e);
            }
        });
    }

    /// RingRTC wants a token or member list for a group call: as it
    /// connects and joins (three asks, just after the join fetched both),
    /// and each day after. The join's own, minutes old, does.
    fn refresh_auth(&self, cid: group_call::ClientId, proof: bool) {
        let Some(group) = self.group_of(cid) else { return };
        let glue = self.clone();
        self.rt.spawn(async move {
            match glue.auth_for(&group).await {
                Ok(auth) => {
                    glue.remember_members(&group, &auth);
                    glue.with_client(cid, move |e| {
                        if proof {
                            e.cm.set_membership_proof(cid, auth.proof.clone());
                        } else {
                            e.cm.set_group_members(cid, group_members(&auth));
                        }
                    });
                }
                Err(err) => tracing::warn!("no group call token: {err}"),
            }
        });
    }
}

impl GroupUpdateHandler for Glue {
    fn handle_group_update(&self, update: GroupUpdate) -> RResult<()> {
        use group_call::{ConnectionState, JoinState};
        match update {
            // Call links' calls carry their own credential.
            GroupUpdate::RequestMembershipProof(cid) | GroupUpdate::RequestGroupMembers(cid)
                if self.groups.lock().unwrap().link_clients.contains(&cid) => {}
            GroupUpdate::RequestMembershipProof(cid) => self.refresh_auth(cid, true),
            GroupUpdate::RequestGroupMembers(cid) => self.refresh_auth(cid, false),
            GroupUpdate::ConnectionStateChanged(cid, state) => {
                let phase = match state {
                    ConnectionState::Connecting => GroupCallPhase::Connecting,
                    ConnectionState::Reconnecting => GroupCallPhase::Reconnecting,
                    _ => return Ok(()),
                };
                if let Some(g) = self.group_of(cid) {
                    self.group_phase(&g, phase);
                }
            }
            GroupUpdate::JoinStateChanged(cid, state) => {
                let phase = match state {
                    // Only our own leave is Left. Otherwise RingRTC is
                    // ending the call itself (a refused join, removed
                    // from the call…): Ended follows with why, and
                    // saying Left first would lose that.
                    JoinState::NotJoined(_) if self.groups.lock().unwrap().current == Some(cid) => return Ok(()),
                    JoinState::NotJoined(_) => GroupCallPhase::Left,
                    JoinState::Joined(ours) => {
                        let mut g = self.groups.lock().unwrap();
                        g.devices.insert(ours, self.me.clone());
                        let admin = g.admin_of == Some(cid);
                        drop(g);
                        if admin {
                            // Said once we're in, whoever's asking: the app
                            // offers what only a link's admin may.
                            let Some(group) = self.group_of(cid) else { return Ok(()) };
                            self.group_phase(&group, GroupCallPhase::Joined);
                            self.asking(cid, None);
                            return Ok(());
                        }
                        GroupCallPhase::Joined
                    }
                    JoinState::Pending(_) => GroupCallPhase::Waiting,
                    _ => GroupCallPhase::Joining,
                };
                if let Some(g) = self.group_of(cid) {
                    self.group_phase(&g, phase);
                }
            }
            GroupUpdate::RemoteDeviceStatesChanged(cid, devices) => {
                let Some(group) = self.group_of(cid) else { return Ok(()) };
                let mut devices_now: Vec<CallPerson> = vec![];
                let mut wants = vec![];
                for d in devices {
                    let Some(who) = aci_of_bytes(&d.user_id) else { continue };
                    self.groups.lock().unwrap().devices.insert(d.demux_id, who.clone());
                    if who == self.me {
                        continue;
                    }
                    let h = &d.heartbeat_state;
                    let video = !h.video_muted.unwrap_or(true);
                    let presenting = h.presenting.unwrap_or(false) || h.sharing_screen.unwrap_or(false);
                    if video {
                        // A screen share sharp; cameras as tiles.
                        let (width, height) = if presenting { (1920, 1080) } else { (640, 360) };
                        wants.push(group_call::VideoRequest { demux_id: d.demux_id, width, height, framerate: None });
                    }
                    devices_now.push(CallPerson { who, muted: h.audio_muted.unwrap_or(false), demux: d.demux_id, video, presenting });
                }
                // One entry each, however many devices they're on.
                let people = guild_core::calls::people_of(&devices_now, &self.me);
                self.with_client(cid, move |e| e.cm.request_video(cid, wants, 0));
                self.events.send(CallEvent::GroupPeople { group, people });
            }
            GroupUpdate::PeekChanged { client_id, peek_info } => {
                self.asking(client_id, Some(peek_info.unique_pending_users().into_iter().filter_map(|u| aci_of_bytes(u)).collect()));
            }
            GroupUpdate::PeekResult { request_id, peek_result } => {
                let Some(tx) = self.peeks.lock().unwrap().remove(&request_id) else { return Ok(()) };
                let result = match peek_result {
                    Ok(info) => {
                        let mut people: Vec<Aci> = vec![];
                        for d in info.devices {
                            if let Some(a) = d.user_id.as_deref().and_then(aci_of_bytes) {
                                if !people.contains(&a) {
                                    people.push(a);
                                }
                            }
                        }
                        Ok(people)
                    }
                    // No call under way.
                    Err(status) if status.code == 404 => Ok(vec![]),
                    // Not translated: for the log: a chat's call banner only waits and asks again.
                    Err(status) => Err(format!("Signal's call server said {}.", status.code)),
                };
                let _ = tx.send(result);
            }
            GroupUpdate::Reactions(cid, reactions) => {
                let Some(group) = self.group_of(cid) else { return Ok(()) };
                let reactions = {
                    let g = self.groups.lock().unwrap();
                    reactions.into_iter().filter_map(|r| Some((g.devices.get(&r.demux_id)?.clone(), r.value))).collect::<Vec<_>>()
                };
                if !reactions.is_empty() {
                    self.events.send(CallEvent::Reactions { group, reactions });
                }
            }
            GroupUpdate::Ring { group_id, ring_id, sender_id, update } => {
                let (Ok(id), Some(from)) = (<[u8; 32]>::try_from(group_id.as_slice()), aci_of_bytes(&sender_id)) else { return Ok(()) };
                use group_call::RingUpdate as R;
                let update = match update {
                    R::Requested => RingUpdate::Requested,
                    R::ExpiredRequest => RingUpdate::Expired,
                    R::AcceptedOnAnotherDevice => RingUpdate::AcceptedElsewhere,
                    R::DeclinedOnAnotherDevice => RingUpdate::DeclinedElsewhere,
                    R::BusyLocally | R::BusyOnAnotherDevice => RingUpdate::Busy,
                    R::CancelledByRinger => RingUpdate::Cancelled,
                };
                self.events.send(CallEvent::GroupRing { group: GroupId(id), ring: ring_id.into(), from, update });
            }
            GroupUpdate::AudioLevels(cid, local, levels) => {
                let Some(group) = self.group_of(cid) else { return Ok(()) };
                let me = self.client.me();
                let now = std::time::Instant::now();
                let changed = {
                    let mut g = self.groups.lock().unwrap();
                    let loud: Vec<Aci> = levels
                        .iter()
                        .filter(|l| l.level >= guild_core::calls::SPEAKING_LEVEL)
                        .filter_map(|l| g.devices.get(&l.demux_id).cloned())
                        .chain((local >= guild_core::calls::SPEAKING_LEVEL).then(|| me.clone()))
                        .collect();
                    for a in loud {
                        g.heard.insert(a, now);
                    }
                    let who = guild_core::calls::speaking_now(&g.heard, now);
                    (who != g.speaking).then(|| {
                        g.speaking = who.clone();
                        who
                    })
                };
                if let Some(who) = changed {
                    self.events.send(CallEvent::Speaking { group, who });
                }
            }
            GroupUpdate::RaisedHands(cid, demuxes) => {
                let Some(group) = self.group_of(cid) else { return Ok(()) };
                let hands = {
                    let g = self.groups.lock().unwrap();
                    let mut out: Vec<Aci> = vec![];
                    for a in demuxes.iter().filter_map(|d| g.devices.get(d)) {
                        if !out.contains(a) {
                            out.push(a.clone());
                        }
                    }
                    out
                };
                self.events.send(CallEvent::RaisedHands { group, hands });
            }
            // Asked to mute (as Signal's apps do, we do): mute, and say who.
            GroupUpdate::RemoteMute { client_id, mute_source } => {
                let Some(group) = self.group_of(client_id) else { return Ok(()) };
                let by = self.groups.lock().unwrap().devices.get(&mute_source).cloned();
                self.actor.send(move |e| {
                    e.mute(true);
                    // Says who muted us, so the others' apps can show it.
                    e.cm.set_outgoing_audio_muted_remotely(client_id, mute_source);
                });
                if let Some(by) = by {
                    self.events.send(CallEvent::MutedBy { group, by });
                }
            }
            // Gone from `by_client` before RingRTC lets go of it, so nothing
            // queued after this calls into it (`Glue::with_client`).
            GroupUpdate::Ended(cid, reason, _) => {
                let (group, status) = {
                    let mut g = self.groups.lock().unwrap();
                    let mut status = None;
                    if g.current == Some(cid) {
                        g.current = None;
                        g.in_call = None;
                        g.devices.clear();
                        g.heard.clear();
                        g.speaking.clear();
                        status = g.join_status.take();
                    }
                    g.link_clients.remove(&cid);
                    g.admin_of = g.admin_of.filter(|c| *c != cid);
                    (g.by_client.remove(&cid), status)
                };
                let reason = match (reason, status) {
                    (CallEndReason::SfuClientFailedToJoin, Some(code)) if code >= 400 => guild_core::calls::refused_reason(code),
                    (reason, _) => format!("{reason:?}"),
                };
                if let Some(group) = group {
                    // A refused join's token isn't offered again: the next
                    // try fetches a fresh one.
                    if guild_core::calls::join_refused(&reason) {
                        self.auth.lock().unwrap().remove(&group);
                    }
                    self.group_phase(&group, GroupCallPhase::Ended(reason));
                }
                self.actor.send(move |e| e.cm.delete_group_call_client(cid));
            }
            _ => {}
        }
        Ok(())
    }
}

/// HTTP for RingRTC (Signal's call server), answered back through RingRTC.
struct Http {
    actor: Actor<Engine>,
    rt: Handle,
    web: reqwest::Client,
    /// For Signal's hosts: trusts only Signal's roots (tls.rs).
    signal: reqwest::Client,
    /// Where a join's answer is kept for its reason (`Groups::join_status`).
    groups: Arc<Mutex<Groups>>,
}

/// The call server's path for peeks (GET) and joins (PUT).
const PARTICIPANTS: &str = "/v2/conference/participants";

/// What the call server said to a request that failed, for the log: its
/// status and the start of its answer (it names what it didn't like), as
/// plain text on one line. Never the request: that has the token.
// Not translated: for the log.
fn refusal_line(method: &reqwest::Method, url: &str, code: u16, body: &[u8]) -> String {
    let path = reqwest::Url::parse(url).map(|u| u.path().to_string()).unwrap_or_default();
    let said: String = String::from_utf8_lossy(body).chars().map(|c| if c.is_control() { ' ' } else { c }).take(200).collect();
    match said.trim() {
        "" => format!("Signal's call server said {code} to {method} {path}"),
        said => format!("Signal's call server said {code} to {method} {path}: {said}"),
    }
}

impl http::Delegate for Http {
    fn send_request(&self, request_id: u32, request: http::Request) {
        let web = if tls::is_signal_host(&request.url) { &self.signal } else { &self.web };
        let (actor, web, groups) = (self.actor.clone(), web.clone(), self.groups.clone());
        self.rt.spawn(async move {
            let method = match request.method {
                http::Method::Get => reqwest::Method::GET,
                http::Method::Put => reqwest::Method::PUT,
                http::Method::Post => reqwest::Method::POST,
                http::Method::Delete => reqwest::Method::DELETE,
            };
            let join = method == reqwest::Method::PUT && request.url.ends_with(PARTICIPANTS);
            let mut b = web.request(method.clone(), &request.url).timeout(Duration::from_secs(30));
            for (k, v) in request.headers {
                b = b.header(k, v);
            }
            if let Some(body) = request.body {
                b = b.body(body);
            }
            let response = match b.send().await {
                Ok(r) => {
                    let code = r.status().as_u16();
                    let body = r.bytes().await.ok();
                    if join {
                        // Kept before RingRTC hears it, so it's there when the call ends.
                        groups.lock().unwrap().join_status = Some(code);
                    }
                    // A peek's 404 only means nobody's in the call.
                    if code >= 400 && !(method == reqwest::Method::GET && code == 404) {
                        tracing::warn!("{}", refusal_line(&method, &request.url, code, body.as_deref().unwrap_or_default()));
                    }
                    body.map(|body| http::Response { status: code.into(), body: body.to_vec() })
                }
                Err(err) => {
                    tracing::warn!("call server request failed: {err}");
                    None
                }
            };
            actor.send(move |e| e.cm.received_http_response(request_id, response));
        });
    }
}

/// Remote video from RingRTC's decoder threads to the app's sink, as RGBA.
#[derive(Clone)]
struct Frames {
    sink: Arc<Mutex<Option<VideoSink>>>,
    /// A 1:1 call's other side; `None` in group calls (frames by device).
    peer: Option<Aci>,
}

impl ringrtc::webrtc::media::VideoSink for Frames {
    fn on_video_frame(&self, demux_id: u32, frame: ringrtc::webrtc::media::VideoFrame) {
        let Some(sink) = self.sink.lock().unwrap().clone() else { return };
        // Copied out at once: the frame's buffer is the decoder's.
        let frame = frame.apply_rotation();
        let (width, height) = (frame.width(), frame.height());
        let mut rgba = vec![0u8; width as usize * height as usize * 4];
        if width == 0 || height == 0 || !frame.to_rgba(&mut rgba) {
            return;
        }
        drop(frame);
        let from = match &self.peer {
            Some(p) => VideoFrom::Peer(p.clone()),
            None => VideoFrom::Device(demux_id),
        };
        sink(from, guild_core::calls::VideoFrame { width, height, rgba: Arc::new(rgba) });
    }

    fn box_clone(&self) -> Box<dyn ringrtc::webrtc::media::VideoSink> {
        Box::new(self.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_in_the_log_has_no_token() {
        let url = "https://sfu.example/v2/conference/participants?token=secret";
        assert_eq!(refusal_line(&reqwest::Method::PUT, url, 400, b""), "Signal's call server said 400 to PUT /v2/conference/participants");
        let said = refusal_line(&reqwest::Method::GET, url, 401, "no\nentry".repeat(100).as_bytes());
        assert!(said.starts_with("Signal's call server said 401 to GET /v2/conference/participants: no entry"), "{said}");
        assert!(!said.contains("secret") && !said.contains('\n') && said.len() < 300, "{said}");
    }
}
