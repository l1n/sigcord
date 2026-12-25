import AVFoundation
import AudioToolbox
import Flutter
import Foundation
import UIKit
import WebRTC

/// Calls through Signal's RingRTC (see lib/calls.dart), on the
/// "signal_guilds/calls" method channel and the "signal_guilds/calls/events"
/// event channel: the same API as Android's Calls.kt. JSON travels as
/// strings.
///
/// Methods: available, init {self}, place {peer, device, relays}, accept
/// {call}, hangup, begin {muted}, mute {muted}, canDeafen → bool, deafen {on}, speaker
/// {on}, received {json}, sent {call, ok}, joinGroup {group, sfu,
/// auth}, groupAuth {group, auth}, react {value}, raiseHand {on},
/// remoteMute {aci}, peekGroup {sfu, auth} → [aci],
/// ring_group, decline_ring {group, ring}, alert {on}, quiet {on} (Do Not
/// Disturb: nothing rings), micPermission → bool,
/// playSound {path}, loopback → json.
/// Call links: linkKeys {link} → {root_key, room_id}; newLink → {link,
/// root_key, room_id, admin}; readLink {sfu, link, presentation} → state;
/// createLink {sfu, link, admin, name, create, auth} → state; joinLink {sfu,
/// link, auth, admin?} (a state: {link, name, approval, revoked,
/// expires_at, room}). Core keeps our links' admin passkeys; oldLinkKeys →
/// {room: admin} and dropOldLinkKeys {keys} move an earlier build's there
/// (call_link_keys.dart).
/// Video (Video.swift): videoTexture {source, pattern?} → texture id;
/// releaseTexture {id}; video {on, screen, fake} → bool; flipCamera →
/// front?; cameraPermission → bool; requestVideo {requests,
/// active_speaker_height}. `video {on: true, screen: true}` shows iOS's
/// broadcast sheet and answers false: the share starts later, if the user
/// starts the broadcast (ScreenShare.swift). Others' screens show like their
/// cameras. videoReaction {png} → bool: an emoji floats up in the video we
/// send (VideoReactions.swift); false when we send none.
///
/// Events (JSON strings): the bridge's `call` events, and RingRTC's sends
/// (`send`, `send_group`, `need_auth`; see RtcEngine.swift),
/// `video_size` {texture, width, height} (a texture's picture, upright), and
/// `call_ui` {action: "screen_started" | "video_stopped"} as our screen
/// share starts and stops by itself (the broadcast).
///
/// Here too: the phone's side of a call (CallAudio). No CallKit or VoIP
/// push yet: calls ring while the app is open, as on Android; the audio
/// background mode keeps a call going when the app is put away.
final class CallsChannel: NSObject, FlutterStreamHandler {
  private let channel: FlutterMethodChannel
  private let events: FlutterEventChannel
  private var sink: FlutterEventSink?
  private var engine: RtcEngine?
  private let audio = CallAudio()
  private let textures: FlutterTextureRegistry
  private lazy var video = CallVideo(registry: textures) { [weak self] e in self?.sink?(J.string(e)) }
  // Used only from main (handle, begin, end).
  private lazy var broadcast: ScreenBroadcast = MainActor.assumeIsolated {
    ScreenBroadcast { [weak self] e in self?.sink?(J.string(e)) }
  }
  /// Where iOS's broadcast sheet goes.
  private let root: () -> UIViewController?
  private var inDirect = false
  private var inGroup = false

  init(messenger: FlutterBinaryMessenger, textures: FlutterTextureRegistry, root: @escaping () -> UIViewController?) {
    self.textures = textures
    self.root = root
    channel = FlutterMethodChannel(name: "signal_guilds/calls", binaryMessenger: messenger)
    events = FlutterEventChannel(name: "signal_guilds/calls/events", binaryMessenger: messenger)
    super.init()
    events.setStreamHandler(self)
    // Flutter calls handlers on the main thread, where RingRTC lives.
    channel.setMethodCallHandler { [weak self] call, result in
      MainActor.assumeIsolated {
        guard let self = self else { return result(nil) }
        do {
          try self.handle(call, result)
        } catch {
          result(FlutterError(code: "calls", message: "\(error)", details: nil))
        }
      }
    }
  }

