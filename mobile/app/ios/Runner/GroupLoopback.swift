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
/// First C calls A, who joins the group's call while it rings: the join
/// goes ahead and C's call is let go, as when a call comes in while the app
/// asks for the microphone or the group's credentials. C hears busy, then,
/// and at once when calling again during the group call.
///
/// Both join; each sees the other (their ACI, from the server's hidden id);
/// their media keys go to each other as call messages; their speakers run
/// (LoopbackSound.swift), and stop while deafened; every button is pressed;
/// A leaves, then B. Then a join the server refuses ends saying so, and A
/// calls B while C's call rings.
@MainActor
enum GroupLoopback {
  private static let sfu = "https://call-server.invalid"

  @MainActor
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
    let key = Data((0..<32).map { _ in UInt8.random(in: 0...255) })
    /// The 1:1 calls, by who: how each stands, and its id.
    var calls: [String: String] = [:]
    var ids: [String: String] = [:]
    var engine: RtcEngine!
    init(_ name: String, tone: Int) {
      self.name = name
      sound = MadeUpSound(tone: tone)
    }

    func signal(_ to: Side, _ signal: [String: Any]) {
      let j: [String: Any] = [
        "peer": aci, "device": 1, "at": Int64(Date().timeIntervalSince1970 * 1000), "signal": signal,
        "keys": ["ours": RtcEngine.b64(to.key), "theirs": RtcEngine.b64(key), "device": 1],
      ]
      RtcEngine.after(0) { to.engine?.received(j) }
    }

    /// What the app does once core says a call is busy (lib/calls.dart, busy).
    func turnAway(_ who: Side) {
      guard let id = ids[who.aci] else { return }
      engine.drop(id)
      signal(who, ["kind": "busy", "id": id])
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
    let c = Side("C", tone: MadeUpSound.tones[0])
    let sides = [a, b, c]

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
            case "phase":
              guard let who = e["peer"] as? String, let phase = e["phase"] as? String, phase != "concluded" else { break }
              let how = phase + ((e["reason"] as? String).map { "(\($0))" } ?? "")
              if let id = e["call"] as? String, id != "0" { me.ids[who] = id }
              me.calls[who] = how
              note("\(me.name) with \(sides.first { $0.aci == who }?.name ?? "?"): \(how)")
            case "group_people":
              me.people = (e["people"] as? [[String: Any]] ?? []).compactMap { $0["aci"] as? String }
            default: break
            }
          },
          send: { s in
            // To the other one, whether it's named or the group is.
            guard let sig = s["signal"] as? [String: Any] else { return }
            // A 1:1 call's.
            if sig["kind"] as? String != "opaque" {
              guard let to = sides.first(where: { $0.aci == s["peer"] as? String }) else { return }
              me.signal(to, sig)
              let call = s["call"] as? String
              RtcEngine.after(0) { me.engine?.sent(call: call, ok: true) }
              return
            }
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
    c.engine = engine(c, a)

    func auth(_ s: Side) -> [String: Any] {
      [
        "proof": RtcEngine.b64(Data("\(s.aci):made-up".utf8)),
        "members": [a, b].map { ["aci": $0.aci, "id": RtcEngine.b64($0.hidden)] },
      ]
    }

    let script = LoopbackSteps { note($0) }
    script.step(
      "A muted and deafened as it asks to join; C's call rings it",
      {
        a.engine.begin(muted: false)
        a.engine.mute(true)
        a.engine.deafen(true)
        c.engine.place(peer: a.aci, device: 1, relays: nil)
      }
    ) { a.calls[c.aci] == "incoming" }
    script.step("A joined, letting it go", { a.engine.joinGroup(group, sfu: sfu, auth: auth(a)) }) {
      a.phase == "joined" && a.calls[c.aci] == "ended(AppDroppedCall)"
    }
    script.step("A in it muted") { a.engine.mutedInGroup == true }
    script.step("C hears busy", { a.turnAway(c) }) { c.calls[a.aci] == "ended(RemoteBusy)" && a.phase == "joined" }
    script.step(
      "C calls again: busy at once",
      {
        c.calls = [:]
        c.engine.place(peer: a.aci, device: 1, relays: nil)
      }
    ) { c.calls[a.aci] == "ended(RemoteBusy)" && a.phase == "joined" }
    script.step("B joined", { b.engine.joinGroup(group, sfu: sfu, auth: auth(b)) }) { b.phase == "joined" }
    script.step("each sees the other") { a.people == [b.aci] && b.people == [a.aci] }
    script.step("media keys both ways") { a.keysCame > 0 && b.keysCame > 0 }
    script.step("B's speaker runs, A's never has") { a.sound.heard(60) == nil && b.sound.heard(0.5) != nil }
    script.step(
      "A unmutes and undeafens",
      {
        a.engine.mute(false)
        a.engine.deafen(false)
      }
    ) { a.engine.mutedInGroup == false }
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
        a.engine.begin(muted: false)
        a.engine.joinGroup(group, sfu: sfu, auth: auth(a))
      }
    ) { a.phase == "ended" && a.reason?.hasPrefix("SfuClientFailedToJoin") == true }
    script.step("C's call rings A again", { c.engine.place(peer: a.aci, device: 1, relays: nil) }) { a.calls[c.aci] == "incoming" }
    script.step("A calls B instead", { a.engine.place(peer: b.aci, device: 1, relays: nil) }) {
      b.calls[a.aci] == "incoming" && a.calls[c.aci] == "ended(AppDroppedCall)"
    }
    script.step("C hears busy, A's call goes on", { a.turnAway(c) }) { c.calls[a.aci] == "ended(RemoteBusy)" && a.calls[b.aci] == "ringing" }
    script.step("B's call dropped: it rings no more", { b.turnAway(a) }) {
      a.calls[b.aci] == "ended(RemoteBusy)" && b.calls[a.aci] == "ended(AppDroppedCall)"
    }
    script.step("C calls B", { c.engine.place(peer: b.aci, device: 1, relays: nil) }) { b.calls[c.aci] == "incoming" }
    script.step("C hangs up", { c.engine.hangup() }) { b.calls[c.aci] == "ended(RemoteHangup)" }

    a.engine.start()
    b.engine.start()
    c.engine.start()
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
        c.engine.close()
        a.engine = nil
        b.engine = nil
        c.engine = nil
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
