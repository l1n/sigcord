import AVFoundation
import Accelerate
import CoreVideo
import Flutter
import Foundation
import UIKit
import WebRTC

/// Video in calls on iPhone, as Android's Video.kt: Flutter textures
/// (`videoTexture`), each showing one source:
///  - "local": what we send (the camera, through RtcEngine's `CameraTee`, or
///    the demo's test pattern, "You");
///  - "peer": the 1:1 call's other side (RtcEngine adds that hub to RingRTC's
///    remote track);
///  - "demux:<n>": a device in the group call (likewise, per remote track);
///  - "pattern:<name>": a test pattern drawn here (the demo's people).
///
/// A hub per source fans its frames out to every texture showing it. Frames
/// become upright BGRA pixel buffers (rotation applied, never mirrored: Dart
/// mirrors our front camera itself). A texture sends `video_size` {texture,
/// width, height} on its first frame and when the size changes. A test
/// pattern runs only while a texture shows it.
///
/// `reactions` are drawn into what we send (VideoReactions.swift): the
/// camera's frames (CameraTee), the screen's (ScreenFeed) and the demo's
/// pattern standing in for our camera ("local").
///
/// Main thread only (as Flutter's channels), but for the hubs' and
/// textures' frame paths, which run on WebRTC's (or a pattern's) thread.
final class CallVideo {
  private let registry: FlutterTextureRegistry
  private let emit: ([String: Any]) -> Void
  private var hubs: [String: VideoHub] = [:]
  private var textures: [Int64: VideoTexture] = [:]
  /// Reactions floating up the video we send (a 1:1 call's).
  let reactions = VideoReactions()

  /// The demo's stand-in for our camera or screen ("camera" | "screen"), if on.
  private(set) var fake: String?
  /// Which camera we want: the front one first.
  var front = true

  init(registry: FlutterTextureRegistry, emit: @escaping ([String: Any]) -> Void) {
    self.registry = registry
    self.emit = emit
  }

  func hub(_ source: String) -> VideoHub {
    if let h = hubs[source] { return h }
    let h = VideoHub(source, reactions: source == "local" ? reactions : nil)
    hubs[source] = h
    return h
  }

  /// A new texture showing `source` (`pattern`: draw it here).
  func texture(source: String, pattern: [String: Any]?) -> Int64 {
    let h = hub(source)
    if let p = pattern {
      h.setPattern(
        PatternSpec(
          label: p["label"] as? String ?? "", style: p["style"] as? String ?? "camera", seed: p["seed"] as? String ?? source))
    }
    let t = VideoTexture()
    let id = registry.register(t)
    t.id = id
    t.ready = { [weak self] in
      DispatchQueue.main.async { self?.frameReady(id) }
    }
    textures[id] = t
    h.add(t)
    return id
  }

  func release(_ id: Int64) {
    guard let t = textures.removeValue(forKey: id) else { return }
    for h in hubs.values { h.remove(t) }
    registry.unregisterTexture(id)
  }

  /// The demo's test pattern in place of our camera ("camera") or screen
  /// ("screen"), or off (nil). Never a camera.
  func setFake(_ style: String?) {
    fake = style
    let h = hub("local")
    h.setPattern(style.map { PatternSpec(label: "You", style: $0, seed: "you") })
    if style == nil { h.clear() }
  }

  private func frameReady(_ id: Int64) {
    guard let t = textures[id] else { return }
    registry.textureFrameAvailable(id)
    if let s = t.takeNewSize() {
      emit(["type": "video_size", "texture": id, "width": s.0, "height": s.1])
    }
  }

  /// Ask for the camera, only now (when Dart turns video on).
  static func cameraPermission(_ done: @escaping (Bool) -> Void) {
    switch AVCaptureDevice.authorizationStatus(for: .video) {
    case .authorized: done(true)
    case .notDetermined:
      AVCaptureDevice.requestAccess(for: .video) { ok in DispatchQueue.main.async { done(ok) } }
    default: done(false)
    }
  }
}

/// One texture: the newest upright BGRA picture of its source.
final class VideoTexture: NSObject, FlutterTexture {
  var id: Int64 = 0
  /// A new frame came (any thread); CallVideo tells Flutter on main.
  var ready: (() -> Void)?
  private let lock = NSLock()
  private var buffer: CVPixelBuffer?
  private var size = (0, 0)
  private var sizeChanged = false
  private var pending = false

