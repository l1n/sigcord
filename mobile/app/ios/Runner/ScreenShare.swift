import AVFoundation
import Foundation
import QuartzCore
import ReplayKit
import SignalRingRTC
import UIKit
import WebRTC

/// Sharing our screen in a call on iPhone, as Android's MediaProjection
/// share (Calls.kt): iOS gives the screen only to a broadcast upload
/// extension (ScreenShare/SampleHandler.swift, a process of its own), which
/// passes it here over a Unix socket in the app group's container
/// (ScreenShare/ScreenWire.swift). Here the frames go into the call's video
/// source in place of the camera, and to our preview ("local").
///
/// Share Screen (Dart's `video {on, screen}`) starts listening and shows
/// iOS's broadcast sheet with our extension picked; the share begins when
/// the user starts the broadcast and the extension connects (then a
/// `call_ui` "screen_started" event). It ends when the user stops the
/// broadcast (`call_ui` "video_stopped"), turns on the camera, presses Stop,
/// or the call ends; the extension is told why and ends the broadcast. While
/// listening, a broadcast started from Control Center comes in too; with no
/// call waiting for one, the extension ends at once saying so.
///
/// Not as Android: SignalRingRTC 2.78.0's iOS API has no call to mark us
/// presenting (group calls) or sharing the screen (1:1), nor the screen
/// content hint (Android has `setPresenting` and
/// `setOutgoingVideoIsScreenShare`; iOS's libringrtc exports neither), so
/// the others see our screen as our camera's video.
@MainActor
final class ScreenBroadcast {
  private let emit: ([String: Any]) -> Void
  private var receiver: ScreenReceiver?
  private weak var engine: RtcEngine?
  private var picker: RPSystemBroadcastPickerView?
  /// The extension is connected and its frames go into the call.
  private(set) var sharing = false

  init(emit: @escaping ([String: Any]) -> Void) {
    self.emit = emit
  }

  /// Our broadcast extension's bundle id (nil: this build has none).
  static let extensionId: String? = {
    guard let dir = Bundle.main.builtInPlugInsURL,
      let items = try? FileManager.default.contentsOfDirectory(at: dir, includingPropertiesForKeys: nil)
    else { return nil }
    for url in items where url.pathExtension == "appex" {
      guard let b = Bundle(url: url), let ext = b.object(forInfoDictionaryKey: "NSExtension") as? [String: Any],
        ext["NSExtensionPointIdentifier"] as? String == "com.apple.broadcast-services-upload"
      else { continue }
      return b.bundleIdentifier
    }
    return nil
  }()

  /// Listen for the extension (if not already) and show iOS's sheet.
  func start(engine e: RtcEngine, root: UIViewController?) throws {
    guard let ext = ScreenBroadcast.extensionId else { throw CallsError("This build has no screen-sharing extension.") }
    let group = Bundle.main.object(forInfoDictionaryKey: ScreenWire.groupKey) as? String
    guard let path = ScreenWire.socketPath(group: group) else {
      throw CallsError("Screen sharing needs this build signed with its app group (\(group ?? "none")).")
    }
    guard e.canShareScreen else { throw CallsError("Screen sharing can start once the call is connected.") }
    if engine !== e {
      stop(.stopped)
      engine = e
    }
    if receiver == nil {
      let feed = e.screenFeed
      let r = try ScreenReceiver(
        path: path,
        begin: { [weak self] r in
          DispatchQueue.main.sync { MainActor.assumeIsolated { self?.began(r) ?? false } }
        },
        frame: { px, h in feed.deliver(px, rotation: h.rotation) },
        end: { [weak self] r in
          DispatchQueue.main.async { MainActor.assumeIsolated { self?.ended(r) } }
        })
      receiver = r
    }
    showPicker(ext, root)
  }

  /// Stop sharing and listening; a connected extension is told `why`.
  func stop(_ why: ScreenWire.Reply) {
    receiver?.close(why)
    receiver = nil
    picker?.removeFromSuperview()
    picker = nil
    if sharing {
      sharing = false
      _ = engine?.setScreen(false)
    }
  }