  func onListen(withArguments arguments: Any?, eventSink events: @escaping FlutterEventSink) -> FlutterError? {
    sink = events
    return nil
  }

  func onCancel(withArguments arguments: Any?) -> FlutterError? {
    sink = nil
    return nil
  }

  @MainActor
  private func engineOrThrow() throws -> RtcEngine {
    guard let e = engine else { throw CallsError("calls haven't started") }
    return e
  }

  @MainActor
  private func handle(_ call: FlutterMethodCall, _ result: @escaping FlutterResult) throws {
    let args = call.arguments as? [String: Any] ?? [:]
    func str(_ k: String) throws -> String {
      guard let s = args[k] as? String else { throw CallsError("\(k) missing") }
      return s
    }
    func json(_ k: String) throws -> [String: Any] { try J.parse(str(k)) }
    func flag(_ k: String) -> Bool { args[k] as? Bool == true }

    switch call.method {
    case "available":
      result(true)
    case "init":
      broadcast.stop(.ended)
      engine?.close()
      let e = RtcEngine(me: try str("self"), out: RtcEngine.Out(
        event: { [weak self] e in self?.event(e) },
        send: { [weak self] s in self?.sink?(J.string(s)) }), video: video)
      e.start()
      engine = e
      result(nil)
    case "place":
      let relays = try (args["relays"] as? String).map(J.parseArray)
      try engineOrThrow().place(peer: str("peer"), device: J.u32(args["device"]) ?? 1, relays: relays)
      result(nil)
    case "accept":
      try engineOrThrow().accept(str("call"))
      result(nil)
    case "drop":
      engine?.drop(try str("call"))
      result(nil)
    case "hangup":
      engine?.hangup()
      audio.alert(false)
      result(nil)
    case "begin":
      engine?.begin(muted: flag("muted"))
      result(nil)
    case "mute":
      engine?.mute(flag("muted"))
      result(nil)
    case "canDeafen":
      result(true)
    case "deafen":
      engine?.deafen(flag("on"))
      result(nil)
    case "speaker":
      result(audio.speaker(flag("on")))
    case "received":
      try engineOrThrow().received(json("json"))
      result(nil)
    case "sent":
      engine?.sent(call: args["call"] as? String, ok: flag("ok"))
      result(nil)
    case "joinGroup":
      try engineOrThrow().joinGroup(str("group"), sfu: str("sfu"), auth: json("auth"))
      result(nil)
    case "raiseHand":
      engine?.raiseHand(flag("on"))
      result(nil)
    case "remoteMute":
      engine?.remoteMute(try str("aci"))
      result(nil)
    case "ring_group":
      try engineOrThrow().ringGroup()
      result(nil)
    case "decline_ring":
      try engineOrThrow().declineRing(group: str("group"), ring: str("ring"))
      result(nil)
    case "linkKeys":
      result(J.string(try engineOrThrow().linkKeys(str("link"))))
    case "newLink":
      result(J.string(try engineOrThrow().newLink()))
    case "askLink":
      let change = try (args["change"] as? String).map(J.parse)
      try engineOrThrow().askLink(
        sfu: str("sfu"), link: str("link"), presentation: str("presentation"), admin: args["admin"] as? String, change: change
      ) { answer, err in
        CallsChannel.reply(result, answer, err)
      }
    case "answerRequest":
      engine?.answerRequest(try str("aci"), letIn: flag("let_in"))
      result(nil)
    case "removeFromCall":
      engine?.removeFromCall(try str("aci"), block: flag("block"))
      result(nil)
    case "createLink":
      try engineOrThrow().createLink(
        sfu: str("sfu"), link: str("link"), admin: str("admin"), name: args["name"] as? String ?? "", create: json("create"),
        auth: str("auth")
      ) { state, err in
        CallsChannel.reply(result, state, err)
      }
    case "joinLink":
      let e = try engineOrThrow()
      let link = try str("link")
      guard let room = try e.linkKeys(link)["room_id"] as? String else { throw CallsError("not a call link") }
      e.joinLink(sfu: try str("sfu"), link: link, auth: try json("auth"), admin: args["admin"] as? String)
      result(room)
    case "oldLinkKeys":
      result(J.string(OldLinkKeys.all()))
    case "dropOldLinkKeys":
      OldLinkKeys.drop(try json("keys"))
      result(nil)
    case "playSound":
      audio.play(try str("path"))
      result(nil)
    case "groupAuth":
      engine?.groupAuth(try str("group"), auth: try json("auth"))
      result(nil)
    case "react":
      engine?.react(try str("value"))
      result(nil)
    case "peekGroup":
      try engineOrThrow().peek(sfu: str("sfu"), auth: json("auth")) { who in result(who) }
    case "alert":
      audio.alert(flag("on"))
      result(nil)
    // Do Not Disturb: calls ring silently (core's presence says).
    case "quiet":
      audio.quiet = flag("on")
      if audio.quiet { audio.alert(false) }
      result(nil)
    case "micPermission":
      CallAudio.micPermission { ok in result(ok) }
    case "videoTexture":
      let pattern = try (args["pattern"] as? String).map(J.parse)
      result(NSNumber(value: video.texture(source: try str("source"), pattern: pattern)))
    case "releaseTexture":
      if let id = args["id"] as? NSNumber { video.release(id.int64Value) }
      result(nil)
    case "video":
      let on = flag("on")
      let screen = flag("screen")
      if flag("fake") {
        // The demo: a test pattern for our camera or screen, never a camera.
        if on {
          video.setFake(screen ? "screen" : "camera")
        } else if video.fake == (screen ? "screen" : "camera") {
          video.setFake(nil)
        }
        result(true)
      } else if !on {
        // Everything we send stops: the camera, and the screen (whose
        // extension is told, and ends the broadcast).
        broadcast.stop(.stopped)
        _ = engine?.setVideo(false)
        result(true)
      } else if screen {
        // iOS's broadcast sheet: the share starts when the user starts the
        // broadcast (a `call_ui` "screen_started"); nothing changes now.
        try broadcast.start(engine: engineOrThrow(), root: root())
        result(false)
      } else {
        // The camera, instead of the screen.
        broadcast.stop(.stopped)
        result(engine?.setVideo(true) ?? false)
      }
    case "videoReaction":
      guard let png = args["png"] as? FlutterStandardTypedData else { throw CallsError("png missing") }
      // Our camera or screen, or the demo's pattern for one.
      let sending = video.fake != nil || engine?.sendingVideo == true
      result(sending && video.reactions.add(png.data))
    case "flipCamera":
      video.front.toggle()
      if video.fake == nil { engine?.cameraFacing(video.front) }
      result(video.front)
    case "cameraPermission":
      CallVideo.cameraPermission { ok in result(ok) }
    case "requestVideo":
      let requests = try J.parseArray(str("requests"))
      engine?.requestVideo(requests, activeSpeakerHeight: (args["active_speaker_height"] as? NSNumber)?.intValue ?? 0)
      result(nil)
    case "loopback":
      // The glue's self-test: two CallManagers in this process call each
      // other (no network beyond this device). See Loopback.swift.
      if flag("group") { GroupLoopback.run { r in result(J.string(r)) } } else { Loopback.run { r in result(J.string(r)) } }
    default:
      result(FlutterMethodNotImplemented)
    }
  }

