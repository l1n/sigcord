import Foundation
import Security

/// A self-test of the calling glue, with no Signal and no servers: two
/// `RtcEngine`s (two RingRTC CallManagers) in this process, each sending its
/// signaling straight into the other in the bridge's JSON, as Dart would pass
/// it on. A calls B; B answers at once, before its RingRTC has rung (so the
/// glue must hold the answer until it rings, or RingRTC drops it); both
/// connect; A mutes (B should hear of it), then hangs up, and both calls end.
/// Host candidates only (hideIp off, no relays), so the media goes over this
/// device's own address. As Android's Loopback.kt.
///
/// No microphone, speaker or camera: WebRTC's manual audio stays off
/// (`RTCAudioSession.isAudioEnabled` is false; nothing here calls
/// CallAudio), so its audio unit is never started, and the capturer RingRTC
/// wants is never started either. The calls carry no sound.
///
/// Two modes (`SG_LOOPBACK` in the environment, e.g. `SIMCTL_CHILD_SG_LOOPBACK`):
///  - "full": as above.
///  - "signaling": the ICE candidates aren't passed on, so no packet goes
///    anywhere: offer, answer, the held accept, and both ends' hangup, but no
///    connection (A hangs up 4 s in). The default in the Simulator: there
///    the full test's ICE goes over the Mac's own network address, which
///    macOS 15 and later count as local-network access, asking the user to
///    allow the app.
///
/// No video crosses: the signaling mode carries no media at all, and a
/// 1:1 call only sends video through RingRTC's `setLocalVideoEnabled`,
/// which starts the camera capturer (never in a test). Instead the result's
/// `video` checks the receiving side's frame path on its own
/// (`VideoSelfTest`: a test pattern as WebRTC frames, I420 and BGRA,
/// upright and turned, through a hub to a texture: size and colours).
///
/// Run from Dart (lib/calls.dart: `NativeCalls.loopback`) by the debug hook
/// `call-loopback`, or at start with `--dart-define=SG_CALL_SELFTEST=true`.
/// The result is logged as "SGLoopback: LOOPBACK PASS|FAIL {...}" too.
@MainActor
enum Loopback {
  private static var running = false

  nonisolated static var defaultMode: String {
    if let m = ProcessInfo.processInfo.environment["SG_LOOPBACK"], m == "full" || m == "signaling" { return m }
    #if targetEnvironment(simulator)
      return "signaling"
    #else
      return "full"
    #endif
  }

