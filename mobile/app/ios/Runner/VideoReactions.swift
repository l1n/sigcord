import CoreVideo
import Foundation
import QuartzCore
import UIKit

/// Reactions drawn into our own video, as Android's VideoReactions.kt and the
/// desktop do (a 1:1 call has no reactions of its own): an emoji floats up
/// from the bottom of the picture and fades, for 2.5 s. It's in the pixels
/// we send, so whoever we call sees it in any app, and our preview shows it
/// too (mirrored there, as Dart mirrors the preview). The emoji is Twemoji's
/// PNG, from Dart.
///
/// The drawing is the Rust core's, the desktop's own code
/// (crates/guild-video-reactions, through guild-ffi; VideoReactions.h).
/// Frames go through untouched unless a reaction is showing. While one is,
/// an NV12 or BGRA pixel buffer is drawn into, upright for the frame's
/// rotation: in place for the camera's and the demo's pattern's (new
/// buffers each frame), into a copy for the screen's (whose last picture
/// goes again while the screen is still). Any thread.
final class VideoReactions: @unchecked Sendable {
  private let o: OpaquePointer?
  private let lock = NSLock()
  private var pool: CVPixelBufferPool?
  private var poolKey: (OSType, Int, Int)?

  init() {
    o = sg_video_reactions_new()
  }

  deinit {
    sg_video_reactions_free(o)
  }

  /// The one clock reactions are added and drawn by, in milliseconds.
  static func clock() -> UInt64 {
    UInt64(CACurrentMediaTime() * 1000)
  }

  /// Float the emoji whose picture is `png` up our video. False: it isn't
  /// a picture.
  func add(_ png: Data, now: UInt64 = VideoReactions.clock()) -> Bool {
    png.withUnsafeBytes { b in
      sg_video_reactions_add(o, b.bindMemory(to: UInt8.self).baseAddress, b.count, now)
    }
  }

  func clear() {
    sg_video_reactions_clear(o)
  }

  /// Draw what's showing into `px` in place (NV12 or BGRA; others are left
  /// alone); true if anything was. `rotation`: how far clockwise it turns
  /// to be shown (an RTCVideoRotation's degrees).
  @discardableResult
  func draw(into px: CVPixelBuffer, rotation: Int, now: UInt64 = VideoReactions.clock()) -> Bool {
    // Most frames: nothing showing, so no lock.
    guard sg_video_reactions_showing(o, now) else { return false }
    let format = CVPixelBufferGetPixelFormatType(px)
    let w = UInt32(CVPixelBufferGetWidth(px))
    let h = UInt32(CVPixelBufferGetHeight(px))
    let turn = UInt32(((rotation % 360) + 360) % 360)
    guard CVPixelBufferLockBaseAddress(px, []) == kCVReturnSuccess else { return false }
    defer { CVPixelBufferUnlockBaseAddress(px, []) }
    switch format {
    case kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange, kCVPixelFormatType_420YpCbCr8BiPlanarFullRange:
      guard CVPixelBufferGetPlaneCount(px) == 2, let y = CVPixelBufferGetBaseAddressOfPlane(px, 0),
        let uv = CVPixelBufferGetBaseAddressOfPlane(px, 1)
      else { return false }
      let ys = CVPixelBufferGetBytesPerRowOfPlane(px, 0)
      let uvs = CVPixelBufferGetBytesPerRowOfPlane(px, 1)
      return sg_video_reactions_draw_nv12(
        o, now, w, h, turn, format == kCVPixelFormatType_420YpCbCr8BiPlanarFullRange,
        y.assumingMemoryBound(to: UInt8.self), ys, ys * CVPixelBufferGetHeightOfPlane(px, 0),
        uv.assumingMemoryBound(to: UInt8.self), uvs, uvs * CVPixelBufferGetHeightOfPlane(px, 1))
    case kCVPixelFormatType_32BGRA:
      guard let base = CVPixelBufferGetBaseAddress(px) else { return false }
      let stride = CVPixelBufferGetBytesPerRow(px)
      return sg_video_reactions_draw_bgra(
        o, now, w, h, turn, base.assumingMemoryBound(to: UInt8.self), stride, stride * CVPixelBufferGetHeight(px))
    default:
      return false
    }
  }