  func copyPixelBuffer() -> Unmanaged<CVPixelBuffer>? {
    lock.lock()
    defer { lock.unlock() }
    pending = false
    return buffer.map { Unmanaged.passRetained($0) }
  }

  func push(_ b: CVPixelBuffer) {
    let s = (CVPixelBufferGetWidth(b), CVPixelBufferGetHeight(b))
    lock.lock()
    buffer = b
    if s != size {
      size = s
      sizeChanged = true
    }
    // One wake-up at a time: Flutter takes the newest buffer anyway.
    let wake = !pending || sizeChanged
    pending = true
    lock.unlock()
    if wake { ready?() }
  }

  /// The picture's size if it changed since last asked (main).
  func takeNewSize() -> (Int, Int)? {
    lock.lock()
    defer { lock.unlock() }
    // Flutter may not ask for the frame (e.g. while hidden): let the next
    // one wake it again.
    pending = false
    guard sizeChanged else { return nil }
    sizeChanged = false
    return size
  }
}

/// A source's frames, to every texture showing it. A renderer for RingRTC's
/// tracks (WebRTC's threads); converts only while something shows it.
final class VideoHub: NSObject, RTCVideoRenderer {
  let source: String
  private let lock = NSLock()
  private var views: [VideoTexture] = []
  private var last: CVPixelBuffer?
  private let converter = FrameConverter()
  /// Drawn into a pattern's frames ("local": the demo's stand-in for our
  /// camera, whose reactions nothing else draws).
  private let reactions: VideoReactions?
  // Main thread:
  private var spec: PatternSpec?
  private var pattern: Pattern?

  init(_ source: String, reactions: VideoReactions? = nil) {
    self.source = source
    self.reactions = reactions
  }

  func add(_ t: VideoTexture) {
    lock.lock()
    views.append(t)
    let l = last
    lock.unlock()
    if let l = l { t.push(l) }
    updatePattern()
  }

  func remove(_ t: VideoTexture) {
    lock.lock()
    views.removeAll { $0 === t }
    lock.unlock()
    updatePattern()
  }

  private var shown: Bool {
    lock.lock()
    defer { lock.unlock() }
    return !views.isEmpty
  }

  /// Draw `s` here (nil: stop drawing). Main.
  func setPattern(_ s: PatternSpec?) {
    if s == spec { return }
    pattern?.stop()
    pattern = nil
    spec = s
    updatePattern()
  }

  /// A pattern runs only while shown.
  private func updatePattern() {
    if let s = spec, shown {
      if pattern == nil {
        let p = Pattern(s) { [weak self] b in
          self?.reactions?.draw(into: b, rotation: 0)
          self?.deliver(b)
        }
        pattern = p
        p.start()
      }
    } else if let p = pattern {
      p.stop()
      pattern = nil
    }
  }

  /// Forget the last picture (its track or pattern went), and for our own
  /// video, its reactions.
  func clear() {
    lock.lock()
    last = nil
    lock.unlock()
    reactions?.clear()
  }

  func deliver(_ b: CVPixelBuffer) {
    lock.lock()
    last = b
    let vs = views
    lock.unlock()
    for v in vs { v.push(b) }
  }

  func setSize(_ size: CGSize) {}

  func renderFrame(_ frame: RTCVideoFrame?) {
    guard let f = frame, shown, let b = converter.upright(f) else { return }
    deliver(b)
  }
}

/// WebRTC's frames (I420, NV12 or BGRA, at any rotation) as upright BGRA.
final class FrameConverter {
  private let lock = NSLock()
  private var pool: CVPixelBufferPool?
  private var poolSize = (0, 0)
  private var scratch: UnsafeMutableRawPointer?
  private var scratchBytes = 0
  private var info = vImage_YpCbCrToARGB()

  init() {
    // WebRTC's I420 is BT.601, video range.
    var range = vImage_YpCbCrPixelRange(
      Yp_bias: 16, CbCr_bias: 128, YpRangeMax: 235, CbCrRangeMax: 240, YpMax: 235, YpMin: 16, CbCrMax: 240, CbCrMin: 16)
    vImageConvert_YpCbCrToARGB_GenerateConversion(
      kvImage_YpCbCrToARGBMatrix_ITU_R_601_4, &range, &info, kvImage420Yp8_Cb8_Cr8, kvImageARGB8888, vImage_Flags(kvImageNoFlags))
  }

