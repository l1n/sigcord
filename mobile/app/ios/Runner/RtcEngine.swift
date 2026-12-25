import AVFoundation
import Foundation
import SignalRingRTC
import WebRTC

/// One RingRTC CallManager (Signal's own calling library, as Signal-iOS uses
/// it), signalled in the bridge's JSON (mobile/rust/guild-ffi/src/calls.rs).
/// The iPhone's twin of Android's RtcEngine.kt, in the same shapes:
///
///  - What RingRTC wants sent comes out of `Out.send`:
///    `{"type":"send","peer","to_device"?,"call"?,"signal":{...}}` (answer it
///    with `sent`), `{"type":"send_group","group","recipients":[aci],"signal"}`
///    and `{"type":"need_auth","group"}` (answer with `groupAuth`).
///  - Incoming call messages (the bridge's `call_signal` events, with `keys`
///    from `call_keys` for offers and answers, and `relays` from `call_relays`
///    for offers) go in through `received`.
///  - What happens comes out of `Out.event` in the bridge's `call` event
///    shape, so the app shows RingRTC's calls and the demo's the same way:
///    phases, group, group_people, reactions, raised_hands, muted_by,
///    remote_*, speaking (who's talking, from audio levels) and group_ring.
///
/// Video (Video.swift): remote tracks go to CallVideo's hubs ("peer",
/// "demux:<n>"), our camera (RingRTC's VideoCaptureController, front first)
/// is switched with `setVideo` (1:1: `setLocalVideoEnabled`; group:
/// `isOutgoingVideoMuted`) and previewed through a `CameraTee` ("local");
/// `requestVideo` passes the group call's wanted sizes on. Our screen
/// (`setScreen`, from the ScreenShare broadcast extension through
/// ScreenShare.swift) goes into the same video source instead of the camera,
/// and the others are told it's a screen (our RingRTC's
/// `setOutgoingVideoIsScreenShare` and `setPresenting`, which upstream's iOS
/// API lacks: third_party/ringrtc/SIGCORD-PATCH.md).
///
/// SignalRingRTC runs everything on the main actor, so this does too.
///
/// An accept that comes before RingRTC rings (ringingLocal) is held until
/// then: RingRTC drops an earlier one.
///
/// Call links (Signal's https://signal.link/call/#key=…) as Signal's apps
/// use them: `readLink`, `createLink` and `joinLink`, with the credentials
/// the bridge makes (`call_link_auth`, `call_link_create_auth`). A link's
/// call goes by its room id (b64) in the `group` events, as in the bridge.
@MainActor
final class RtcEngine: CallManagerDelegate, HTTPDelegate, GroupCallDelegate {
  typealias CallManagerDelegateCallType = RtcPeer

  /// Where events and sends go (Calls.swift, or the loopback's other side).
  struct Out {
    let event: @MainActor ([String: Any]) -> Void
    let send: @MainActor ([String: Any]) -> Void
  }

  nonisolated static let tag = "SGCalls"
  nonisolated static let linkPrefix = "https://signal.link/call/#key="

  /// Our ACI.
  private let me: String
  private let out: Out
  /// Relay-only (Signal's default): the other side never learns our IP.
  private let hideIp: Bool

  private let http = HTTPClient()
  private var manager: CallManager<RtcPeer, RtcEngine>?
  private lazy var web = HttpsOnly()

  /// The capturer RingRTC wants for every call: started only when Dart
  /// turns our video on (after asking for the camera). Until then our video
  /// track stays off, which is what Signal's apps send for a voice call.
  /// Gated (CameraGate), so a 1:1 call can send our screen without it.
  private lazy var camera: VideoCaptureController = {
    let c = VideoCaptureController()
    CameraGate.install(c)
    return c
  }()
  /// Where video goes to be seen (nil: nowhere, as in the loopback test).
  private let video: CallVideo?
  /// Our camera's on in the call now (as Dart asked).
  private var videoOn = false
  /// Our screen goes into the call instead (ScreenShare.swift).
  private(set) var screenOn = false
  let screenFeed = ScreenFeed()
  /// SignalRingRTC's caps on a call's video source (GroupCall.swift,
  /// CallManager.swift), put back after a screen share.
  static let groupVideoFormat = (640, 360)
  static let directVideoFormat = (1280, 720)
  private var tee: CameraTee?
  private var peerTrack: RTCVideoTrack?
  private var groupTracks: [UInt32: RTCVideoTrack] = [:]

  /// The 1:1 call now.
  private final class Direct {
    let peer: String
    let outgoing: Bool
    var id: UInt64?
    var relays: [[String: Any]]?
    var video = false
    /// RingRTC has its media (proceed done): audio can be switched.
    var proceeded = false
    /// We answered it.
    var accepted = false
    var connected = false
    /// Our microphone's sound has gone out (said once in the log).
    var heardMic = false
    /// Placed or answered (core's DirectLive::ours): else it only rings
    /// us, and gives way to a call we start.
    var ours: Bool { outgoing || accepted || connected }
    init(peer: String, outgoing: Bool) {
      self.peer = peer
      self.outgoing = outgoing
    }
  }

  private var direct: Direct?

  /// A call accepted before it rang: accepted when it does.
  private var acceptWhenRinging: String?
  private var rang = Set<String>()

  /// Relays sent along with offers, until RingRTC starts the call.
  private var offerRelays: [String: [[String: Any]]] = [:]

  private final class Group {
    let id: String
    let call: GroupCall
    let link: Bool
    /// A call on a link we made.
    let admin: Bool
    var auth: [String: Any]?
    var phase = ""
    var leaving = false
    /// Who each device in the call is (its demux id).
    var demux: [UInt32: String] = [:]
    /// Who was last loud when (by ACI), and who counts as talking now.
    var loudAt: [String: Date] = [:]
    var speaking = Set<String>()
    var speakCheck = 0
    init(id: String, call: GroupCall, link: Bool = false, admin: Bool = false) {
      self.id = id
      self.call = call
      self.link = link
      self.admin = admin
    }
  }

  private var group: Group?
  private var muted = false

  /// Deafened: nothing of the call plays, through our RingRTC's Deafen
  /// (their levels still come, so who's talking still shows). Kept, as
  /// `muted` is, for a call RingRTC hasn't made yet: only `begin` starts them
  /// afresh.
  private var deafened = false

  /// The self-test's (Loopback.swift): what answers for the call server, what
  /// stands in for the microphone and speaker, and a 1:1 call's sound levels
  /// (ours, theirs).
  typealias Server = @MainActor (HTTPRequest) -> (UInt16, Data?)
  private let server: Server?
  private let sound: RTCAudioDevice?
  private let levels: (@Sendable (UInt16, UInt16) -> Void)?

  /// Audio level (of 32767) at which someone counts as talking, how long
  /// they stay talking after, and how often RingRTC reports levels.
  static let talkingLevel: UInt16 = 1000
  static let talkingHold: TimeInterval = 0.6
  static let levelsEveryMs: UInt64 = 200

  init(
    me: String, out: Out, hideIp: Bool = true, video: CallVideo? = nil, server: Server? = nil, sound: RTCAudioDevice? = nil,
    levels: (@Sendable (UInt16, UInt16) -> Void)? = nil
  ) {
    self.me = me.lowercased()
    self.out = out
    self.hideIp = hideIp
    self.video = video
    self.server = server
    self.sound = sound
    self.levels = levels
  }

  func start() {
    RtcEngine.initialize()
    guard let uuid = UUID(uuidString: me) else {
      DebugLog.w(RtcEngine.tag, "not an ACI, calls off")
      return
    }
    http.delegate = self
    let m = CallManager<RtcPeer, RtcEngine>(httpClient: http, audioDevice: sound)
    m.delegate = self
    m.setSelfUuid(uuid)
    manager = m
  }

  var started: Bool { manager != nil }