  /// A copy of `px` with what's showing drawn in; nil when nothing is (or
  /// it can't be drawn into), so `px` goes as it is.
  func drawnCopy(_ px: CVPixelBuffer, rotation: Int) -> CVPixelBuffer? {
    let now = VideoReactions.clock()
    guard sg_video_reactions_showing(o, now), let out = copy(px), draw(into: out, rotation: rotation, now: now) else {
      return nil
    }
    return out
  }

  /// `px`'s pixels in a buffer of the same format and size (from a pool).
  private func copy(_ px: CVPixelBuffer) -> CVPixelBuffer? {
    let format = CVPixelBufferGetPixelFormatType(px)
    let w = CVPixelBufferGetWidth(px)
    let h = CVPixelBufferGetHeight(px)
    lock.lock()
    if pool == nil || poolKey.map({ $0 != (format, w, h) }) ?? true {
      let attrs: [String: Any] = [
        kCVPixelBufferPixelFormatTypeKey as String: format,
        kCVPixelBufferWidthKey as String: w,
        kCVPixelBufferHeightKey as String: h,
        kCVPixelBufferIOSurfacePropertiesKey as String: [String: Any](),
      ]
      var p: CVPixelBufferPool?
      CVPixelBufferPoolCreate(nil, nil, attrs as CFDictionary, &p)
      pool = p
      poolKey = (format, w, h)
    }
    let pool = self.pool
    lock.unlock()
    var made: CVPixelBuffer?
    guard let pool = pool, CVPixelBufferPoolCreatePixelBuffer(nil, pool, &made) == kCVReturnSuccess, let out = made else {
      return nil
    }
    CVPixelBufferLockBaseAddress(px, .readOnly)
    CVPixelBufferLockBaseAddress(out, [])
    defer {
      CVPixelBufferUnlockBaseAddress(out, [])
      CVPixelBufferUnlockBaseAddress(px, .readOnly)
    }
    let planar = CVPixelBufferIsPlanar(px)
    let planes = planar ? CVPixelBufferGetPlaneCount(px) : 1
    guard planar == CVPixelBufferIsPlanar(out), !planar || CVPixelBufferGetPlaneCount(out) == planes else { return nil }
    for i in 0..<planes {
      let from = planar ? CVPixelBufferGetBaseAddressOfPlane(px, i) : CVPixelBufferGetBaseAddress(px)
      let to = planar ? CVPixelBufferGetBaseAddressOfPlane(out, i) : CVPixelBufferGetBaseAddress(out)
      let fromRow = planar ? CVPixelBufferGetBytesPerRowOfPlane(px, i) : CVPixelBufferGetBytesPerRow(px)
      let toRow = planar ? CVPixelBufferGetBytesPerRowOfPlane(out, i) : CVPixelBufferGetBytesPerRow(out)
      let rows = planar ? min(CVPixelBufferGetHeightOfPlane(px, i), CVPixelBufferGetHeightOfPlane(out, i)) : h
      guard let from = from, let to = to else { return nil }
      let n = min(fromRow, toRow)
      for r in 0..<rows { memcpy(to + r * toRow, from + r * fromRow, n) }
    }
    // Its colour space and the like, for the encoder.
    CVBufferPropagateAttachments(px, out)
    return out
  }
}