  deinit { scratch?.deallocate() }

  func upright(_ frame: RTCVideoFrame) -> CVPixelBuffer? {
    lock.lock()
    defer { lock.unlock() }
    let rot = frame.rotation
    if let cv = frame.buffer as? RTCCVPixelBuffer, rot == ._0, !cv.requiresCropping(),
      CVPixelBufferGetPixelFormatType(cv.pixelBuffer) == kCVPixelFormatType_32BGRA
    {
      return cv.pixelBuffer
    }
    let yuv = frame.buffer.toI420()
    // vImage's 4:2:0 wants even sizes (video's always are).
    let w = Int(yuv.width) & ~1
    let h = Int(yuv.height) & ~1
    guard w > 0, h > 0 else { return nil }
    let turned = rot == ._90 || rot == ._270
    let ow = turned ? h : w
    let oh = turned ? w : h
    guard let out = buffer(ow, oh) else { return nil }
    CVPixelBufferLockBaseAddress(out, [])
    defer { CVPixelBufferUnlockBaseAddress(out, []) }
    var dst = vImage_Buffer(
      data: CVPixelBufferGetBaseAddress(out), height: vImagePixelCount(oh), width: vImagePixelCount(ow),
      rowBytes: CVPixelBufferGetBytesPerRow(out))
    var y = vImage_Buffer(
      data: UnsafeMutableRawPointer(mutating: yuv.dataY), height: vImagePixelCount(h), width: vImagePixelCount(w),
      rowBytes: Int(yuv.strideY))
    var u = vImage_Buffer(
      data: UnsafeMutableRawPointer(mutating: yuv.dataU), height: vImagePixelCount(h / 2), width: vImagePixelCount(w / 2),
      rowBytes: Int(yuv.strideU))
    var v = vImage_Buffer(
      data: UnsafeMutableRawPointer(mutating: yuv.dataV), height: vImagePixelCount(h / 2), width: vImagePixelCount(w / 2),
      rowBytes: Int(yuv.strideV))
    // ARGB → B, G, R, A in memory.
    let bgra: [UInt8] = [3, 2, 1, 0]
    let none = vImage_Flags(kvImageNoFlags)
    if rot == ._0 {
      return vImageConvert_420Yp8_Cb8_Cr8ToARGB8888(&y, &u, &v, &dst, &info, bgra, 255, none) == kvImageNoError ? out : nil
    }
    let bytes = w * h * 4
    if scratchBytes < bytes {
      scratch?.deallocate()
      scratch = UnsafeMutableRawPointer.allocate(byteCount: bytes, alignment: 64)
      scratchBytes = bytes
    }
    var mid = vImage_Buffer(data: scratch, height: vImagePixelCount(h), width: vImagePixelCount(w), rowBytes: w * 4)
    guard vImageConvert_420Yp8_Cb8_Cr8ToARGB8888(&y, &u, &v, &mid, &info, bgra, 255, none) == kvImageNoError else { return nil }
    // The rotation is how far clockwise the picture must turn to stand up.
    let turn: Int
    switch rot {
    case ._90: turn = kRotate90DegreesClockwise
    case ._180: turn = kRotate180DegreesClockwise
    default: turn = kRotate270DegreesClockwise
    }
    let black: [UInt8] = [255, 0, 0, 0]
    return vImageRotate90_ARGB8888(&mid, &dst, UInt8(turn), black, none) == kvImageNoError ? out : nil
  }

  private func buffer(_ w: Int, _ h: Int) -> CVPixelBuffer? {
    if pool == nil || poolSize != (w, h) {
      pool = PixelBuffers.pool(w, h)
      poolSize = (w, h)
    }
    return pool.flatMap(PixelBuffers.take)
  }
}