  /// Ends what's going on and lets the CallManager go (which closes
  /// RingRTC). With a group call still around it's kept instead: closing
  /// RingRTC under a group call's client isn't safe (see the desktop's).
  func close() {
    let hadGroup = group != nil
    if hadGroup { leave() }
    if direct != nil { attempt("hangup") { try manager?.hangup() } }
    if let m = manager {
      if hadGroup {
        RtcEngine.retired.append(m)
      } else {
        // Let RingRTC finish with the call first.
        RtcEngine.after(1.5) { withExtendedLifetime(m) {} }
      }
    }
    manager = nil
  }

  private static var retired: [AnyObject] = []

  // MARK: - 1:1 calls

  /// Call `peer` (voice). `device` is our device id.
  func place(peer: String, device: UInt32, relays: [[String: Any]]?) {
    let peer = peer.lowercased()
    guard let m = manager else { return phase(peer, "0", "rejected", reason: "NotStarted") }
    if direct?.ours == true || group != nil { return phase(peer, "0", "rejected", reason: "AlreadyInCall") }
    guard let uuid = UUID(uuidString: peer) else { return phase(peer, "0", "rejected", reason: "InternalFailure") }
    giveWay()
    let d = Direct(peer: peer, outgoing: true)
    d.relays = relays
    direct = d
    videoOn = false
    attempt("place") { try m.placeCall(call: RtcPeer(peer), remoteUuid: uuid, callMediaType: .audioCall, localDevice: device) }
  }

  /// The call only ringing us gives way to one of ours. Core sends its busy
  /// if it has heard of the call (it rang); otherwise we do, as in
  /// shouldStartCall. Never the group call's or placed call's end: RingRTC's
  /// word that this one ended no longer finds it in `direct`.
  private func giveWay() {
    guard let d = direct, !d.ours else { return }
    direct = nil
    dropPeerTrack()
    guard let id = d.id else { return }
    if !rang.contains(String(id)) { sendBusy(d.peer, id) }
    manager?.drop(callId: id)
  }

  /// Let go of a call core has turned away busy, telling them nothing.
  func drop(_ call: String) {
    guard let id = UInt64(call) else { return }
    if let d = direct, d.id == id {
      if d.ours { return }
      direct = nil
      dropPeerTrack()
    }
    manager?.drop(callId: id)
  }

  func accept(_ call: String) {
    if let d = direct, let id = d.id, String(id) == call { d.accepted = true }
    if !rang.contains(call) {
      acceptWhenRinging = call
      return
    }
    attempt("accept") { try manager?.accept(callId: RtcEngine.idOf(call)) }
  }

  /// Hang up or decline the 1:1 call, or leave the group call.
  func hangup() {
    if group != nil { return leave() }
    attempt("hangup") { try manager?.hangup() }
  }

  /// A reaction (an emoji) in the group call.
  func react(_ value: String) {
    group?.call.react(value: value)
  }

  /// Hear nothing of the call, or hear it again.
  func deafen(_ on: Bool) {
    deafened = on
    if let g = group { g.call.setDeafened(on) } else if direct != nil { manager?.setDeafened(on) }
  }

  /// The app starts a call of ours, or answers one: heard, and muted or
  /// not, however the last ended. Before it asks for the microphone or
  /// anything else, so a `mute` or `deafen` since then holds.
  func begin(muted: Bool) {
    self.muted = muted
    deafened = false
  }

  /// Whether the group call has our microphone off, as the others see it (the
  /// self-test).
  var mutedInGroup: Bool? { group?.call.isOutgoingAudioMuted }

  func mute(_ on: Bool) {
    muted = on
    if let g = group {
      // Already so after a remote mute (Dart's muted_by answer): leave it,
      // so the others keep seeing who muted us.
      if g.call.isOutgoingAudioMuted != on { g.call.isOutgoingAudioMuted = on }
    } else if let d = direct, d.proceeded {
      // Before RingRTC has the call's media there's nothing to switch;
      // the call starts with !muted once connected.
      manager?.setLocalAudioEnabled(enabled: !on)
    }
  }

  /// What happened to a message RingRTC asked us to send.
  func sent(call: String?, ok: Bool) {
    guard let call = call, let id = UInt64(call), let m = manager else { return }
    if ok {
      attempt("sent") { try m.signalingMessageDidSend(callId: id) }
    } else {
      m.signalingMessageDidFail(callId: id)
    }
  }

  /// An incoming call message: a `call_signal` event (+ keys, relays).
  func received(_ j: [String: Any]) {
    guard let m = manager else { return }
    attempt("received") {
      let peer = try J.str(j, "peer").lowercased()
      guard let remote = UUID(uuidString: peer) else { throw CallsError("not an ACI") }
      let device = J.u32(j["device"]) ?? 1
      let sig = try J.obj(j, "signal")
      let keys = j["keys"] as? [String: Any]
      let local = J.u32(keys?["device"]) ?? J.u32(j["to_device"]) ?? 1
      let nowMs = Date().timeIntervalSince1970 * 1000
      let atMs = (j["at"] as? NSNumber)?.doubleValue ?? nowMs
      let age = UInt64(max(0, (nowMs - atMs) / 1000))
      switch try J.str(sig, "kind") {
      case "offer":
        guard let k = keys else { throw CallsError("an offer needs keys") }
        let id = try RtcEngine.idOf(J.str(sig, "id"))
        if let r = j["relays"] as? [[String: Any]] { offerRelays[String(id)] = r }
        let type: CallMediaType = (sig["video"] as? Bool) == true ? .videoCall : .audioCall
        // The offer's id goes with it: RingRTC names only the call
        // reference when it turns the offer away (onEvent).
        try m.receivedOffer(
          call: RtcPeer(peer, offer: String(id)), remoteUuid: remote, sourceDevice: device, callId: id, opaque: J.bytes(sig, "opaque"),
          messageAgeSec: age, callMediaType: type, localDevice: local,
          senderIdentityKey: J.bytes(k, "theirs"), receiverIdentityKey: J.bytes(k, "ours"))
      case "answer":
        guard let k = keys else { throw CallsError("an answer needs keys") }
        try m.receivedAnswer(
          remoteUuid: remote, sourceDevice: device, callId: RtcEngine.idOf(J.str(sig, "id")), opaque: J.bytes(sig, "opaque"),
          senderIdentityKey: J.bytes(k, "theirs"), receiverIdentityKey: J.bytes(k, "ours"))
      case "ice":
        let c = (sig["candidates"] as? [String] ?? []).compactMap { RtcEngine.unb64($0) }
        try m.receivedIceCandidates(remoteUuid: remote, sourceDevice: device, callId: RtcEngine.idOf(J.str(sig, "id")), candidates: c)
      case "hangup":
        let kind = RtcEngine.hangupType(sig["hangup"] as? String ?? "normal")
        try m.receivedHangup(
          remoteUuid: remote, sourceDevice: device, callId: RtcEngine.idOf(J.str(sig, "id")), hangupType: kind,
          deviceId: J.u32(sig["device"]) ?? 0)
      case "busy":
        try m.receivedBusy(remoteUuid: remote, sourceDevice: device, callId: RtcEngine.idOf(J.str(sig, "id")))
      case "opaque":
        m.receivedCallMessage(senderUuid: remote, senderDeviceId: device, localDeviceId: local, message: try J.bytes(sig, "data"), messageAgeSec: age)
      case let other:
        DebugLog.w(RtcEngine.tag, "unknown call signal \(other)")
      }
    }
  }

