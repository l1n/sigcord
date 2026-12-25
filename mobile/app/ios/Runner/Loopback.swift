import Flutter
import Foundation
import Security

/// A self-test of the calling glue, with no Signal and no servers: two
/// `RtcEngine`s (two RingRTC CallManagers) in this process, each sending its
/// signaling straight into the other in the bridge's JSON, as Dart would pass
/// it on. As Android's Loopback.kt. A calls B; B answers at once, before its
/// RingRTC has rung (so the glue must hold the answer until it rings, or
/// RingRTC drops it); both connect, and then, each step waiting for the one
/// before to show:
///  - each hears the other (LoopbackSound.swift's made-up tones);
///  - A shares its screen, a test pattern of red, green, blue and white
///    quarters: B is told it's a screen, and its picture has the right size
///    and colours; then A stops, and B is told that too;
///  - B deafens: its speaker stops, A's sound still arrives, A still hears
///    B; then undeafens;
///  - A mutes: B is told, and hears nothing;
///  - A hangs up, and both calls end.
/// Host candidates only (hideIp off, no relays), so the media goes over this
/// device's own address. A group call's part: GroupLoopback.swift.
///
/// No microphone, speaker or camera is opened. RingRTC's iOS video only
/// starts from a camera, so the camera's way in (`setVideo`) isn't tried;
/// the share takes the same track.
///
/// The result's `video` also checks the receiving side's frame path on its
/// own (`VideoSelfTest`: I420 and BGRA, upright and turned).
///
/// Run from Dart (lib/calls.dart: `NativeCalls.loopback`) by
/// `./dev itest ios call_loopback_test.dart`, by the debug hook
/// `call-loopback`, or at start with `--dart-define=SG_CALL_SELFTEST=true`.
/// The result is logged as "SGLoopback: LOOPBACK PASS|FAIL {...}" too.
@MainActor
enum Loopback {
  private static var running = false

  /// Long enough for the tones' pauses (they come every half second).
  static let heardFor: TimeInterval = 0.9