enum PixelBuffers {
  /// BGRA, IOSurface-backed (as Flutter's textures want).
  static func pool(_ w: Int, _ h: Int) -> CVPixelBufferPool? {
    let attrs: [String: Any] = [
      kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA,
      kCVPixelBufferWidthKey as String: w,
      kCVPixelBufferHeightKey as String: h,
      kCVPixelBufferIOSurfacePropertiesKey as String: [String: Any](),
      kCVPixelBufferMetalCompatibilityKey as String: true,
      kCVPixelBufferCGBitmapContextCompatibilityKey as String: true,
    ]
    var p: CVPixelBufferPool?
    CVPixelBufferPoolCreate(nil, nil, attrs as CFDictionary, &p)
    return p
  }

  static func take(_ pool: CVPixelBufferPool) -> CVPixelBuffer? {
    var b: CVPixelBuffer?
    CVPixelBufferPoolCreatePixelBuffer(nil, pool, &b)
    return b
  }
}

struct PatternSpec: Equatable {
  let label: String
  /// "camera" (640x480, 15 fps), "screen" (1280x720, 5 fps) or "quadrants"
  /// (320x240: red, green, blue, white; for checks).
  let style: String
  let seed: String
}

/// A test pattern, drawn with CoreGraphics straight into BGRA buffers on its
/// own queue (as Android's Pattern, in the same colours).
final class Pattern {
  let spec: PatternSpec
  let width: Int
  let height: Int
  private let fps: Int
  private let out: (CVPixelBuffer) -> Void
  private let queue = DispatchQueue(label: "sg-pattern")
  private var timer: DispatchSourceTimer?
  private var running = false
  private let t0 = DispatchTime.now()
  private lazy var pool = PixelBuffers.pool(width, height)
  private let hue: CGFloat

  init(_ spec: PatternSpec, out: @escaping (CVPixelBuffer) -> Void) {
    self.spec = spec
    self.out = out
    switch spec.style {
    case "screen": (width, height, fps) = (1280, 720, 5)
    case "quadrants": (width, height, fps) = (320, 240, 15)
    default: (width, height, fps) = (640, 480, 15)
    }
    hue = CGFloat(abs(Int(Pattern.javaHash(spec.seed))) % 360)
  }

  func start() {
    queue.sync {
      if running { return }
      running = true
      let t = DispatchSource.makeTimerSource(queue: queue)
      t.schedule(deadline: .now(), repeating: .milliseconds(1000 / fps), leeway: .milliseconds(5))
      t.setEventHandler { [weak self] in self?.frame() }
      t.resume()
      timer = t
    }
  }

  /// Stops; no frame comes after this returns.
  func stop() {
    queue.sync {
      running = false
      timer?.cancel()
      timer = nil
    }
  }

  private func frame() {
    guard running, let b = draw() else { return }
    if running { out(b) }
  }

  /// One frame, now.
  func draw() -> CVPixelBuffer? {
    guard let pool = pool, let b = PixelBuffers.take(pool) else { return nil }
    let ms = Int((DispatchTime.now().uptimeNanoseconds - t0.uptimeNanoseconds) / 1_000_000)
    CVPixelBufferLockBaseAddress(b, [])
    if let c = CGContext(
      data: CVPixelBufferGetBaseAddress(b), width: width, height: height, bitsPerComponent: 8,
      bytesPerRow: CVPixelBufferGetBytesPerRow(b), space: CGColorSpaceCreateDeviceRGB(),
      bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue)
    {
      // UIKit's coordinates (top left), for its text drawing.
      c.translateBy(x: 0, y: CGFloat(height))
      c.scaleBy(x: 1, y: -1)
      UIGraphicsPushContext(c)
      switch spec.style {
      case "screen": screen(c, ms)
      case "quadrants": quadrants(c)
      default: camera(c, ms)
      }
      UIGraphicsPopContext()
    }
    CVPixelBufferUnlockBaseAddress(b, [])
    return b
  }

  private func hsv(_ h: CGFloat, _ s: CGFloat, _ v: CGFloat, _ a: CGFloat = 1) -> UIColor {
    UIColor(hue: (h + 360).truncatingRemainder(dividingBy: 360) / 360, saturation: s, brightness: v, alpha: a)
  }

  private static func rgb(_ r: Int, _ g: Int, _ b: Int, _ a: Int = 255) -> UIColor {
    UIColor(red: CGFloat(r) / 255, green: CGFloat(g) / 255, blue: CGFloat(b) / 255, alpha: CGFloat(a) / 255)
  }