  private func proceed(_ id: UInt64, _ relays: [[String: Any]]?) {
    guard let m = manager else { return }
    do {
      try m.proceed(
        callId: id, iceServers: RtcEngine.iceServers(relays), hideIp: hideIp, videoCaptureController: camera,
        // Levels: only to log whether our microphone's sound goes out.
        dataMode: .normal, audioLevelsIntervalMillis: RtcEngine.levelsEveryMs)
      if let d = direct, d.id == id { d.proceeded = true }
    } catch {
      DebugLog.w(RtcEngine.tag, "proceed: \(error)")
      m.drop(callId: id)
    }
  }

  // MARK: - video

  /// Our camera on or off in the call (Dart asked for the camera first).
  /// Before the call has its media it's remembered, and switched on with it.
  func setVideo(_ on: Bool) -> Bool {
    if direct == nil && group == nil { return false }
    if on && screenOn { _ = setScreen(false) }
    videoOn = on
    applyVideo()
    if !on { video?.hub("local").clear() }
    return true
  }

  /// Point the camera we use (if it's running) the way Dart asked.
  func cameraFacing(_ front: Bool) {
    if videoOn && (group != nil || direct?.proceeded == true) && camera.isUsingFrontCamera != front {
      camera.switchCamera(isUsingFrontCamera: front)
    }
  }

  private func applyVideo() {
    if let g = group {
      watchCamera()
      if g.call.isOutgoingVideoMuted == videoOn { g.call.isOutgoingVideoMuted = !videoOn }
      if videoOn {
        camera.startCapture()
        cameraFacing(video?.front ?? true)
      } else {
        camera.stopCapture()
      }
    } else if let d = direct, d.proceeded, let m = manager {
      watchCamera()
      // Starts or stops the capturer, and tells them.
      m.setLocalVideoEnabled(call: RtcPeer(d.peer), enabled: videoOn)
      if videoOn { cameraFacing(video?.front ?? true) }
    }
  }

  /// Whether we send video now (our camera or screen), so a reaction can be
  /// drawn into it.
  var sendingVideo: Bool { videoOn || screenOn }

  /// Whether our screen could go into the call now: a group call, or a 1:1
  /// call with its media.
  var canShareScreen: Bool { group != nil || direct?.proceeded == true }

  /// Our screen into the call instead of the camera (frames come through
  /// `screenFeed`), or off, and the others told which it is. In a group call
  /// that's our video unmuted; in a 1:1 call, RingRTC's video on with the
  /// camera gate shut, so its capturer never starts. False: not now.
  func setScreen(_ on: Bool) -> Bool {
    if !on {
      guard screenOn else { return true }
      screenOn = false
      screenFeed.detach()
      if let g = group {
        if !g.call.isOutgoingVideoMuted { g.call.isOutgoingVideoMuted = true }
      } else if let d = direct, d.proceeded, let m = manager {
        m.setLocalVideoEnabled(call: RtcPeer(d.peer), enabled: false)
      }
      markScreen(false)
      // What RingRTC "started" behind the gate counts as stopped.
      camera.stopCapture()
      CameraGate.shut(camera, false)
      video?.hub("local").clear()
      return true
    }
    if screenOn { return true }
    guard canShareScreen, let source = videoSource() else { return false }
    if direct != nil && !CameraGate.shut(camera, true) { return false }
    if videoOn {
      camera.stopCapture()
      videoOn = false
    }
    screenOn = true
    screenFeed.attach(
      source: source, preview: video?.hub("local"), reactions: video?.reactions,
      restore: group != nil ? RtcEngine.groupVideoFormat : RtcEngine.directVideoFormat)
    if let g = group {
      if g.call.isOutgoingVideoMuted { g.call.isOutgoingVideoMuted = false }
    } else if let d = direct, let m = manager {
      // Our video on, and they're told; the gate keeps the camera off.
      m.setLocalVideoEnabled(call: RtcPeer(d.peer), enabled: true)
    }
    markScreen(true)
    return true
  }

  /// Tell the others whether our video is our screen (and have it encoded as
  /// one: sharp rather than smooth).
  private func markScreen(_ on: Bool) {
    if let g = group {
      g.call.setOutgoingVideoIsScreenShare(on)
      g.call.setPresenting(on)
    } else if direct?.proceeded == true {
      manager?.setOutgoingVideoIsScreenShare(on)
    }
  }

  /// The call's video source: the capturer's delegate (RingRTC sets it for
  /// each call), perhaps behind our tee.
  private func videoSource() -> RTCVideoSource? {
    guard let cap = CameraGate.capturer(camera) else { return nil }
    if let t = cap.delegate as? CameraTee { return t.source as? RTCVideoSource }
    return cap.delegate as? RTCVideoSource
  }

  /// RingRTC hands the capturer's frames straight to the call's video source
  /// (set as the capturer's delegate at proceed or connect); our preview
  /// needs them too, so a tee goes between. VideoCaptureController keeps its
  /// capturer private: it's found by reflection.
  private func watchCamera() {
    guard let v = video, let cap = CameraGate.capturer(camera)
    else { return DebugLog.w(RtcEngine.tag, "no camera preview (capturer not found)") }
    if let t = cap.delegate as? CameraTee, t === tee { return }
    let t = CameraTee(source: cap.delegate, preview: v.hub("local"), reactions: v.reactions)
    cap.delegate = t
    tee = t
  }

  /// The call's over: camera and screen off, remote video let go.
  private func endVideo() {
    if videoOn { camera.stopCapture() }
    videoOn = false
    if screenOn {
      screenOn = false
      screenFeed.detach()
      camera.stopCapture()
    }
    CameraGate.shut(camera, false)
    video?.hub("local").clear()
    dropPeerTrack()
    guard let v = video else { return groupTracks.removeAll() }
    for (demux, t) in groupTracks {
      t.remove(v.hub("demux:\(demux)"))
      v.hub("demux:\(demux)").clear()
    }
    groupTracks.removeAll()
  }

  private func dropPeerTrack() {
    if let t = peerTrack, let v = video {
      t.remove(v.hub("peer"))
      v.hub("peer").clear()
    }
    peerTrack = nil
  }

  /// Each remote device's video track to its "demux:<n>" hub, as they come
  /// and go.
  private func attachGroupVideo(_ gc: GroupCall) {
    guard let v = video else { return }
    let states = gc.remoteDeviceStates
    for (demux, t) in groupTracks where states[demux]?.videoTrack !== t {
      t.remove(v.hub("demux:\(demux)"))
      v.hub("demux:\(demux)").clear()
      groupTracks[demux] = nil
    }
    for (demux, d) in states {
      guard let t = d.videoTrack, groupTracks[demux] == nil else { continue }
      t.add(v.hub("demux:\(demux)"))
      groupTracks[demux] = t
    }
  }

  /// The sizes the group call's tiles show ({demux, width, height}), so the
  /// SFU sends each device's video at about that size.
  func requestVideo(_ requests: [[String: Any]], activeSpeakerHeight: Int) {
    guard let g = group else { return }
    func u16(_ v: Any?) -> UInt16 { UInt16(clamping: max(0, (v as? NSNumber)?.intValue ?? 0)) }
    let list = requests.compactMap { r -> VideoRequest? in
      guard let demux = J.u32(r["demux"]) else { return nil }
      return VideoRequest(demuxId: demux, width: u16(r["width"]), height: u16(r["height"]), framerate: nil)
    }
    g.call.updateVideoRequests(resolutions: list, activeSpeakerHeight: u16(activeSpeakerHeight))
  }

  // MARK: - group calls

  /// Join `groupB64`'s call on the SFU at `sfu`, with `group_call_auth`'s
  /// answer ({proof, members:[{aci,id}]}).
  func joinGroup(_ groupB64: String, sfu: String, auth: [String: Any]) {
    guard let m = manager else { return groupPhase(groupB64, "ended", reason: "NotStarted") }
    if direct?.ours == true || group != nil { return groupPhase(groupB64, "ended", reason: "AlreadyInCall") }
    giveWay()
    guard let gid = RtcEngine.unb64(groupB64),
      let gc = m.createGroupCall(
        groupId: gid, sfuUrl: sfu, hkdfExtraInfo: Data(), audioLevelsIntervalMillis: RtcEngine.levelsEveryMs,
        videoCaptureController: camera)
    else { return groupPhase(groupB64, "ended", reason: "InternalFailure") }
    let g = Group(id: groupB64, call: gc)
    g.auth = auth
    enter(g) { self.applyAuth(gc, auth) }
  }