  private static func reply(_ result: FlutterResult, _ state: [String: Any]?, _ err: String?) {
    if let s = state {
      result(J.string(s))
    } else {
      result(FlutterError(code: "calls", message: err ?? "the call server didn't answer", details: nil))
    }
  }

  /// RtcEngine's events: on to Dart; the phone's side of the call follows.
  @MainActor
  private func event(_ e: [String: Any]) {
    switch e["event"] as? String {
    case "phase":
      // The ringtone starts when core's call state says (Dart's alert):
      // not for a call turned away busy, nor on Do Not Disturb. It stops
      // here too, in case.
      switch e["phase"] as? String {
      case "outgoing":
        begin(direct: true)
      case "connected":
        audio.alert(false)
        begin(direct: true)
        audio.connected()
      // Not "rejected": an offer turned away never began, and the call we
      // have (ringing or on) goes on.
      case "ended":
        audio.alert(false)
        if inDirect { end(direct: true) }
      default:
        break
      }
    case "group":
      switch e["phase"] as? String {
      case "connecting": begin(direct: false)
      case "joined": audio.connected()
      case "left", "ended": end(direct: false)
      default: break
      }
    default:
      break
    }
    sink?(J.string(e))
  }

  @MainActor
  private func begin(direct: Bool) {
    if direct { inDirect = true } else { inGroup = true }
    audio.begin()
  }