  private func fill(_ c: CGContext, _ r: CGRect, _ color: UIColor, radius: CGFloat = 0) {
    c.setFillColor(color.cgColor)
    if radius > 0 {
      c.addPath(UIBezierPath(roundedRect: r, cornerRadius: radius).cgPath)
      c.fillPath()
    } else {
      c.fill(r)
    }
  }

  private func text(_ s: String, _ font: UIFont, _ color: UIColor, x: CGFloat, baseline: CGFloat, centered: Bool = false) {
    let a: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: color]
    let str = s as NSString
    let left = centered ? x - str.size(withAttributes: a).width / 2 : x
    str.draw(at: CGPoint(x: left, y: baseline - font.ascender), withAttributes: a)
  }

  private func quadrants(_ c: CGContext) {
    let w2 = CGFloat(width) / 2
    let h2 = CGFloat(height) / 2
    fill(c, CGRect(x: 0, y: 0, width: w2, height: h2), .red)
    fill(c, CGRect(x: w2, y: 0, width: w2, height: h2), .green)
    fill(c, CGRect(x: 0, y: h2, width: w2, height: h2), .blue)
    fill(c, CGRect(x: w2, y: h2, width: w2, height: h2), .white)
  }

  private func camera(_ c: CGContext, _ ms: Int) {
    let w = CGFloat(width)
    let h = CGFloat(height)
    let space = CGColorSpaceCreateDeviceRGB()
    if let g = CGGradient(
      colorsSpace: space, colors: [hsv(hue, 0.55, 0.55).cgColor, hsv(hue + 40, 0.65, 0.22).cgColor] as CFArray, locations: nil)
    {
      c.drawLinearGradient(g, start: .zero, end: CGPoint(x: w, y: h), options: [])
    }
    // A light drifting across, so it's plainly moving.
    let x = CGFloat((ms / 16) % (width + 200) - 100)
    if let g = CGGradient(
      colorsSpace: space, colors: [UIColor(white: 1, alpha: 110 / 255).cgColor, UIColor(white: 1, alpha: 0).cgColor] as CFArray,
      locations: nil)
    {
      let at = CGPoint(x: x, y: h * 0.45)
      c.drawRadialGradient(g, startCenter: at, startRadius: 0, endCenter: at, endRadius: h * 0.45, options: [])
    }
    // Head and shoulders, as a camera would frame someone.
    let shade = UIColor(white: 0, alpha: 70 / 255)
    c.setFillColor(shade.cgColor)
    c.fillEllipse(in: CGRect(x: w / 2 - h * 0.17, y: h * 0.42 - h * 0.17, width: h * 0.34, height: h * 0.34))
    fill(c, CGRect(x: w / 2 - h * 0.3, y: h * 0.64, width: h * 0.6, height: h * 0.46), shade, radius: h * 0.2)
    text(
      spec.label.isEmpty ? "Camera" : spec.label, .boldSystemFont(ofSize: h * 0.12), .white, x: w / 2, baseline: h * 0.47,
      centered: true)
    // Colour bars along the bottom, and what this is.
    let bars: [UIColor] = [.white, .yellow, .cyan, .green, .magenta, .red, .blue]
    let bw = w / CGFloat(bars.count)
    for (i, col) in bars.enumerated() {
      fill(c, CGRect(x: CGFloat(i) * bw, y: h - h * 0.035, width: bw, height: h * 0.035), col)
    }
    let s = ms / 1000
    text(
      String(format: "TEST PATTERN  %02d:%02d", s / 60, s % 60), .monospacedSystemFont(ofSize: h * 0.045, weight: .regular),
      UIColor(white: 1, alpha: 200 / 255), x: h * 0.04, baseline: h - h * 0.06)
  }

  private func screen(_ c: CGContext, _ ms: Int) {
    let w = CGFloat(width)
    let h = CGFloat(height)
    fill(c, CGRect(x: 0, y: 0, width: w, height: h), Pattern.rgb(30, 31, 35))
    // A window: title bar, its title, three dots.
    let win = CGRect(x: w * 0.05, y: h * 0.07, width: w * 0.9, height: h * 0.86)
    fill(c, win, Pattern.rgb(43, 45, 49), radius: 14)
    fill(c, CGRect(x: win.minX, y: win.minY, width: win.width, height: 44), Pattern.rgb(56, 58, 64), radius: 14)
    fill(c, CGRect(x: win.minX, y: win.minY + 30, width: win.width, height: 14), Pattern.rgb(56, 58, 64))
    for (i, col) in [Pattern.rgb(237, 106, 94), Pattern.rgb(245, 191, 79), Pattern.rgb(98, 197, 84)].enumerated() {
      c.setFillColor(col.cgColor)
      c.fillEllipse(in: CGRect(x: win.minX + 24 + CGFloat(i) * 22 - 7, y: win.minY + 22 - 7, width: 14, height: 14))
    }
    text(
      spec.label.isEmpty ? "Screen" : spec.label, .boldSystemFont(ofSize: 20), Pattern.rgb(219, 222, 225), x: w / 2,
      baseline: win.minY + 29, centered: true)
    // A heading, rows of "text", and a bar chart.
    text("Quarterly plan", .boldSystemFont(ofSize: 40), .white, x: win.minX + 40, baseline: win.minY + 110)
    var rnd = UInt64(bitPattern: Int64(Pattern.javaHash(spec.seed))) | 1
    func next(_ n: Int) -> Int {
      rnd = rnd &* 6_364_136_223_846_793_005 &+ 1_442_695_040_888_963_407
      return Int((rnd >> 33) % UInt64(n))
    }
    for i in 0..<9 {
      let y = win.minY + 150 + CGFloat(i) * 34
      fill(c, CGRect(x: win.minX + 40, y: y, width: 180 + CGFloat(next(300)), height: 14), Pattern.rgb(148, 155, 164), radius: 7)
    }
    let chart = CGRect(x: win.minX + win.width * 0.6, y: win.minY + 140, width: win.width * 0.4 - 40, height: win.height - 190)
    let accent = [
      Pattern.rgb(88, 101, 242), Pattern.rgb(35, 165, 89), Pattern.rgb(240, 178, 50), Pattern.rgb(242, 63, 67),
      Pattern.rgb(235, 69, 158),
    ]
    let gap = chart.width / CGFloat(accent.count * 2)
    for (i, col) in accent.enumerated() {
      let v = 0.3 + 0.6 * CGFloat((next(100) + i * 13) % 100) / 100
      let left = chart.minX + gap / 2 + CGFloat(i) * 2 * gap
      fill(c, CGRect(x: left, y: chart.maxY - chart.height * v, width: gap * 1.4, height: chart.height * v), col, radius: 6)
    }
    // A pointer that moves, and what this is.
    let px = win.minX + 60 + CGFloat((ms / 10) % (Int(win.width) - 120))
    let py = h * 0.6
    c.setFillColor(UIColor.white.cgColor)
    c.move(to: CGPoint(x: px, y: py))
    c.addLine(to: CGPoint(x: px, y: py + 30))
    c.addLine(to: CGPoint(x: px + 8, y: py + 23))
    c.addLine(to: CGPoint(x: px + 20, y: py + 22))
    c.closePath()
    c.fillPath()
    text(
      "TEST PATTERN", .monospacedSystemFont(ofSize: 18, weight: .regular), UIColor(white: 1, alpha: 170 / 255),
      x: win.minX + 40, baseline: win.maxY - 20)
  }

  /// Java's String.hashCode, so a person gets the same colour as on Android.
  static func javaHash(_ s: String) -> Int32 {
    var h: Int32 = 0
    for u in s.utf16 { h = h &* 31 &+ Int32(u) }
    return h
  }
}