  private func enter(_ g: Group, then: () -> Void) {
    g.call.delegate = self
    group = g
    groupPhase(g.id, "connecting")
    videoOn = false
    g.call.isOutgoingVideoMuted = true
    g.call.isOutgoingAudioMuted = muted
    // On iOS the call's RingRTC client comes with connect(): the
    // credentials go to it after that, before joining.
    guard g.call.connect() else {
      group = nil
      return groupPhase(g.id, "ended", reason: "InternalFailure")
    }
    // Deafened while the app set the call up: silent from the start.
    if deafened { g.call.setDeafened(true) }
    then()
    g.call.join()
  }

  /// Raise or lower our hand in the group call.
  func raiseHand(_ on: Bool) {
    group?.call.raiseHand(raise: on)
  }

  /// Ask `aci` to mute (each of their devices in the group call).
  func remoteMute(_ aci: String) {
    guard let g = group else { return }
    let aci = aci.lowercased()
    for (demux, who) in g.demux where who == aci { g.call.sendRemoteMuteRequest(demux) }
  }

  /// Ring the group's members for the group call we're in.
  func ringGroup() {
    group?.call.ringAll()
  }

  /// Turn down a group call's ring (a `group_ring` "requested").
  func declineRing(group groupB64: String, ring: String) throws {
    guard let m = manager else { throw CallsError("calls haven't started") }
    guard let gid = RtcEngine.unb64(groupB64), let id = Int64(ring) else { throw CallsError("bad group or ring") }
    try m.cancelGroupRing(groupId: gid, ringId: id, reason: .declinedByUser)
  }

  /// Fresh `group_call_auth` for the group call (after `need_auth`).
  func groupAuth(_ groupB64: String, auth: [String: Any]) {
    guard let g = group, g.id == groupB64 else { return }
    g.auth = auth
    applyAuth(g.call, auth)
  }

  private func applyAuth(_ gc: GroupCall, _ auth: [String: Any]) {
    if let proof = auth["proof"] as? String, let p = RtcEngine.unb64(proof) {
      gc.updateMembershipProof(proof: p)
    }
    gc.updateGroupMembers(members: RtcEngine.members(auth))
  }

  private func leave() {
    guard let g = group else { return }
    g.leaving = true
    g.speakCheck += 1
    g.call.leave()
    g.call.disconnect()
    group = nil
    endVideo()
    groupPhase(g.id, "left")
  }

  /// Who's in a group's call (ACIs), without joining; nil: failed.
  func peek(sfu: String, auth: [String: Any], done: @escaping @MainActor ([String]?) -> Void) {
    guard let m = manager, let proof = (auth["proof"] as? String).flatMap(RtcEngine.unb64) else { return done(nil) }
    let req = PeekRequest(sfuURL: sfu, membershipProof: proof, groupMembers: RtcEngine.members(auth))
    Task { @MainActor in
      let r = await m.sfuClient.peek(request: req)
      done(r.errorStatusCode == nil ? r.peekInfo.joinedMembers.map { $0.uuidString.lowercased() } : nil)
    }
  }

  nonisolated static func members(_ auth: [String: Any]) -> [GroupMember] {
    (auth["members"] as? [[String: Any]] ?? []).compactMap { o in
      guard let aci = (o["aci"] as? String).flatMap(UUID.init(uuidString:)),
        let id = (o["id"] as? String).flatMap(RtcEngine.unb64)
      else { return nil }
      return GroupMember(userId: aci, userIdCipherText: id)
    }
  }

  // MARK: - call links

  /// A link's root key and room id (b64), for `call_link_auth`.
  func linkKeys(_ link: String) throws -> [String: Any] {
    let key = try RtcEngine.rootKey(link)
    return ["root_key": RtcEngine.b64(key.bytes), "room_id": RtcEngine.b64(key.deriveRoomId())]
  }

  /// A new link's keys (not yet made on the server): see `createLink`.
  func newLink() -> [String: Any] {
    let key = CallLinkRootKey.generate()
    return [
      "link": RtcEngine.linkPrefix + key.unredactedString,
      "root_key": RtcEngine.b64(key.bytes),
      "room_id": RtcEngine.b64(key.deriveRoomId()),
      "admin": RtcEngine.b64(CallLinkRootKey.generateAdminPasskey()),
    ]
  }

  /// Look `link` up, or make `change` (core's LinkChange) to it with its
  /// `admin` passkey. `done` gets the call server's answer as core takes it
  /// (its LinkAnswer): {info}, {deleted} or {fail: {status}}.
  func askLink(
    sfu: String, link: String, presentation: String, admin: String?, change: [String: Any]?,
    done: @escaping @MainActor ([String: Any]?, String?) -> Void
  ) {
    guard let m = manager else { return done(nil, "calls haven't started") }
    do {
      let key = try RtcEngine.rootKey(link)
      let auth = [UInt8](try RtcEngine.bytes(presentation))
      let pass = try admin.map(RtcEngine.bytes) ?? Data()
      let what = change?["change"] as? String
      let name = change?["name"] as? String ?? ""
      let on = change?["on"] as? Bool
      Task { @MainActor in
        let told: SFUResult<CallLinkState>
        switch what {
        case nil:
          told = await m.sfuClient.readCallLink(sfuUrl: sfu, authCredentialPresentation: auth, linkRootKey: key)
        case "rename":
          told = await m.sfuClient.updateCallLinkName(
            sfuUrl: sfu, authCredentialPresentation: auth, linkRootKey: key, adminPasskey: pass, newName: name)
        case "approval":
          guard let on = on else { return done(nil, "on missing") }
          told = await m.sfuClient.updateCallLinkRestrictions(
            sfuUrl: sfu, authCredentialPresentation: auth, linkRootKey: key, adminPasskey: pass, restrictions: on ? .adminApproval : .none)
        case "delete":
          switch await m.sfuClient.deleteCallLink(sfuUrl: sfu, authCredentialPresentation: auth, linkRootKey: key, adminPasskey: pass) {
          case .success: done(["deleted": true], nil)
          case .failure(let status): done(RtcEngine.linkFail(status), nil)
          }
          return
        default:
          return done(nil, "unknown change to a call link")
        }
        switch told {
        case .success(let state): done(["info": RtcEngine.linkJson(link, key, state)], nil)
        case .failure(let status): done(RtcEngine.linkFail(status), nil)
        }
      }
    } catch {
      done(nil, "\(error)")
    }
  }