  @MainActor
  private func end(direct: Bool) {
    // Our screen share ends with the call (the extension is told).
    if engine?.canShareScreen != true { broadcast.stop(.ended) }
    if direct { inDirect = false } else { inGroup = false }
    if inDirect || inGroup { return }
    audio.end()
  }
}

/// Where builds before December 2026 kept the admin passkeys of the call
/// links we made (by room id): in Library/Preferences, which goes into
/// iCloud's and Finder's backups. Core keeps them now.
enum OldLinkKeys {
  private static let suite = "call_links"

  // The suite's own, without the system's settings a UserDefaults adds.
  static func all() -> [String: String] {
    (UserDefaults.standard.persistentDomain(forName: suite) ?? [:]).compactMapValues { $0 as? String }
  }

  /// Forget `keys`, those that still say what core has.
  static func drop(_ keys: [String: Any]) {
    let old = all()
    let d = UserDefaults(suiteName: suite)
    for (room, admin) in keys where old[room] != nil && old[room] == admin as? String { d?.removeObject(forKey: room) }
  }
}

/// The audio side of a call on iPhone: the voice-chat session (earpiece or
/// loudspeaker), WebRTC's manual audio switched on once connected, and the
/// ring for an incoming call.
final class CallAudio {
  private var active = false
  private var ringer: AVAudioPlayer?
  private var ringing = false
  /// Do Not Disturb: nothing rings.
  var quiet = false
  private var players: [AVAudioPlayer] = []

  /// In a call: play-and-record for voice chat, through the earpiece.
  /// WebRTC's audio stays off until `connected` (Signal-iOS does the same).
  func begin() {
    if active { return }
    active = true
    let rtc = RTCAudioSession.sharedInstance()
    rtc.lockForConfiguration()
    defer { rtc.unlockForConfiguration() }
    do {
      try rtc.setCategory(.playAndRecord, mode: .voiceChat, options: [.allowBluetooth])
      try rtc.overrideOutputAudioPort(.none)
      try rtc.setActive(true)
    } catch {
      DebugLog.w(RtcEngine.tag, "call audio session: \(error)")
    }
  }

  /// The call is connected: WebRTC may open the microphone and speaker.
  func connected() {
    if !active { begin() }
    RTCAudioSession.sharedInstance().isAudioEnabled = true
  }

  func end() {
    if !active { return }
    active = false
    let rtc = RTCAudioSession.sharedInstance()
    rtc.isAudioEnabled = false
    rtc.lockForConfiguration()
    defer { rtc.unlockForConfiguration() }
    try? rtc.overrideOutputAudioPort(.none)
    try? rtc.setActive(false)
  }

  /// The loudspeaker (on) or the earpiece; whether it's the loudspeaker now.
  func speaker(_ on: Bool) -> Bool {
    let rtc = RTCAudioSession.sharedInstance()
    rtc.lockForConfiguration()
    defer { rtc.unlockForConfiguration() }
    do {
      try rtc.overrideOutputAudioPort(on ? .speaker : .none)
    } catch {
      DebugLog.w(RtcEngine.tag, "speaker: \(error)")
    }
    return AVAudioSession.sharedInstance().currentRoute.outputs.contains { $0.portType == .builtInSpeaker }
  }

