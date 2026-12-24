import CryptoKit
import Foundation
import SignalRingRTC

/// A group call as far as it goes without Signal's call server, as Android's
/// GroupLoopback.kt: two `RtcEngine`s in this process join the same group's
/// call, with the call server's HTTP answered here (`FakeServer`). It lets
/// them in and says who's there, but carries no media, so what the others
/// see of mute, video, a share, hands and reactions (which travel through
/// it) isn't checked, only that asking for each goes through.
///
/// Both join; each sees the other (their ACI, from the server's hidden id);
/// their media keys go to each other as call messages; their speakers run
/// (LoopbackSound.swift), and stop while deafened; every button is pressed;
/// A leaves, then B. Then a join the server refuses ends saying so.
@MainActor
enum GroupLoopback {
  private static let sfu = "https://call-server.invalid"

  private final class Side {
    let name: String
    let aci = UUID().uuidString.lowercased()
    /// The group's encrypted id for them: 65 bytes, as Signal's are.
    var hidden: Data { Data(aci.utf8) + Data(count: 65 - aci.utf8.count) }
    let sound: MadeUpSound
    var phase = ""
    var reason: String?
    var people: [String] = []
    var keysCame = 0
    var engine: RtcEngine!
    init(_ name: String, tone: Int) {
      self.name = name
      sound = MadeUpSound(tone: tone)
    }
  }

  static func run(done: @escaping @MainActor ([String: Any]) -> Void) {
    let t0 = Date()
    var steps: [String] = []
    func note(_ what: String) {
      steps.append("\(Int(Date().timeIntervalSince(t0) * 1000))ms \(what)")
      DebugLog.i("SGLoopback", "group: \(what)")
    }

    let group = RtcEngine.b64(Data(repeating: 7, count: 32))
    let server = FakeServer()
    let a = Side("A", tone: MadeUpSound.tones[0])
    let b = Side("B", tone: MadeUpSound.tones[1])

    func engine(_ me: Side, _ other: Side) -> RtcEngine {
      RtcEngine(
        me: me.aci,
        out: RtcEngine.Out(
          event: { e in
            switch e["event"] as? String {
            case "group":
              me.phase = e["phase"] as? String ?? ""
              me.reason = e["reason"] as? String
              note("\(me.name) \(me.phase)" + (me.reason.map { "(\($0))" } ?? ""))
            case "group_people":
              me.people = (e["people"] as? [[String: Any]] ?? []).compactMap { $0["aci"] as? String }
            default: break
            }
          },
          send: { s in
            // To the other one, whether it's named or the group is.
            guard let sig = s["signal"] as? [String: Any], sig["kind"] as? String == "opaque" else { return }
            RtcEngine.after(0) {
              other.keysCame += 1
              other.engine?.received([
                "peer": me.aci, "device": 1, "at": Int64(Date().timeIntervalSince1970 * 1000), "signal": sig,
              ])
            }
          }),
        hideIp: false, server: { server.ask(me.hidden, $0) }, sound: me.sound)
    }
    a.engine = engine(a, b)
    b.engine = engine(b, a)

    func auth(_ s: Side) -> [String: Any] {
      [
        "proof": RtcEngine.b64(Data("\(s.aci):made-up".utf8)),
        "members": [a, b].map { ["aci": $0.aci, "id": RtcEngine.b64($0.hidden)] },
      ]
    }

    let script = LoopbackSteps { note($0) }
    script.step("A joined", { a.engine.joinGroup(group, sfu: sfu, auth: auth(a)) }) { a.phase == "joined" }
    script.step("B joined", { b.engine.joinGroup(group, sfu: sfu, auth: auth(b)) }) { b.phase == "joined" }
    script.step("each sees the other") { a.people == [b.aci] && b.people == [a.aci] }
    script.step("media keys both ways") { a.keysCame > 0 && b.keysCame > 0 }
    script.step("both speakers run") { a.sound.heard(0.5) != nil && b.sound.heard(0.5) != nil }
    script.step("A deafened: its speaker stops", { a.engine.deafen(true) }) { a.sound.heard(0.5) == nil && b.sound.heard(0.5) != nil }
    script.step("A undeafened", { a.engine.deafen(false) }) { a.sound.heard(0.5) != nil }
    script.step(
      "every button",
      {
        note("A shares: \(a.engine.setScreen(true))")
        if let px = Pattern(PatternSpec(label: "", style: "quadrants", seed: ""), out: { _ in }).draw() {
          a.engine.screenFeed.deliver(px, rotation: 0)
        }
        _ = a.engine.setScreen(false)
        a.engine.mute(true)
        a.engine.mute(false)
        a.engine.react("👍")
        a.engine.raiseHand(true)
        a.engine.raiseHand(false)
        a.engine.ringGroup()
        a.engine.requestVideo([["demux": server.demux(b.hidden), "width": 640, "height": 360]], activeSpeakerHeight: 360)
        a.engine.remoteMute(b.aci)
      }
    ) { a.phase == "joined" && b.phase == "joined" }
    script.step(
      "A left",
      {
        server.gone(a.hidden)
        a.engine.hangup()
      }
    ) { a.phase == "left" }
    script.step("B alone") { b.people.isEmpty }
    script.step("B left", { b.engine.hangup() }) { b.phase == "left" }
    script.step(
      "a refused join says so",
      {
        server.refuse = 403
        a.engine.joinGroup(group, sfu: sfu, auth: auth(a))
      }
    ) { a.phase == "ended" && a.reason?.hasPrefix("SfuClientFailedToJoin") == true }

    a.engine.start()
    b.engine.start()
    Task { @MainActor in
      let missing = await script.run()
      let r: [String: Any] = [
        "ok": missing == nil,
        "why": missing.map { "never: \($0)" } ?? "done",
        "sound": "checked",
        "a_reason": a.reason ?? NSNull(),
        "ms": Int(Date().timeIntervalSince(t0) * 1000),
        "steps": steps,
      ]
      DebugLog.i("SGLoopback", "GROUP \(missing == nil ? "PASS" : "FAIL") \(J.string(r))")
      RtcEngine.after(1) {
        a.engine.close()
        b.engine.close()
        a.engine = nil
        b.engine = nil
        done(r)
      }
    }
  }