  /// Make `link` (from `newLink`) on the server, with admin approval on as
  /// Signal makes them, then name it. `done`: as `askLink`.
  func createLink(
    sfu: String, link: String, admin: String, name: String, create: [String: Any], auth: String,
    done: @escaping @MainActor ([String: Any]?, String?) -> Void
  ) {
    guard let m = manager else { return done(nil, "calls haven't started") }
    do {
      let key = try RtcEngine.rootKey(link)
      let pass = try RtcEngine.bytes(admin)
      let presentation = try J.bytes(create, "presentation")
      let params = try J.bytes(create, "public_params")
      let nameAuth = try RtcEngine.bytes(auth)
      Task { @MainActor in
        let made = await m.sfuClient.createCallLink(
          sfuUrl: sfu, createCredentialPresentation: [UInt8](presentation), linkRootKey: key, adminPasskey: pass,
          callLinkPublicParams: [UInt8](params), restrictions: .adminApproval)
        guard case .success(let state) = made else {
          if case .failure(let status) = made { done(RtcEngine.linkFail(status), nil) }
          return
        }
        if name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
          return done(["info": RtcEngine.linkJson(link, key, state)], nil)
        }
        let named = await m.sfuClient.updateCallLinkName(
          sfuUrl: sfu, authCredentialPresentation: [UInt8](nameAuth), linkRootKey: key, adminPasskey: pass, newName: name)
        if case .success(let n) = named {
          done(["info": RtcEngine.linkJson(link, key, n)], nil)
        } else {
          done(["info": RtcEngine.linkJson(link, key, state)], nil)
        }
      }
    } catch {
      done(nil, "\(error)")
    }
  }

  /// Join `link`'s call (`admin`: its passkey, if it's ours).
  func joinLink(sfu: String, link: String, auth: [String: Any], admin: String?) {
    guard let key = try? RtcEngine.rootKey(link) else { return }
    let room = RtcEngine.b64(key.deriveRoomId())
    guard let m = manager else { return groupPhase(room, "ended", reason: "NotStarted") }
    if direct?.ours == true || group != nil { return groupPhase(room, "ended", reason: "AlreadyInCall") }
    giveWay()
    guard let endorsement = (auth["endorsement_public_key"] as? String).flatMap(RtcEngine.unb64),
      let presentation = (auth["presentation"] as? String).flatMap(RtcEngine.unb64),
      let gc = m.createCallLinkCall(
        sfuUrl: sfu, endorsementPublicKey: endorsement, authCredentialPresentation: [UInt8](presentation), linkRootKey: key,
        adminPasskey: admin.flatMap(RtcEngine.unb64), hkdfExtraInfo: Data(), audioLevelsIntervalMillis: RtcEngine.levelsEveryMs,
        videoCaptureController: camera)
    else { return groupPhase(room, "ended", reason: "InternalFailure") }
    enter(Group(id: room, call: gc, link: true, admin: admin != nil)) {}
  }

  /// Let `aci` into the call on our link, or refuse them.
  func answerRequest(_ aci: String, letIn: Bool) {
    guard let g = group, g.admin, let who = UUID(uuidString: aci) else { return }
    if letIn { g.call.approveUser(who) } else { g.call.denyUser(who) }
  }

  /// Put `aci` out of the call on our link (each of their devices); `block`:
  /// for good.
  func removeFromCall(_ aci: String, block: Bool) {
    guard let g = group, g.admin else { return }
    let aci = aci.lowercased()
    for (demux, who) in g.demux where who == aci {
      if block { g.call.blockClient(demuxId: demux) } else { g.call.removeClient(demuxId: demux) }
    }
  }

  /// Who's asking to join: only the link's admin hears, once in the call.
  private func sayAsking(_ g: Group) {
    guard g.admin, g.phase == "joined" else { return }
    var who: [String] = []
    for u in g.call.peekInfo?.pendingUsers ?? [] where !who.contains(u.uuidString.lowercased()) { who.append(u.uuidString.lowercased()) }
    emit(["event": "join_requests", "group": g.id, "who": who])
  }

  /// What core makes words of (LinkFail).
  nonisolated private static func linkFail(_ status: UInt16) -> [String: Any] { ["fail": ["status": status]] }

  nonisolated private static func linkJson(_ link: String, _ key: CallLinkRootKey, _ s: CallLinkState) -> [String: Any] {
    [
      "link": link,
      "name": s.name,
      "approval": s.restrictions == .adminApproval,
      "revoked": s.revoked,
      "expires_at": Int64(s.expiration.timeIntervalSince1970 * 1000),
      "room": b64(key.deriveRoomId()),
    ]
  }

  /// A call link's root key, from its URL's `#key=…` (or the bare key).
  nonisolated static func rootKey(_ link: String) throws -> CallLinkRootKey {
    let fragment = link.firstIndex(of: "#").map { String(link[link.index(after: $0)...]) } ?? link
    let key = fragment.split(separator: "&").first { $0.hasPrefix("key=") }.map { String($0.dropFirst(4)) } ?? fragment
    return try CallLinkRootKey(key)
  }

  // MARK: - events

  private func emit(_ e: [String: Any]) {
    var e = e
    e["type"] = "call"
    out.event(e)
  }

  private func phase(_ peer: String, _ call: String, _ phase: String, video: Bool? = nil, reason: String? = nil) {
    var e: [String: Any] = ["event": "phase", "peer": peer, "call": call, "phase": phase]
    if let v = video { e["video"] = v }
    if let r = reason { e["reason"] = r }
    emit(e)
  }

  private func groupPhase(_ g: String, _ phase: String, reason: String? = nil) {
    var e: [String: Any] = ["event": "group", "group": g, "phase": phase]
    if let r = reason { e["reason"] = r }
    emit(e)
  }

  private func remoteFlag(_ kind: String, _ peer: String, _ on: Bool) {
    emit(["event": kind, "peer": peer, "on": on])
  }

  private func send(_ peer: String, toDevice: UInt32?, id: UInt64?, signal: [String: Any]) {
    var j: [String: Any] = ["type": "send", "peer": peer, "signal": signal]
    if let d = toDevice { j["to_device"] = d }
    if let id = id { j["call"] = String(id) }
    out.send(j)
  }

  /// A call we turn away, before it has rung here.
  private func sendBusy(_ peer: String, _ id: UInt64) {
    send(peer, toDevice: nil, id: id, signal: ["kind": "busy", "id": String(id)])
  }

  /// The call RingRTC means, if it's still ours: an incoming one by its
  /// offer's id, since one from the same person may have given way to the
  /// call we placed to them.
  private func directFor(_ call: RtcPeer) -> Direct? {
    guard let d = direct, d.peer == call.aci else { return nil }
    guard let offer = call.offer else { return d.outgoing ? d : nil }
    return d.id.map { String($0) } == offer ? d : nil
  }

  // MARK: CallManagerDelegate

  func callManager(
    _ callManager: CallManager<RtcPeer, RtcEngine>, shouldStartCall call: RtcPeer, callId: UInt64, isOutgoing: Bool,
    callMediaType: CallMediaType
  ) {
    let peer = call.aci
    let id = String(callId)
    if isOutgoing {
      guard let d = direct, d.peer == peer, d.outgoing, d.id == nil else { return callManager.drop(callId: callId) }
      d.id = callId
      phase(peer, id, "outgoing", video: false)
      // Deafened before RingRTC made the call: it's the active call now.
      if deafened { callManager.setDeafened(true) }
      proceed(callId, d.relays)
    } else {
      let relays = offerRelays.removeValue(forKey: id)
      offerRelays.removeAll()
      if direct != nil || group != nil {
        // Busy with another call (RingRTC knows only its own 1:1).
        sendBusy(peer, callId)
        return callManager.drop(callId: callId)
      }
      let d = Direct(peer: peer, outgoing: false)
      d.id = callId
      d.relays = relays
      d.video = callMediaType == .videoCall
      d.accepted = acceptWhenRinging == id
      direct = d
      videoOn = false
      proceed(callId, relays)
    }
  }

  func callManager(
    _ callManager: CallManager<RtcPeer, RtcEngine>, onCallEnded call: RtcPeer, callId: UInt64, reason: CallEndReason,
    summary: CallSummary
  ) {
    let peer = call.aci
    let d = directFor(call)
    let id = d?.id.map { String($0) } ?? call.offer ?? "0"
    if let d = d {
      if d.connected && !d.heardMic { DebugLog.w(RtcEngine.tag, "1:1 call ended: no sound from our microphone went out (muted: \(muted))") }
      direct = nil
      endVideo()
    }
    rang.remove(id)
    if acceptWhenRinging == id { acceptWhenRinging = nil }
    phase(peer, id, "ended", reason: RtcEngine.camel(reason))
  }

  func callManager(_ callManager: CallManager<RtcPeer, RtcEngine>, onEvent call: RtcPeer, event: CallManagerEvent) {
    let peer = call.aci
    let d = directFor(call)
    let id = d?.id.map { String($0) } ?? call.offer ?? "0"
    switch event {
    case .ringingLocal:
      // It has given way to a call of ours.
      if d == nil { return }
      rang.insert(id)
      phase(peer, id, "incoming", video: d?.video ?? false)
      if acceptWhenRinging == id, let c = UInt64(id) {
        acceptWhenRinging = nil
        attempt("accept") { try callManager.accept(callId: c) }
      }
    case .ringingRemote:
      phase(peer, id, "ringing")
    case .connectedLocal, .connectedRemote:
      // Our audio on (unless muted): RingRTC sends it, and tells them.
      d?.connected = true
      if let d = d, d.proceeded {
        callManager.setLocalAudioEnabled(enabled: !muted)
        if videoOn { applyVideo() }
      }
      phase(peer, id, "connected")
    case .reconnected:
      phase(peer, id, "connected")
    case .reconnecting:
      phase(peer, id, "connecting")
    case .remoteAudioEnable: remoteFlag("remote_audio", peer, true)
    case .remoteAudioDisable: remoteFlag("remote_audio", peer, false)
    case .remoteVideoEnable: remoteFlag("remote_video", peer, true)
    case .remoteVideoDisable: remoteFlag("remote_video", peer, false)
    case .remoteSharingScreenEnable: remoteFlag("remote_sharing_screen", peer, true)
    case .remoteSharingScreenDisable: remoteFlag("remote_sharing_screen", peer, false)
    // Offers turned away (old, while busy, both calling at once): said
    // with the offer's own id, never the call we have (an expired re-send
    // from the same person once ended a real ring), and not at all
    // without one.
    case .glareHandlingFailure, .receivedOfferExpired, .receivedOfferWhileActive, .receivedOfferWithGlare:
      if let offer = call.offer { phase(peer, offer, "rejected", reason: RtcEngine.camel(event)) }
    }
  }

  func callManager(_ callManager: CallManager<RtcPeer, RtcEngine>, onCallConcluded call: RtcPeer) {
    phase(call.aci, "0", "concluded")
  }

  func callManager(_ callManager: CallManager<RtcPeer, RtcEngine>, onNetworkRouteChangedFor call: RtcPeer, networkRoute: NetworkRoute) {}

  nonisolated func callManager(
    _ callManager: CallManager<RtcPeer, RtcEngine>, onAudioLevelsFor call: RtcPeer, capturedLevel: UInt16, receivedLevel: UInt16
  ) {
    levels?(capturedLevel, receivedLevel)
    if capturedLevel == 0 { return }
    Task { @MainActor in
      guard let d = self.direct, !d.heardMic else { return }
      d.heardMic = true
      DebugLog.i(RtcEngine.tag, "1:1 call: our microphone's sound is going out")
    }
  }

  func callManager(_ callManager: CallManager<RtcPeer, RtcEngine>, onLowBandwidthForVideoFor call: RtcPeer, recovered: Bool) {}

  func callManager(
    _ callManager: CallManager<RtcPeer, RtcEngine>, shouldSendOffer callId: UInt64, call: RtcPeer, destinationDeviceId: UInt32?,
    opaque: Data, callMediaType: CallMediaType
  ) {
    send(
      call.aci, toDevice: destinationDeviceId, id: callId,
      signal: ["kind": "offer", "id": String(callId), "video": callMediaType == .videoCall, "opaque": RtcEngine.b64(opaque)])
  }

  func callManager(
    _ callManager: CallManager<RtcPeer, RtcEngine>, shouldSendAnswer callId: UInt64, call: RtcPeer, destinationDeviceId: UInt32?,
    opaque: Data
  ) {
    send(call.aci, toDevice: destinationDeviceId, id: callId, signal: ["kind": "answer", "id": String(callId), "opaque": RtcEngine.b64(opaque)])
  }

  func callManager(
    _ callManager: CallManager<RtcPeer, RtcEngine>, shouldSendIceCandidates callId: UInt64, call: RtcPeer,
    destinationDeviceId: UInt32?, candidates: [Data]
  ) {
    send(
      call.aci, toDevice: destinationDeviceId, id: callId,
      signal: ["kind": "ice", "id": String(callId), "candidates": candidates.map(RtcEngine.b64)])
  }

  func callManager(
    _ callManager: CallManager<RtcPeer, RtcEngine>, shouldSendHangup callId: UInt64, call: RtcPeer, destinationDeviceId: UInt32?,
    hangupType: HangupType, deviceId: UInt32
  ) {
    send(
      call.aci, toDevice: destinationDeviceId, id: callId,
      signal: ["kind": "hangup", "id": String(callId), "hangup": RtcEngine.hangupName(hangupType), "device": deviceId])
  }

  func callManager(
    _ callManager: CallManager<RtcPeer, RtcEngine>, shouldSendBusy callId: UInt64, call: RtcPeer, destinationDeviceId: UInt32?
  ) {
    send(call.aci, toDevice: destinationDeviceId, id: callId, signal: ["kind": "busy", "id": String(callId)])
  }

  func callManager(
    _ callManager: CallManager<RtcPeer, RtcEngine>, shouldSendCallMessage recipientUuid: UUID, message: Data,
    urgency: CallMessageUrgency
  ) {
    let signal: [String: Any] = ["kind": "opaque", "data": RtcEngine.b64(message), "urgent": urgency == .handleImmediately]
    out.send(["type": "send", "peer": recipientUuid.uuidString.lowercased(), "signal": signal])
  }

  func callManager(
    _ callManager: CallManager<RtcPeer, RtcEngine>, shouldSendCallMessageToGroup groupId: Data, message: Data,
    urgency: CallMessageUrgency, overrideRecipients: [UUID]
  ) {
    let signal: [String: Any] = ["kind": "opaque", "data": RtcEngine.b64(message), "urgent": urgency == .handleImmediately]
    out.send([
      "type": "send_group", "group": RtcEngine.b64(groupId), "signal": signal,
      // Empty: everyone in the group (but us).
      "recipients": overrideRecipients.map { $0.uuidString.lowercased() },
    ])
  }

  // A call link's. Our media key among them: unsent, nobody there could
  // hear us. One by one, as RingRTC itself sends them to people it has no
  // endorsement for.
  func callManager(
    _ callManager: CallManager<RtcPeer, RtcEngine>, shouldSendCallMessageToAdhocGroup message: Data, urgency: CallMessageUrgency,
    expiration: Date, recipientsToEndorsements: [UUID: Data]
  ) {
    for to in recipientsToEndorsements.keys where to.uuidString.lowercased() != me {
      self.callManager(callManager, shouldSendCallMessage: to, message: message, urgency: urgency)
    }
  }

  func callManager(_ callManager: CallManager<RtcPeer, RtcEngine>, onUpdateLocalVideoSession call: RtcPeer, session: AVCaptureSession?) {}

  /// The 1:1 call's remote video: to the "peer" hub.
  func callManager(_ callManager: CallManager<RtcPeer, RtcEngine>, onAddRemoteVideoTrack call: RtcPeer, track: RTCVideoTrack) {
    guard let v = video, directFor(call) != nil else { return }
    dropPeerTrack()
    track.add(v.hub("peer"))
    peerTrack = track
  }

  /// A group call's ring, as it changes: `group_ring`.
  func callManager(
    _ callManager: CallManager<RtcPeer, RtcEngine>, didUpdateRingForGroup groupId: Data, ringId: Int64, sender: UUID,
    update: RingUpdate
  ) {
    emit([
      "event": "group_ring", "group": RtcEngine.b64(groupId), "ring": String(ringId), "from": sender.uuidString.lowercased(),
      "update": RtcEngine.ringUpdateName(update),
    ])
  }

  // MARK: HTTPDelegate

  /// RingRTC's HTTP (the SFU), over HTTPS only.
  func sendRequest(requestId: UInt32, request: HTTPRequest) {
    let client = http
    if let s = server {
      let r = s(request)
      // Later, as over the network.
      return RtcEngine.after(0) { client.receivedResponse(requestId: requestId, response: HTTPResponse(statusCode: r.0, body: r.1)) }
    }
    web.send(request) { res in
      if let r = res {
        client.receivedResponse(requestId: requestId, response: HTTPResponse(statusCode: r.0, body: r.1))
      } else {
        client.httpRequestFailed(requestId: requestId)
      }
    }
  }

  // MARK: GroupCallDelegate

  func groupCall(requestMembershipProof groupCall: GroupCall) { needAuth(groupCall) }
  func groupCall(requestGroupMembers groupCall: GroupCall) { needAuth(groupCall) }

  private func needAuth(_ gc: GroupCall) {
    // A link's call needs none (its credentials came with it).
    guard let g = group, g.call === gc, !g.link else { return }
    if let a = g.auth { applyAuth(g.call, a) }
    out.send(["type": "need_auth", "group": g.id])
  }

  func groupCall(onLocalDeviceStateChanged groupCall: GroupCall) {
    guard let g = group, g.call === groupCall else { return }
    let s = groupCall.localDeviceState
    let p: String
    if s.connectionState == .reconnecting {
      p = "reconnecting"
    } else if s.joinState == .joined {
      p = "joined"
    } else if s.joinState == .pending {
      p = "waiting"
    } else if s.connectionState == .connected {
      p = "joining"
    } else if s.connectionState == .connecting {
      p = "connecting"
    } else {
      p = ""
    }
    if !p.isEmpty && p != g.phase {
      g.phase = p
      groupPhase(g.id, p)
      sayAsking(g)
    }
  }

  func groupCall(onRemoteDeviceStatesChanged groupCall: GroupCall) {
    guard let g = group, g.call === groupCall else { return }
    // One entry per device in the call, as the bridge gives them.
    g.demux.removeAll()
    var list: [[String: Any]] = []
    for d in groupCall.remoteDeviceStates.values.sorted(by: { $0.addedTime < $1.addedTime }) {
      let who = d.userId.uuidString.lowercased()
      g.demux[d.demuxId] = who
      list.append([
        "aci": who, "demux": d.demuxId, "muted": d.audioMuted ?? false, "video": d.videoMuted == false,
        "presenting": d.presenting == true || d.sharingScreen == true,
      ])
    }
    attachGroupVideo(groupCall)
    emit(["event": "group_people", "group": g.id, "people": list])
  }

  /// Who's talking: anyone (us too) whose level reached `talkingLevel` in
  /// the last `talkingHold`; `speaking` when that set changes.
  func groupCall(onAudioLevels groupCall: GroupCall) {
    guard let g = group, g.call === groupCall else { return }
    let now = Date()
    let ours = groupCall.localDeviceState.demuxId
    if groupCall.localDeviceState.audioLevel >= RtcEngine.talkingLevel { g.loudAt[me] = now }
    for (demux, d) in groupCall.remoteDeviceStates where d.audioLevel >= RtcEngine.talkingLevel {
      guard let who = demux == ours ? me : g.demux[demux] else { continue }
      g.loudAt[who] = now
    }
    updateSpeaking(g)
  }

  private func updateSpeaking(_ g: Group) {
    let now = Date()
    g.loudAt = g.loudAt.filter { now.timeIntervalSince($0.value) < RtcEngine.talkingHold }
    let who = Set(g.loudAt.keys)
    if who != g.speaking {
      g.speaking = who
      emit(["event": "speaking", "group": g.id, "who": who.sorted()])
    }
    // Look again when the first of them lapses, should the levels stop.
    g.speakCheck += 1
    guard let first = g.loudAt.values.min() else { return }
    let check = g.speakCheck
    RtcEngine.after(max(0.02, RtcEngine.talkingHold - now.timeIntervalSince(first) + 0.01)) { [weak self, weak g] in
      guard let self = self, let g = g, self.group === g, g.speakCheck == check else { return }
      self.updateSpeaking(g)
    }
  }

  func groupCall(onLowBandwidthForVideo groupCall: GroupCall, recovered: Bool) {}

  func groupCall(onReactions groupCall: GroupCall, reactions: [Reaction]) {
    guard let g = group, g.call === groupCall else { return }
    let ours = groupCall.localDeviceState.demuxId
    var list: [[String: Any]] = []
    for r in reactions {
      guard let who = r.demuxId == ours ? me : g.demux[r.demuxId] else { continue }
      list.append(["aci": who, "value": r.value])
    }
    if !list.isEmpty { emit(["event": "reactions", "group": g.id, "reactions": list]) }
  }

  func groupCall(onRaisedHands groupCall: GroupCall, raisedHands: [UInt32]) {
    guard let g = group, g.call === groupCall else { return }
    let ours = groupCall.localDeviceState.demuxId
    let hands = raisedHands.compactMap { d in d == ours ? me : g.demux[d] }
    emit(["event": "raised_hands", "group": g.id, "hands": hands])
  }

  func groupCall(onPeekChanged groupCall: GroupCall) {
    if let g = group, g.call === groupCall { sayAsking(g) }
  }

  func groupCall(onEnded groupCall: GroupCall, reason: CallEndReason, summary: CallSummary) {
    guard let g = group, g.call === groupCall else { return }
    group = nil
    g.speakCheck += 1
    endVideo()
    groupPhase(g.id, "ended", reason: RtcEngine.camel(reason))
  }

  func groupCall(onSpeakingNotification groupCall: GroupCall, event: SpeechEvent) {}

  // Someone asked us to mute: we do, as Signal's apps do (RingRTC tells the
  // others who muted us), and say who.
  func groupCall(onRemoteMuteRequest groupCall: GroupCall, muteSource: UInt32) {
    guard let g = group, g.call === groupCall else { return }
    if !muted {
      muted = true
      groupCall.setOutgoingAudioRemotelyMuted(muteSource)
    }
    // Who asked, if we know them yet.
    var e: [String: Any] = ["event": "muted_by", "group": g.id]
    if let by = g.demux[muteSource] { e["by"] = by }
    emit(e)
  }

  func groupCall(onObservedRemoteMute groupCall: GroupCall, muteSource: UInt32, muteTarget: UInt32) {}

  // MARK: - helpers

  private func attempt(_ what: String, _ f: () throws -> Void) {
    do { try f() } catch { DebugLog.w(RtcEngine.tag, "\(what): \(error)") }
  }

  static func after(_ seconds: Double, _ f: @escaping @MainActor () -> Void) {
    Task { @MainActor in
      try? await Task.sleep(nanoseconds: UInt64(max(0, seconds) * 1_000_000_000))
      f()
    }
  }

  private static var initialized = false

  /// RingRTC's one-time setup: its logging, and manual audio as Signal-iOS
  /// has it. WebRTC opens no microphone or speaker until
  /// `RTCAudioSession.isAudioEnabled` (CallAudio, once a call connects).
  static func initialize() {
    if initialized { return }
    initialized = true
    let session = RTCAudioSession.sharedInstance()
    session.useManualAudio = true
    session.isAudioEnabled = false
    RingLog().setUpRingRTCLogging(maxLogLevel: .info)
  }

  /// Signal's relays: the IP-literal URLs (with the TLS name), then the named ones.
  nonisolated static func iceServers(_ relays: [[String: Any]]?) -> [RTCIceServer] {
    var list: [RTCIceServer] = []
    for r in relays ?? [] {
      let user = r["username"] as? String ?? ""
      let pass = r["password"] as? String ?? ""
      let host = r["hostname"] as? String ?? ""
      let withIps = r["urls_with_ips"] as? [String] ?? []
      if !withIps.isEmpty {
        list.append(
          RTCIceServer(urlStrings: withIps, username: user, credential: pass, tlsCertPolicy: .secure, hostname: host.isEmpty ? nil : host))
      }
      let urls = r["urls"] as? [String] ?? []
      if !urls.isEmpty { list.append(RTCIceServer(urlStrings: urls, username: user, credential: pass)) }
    }
    return list
  }

  /// Call ids are unsigned 64-bit numbers, kept as decimal strings.
  nonisolated static func idOf(_ s: String) throws -> UInt64 {
    guard let id = UInt64(s) else { throw CallsError("bad call id") }
    return id
  }

  /// localHangup → LocalHangup, as core (and RtcEngine.kt) name reasons.
  nonisolated static func camel<T>(_ e: T) -> String {
    let s = String(describing: e)
    return s.prefix(1).uppercased() + s.dropFirst()
  }

  nonisolated static func hangupName(_ t: HangupType) -> String {
    switch t {
    case .normal: return "normal"
    case .accepted: return "accepted"
    case .declined: return "declined"
    case .busy: return "busy"
    case .needPermission: return "need_permission"
    }
  }

  nonisolated static func hangupType(_ s: String) -> HangupType {
    switch s {
    case "accepted": return .accepted
    case "declined": return .declined
    case "busy": return .busy
    case "need_permission": return .needPermission
    default: return .normal
    }
  }

  nonisolated static func ringUpdateName(_ u: RingUpdate) -> String {
    switch u {
    case .requested: return "requested"
    case .expiredRing: return "expired"
    case .acceptedOnAnotherDevice: return "acceptedelsewhere"
    case .declinedOnAnotherDevice: return "declinedelsewhere"
    case .busyLocally, .busyOnAnotherDevice: return "busy"
    case .cancelledByRinger: return "cancelled"
    }
  }

  nonisolated static func b64(_ d: Data) -> String { d.base64EncodedString() }
  nonisolated static func unb64(_ s: String) -> Data? { Data(base64Encoded: s, options: .ignoreUnknownCharacters) }
  nonisolated static func bytes(_ s: String) throws -> Data {
    guard let d = unb64(s) else { throw CallsError("bad base64") }
    return d
  }
}