  /// Ring (and vibrate) for an incoming call. The ring obeys the Ring/Silent
  /// switch (the solo-ambient category); the vibration doesn't.
  func alert(_ on: Bool) {
    if !on {
      ringing = false
      ringer?.stop()
      ringer = nil
      return
    }
    if ringing || quiet { return }
    ringing = true
    if !active {
      try? AVAudioSession.sharedInstance().setCategory(.soloAmbient)
      try? AVAudioSession.sharedInstance().setActive(true)
    }
    if let url = CallAudio.ringTone(), let p = try? AVAudioPlayer(contentsOf: url) {
      p.numberOfLoops = -1
      p.play()
      ringer = p
    }
    vibrate()
  }

  private func vibrate() {
    guard ringing else { return }
    AudioServicesPlaySystemSound(kSystemSoundID_Vibrate)
    DispatchQueue.main.asyncAfter(deadline: .now() + 2) { [weak self] in self?.vibrate() }
  }

  /// A soundboard sound (a WAV file), heard where the call is: over the
  /// call's session when in one, else over whatever else plays.
  func play(_ path: String) {
    do {
      if !active {
        try AVAudioSession.sharedInstance().setCategory(.playback, options: [.mixWithOthers])
      }
      let p = try AVAudioPlayer(contentsOf: URL(fileURLWithPath: path))
      players.removeAll { !$0.isPlaying }
      players.append(p)
      p.play()
    } catch {
      DebugLog.w(RtcEngine.tag, "sound: \(error)")
    }
  }

  static func micPermission(_ done: @escaping (Bool) -> Void) {
    let session = AVAudioSession.sharedInstance()
    switch session.recordPermission {
    case .granted: done(true)
    case .denied: done(false)
    default:
      session.requestRecordPermission { ok in DispatchQueue.main.async { done(ok) } }
    }
  }

  /// A ring (two short trills, then a pause), made once: iOS has no public
  /// way to play the system ringtone without CallKit.
  private static func ringTone() -> URL? {
    let url = URL(fileURLWithPath: NSTemporaryDirectory()).appendingPathComponent("sg-ring.wav")
    if FileManager.default.fileExists(atPath: url.path) { return url }
    let rate = 16_000
    var samples = [Int16]()
    func tone(_ seconds: Double) {
      let n = Int(seconds * Double(rate))
      for i in 0..<n {
        let t = Double(i) / Double(rate)
        // 440 + 480 Hz, trilled at 20 Hz, with 10 ms fades.
        let fade = min(1, min(t, seconds - t) / 0.01)
        let trill = 0.6 + 0.4 * sin(2 * .pi * 20 * t)
        let v = (sin(2 * .pi * 440 * t) + sin(2 * .pi * 480 * t)) * 0.25 * trill * fade
        samples.append(Int16(max(-1, min(1, v)) * 32767))
      }
    }
    func silence(_ seconds: Double) { samples += [Int16](repeating: 0, count: Int(seconds * Double(rate))) }
    tone(0.4)
    silence(0.2)
    tone(0.4)
    silence(2.0)
    var wav = Data()
    func put<T>(_ v: T) { withUnsafeBytes(of: v) { wav.append(contentsOf: $0) } }
    let bytes = samples.count * 2
    wav.append(contentsOf: Array("RIFF".utf8)); put(UInt32(36 + bytes).littleEndian)
    wav.append(contentsOf: Array("WAVEfmt ".utf8)); put(UInt32(16).littleEndian)
    put(UInt16(1).littleEndian); put(UInt16(1).littleEndian)
    put(UInt32(rate).littleEndian); put(UInt32(rate * 2).littleEndian)
    put(UInt16(2).littleEndian); put(UInt16(16).littleEndian)
    wav.append(contentsOf: Array("data".utf8)); put(UInt32(bytes).littleEndian)
    for s in samples { put(s.littleEndian) }
    return (try? wav.write(to: url)) != nil ? url : nil
  }
}