  /// The extension connected (to `r`, if it's still ours): share, if the
  /// call can take it.
  private func began(_ r: ScreenReceiver) -> Bool {
    guard !sharing, r === receiver, let e = engine, e.setScreen(true) else { return false }
    sharing = true
    emit(["type": "call_ui", "action": "screen_started"])
    return true
  }

  /// The broadcast ended by itself (the user stopped it, or it went).
  private func ended(_ r: ScreenReceiver) {
    guard r === receiver, sharing else { return }
    sharing = false
    _ = engine?.setScreen(false)
    emit(["type": "call_ui", "action": "video_stopped"])
  }

  /// iOS's broadcast sheet for our extension: the picker's own button,
  /// pressed for the user (they start the broadcast on the sheet). Should
  /// the picker ever have no button to press, it's shown for them to tap.
  private func showPicker(_ ext: String, _ root: UIViewController?) {
    let p = picker ?? RPSystemBroadcastPickerView(frame: CGRect(x: 0, y: 0, width: 1, height: 1))
    picker = p
    p.preferredExtension = ext
    p.showsMicrophoneButton = false
    if p.superview == nil, let v = root?.view {
      p.alpha = 0
      p.isUserInteractionEnabled = false
      v.addSubview(p)
    }
    if let b = ScreenBroadcast.button(in: p) {
      b.sendActions(for: .touchUpInside)
    } else {
      showSheet(p, root)
    }
  }

  private static func button(in v: UIView) -> UIButton? {
    for s in v.subviews {
      if let b = s as? UIButton ?? button(in: s) { return b }
    }
    return nil
  }

  private func showSheet(_ p: RPSystemBroadcastPickerView, _ root: UIViewController?) {
    var top = root
    while let next = top?.presentedViewController { top = next }
    guard let top = top else { return }
    p.removeFromSuperview()
    picker = nil
    p.alpha = 1
    p.isUserInteractionEnabled = true
    let vc = UIViewController()
    vc.view.backgroundColor = .systemBackground
    let label = UILabel()
    label.text = "Tap the button, then Start Broadcast, to share your screen in the call."
    label.numberOfLines = 0
    label.textAlignment = .center
    for v in [label, p] as [UIView] {
      v.translatesAutoresizingMaskIntoConstraints = false
      vc.view.addSubview(v)
    }
    NSLayoutConstraint.activate([
      p.centerXAnchor.constraint(equalTo: vc.view.centerXAnchor),
      p.topAnchor.constraint(equalTo: vc.view.safeAreaLayoutGuide.topAnchor, constant: 40),
      p.widthAnchor.constraint(equalToConstant: 64),
      p.heightAnchor.constraint(equalToConstant: 64),
      label.topAnchor.constraint(equalTo: p.bottomAnchor, constant: 20),
      label.leadingAnchor.constraint(equalTo: vc.view.leadingAnchor, constant: 24),
      label.trailingAnchor.constraint(equalTo: vc.view.trailingAnchor, constant: -24),
    ])
    vc.sheetPresentationController?.detents = [.medium()]
    top.present(vc, animated: true)
  }
}

/// The app's end of the socket, on a thread of its own: accepts the
/// extension, asks `begin` (on main) whether to share, answers it, then
/// reads its frames into `frame` until it goes (`end`) or `close` (which
/// tells it why). One broadcast at a time. A still screen sends nothing, so
/// its last picture goes again each second, for anyone joining or asking
/// for a key frame. The listening socket goes with the thread. (Sendable:
/// what changes after init is behind `lock`.)
final class ScreenReceiver: @unchecked Sendable {
  private let listener: ScreenListener
  private let begin: @Sendable (ScreenReceiver) -> Bool
  private let frame: @Sendable (CVPixelBuffer, ScreenWire.Header) -> Void
  private let end: @Sendable (ScreenReceiver) -> Void
  private let lock = NSLock()
  private var closing: ScreenWire.Reply?