/// Who RingRTC calls: an ACI (RingRTC holds one per 1:1 call until it
/// concludes); for an offer coming in, its call id too (RingRTC hands this
/// back when it turns the offer away).
final class RtcPeer: CallManagerCallReference {
  let aci: String
  let offer: String?
  init(_ aci: String, offer: String? = nil) {
    self.aci = aci.lowercased()
    self.offer = offer
  }
}

struct CallsError: Error, CustomStringConvertible {
  let description: String
  init(_ message: String) { description = message }
}

/// JSON field helpers (JSON travels as strings over the channel).
enum J {
  static func str(_ o: [String: Any], _ k: String) throws -> String {
    guard let s = o[k] as? String else { throw CallsError("\(k) missing") }
    return s
  }

  static func obj(_ o: [String: Any], _ k: String) throws -> [String: Any] {
    guard let v = o[k] as? [String: Any] else { throw CallsError("\(k) missing") }
    return v
  }

  static func bytes(_ o: [String: Any], _ k: String) throws -> Data {
    try RtcEngine.bytes(str(o, k))
  }

  static func u32(_ v: Any?) -> UInt32? {
    guard let n = v as? NSNumber else { return nil }
    return n.int64Value >= 0 && n.int64Value <= Int64(UInt32.max) ? UInt32(n.int64Value) : nil
  }