/// Our camera's frames, to the call (RingRTC's video source, which the
/// capturer fed directly) and to our preview ("local"), with our reactions
/// drawn in first, so both have them.
final class CameraTee: NSObject, RTCVideoCapturerDelegate {
  weak var source: RTCVideoCapturerDelegate?
  let preview: VideoHub
  let reactions: VideoReactions?

  init(source: RTCVideoCapturerDelegate?, preview: VideoHub, reactions: VideoReactions?) {
    self.source = source
    self.preview = preview
    self.reactions = reactions
  }

  func capturer(_ capturer: RTCVideoCapturer, didCapture frame: RTCVideoFrame) {
    // In place: the camera's buffer is new each frame, and only ours.
    if let r = reactions, let cv = frame.buffer as? RTCCVPixelBuffer {
      r.draw(into: cv.pixelBuffer, rotation: frame.rotation.rawValue)
    }
    source?.capturer(capturer, didCapture: frame)
    preview.renderFrame(frame)
  }
}

/// The frame path without a call or a camera (the loopback's signaling mode
/// carries no media): a "quadrants" pattern (red, green over blue, white) as
/// WebRTC frames (I420; BGRA as is; BGRA to be turned 90°) through a hub to
/// a texture, whose picture must be upright, the right size, and the right
/// colour in each quarter. And our reactions' drawing (`reactions`; see
/// VideoReactionsSelfTest).
enum VideoSelfTest {
  static func run() -> [String: Any] {
    let p = Pattern(PatternSpec(label: "", style: "quadrants", seed: ""), out: { _ in })
    guard let px = p.draw() else { return ["ok": false, "why": "no pattern frame"] }
    let bgra = RTCVideoFrame(buffer: RTCCVPixelBuffer(pixelBuffer: px), rotation: ._0, timeStampNs: 0)
    let upright = ["red", "green", "blue", "white"]
    let cases: [(String, RTCVideoFrame, Int, Int, [String])] = [
      ("i420", bgra.newI420(), 320, 240, upright),
      ("bgra", bgra, 320, 240, upright),
      // Turned 90° clockwise: blue comes up to the top left.
      (
        "i420_90", RTCVideoFrame(buffer: bgra.newI420().buffer, rotation: ._90, timeStampNs: 0), 240, 320,
        ["blue", "red", "white", "green"]
      ),
      (
        "bgra_270", RTCVideoFrame(buffer: RTCCVPixelBuffer(pixelBuffer: px), rotation: ._270, timeStampNs: 0), 240, 320,
        ["green", "white", "red", "blue"]
      ),
    ]
    var r: [String: Any] = [:]
    var ok = true
    for (name, frame, w, h, want) in cases {
      let hub = VideoHub("selftest")
      let t = VideoTexture()
      hub.add(t)
      hub.renderFrame(frame)
      guard let b = t.copyPixelBuffer()?.takeRetainedValue() else {
        ok = false
        r[name] = ["ok": false, "why": "no frame"]
        continue
      }
      let size = (CVPixelBufferGetWidth(b), CVPixelBufferGetHeight(b))
      let got = quarters(b)
      let pass = size == (w, h) && got == want
      ok = ok && pass
      r[name] = ["ok": pass, "size": "\(size.0)x\(size.1)", "quarters": got]
    }
    let reactions = VideoReactionsSelfTest.run()
    r["reactions"] = reactions
    r["ok"] = ok && reactions["ok"] as? Bool == true
    return r
  }