  init(
    path: String, begin: @escaping @Sendable (ScreenReceiver) -> Bool, frame: @escaping @Sendable (CVPixelBuffer, ScreenWire.Header) -> Void,
    end: @escaping @Sendable (ScreenReceiver) -> Void
  ) throws {
    listener = try ScreenListener(path: path)
    self.begin = begin
    self.frame = frame
    self.end = end
    // The thread holds this until it's done.
    let t = Thread { self.run() }
    t.name = "sg-screen-receive"
    t.qualityOfService = .userInitiated
    t.start()
  }

  /// Stop (within a quarter second): the extension, if connected, is told `why`.
  func close(_ why: ScreenWire.Reply) {
    lock.lock()
    if closing == nil { closing = why }
    lock.unlock()
  }

  private var closed: ScreenWire.Reply? {
    lock.lock()
    defer { lock.unlock() }
    return closing
  }

  private func run() {
    defer { listener.close() }
    while closed == nil {
      guard let c = listener.accept(within: 0.25) else { continue }
      c.timeouts(send: 2, receive: 2)
      guard closed == nil, begin(self) else {
        try? c.send(.noCall)
        continue
      }
      try? c.send(.accept)
      serve(c)
    }
  }

  private func serve(_ c: ScreenSocket) {
    let reader = ScreenFrameReader()
    var last: (CVPixelBuffer, ScreenWire.Header)?
    var lastAt = CACurrentMediaTime()
    while true {
      if let why = closed {
        try? c.send(why)
        c.shutdown()
        return
      }
      guard c.readable(within: 0.25) else {
        if let l = last, CACurrentMediaTime() - lastAt >= 1 {
          frame(l.0, l.1)
          lastAt = CACurrentMediaTime()
        }
        continue
      }
      // The extension went (or sent what isn't a frame, or stalled).
      guard let f = try? reader.next(from: c) else { break }
      frame(f.0, f.1)
      last = f
      lastAt = CACurrentMediaTime()
    }
    c.shutdown()
    end(self)
  }
}

/// Our screen's frames (ScreenReceiver's thread) to the call's video source,
/// as the camera's go, and to our preview. The source's output size, which
/// SignalRingRTC caps at 640x360 (group calls) or 1280x720 (1:1) and crops
/// to that shape, is opened to each frame's own size while sharing (at most
/// 1920x1080, as ScreenWire fits them) and put back after. Our reactions
/// are drawn in, into a copy (VideoReactions.swift). (Sendable: all behind
/// `lock`.)
final class ScreenFeed: @unchecked Sendable {
  private let lock = NSLock()
  private var source: RTCVideoSource?
  private var capturer: RTCVideoCapturer?
  private var preview: VideoHub?
  private var reactions: VideoReactions?
  private var restore = (0, 0)
  private var adapted = (0, 0)

  func attach(source s: RTCVideoSource, preview p: VideoHub?, reactions re: VideoReactions?, restore r: (Int, Int)) {
    lock.lock()
    defer { lock.unlock() }
    source = s
    capturer = RTCVideoCapturer(delegate: s)
    preview = p
    reactions = re
    restore = r
    adapted = (0, 0)
  }

  /// No more frames into the call once this returns.
  func detach() {
    lock.lock()
    defer { lock.unlock() }
    if let s = source, adapted != (0, 0) {
      s.adaptOutputFormat(toWidth: Int32(restore.0), height: Int32(restore.1), fps: 30)
    }
    source = nil
    capturer = nil
    preview = nil
    reactions = nil
  }

