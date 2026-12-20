import CoreMedia
import Foundation
import QuartzCore
import ReplayKit

/// The ScreenShare broadcast upload extension: when the user starts iOS's
/// screen broadcast for Signal Guilds (its sheet, from Share Screen in a
/// call, or Control Center), this process gets the screen and passes it to
/// the app, which sends it into the call (Runner/ScreenShare.swift). How the
/// two talk: ScreenWire.swift.
///
/// It connects to the app's socket in the app group's container. No app
/// listening (no call waiting for a share), or the app saying no, ends the
/// broadcast at once with a message saying why; so does the app later
/// saying stop (Stop in the app, the camera instead, the call's end) or
/// going away. The user stopping the broadcast (the status bar, Control
/// Center) closes the socket, which tells the app.
///
/// Video only: ReplayKit's app and microphone audio are never sent. About
/// 15 frames a second, each scaled to fit 1920x1080 as it comes and written
/// while the next ones are dropped: one frame's buffer (about 2.5 MB), no
/// queue, well inside an extension's 50 MB.
final class SampleHandler: RPBroadcastSampleHandler {
  /// A little under 1/15 s, so a 60 or 120 Hz screen gives 15 frames a second.
  private static let minInterval = 0.95 / Double(ScreenWire.fps)

  private let queue = DispatchQueue(label: "sg-screen-send", qos: .userInitiated)
  private let lock = NSLock()
  private var socket: ScreenSocket?
  private var busy = false
  private var last = 0.0
  private var over = false
  private let packer = ScreenPacker()

  override func broadcastStarted(withSetupInfo setupInfo: [String: NSObject]?) {
    queue.async { self.connect() }
  }

  private func connect() {
    let group = Bundle.main.object(forInfoDictionaryKey: ScreenWire.groupKey) as? String
    guard let path = ScreenWire.socketPath(group: group) else {
      return finish("Screen sharing isn't set up in this build of Signal Guilds (its app group is missing).")
    }
    guard let s = try? ScreenSocket.connect(path: path) else { return finish(ScreenWire.Reply.noCall.message) }
    s.timeouts(send: 3, receive: 3)
    // The app answers at once.
    guard let b = s.readByte(within: 3), let reply = ScreenWire.Reply(rawValue: b) else {
      return finish("Signal Guilds didn't answer.")
    }
    guard reply == .accept else { return finish(reply.message) }
    lock.lock()
    if over {
      lock.unlock()
      return s.shutdown()
    }
    socket = s
    lock.unlock()
    let watcher = Thread { [weak self] in self?.watch(s) }
    watcher.name = "sg-screen-watch"
    watcher.start()
  }

  /// The app's later word, or its going away: the end of the broadcast.
  private func watch(_ s: ScreenSocket) {
    while !isOver {
      guard s.readable(within: 0.5) else { continue }
      var b: UInt8 = 0
      let said = s.read(into: &b, count: 1) ? ScreenWire.Reply(rawValue: b) : nil
      return finish(said?.message ?? "Signal Guilds stopped screen sharing.")
    }
  }

  private var isOver: Bool {
    lock.lock()
    defer { lock.unlock() }
    return over
  }

  override func processSampleBuffer(_ sampleBuffer: CMSampleBuffer, with sampleBufferType: RPSampleBufferType) {
    guard sampleBufferType == .video else { return }
    let now = CACurrentMediaTime()
    lock.lock()
    guard let s = socket, !busy, !over, now - last >= SampleHandler.minInterval else {
      lock.unlock()
      return
    }
    busy = true
    last = now
    lock.unlock()
    guard let px = CMSampleBufferGetImageBuffer(sampleBuffer) else { return idle() }
    let orientation = (CMGetAttachment(sampleBuffer, key: RPVideoSampleOrientationKey as CFString, attachmentModeOut: nil) as? NSNumber)?
      .uint32Value
    let pts = CMSampleBufferGetPresentationTimeStamp(sampleBuffer)
    let ns = pts.isValid ? Int64(CMTimeGetSeconds(pts) * 1_000_000_000) : 0
    // Scaled here, while ReplayKit's buffer is ours; written on our queue.
    guard let message = packer.pack(px, rotation: ScreenWire.rotation(orientation: orientation), timeNs: ns) else { return idle() }
    queue.async {
      do {
        try s.send(message)
      } catch {
        // The app stopped reading: the watcher says why.
        s.shutdown()
      }
      self.idle()
    }
  }

  private func idle() {
    lock.lock()
    busy = false
    lock.unlock()
  }

  override func broadcastFinished() {
    lock.lock()
    over = true
    let s = socket
    socket = nil
    lock.unlock()
    s?.shutdown()
  }

  /// End the broadcast, saying why (once).
  private func finish(_ message: String) {
    lock.lock()
    if over {
      lock.unlock()
      return
    }
    over = true
    let s = socket
    socket = nil
    lock.unlock()
    s?.shutdown()
    finishBroadcastWithError(NSError(domain: "SignalGuilds", code: 1, userInfo: [NSLocalizedDescriptionKey: message]))
  }
}