  static func run(mode: String = defaultMode, done: @escaping @MainActor ([String: Any]) -> Void) {
    if running { return done(["ok": false, "why": "already running"]) }
    running = true
    let full = mode == "full"
    let t0 = Date()
    var steps: [String] = []
    let a = UUID().uuidString.lowercased()
    let b = UUID().uuidString.lowercased()
    let keyA = random(32)
    let keyB = random(32)
    var finished = false
    var aOutgoing = false
    var aConnected = false
    var bConnected = false
    var aEnded: String?
    var bEnded: String?
    var muteHeard = false
    var hungUp = false
    var signals = 0
    var kinds: [String: Int] = [:]
    var iceHeld = 0
    var ea: RtcEngine!
    var eb: RtcEngine!

    func ms() -> Int { Int(Date().timeIntervalSince(t0) * 1000) }

    func finish(_ why: String) {
      if finished { return }
      finished = true
      let ok: Bool
      if full {
        ok = aConnected && bConnected && aEnded != nil && bEnded != nil
      } else {
        // Offer and answer through the glue, both ends hung up.
        ok = aOutgoing && (kinds["offer"] ?? 0) > 0 && (kinds["answer"] ?? 0) > 0 && aEnded != nil && bEnded != nil
      }
      var r: [String: Any] = [
        "ok": ok,
        "mode": mode,
        "why": why,
        "a_connected": aConnected,
        "b_connected": bConnected,
        "a_ended": aEnded ?? NSNull(),
        "b_ended": bEnded ?? NSNull(),
        "mute_heard": muteHeard,
        "signals": signals,
        "signal_kinds": kinds,
        "ms": ms(),
        "steps": steps,
      ]
      if !full { r["ice_held_back"] = iceHeld }
      // Video's frame path (Video.swift), here in this process.
      let video = VideoSelfTest.run()
      r["video"] = video
      if video["ok"] as? Bool != true { r["ok"] = false }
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

    func step(_ who: String, _ e: [String: Any]) {
      let what: String
      if e["event"] as? String == "phase" {
        what = (e["phase"] as? String ?? "") + ((e["reason"] as? String).map { "(\($0))" } ?? "")
      } else {
        what = "\(e["event"] ?? "")=\(e["on"] ?? "")"
      }
      steps.append("\(ms())ms \(who) \(what)")
      DebugLog.i("SGLoopback", "\(who) \(what)")
    }

    /// What `from` sent, as the bridge would hand it to `to`'s side.
    func deliver(_ from: String, _ s: [String: Any], to: RtcEngine, ours: Data, theirs: Data) {
      guard s["type"] as? String == "send", let sig = s["signal"] as? [String: Any] else { return }
      let kind = sig["kind"] as? String ?? "?"
      if !full && kind == "ice" {
        // Signaling only: no candidates, so no connectivity checks.
        iceHeld += 1
        return
      }
      signals += 1
      kinds[kind, default: 0] += 1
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
        if to === eb, kind == "offer", let id = sig["id"] as? String {
          steps.append("\(ms())ms B accepts before ringing")
          eb.accept(id)
        }
      }
    }

    func maybeHangUp() {
      if !(aConnected && bConnected) || hungUp { return }
      hungUp = true
      // Talk for a moment, mute (B should hear of it), then hang up.
      RtcEngine.after(1.5) { ea.mute(true) }
      RtcEngine.after(4) { ea.hangup() }
    }

    ea = RtcEngine(
      me: a,
      out: RtcEngine.Out(
        event: { e in
          step("A", e)
          guard e["event"] as? String == "phase" else { return }
          switch e["phase"] as? String {
          case "outgoing":
            aOutgoing = true
            if !full {
              RtcEngine.after(4) {
                steps.append("\(ms())ms A hangs up")
                ea?.hangup()
              }
            }
          case "connected":
            aConnected = true
            maybeHangUp()
          case "ended":
            aEnded = e["reason"] as? String ?? ""
            if bEnded != nil { finish("both ended") }
          case "rejected":
            finish("A rejected: \(e["reason"] ?? "")")
          default:
            break
          }
        },
        send: { s in
          deliver(a, s, to: eb, ours: keyB, theirs: keyA)
          let call = s["call"] as? String
          RtcEngine.after(0) { ea?.sent(call: call, ok: true) }
        }),
      hideIp: false)

    eb = RtcEngine(
      me: b,
      out: RtcEngine.Out(
        event: { e in
          step("B", e)
          switch e["event"] as? String {
          case "remote_audio":
            if e["on"] as? Bool == false { muteHeard = true }
          case "phase":
            switch e["phase"] as? String {
            case "connected":
              bConnected = true
              maybeHangUp()
            case "ended":
              bEnded = e["reason"] as? String ?? ""
              if aEnded != nil { finish("both ended") }
            case "rejected":
              finish("B rejected: \(e["reason"] ?? "")")
            default:
              break
            }
          default:
            break
          }
        },
        send: { s in
          deliver(b, s, to: ea, ours: keyA, theirs: keyB)
          let call = s["call"] as? String
          RtcEngine.after(0) { eb?.sent(call: call, ok: true) }
        }),
      hideIp: false)

    DebugLog.i("SGLoopback", "start (\(mode))")
    ea.start()
    eb.start()
    guard ea.started, eb.started else {
      running = false
      return done(["ok": false, "mode": mode, "why": "RingRTC didn't start"])
    }
    ea.place(peer: b, device: 1, relays: nil)
    RtcEngine.after(45) { finish("timed out") }
  }

  private static func random(_ n: Int) -> Data {
    var d = Data(count: n)
    let ok = d.withUnsafeMutableBytes { SecRandomCopyBytes(kSecRandomDefault, n, $0.baseAddress!) }
    return ok == errSecSuccess ? d : Data((0..<n).map { _ in UInt8.random(in: 0...255) })
  }
}