  /// The colour in the middle of each quarter: top left, top right, bottom
  /// left, bottom right.
  static func quarters(_ b: CVPixelBuffer) -> [String] {
    CVPixelBufferLockBaseAddress(b, .readOnly)
    defer { CVPixelBufferUnlockBaseAddress(b, .readOnly) }
    guard let base = CVPixelBufferGetBaseAddress(b)?.assumingMemoryBound(to: UInt8.self) else { return [] }
    let w = CVPixelBufferGetWidth(b)
    let h = CVPixelBufferGetHeight(b)
    let row = CVPixelBufferGetBytesPerRow(b)
    return [(w / 4, h / 4), (3 * w / 4, h / 4), (w / 4, 3 * h / 4), (3 * w / 4, 3 * h / 4)].map { x, y in
      let p = base + y * row + x * 4
      let (bl, g, r) = (Int(p[0]), Int(p[1]), Int(p[2]))
      func hi(_ v: Int) -> Bool { v > 200 }
      func lo(_ v: Int) -> Bool { v < 60 }
      if hi(r) && hi(g) && hi(bl) { return "white" }
      if hi(r) && lo(g) && lo(bl) { return "red" }
      if lo(r) && hi(g) && lo(bl) { return "green" }
      if lo(r) && lo(g) && hi(bl) { return "blue" }
      return "\(r),\(g),\(bl)"
    }
  }
}