  /// Signal's call server's answers, for one room (RingRTC's lite/sfu.rs has
  /// the shapes): who's in it (GET), and a way in (PUT) to an address where
  /// nothing listens.
  @MainActor
  private final class FakeServer {
    var refuse: UInt16 = 0
    private var here: [(who: String, demux: UInt32)] = []
    private var next: UInt32 = 16

    private func hide(_ id: Data) -> String { SHA256.hash(data: id).map { String(format: "%02x", $0) }.joined() }

    func demux(_ id: Data) -> UInt32 { here.first { $0.who == hide(id) }?.demux ?? 0 }

    func gone(_ id: Data) { here.removeAll { $0.who == hide(id) } }

    func ask(_ id: Data, _ r: HTTPRequest) -> (UInt16, Data?) {
      if refuse != 0 { return (refuse, Data()) }
      if r.method == .put {
        guard let body = r.body, let asked = try? JSONSerialization.jsonObject(with: body) as? [String: Any],
          (asked["dhePublicKey"] as? String)?.count == 64, (asked["iceUfrag"] as? String)?.isEmpty == false
        else { return (400, Data()) }
        if demux(id) == 0 {
          here.append((hide(id), next))
          // Demux ids go up in sixteens.
          next += 16
        }
        return json([
          "demuxId": demux(id), "udpAddresses": ["127.0.0.1:9"], "iceUfrag": "madeup", "icePwd": "madeupmadeupmadeupmadeup",
          "dhePublicKey": "09" + String(repeating: "0", count: 62), "callCreator": here[0].who, "conferenceId": "made up",
          "clientStatus": "ACTIVE",
        ])
      }
      if here.isEmpty { return (404, Data()) }
      return json([
        "conferenceId": "made up", "maxDevices": 40, "creator": here[0].who,
        "participants": here.map { ["opaqueUserId": $0.who, "demuxId": $0.demux] as [String: Any] },
      ])
    }

    private func json(_ o: [String: Any]) -> (UInt16, Data?) { (200, try? JSONSerialization.data(withJSONObject: o)) }
  }
}