  func deliver(_ px: CVPixelBuffer, rotation: Int) {
    lock.lock()
    let re = reactions
    lock.unlock()
    // A copy: the receiver sends a still screen's last picture again, which
    // must stay as it came.
    let px = re?.drawnCopy(px, rotation: rotation) ?? px
    let frame = RTCVideoFrame(
      buffer: RTCCVPixelBuffer(pixelBuffer: px), rotation: RTCVideoRotation(rawValue: rotation) ?? ._0,
      timeStampNs: Int64(CACurrentMediaTime() * 1_000_000_000))
    lock.lock()
    guard let s = source, let c = capturer else { return lock.unlock() }
    let size = (CVPixelBufferGetWidth(px), CVPixelBufferGetHeight(px))
    if size != adapted {
      s.adaptOutputFormat(toWidth: Int32(size.0), height: Int32(size.1), fps: 30)
      adapted = size
    }
    s.capturer(c, didCapture: frame)
    let p = preview
    lock.unlock()
    p?.renderFrame(frame)
  }
}

/// RingRTC's 1:1 calls turn our video on only with the camera
/// (`setLocalVideoEnabled` also starts VideoCaptureController's capturer).
/// To send the screen instead, without the camera ever opening, the
/// RTCCameraVideoCapturer that VideoCaptureController makes (and keeps
/// private) has its class changed to this subclass, which adds no storage;
/// while the gate is shut its starts do nothing, and a stop without a start
/// does nothing either. Open, it's the camera as before.
final class GatedCameraCapturer: RTCCameraVideoCapturer {
  override func startCapture(
    with device: AVCaptureDevice, format: AVCaptureDevice.Format, fps: Int, completionHandler: ((Error?) -> Void)?
  ) {
    guard CameraGate.mayStart(self) else {
      completionHandler?(nil)
      return
    }
    super.startCapture(with: device, format: format, fps: fps, completionHandler: completionHandler)
  }

  override func startCapture(with device: AVCaptureDevice, format: AVCaptureDevice.Format, fps: Int) {
    startCapture(with: device, format: format, fps: fps, completionHandler: nil)
  }

  override func stopCapture(completionHandler: (() -> Void)?) {
    guard CameraGate.mayStop(self) else {
      completionHandler?()
      return
    }
    super.stopCapture(completionHandler: completionHandler)
  }

  override func stopCapture() {
    stopCapture(completionHandler: nil)
  }
}

enum CameraGate {
  private final class State {
    let lock = NSLock()
    var shut = false
    var running = false
  }

  private static let key = UnsafeMutableRawPointer.allocate(byteCount: 1, alignment: 1)

  /// VideoCaptureController's camera capturer (private: found by reflection).
  static func capturer(_ c: VideoCaptureController) -> RTCCameraVideoCapturer? {
    Mirror(reflecting: c).descendant("capturer") as? RTCCameraVideoCapturer
  }

  /// Fit the gate to `c`'s capturer, before it's ever started.
  static func install(_ c: VideoCaptureController) {
    guard let cap = capturer(c), ObjectIdentifier(type(of: cap)) == ObjectIdentifier(RTCCameraVideoCapturer.self),
      class_getInstanceSize(GatedCameraCapturer.self) == class_getInstanceSize(RTCCameraVideoCapturer.self)
    else { return DebugLog.w(RtcEngine.tag, "no camera gate (screen sharing in 1:1 calls is off)") }
    objc_setAssociatedObject(cap, key, State(), .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    object_setClass(cap, GatedCameraCapturer.self)
  }

  private static func state(_ cap: AnyObject) -> State? {
    objc_getAssociatedObject(cap, key) as? State
  }

  /// Hold `c`'s camera shut, or let it start again. False: there's no gate.
  @discardableResult
  static func shut(_ c: VideoCaptureController, _ on: Bool) -> Bool {
    guard let cap = capturer(c), let s = state(cap) else { return false }
    s.lock.lock()
    s.shut = on
    s.lock.unlock()
    return true
  }

  fileprivate static func mayStart(_ cap: AnyObject) -> Bool {
    guard let s = state(cap) else { return true }
    s.lock.lock()
    defer { s.lock.unlock() }
    if s.shut { return false }
    s.running = true
    return true
  }

  fileprivate static func mayStop(_ cap: AnyObject) -> Bool {
    guard let s = state(cap) else { return true }
    s.lock.lock()
    defer { s.lock.unlock() }
    let was = s.running
    s.running = false
    return was
  }
}