  static func parse(_ s: String) throws -> [String: Any] {
    guard let o = try JSONSerialization.jsonObject(with: Data(s.utf8)) as? [String: Any] else { throw CallsError("not a JSON object") }
    return o
  }

  static func parseArray(_ s: String) throws -> [[String: Any]] {
    guard let a = try JSONSerialization.jsonObject(with: Data(s.utf8)) as? [[String: Any]] else { throw CallsError("not a JSON array") }
    return a
  }

  static func string(_ o: Any) -> String {
    guard let d = try? JSONSerialization.data(withJSONObject: o), let s = String(data: d, encoding: .utf8) else { return "{}" }
    return s
  }
}

/// RingRTC's log, into the system log (info and up).
struct RingLog: RingRTCLogger {
  func log(level: RingRTCLogLevel, file: String, function: String, line: UInt32, message: String) {
    guard level <= .info else { return }
    // Warnings and errors into the debug log; its many info lines (a call
    // makes plenty) to the system log alone.
    if level == .error {
      DebugLog.e("RingRTC", "\(file): \(message)")
    } else if level == .warn {
      DebugLog.w("RingRTC", "\(file): \(message)")
    } else {
      NSLog("RingRTC %@: %@", file, message)
    }
  }

  func flush() {}
}

/// RingRTC's HTTP requests (to the SFU), HTTPS only, no redirects, no
/// cookies or cache, and Signal's hosts trusting only Signal's roots.
final class HttpsOnly: NSObject, URLSessionTaskDelegate {
  private lazy var session: URLSession = {
    let c = URLSessionConfiguration.ephemeral
    c.timeoutIntervalForRequest = 15
    c.httpCookieStorage = nil
    c.urlCache = nil
    return URLSession(configuration: c, delegate: self, delegateQueue: nil)
  }()