  static func run(done: @escaping @MainActor ([String: Any]) -> Void) {
    if running { return done(["ok": false, "why": "already running"]) }
    running = true
    let t0 = Date()
    var steps: [String] = []
    let a = UUID().uuidString.lowercased()
    let b = UUID().uuidString.lowercased()
    let keyA = random(32)
    let keyB = random(32)
    var aConnected = false
    var bConnected = false
    var aEnded: String?
    var bEnded: String?
    var muteHeard = false
    var videoOn = false
    var sharing: Bool?
    var signals = 0
    var ea: RtcEngine!
    var eb: RtcEngine!

    func note(_ what: String) {
      steps.append("\(Int(Date().timeIntervalSince(t0) * 1000))ms \(what)")
      DebugLog.i("SGLoopback", what)
    }

    func step(_ who: String, _ e: [String: Any]) {
      if e["event"] as? String == "phase" {
        note("\(who) \(e["phase"] ?? "")" + ((e["reason"] as? String).map { "(\($0))" } ?? ""))
      } else {
        note("\(who) \(e["event"] ?? "")=\(e["on"] ?? "")")
      }
    }

    /// What `from` sent, as the bridge would hand it to `to`'s side.
    func deliver(_ from: String, _ s: [String: Any], to: RtcEngine, ours: Data, theirs: Data) {
      guard s["type"] as? String == "send", let sig = s["signal"] as? [String: Any] else { return }
      signals += 1
      var j: [String: Any] = [
        "type": "call_signal",
        "peer": from,
        "device": 1,
        "at": Int64(Date().timeIntervalSince1970 * 1000),
        "signal": sig,
        "keys": ["ours": RtcEngine.b64(ours), "theirs": RtcEngine.b64(theirs), "device": 1],
      ]
      if let d = s["to_device"] { j["to_device"] = d }
      // As over the network: later, in order.
      RtcEngine.after(0) {
        to.received(j)
        // B answers the moment the offer is in: before it rings.
        if to === eb, sig["kind"] as? String == "offer", let id = sig["id"] as? String {
          note("B accepts before ringing")
          eb.begin(muted: false)
          eb.accept(id)
        }
      }
    }

    let soundA = MadeUpSound(tone: MadeUpSound.tones[0])
    let soundB = MadeUpSound(tone: MadeUpSound.tones[1])
    let arrived = LastArrival()
    // Where B shows A's video.
    let videoB = CallVideo(registry: NoTextures(), emit: { _ in })
    let seen = VideoTexture()
    videoB.hub("peer").add(seen)

    ea = RtcEngine(
      me: a,
      out: RtcEngine.Out(
        event: { e in
          step("A", e)
          guard e["event"] as? String == "phase" else { return }
          switch e["phase"] as? String {
          case "connected": aConnected = true
          case "ended", "rejected": aEnded = e["reason"] as? String ?? ""
          default: break
          }
        },
        send: { s in
          deliver(a, s, to: eb, ours: keyB, theirs: keyA)
          let call = s["call"] as? String
          RtcEngine.after(0) { ea?.sent(call: call, ok: true) }
        }),
      hideIp: false, sound: soundA)

    eb = RtcEngine(
      me: b,
      out: RtcEngine.Out(
        event: { e in
          step("B", e)
          let on = e["on"] as? Bool
          switch e["event"] as? String {
          case "remote_audio": if on == false { muteHeard = true }
          case "remote_video": videoOn = on == true
          case "remote_sharing_screen": sharing = on
          case "phase":
            switch e["phase"] as? String {
            case "connected": bConnected = true
            case "ended", "rejected": bEnded = e["reason"] as? String ?? ""
            default: break
            }
          default: break
          }
        },
        send: { s in
          deliver(b, s, to: ea, ours: keyA, theirs: keyB)
          let call = s["call"] as? String
          RtcEngine.after(0) { eb?.sent(call: call, ok: true) }
        }),
      hideIp: false, video: videoB, sound: soundB, levels: { _, received in if received > 300 { arrived.now() } })

    let pattern = Pattern(PatternSpec(label: "", style: "quadrants", seed: "")) { [feed = ea.screenFeed] px in
      feed.deliver(px, rotation: 0)
    }

    func bothHear() -> Bool { soundA.heard(heardFor) == [MadeUpSound.tones[1]] && soundB.heard(heardFor) == [MadeUpSound.tones[0]] }

    let script = LoopbackSteps { note($0) }
    // A muted and deafened as the call was being placed, as while the app asks
    // for the microphone. All of the call so far: not a moment of A's sound.
    script.step("both connected, B told A's muted") { aConnected && bConnected && muteHeard }
    var since = Date()
    script.step("A muted and deafened from the start: B plays, but nothing of A's; A plays nothing", { since = Date() }) {
      let all = Date().timeIntervalSince(t0)
      return soundB.heard(all) == [] && soundA.heard(all) == nil && Date().timeIntervalSince(since) > 2 * heardFor
    }
    script.step(
      "A unmutes and undeafens",
      {
        muteHeard = false
        ea.mute(false)
        ea.deafen(false)
      }
    ) { true }
    script.step("each hears the other") { bothHear() }
    script.step(
      "A's screen at B, said to be one",
      {
        note("A shares: \(ea.setScreen(true))")
        pattern.start()
      }
    ) {
      guard videoOn, sharing == true, let px = seen.copyPixelBuffer()?.takeRetainedValue() else { return false }
      return VideoSelfTest.quarters(px) == ["red", "green", "blue", "white"]
        && CVPixelBufferGetWidth(px) == pattern.width && CVPixelBufferGetHeight(px) == pattern.height
    }
    script.step(
      "A's share over",
      {
        pattern.stop()
        _ = ea.setScreen(false)
      }
    ) { sharing == false && !videoOn }
    script.step("B deafened: its speaker stops, A's sound still arrives, A still hears", { eb.deafen(true) }) {
      soundB.heard(heardFor) == nil && arrived.ago < heardFor && soundA.heard(heardFor) == [MadeUpSound.tones[1]]
    }
    script.step("B undeafened: each hears the other again", { eb.deafen(false) }) { bothHear() }
    script.step("A's mute heard", { ea.mute(true) }) { muteHeard }
    script.step("A muted: B hears nothing, A still hears") {
      soundB.heard(heardFor) == [] && soundA.heard(heardFor) == [MadeUpSound.tones[1]]
    }
    script.step("both ended", { ea.hangup() }) { aEnded != nil && bEnded != nil }

    DebugLog.i("SGLoopback", "start")
    ea.start()
    eb.start()
    guard ea.started, eb.started else {
      running = false
      return done(["ok": false, "why": "RingRTC didn't start"])
    }
    // As a call before left it: answering starts B afresh.
    eb.mute(true)
    ea.begin(muted: false)
    ea.mute(true)
    ea.deafen(true)
    ea.place(peer: b, device: 1, relays: nil)
    Task { @MainActor in
      let missing = await script.run()
      pattern.stop()
      let video = VideoSelfTest.run()
      let r: [String: Any] = [
        "ok": missing == nil && video["ok"] as? Bool == true,
        "why": missing.map { "never: \($0)" } ?? "both ended",
        "a_connected": aConnected,
        "b_connected": bConnected,
        "a_ended": aEnded ?? NSNull(),
        "b_ended": bEnded ?? NSNull(),
        "mute_heard": muteHeard,
        "sound": "checked",
        "signals": signals,
        "video": video,
        "ms": Int(Date().timeIntervalSince(t0) * 1000),
        "steps": steps,
      ]
      DebugLog.i("SGLoopback", "LOOPBACK \(r["ok"] as? Bool == true ? "PASS" : "FAIL") \(J.string(r))")
      // Let RingRTC conclude before the managers close.
      RtcEngine.after(1.5) {
        ea.close()
        eb.close()
        // The engines' closures hold these: let them go.
        ea = nil
        eb = nil
        running = false
        done(r)
      }
    }
  }

  private static func random(_ n: Int) -> Data {
    var d = Data(count: n)
    let ok = d.withUnsafeMutableBytes { SecRandomCopyBytes(kSecRandomDefault, n, $0.baseAddress!) }
    return ok == errSecSuccess ? d : Data((0..<n).map { _ in UInt8.random(in: 0...255) })
  }

  /// When sound last arrived, played or not (RingRTC's thread says).
  private final class LastArrival: @unchecked Sendable {
    private let lock = NSLock()
    private var at: TimeInterval = 0

    func now() {
      lock.lock()
      at = ProcessInfo.processInfo.systemUptime
      lock.unlock()
    }

    var ago: TimeInterval {
      lock.lock()
      defer { lock.unlock() }
      return ProcessInfo.processInfo.systemUptime - at
    }
  }
}

/// CallVideo's textures without Flutter: the self-test looks at the picture itself.
final class NoTextures: NSObject, FlutterTextureRegistry {
  func register(_ texture: FlutterTexture) -> Int64 { 0 }
  func textureFrameAvailable(_ textureId: Int64) {}
  func unregisterTexture(_ textureId: Int64) {}
}