/// The drawing without a call or a camera, for VideoSelfTest: a red emoji
/// into a "quadrants" pattern (BGRA, upright) and into an NV12 frame stored
/// turned a quarter (as the camera's are with the phone upright). It must
/// land in the bottom half of each picture as shown, and nowhere else.
enum VideoReactionsSelfTest {
  static func run() -> [String: Any] {
    // Plain sRGB, 8 bits (not a wide-colour screen's own).
    let format = UIGraphicsImageRendererFormat()
    format.preferredRange = .standard
    format.scale = 1
    let png = UIGraphicsImageRenderer(size: CGSize(width: 8, height: 8), format: format).pngData { c in
      UIColor.red.setFill()
      c.fill(CGRect(x: 0, y: 0, width: 8, height: 8))
    }
    let t = VideoReactions.clock()
    var r: [String: Any] = [:]
    // Upright BGRA: red over the bottom half (blue and white), the top as it was.
    let bgra = VideoReactions()
    guard let pattern = Pattern(PatternSpec(label: "", style: "quadrants", seed: ""), out: { _ in }).draw() else {
      return ["ok": false, "why": "no pattern frame"]
    }
    let was = plane(pattern, bytes: 4)
    let added = bgra.add(png, now: t)
    let drewBgra = bgra.draw(into: pattern, rotation: 0, now: t + 500)
    let (topChanged, redBottom) = look(pattern, was: was, bytes: 4, turned: false) { p in p[2] > 200 && p[1] < 60 && p[0] < 60 }
    let bgraOk = added && drewBgra && !topChanged && redBottom
    r["bgra"] = ["ok": bgraOk, "drew": drewBgra, "top_changed": topChanged, "red_bottom": redBottom]
    // NV12 stored 320x240, shown 240x320 (turned 90° clockwise): the bottom
    // as shown is the stored frame's right side. Red's luma (video range) is 81.
    let nv12 = VideoReactions()
    var made: CVPixelBuffer?
    CVPixelBufferCreate(nil, 320, 240, kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange, nil, &made)
    guard let px = made else { return ["ok": false, "why": "no NV12 buffer"] }
    fill(px)
    let wasNv12 = plane(px, bytes: 1)
    _ = nv12.add(png, now: t)
    let drewNv12 = nv12.draw(into: px, rotation: 90, now: t + 500)
    let (leftChanged, redRight) = look(px, was: wasNv12, bytes: 1, turned: true) { p in abs(Int(p[0]) - 81) <= 2 }
    let nv12Ok = drewNv12 && !leftChanged && redRight
    r["nv12_90"] = ["ok": nv12Ok, "drew": drewNv12, "left_changed": leftChanged, "red_right": redRight]
    // Over: nothing drawn.
    let over = !nv12.draw(into: px, rotation: 90, now: t + 2600)
    r["over"] = over
    r["ok"] = bgraOk && nv12Ok && over
    return r
  }

  /// Y 100 and grey chroma.
  private static func fill(_ px: CVPixelBuffer) {
    CVPixelBufferLockBaseAddress(px, [])
    defer { CVPixelBufferUnlockBaseAddress(px, []) }
    for (i, v) in [(0, Int32(100)), (1, Int32(128))] {
      guard let base = CVPixelBufferGetBaseAddressOfPlane(px, i) else { continue }
      memset(base, v, CVPixelBufferGetBytesPerRowOfPlane(px, i) * CVPixelBufferGetHeightOfPlane(px, i))
    }
  }

  /// `px`'s first plane, `bytes` a pixel, row after row.
  private static func plane(_ px: CVPixelBuffer, bytes: Int) -> [UInt8] {
    CVPixelBufferLockBaseAddress(px, .readOnly)
    defer { CVPixelBufferUnlockBaseAddress(px, .readOnly) }
    let planar = CVPixelBufferIsPlanar(px)
    guard let base = (planar ? CVPixelBufferGetBaseAddressOfPlane(px, 0) : CVPixelBufferGetBaseAddress(px))?
      .assumingMemoryBound(to: UInt8.self)
    else { return [] }
    let row = planar ? CVPixelBufferGetBytesPerRowOfPlane(px, 0) : CVPixelBufferGetBytesPerRow(px)
    let w = CVPixelBufferGetWidth(px)
    return (0..<CVPixelBufferGetHeight(px)).flatMap { y in Array(UnsafeBufferPointer(start: base + y * row, count: w * bytes)) }
  }

  /// Whether any pixel changed from `was` in the first half of `px` (the
  /// top, or `turned`: the left), and whether `red` holds for any in the
  /// second.
  private static func look(_ px: CVPixelBuffer, was: [UInt8], bytes: Int, turned: Bool, red: ([UInt8]) -> Bool) -> (Bool, Bool) {
    let now = plane(px, bytes: bytes)
    let w = CVPixelBufferGetWidth(px)
    let h = CVPixelBufferGetHeight(px)
    guard now.count == was.count, now.count == w * h * bytes else { return (true, false) }
    var found = (false, false)
    for y in 0..<h {
      for x in 0..<w {
        let i = (y * w + x) * bytes
        let p = Array(now[i..<i + bytes])
        if turned ? x < w / 2 : y < h / 2 {
          if p != Array(was[i..<i + bytes]) { found.0 = true }
        } else if red(p) {
          found.1 = true
        }
      }
    }
    return found
  }
}