  /// `done` gets (status, body) on the main actor, or nil if it failed.
  @MainActor
  func send(_ request: HTTPRequest, done: @escaping @MainActor ((UInt16, Data?)?) -> Void) {
    guard request.url.hasPrefix("https://"), let url = URL(string: request.url), url.scheme == "https" else {
      DebugLog.w(RtcEngine.tag, "calls only talk HTTPS")
      return done(nil)
    }
    var r = URLRequest(url: url)
    switch request.method {
    case .get: r.httpMethod = "GET"
    case .put: r.httpMethod = "PUT"
    case .post: r.httpMethod = "POST"
    case .delete: r.httpMethod = "DELETE"
    }
    for (k, v) in request.headers { r.setValue(v, forHTTPHeaderField: k) }
    if request.method == .put || request.method == .post { r.httpBody = request.body }
    session.dataTask(with: r) { data, response, error in
      let status = (response as? HTTPURLResponse)?.statusCode
      Task { @MainActor in
        if let status = status, error == nil, status >= 0, status <= Int(UInt16.max) {
          done((UInt16(status), data))
        } else {
          DebugLog.w(RtcEngine.tag, "call HTTP request failed: \(error?.localizedDescription ?? "no response")")
          done(nil)
        }
      }
    }.resume()
  }

  func urlSession(
    _ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse, newRequest request: URLRequest,
    completionHandler: @escaping @Sendable (URLRequest?) -> Void
  ) {
    completionHandler(nil)
  }

  /// Signal's hosts: only Signal's roots vouch for them (SignalTls.swift).
  /// Others: the system's trust, as before.
  func urlSession(
    _ session: URLSession, didReceive challenge: URLAuthenticationChallenge,
    completionHandler: @escaping @Sendable (URLSession.AuthChallengeDisposition, URLCredential?) -> Void
  ) {
    let space = challenge.protectionSpace
    guard space.authenticationMethod == NSURLAuthenticationMethodServerTrust, SignalTls.isSignalHost(space.host),
      let trust = space.serverTrust
    else { return completionHandler(.performDefaultHandling, nil) }
    do {
      try SignalTls.evaluate(trust, host: space.host)
      completionHandler(.useCredential, URLCredential(trust: trust))
    } catch {
      DebugLog.w(RtcEngine.tag, "\(space.host) not vouched for by Signal's roots: \(error)")
      completionHandler(.cancelAuthenticationChallenge, nil)
    }
  }
}
