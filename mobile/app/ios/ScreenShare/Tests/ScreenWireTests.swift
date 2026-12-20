import CoreVideo
import Foundation
import XCTest

@testable import ScreenWire

/// ScreenWire on the Mac: sizes, turns, headers, the packer's scaling, and
/// frames over a real Unix socket from the extension's side to the app's.
/// The pictures are made here (quadrants of known colours); nothing records
/// a screen or opens a camera.
final class ScreenWireTests: XCTestCase {
  // MARK: sizes and turns

  func testFitKeepsShapeWithin1920x1080() {
    // iPhone 15 Pro, portrait: the long side to 1920.
    XCTAssertTrue(ScreenWire.fit(width: 1179, height: 2556) == (886, 1920))
    XCTAssertTrue(ScreenWire.fit(width: 2556, height: 1179) == (1920, 886))
    // Already small enough: unchanged.
    XCTAssertTrue(ScreenWire.fit(width: 750, height: 1334) == (750, 1334))
    XCTAssertTrue(ScreenWire.fit(width: 1920, height: 1080) == (1920, 1080))
    // 4K, and an iPad (4:3): the short side's limit can be the one that binds.
    XCTAssertTrue(ScreenWire.fit(width: 3840, height: 2160) == (1920, 1080))
    XCTAssertTrue(ScreenWire.fit(width: 2048, height: 2732) == (1080, 1440))
    // Odd sizes come out even; nothing comes out empty.
    XCTAssertTrue(ScreenWire.fit(width: 1001, height: 501) == (1000, 500))
    XCTAssertTrue(ScreenWire.fit(width: 1, height: 1) == (2, 2))
    XCTAssertTrue(ScreenWire.fit(width: 0, height: 10) == (0, 0))
    for (w, h) in [(1179, 2556), (2732, 2048), (1290, 2796), (640, 1136)] {
      let (ow, oh) = ScreenWire.fit(width: w, height: h)
      XCTAssertLessThanOrEqual(max(ow, oh), 1920)
      XCTAssertLessThanOrEqual(min(ow, oh), 1080)
      XCTAssertEqual(Double(ow) / Double(oh), Double(w) / Double(h), accuracy: 0.01)
    }
  }

  func testRotationFromReplayKitsOrientation() {
    // CGImagePropertyOrientation: up 1, down 3, right 6, left 8.
    XCTAssertEqual(ScreenWire.rotation(orientation: 1), 0)
    XCTAssertEqual(ScreenWire.rotation(orientation: 3), 180)
    XCTAssertEqual(ScreenWire.rotation(orientation: 6), 90)
    XCTAssertEqual(ScreenWire.rotation(orientation: 8), 270)
    XCTAssertEqual(ScreenWire.rotation(orientation: nil), 0)
    XCTAssertEqual(ScreenWire.rotation(orientation: 99), 0)
  }

  // MARK: headers

  func testHeaderRoundTripsAndRefusesWhatIsntOurs() throws {
    let h = ScreenWire.Header(format: .nv12Full, width: 886, height: 1920, rotation: 90, timeNs: 123_456_789)
    var raw = [UInt8](repeating: 0, count: ScreenWire.Header.size)
    raw.withUnsafeMutableBytes { h.write(to: $0.baseAddress!) }
    XCTAssertEqual(Array(raw[0..<4]), Array("SGSF".utf8))
    XCTAssertEqual(try raw.withUnsafeBytes { try ScreenWire.Header.read($0.baseAddress!) }, h)
    XCTAssertEqual(h.bytes, 886 * 1920 * 3 / 2)

    func broken(_ change: (inout [UInt8]) -> Void) -> Bool {
      var b = raw
      change(&b)
      return (try? b.withUnsafeBytes { try ScreenWire.Header.read($0.baseAddress!) }) == nil
    }
    func put32(_ b: inout [UInt8], _ at: Int, _ v: UInt32) {
      for i in 0..<4 { b[at + i] = UInt8((v >> (8 * UInt32(i))) & 0xFF) }
    }
    XCTAssertTrue(broken { $0[0] = 0 }, "magic")
    XCTAssertTrue(broken { $0[4] = 9 }, "version")
    XCTAssertTrue(broken { $0[6] = 7 }, "format")
    XCTAssertTrue(broken { put32(&$0, 8, 887) }, "odd width")
    XCTAssertTrue(broken { put32(&$0, 8, 4096) }, "too wide")
    XCTAssertTrue(broken { put32(&$0, 8, 1920); put32(&$0, 12, 1920) }, "too many pixels")
    XCTAssertTrue(broken { $0[16] = 45 }, "rotation")
    XCTAssertTrue(broken { put32(&$0, 20, 10) }, "length")
  }

  // MARK: the packer

  /// An NV12 (full range) picture in quadrants: top left, top right,
  /// bottom left, bottom right, each (Y, Cb, Cr).
  static let quads: [(UInt8, UInt8, UInt8)] = [(76, 85, 255), (150, 44, 21), (29, 255, 107), (255, 128, 128)]

  static func nv12(_ w: Int, _ h: Int) -> CVPixelBuffer {
    var px: CVPixelBuffer?
    CVPixelBufferCreate(nil, w, h, kCVPixelFormatType_420YpCbCr8BiPlanarFullRange, nil, &px)
    let b = px!
    CVPixelBufferLockBaseAddress(b, [])
    let y = CVPixelBufferGetBaseAddressOfPlane(b, 0)!.assumingMemoryBound(to: UInt8.self)
    let c = CVPixelBufferGetBaseAddressOfPlane(b, 1)!.assumingMemoryBound(to: UInt8.self)
    let yRow = CVPixelBufferGetBytesPerRowOfPlane(b, 0)
    let cRow = CVPixelBufferGetBytesPerRowOfPlane(b, 1)
    func quad(_ x: Int, _ yy: Int, _ w: Int, _ h: Int) -> (UInt8, UInt8, UInt8) {
      quads[(yy < h / 2 ? 0 : 2) + (x < w / 2 ? 0 : 1)]
    }
    for r in 0..<h { for x in 0..<w { y[r * yRow + x] = quad(x, r, w, h).0 } }
    for r in 0..<h / 2 {
      for x in 0..<w / 2 {
        let q = quad(x, r, w / 2, h / 2)
        c[r * cRow + 2 * x] = q.1
        c[r * cRow + 2 * x + 1] = q.2
      }
    }
    CVPixelBufferUnlockBaseAddress(b, [])
    return b
  }

  /// The quadrants' middles in a packed NV12 picture: [(Y, Cb, Cr)].
  static func sample(_ p: UnsafeRawPointer, _ w: Int, _ h: Int) -> [(UInt8, UInt8, UInt8)] {
    let b = p.assumingMemoryBound(to: UInt8.self)
    return [(w / 4, h / 4), (3 * w / 4, h / 4), (w / 4, 3 * h / 4), (3 * w / 4, 3 * h / 4)].map { x, y in
      let c = b + w * h + (y / 2) * w + (x / 2) * 2
      return (b[y * w + x], c[0], c[1])
    }
  }

  static func same(_ a: [(UInt8, UInt8, UInt8)], _ b: [(UInt8, UInt8, UInt8)], within: Int = 2) -> Bool {
    zip(a, b).allSatisfy { abs(Int($0.0) - Int($1.0)) <= within && abs(Int($0.1) - Int($1.1)) <= within && abs(Int($0.2) - Int($1.2)) <= within }
  }

  func testPackerScalesAScreenDownToFit() throws {
    // A portrait 4K-ish screen: scaled to 1080 wide, the colours kept.
    let packer = ScreenPacker()
    let msg = try XCTUnwrap(packer.pack(Self.nv12(1440, 2560), rotation: 270, timeNs: 5))
    let h = try ScreenWire.Header.read(msg.baseAddress!)
    XCTAssertTrue((h.width, h.height, h.rotation, h.format) == (1080, 1920, 270, .nv12Full))
    XCTAssertEqual(msg.count, ScreenWire.Header.size + 1080 * 1920 * 3 / 2)
    XCTAssertTrue(Self.same(Self.sample(msg.baseAddress! + ScreenWire.Header.size, 1080, 1920), Self.quads))
  }

  func testPackerCopiesWhatFitsAndCropsAnOddPixel() throws {
    let packer = ScreenPacker()
    let msg = try XCTUnwrap(packer.pack(Self.nv12(640, 480), rotation: 0, timeNs: 0))
    let h = try ScreenWire.Header.read(msg.baseAddress!)
    XCTAssertTrue((h.width, h.height) == (640, 480))
    // Copied exactly.
    XCTAssertTrue(Self.same(Self.sample(msg.baseAddress! + ScreenWire.Header.size, 640, 480), Self.quads, within: 0))
    // An odd size loses its last column and row; the buffer is reused.
    let odd = try XCTUnwrap(packer.pack(Self.nv12(641, 481), rotation: 0, timeNs: 0))
    let oh = try ScreenWire.Header.read(odd.baseAddress!)
    XCTAssertTrue((oh.width, oh.height) == (640, 480))
  }

  func testPackerTakesBGRAAndSkipsOtherFormats() throws {
    var px: CVPixelBuffer?
    CVPixelBufferCreate(nil, 3840, 2160, kCVPixelFormatType_32BGRA, nil, &px)
    CVPixelBufferLockBaseAddress(px!, [])
    memset(CVPixelBufferGetBaseAddress(px!), 0x7F, CVPixelBufferGetBytesPerRow(px!) * 2160)
    CVPixelBufferUnlockBaseAddress(px!, [])
    let packer = ScreenPacker()
    let msg = try XCTUnwrap(packer.pack(px!, rotation: 180, timeNs: 0))
    let h = try ScreenWire.Header.read(msg.baseAddress!)
    XCTAssertTrue((h.width, h.height, h.format) == (1920, 1080, .bgra))
    XCTAssertEqual(msg.load(fromByteOffset: ScreenWire.Header.size + 1920 * 540 * 4 + 400, as: UInt8.self), 0x7F)
    var other: CVPixelBuffer?
    CVPixelBufferCreate(nil, 64, 64, kCVPixelFormatType_32ARGB, nil, &other)
    XCTAssertNil(packer.pack(other!, rotation: 0, timeNs: 0))
  }

  // MARK: over a socket

  func shortDir() throws -> URL {
    // sockaddr_un holds 104 bytes: a short directory of our own.
    let d = URL(fileURLWithPath: "/tmp").appendingPathComponent("sgsw-\(getpid())-\(UInt32.random(in: 0...UInt32.max))")
    try FileManager.default.createDirectory(at: d, withIntermediateDirectories: true)
    addTeardownBlock { try? FileManager.default.removeItem(at: d) }
    return d
  }

  func testFramesCrossTheSocketAndTheAppSaysWhenToStop() throws {
    let dir = try shortDir()
    let path = try XCTUnwrap(ScreenWire.socketPath(in: dir))
    // Nobody listening: the extension can't connect (no call).
    XCTAssertThrowsError(try ScreenSocket.connect(path: path))

    let listener = try ScreenListener(path: path)
    let ext = try ScreenSocket.connect(path: path)
    ext.timeouts(send: 2, receive: 2)
    let app = try XCTUnwrap(listener.accept(within: 2))
    app.timeouts(send: 2, receive: 2)
    try app.send(.accept)
    XCTAssertEqual(ext.readByte(within: 2), ScreenWire.Reply.accept.rawValue)

    // Two frames, as the extension sends them (the second smaller), read on
    // another thread as the app does.
    let packer = ScreenPacker()
    let got = expectation(description: "frames")
    var frames: [(Int, Int, Int, [(UInt8, UInt8, UInt8)])] = []
    var ended = false
    Thread.detachNewThread {
      let reader = ScreenFrameReader()
      while let (px, h) = try? reader.next(from: app) {
        CVPixelBufferLockBaseAddress(px, .readOnly)
        // Pack the planes again to sample them the same way.
        let w = CVPixelBufferGetWidth(px)
        let hh = CVPixelBufferGetHeight(px)
        var packed = [UInt8](repeating: 0, count: w * hh * 3 / 2)
        let y = CVPixelBufferGetBaseAddressOfPlane(px, 0)!
        let c = CVPixelBufferGetBaseAddressOfPlane(px, 1)!
        packed.withUnsafeMutableBytes { out in
          for r in 0..<hh { memcpy(out.baseAddress! + r * w, y + r * CVPixelBufferGetBytesPerRowOfPlane(px, 0), w) }
          for r in 0..<hh / 2 {
            memcpy(out.baseAddress! + w * hh + r * w, c + r * CVPixelBufferGetBytesPerRowOfPlane(px, 1), w)
          }
        }
        CVPixelBufferUnlockBaseAddress(px, .readOnly)
        frames.append((w, hh, h.rotation, packed.withUnsafeBytes { Self.sample($0.baseAddress!, w, hh) }))
      }
      ended = true
      got.fulfill()
    }
    try ext.send(XCTUnwrap(packer.pack(Self.nv12(2560, 1440), rotation: 90, timeNs: 1)))
    try ext.send(XCTUnwrap(packer.pack(Self.nv12(320, 240), rotation: 0, timeNs: 2)))
    // The app stops it: the extension hears why, and goes.
    try app.send(.stopped)
    XCTAssertEqual(ext.readByte(within: 2), ScreenWire.Reply.stopped.rawValue)
    ext.shutdown()
    wait(for: [got], timeout: 5)
    XCTAssertTrue(ended)
    XCTAssertEqual(frames.count, 2)
    XCTAssertTrue((frames[0].0, frames[0].1, frames[0].2) == (1920, 1080, 90))
    XCTAssertTrue(Self.same(frames[0].3, Self.quads))
    XCTAssertTrue((frames[1].0, frames[1].1, frames[1].2) == (320, 240, 0))
    XCTAssertTrue(Self.same(frames[1].3, Self.quads, within: 0))

    // Closing the listener takes its file away (the next connect fails).
    listener.close()
    XCTAssertFalse(FileManager.default.fileExists(atPath: path))
    XCTAssertThrowsError(try ScreenSocket.connect(path: path))
  }

  func testTheAppDropsWhatIsntAFrameAndALaterListenerKeepsThePath() throws {
    let dir = try shortDir()
    let path = try XCTUnwrap(ScreenWire.socketPath(in: dir))
    let old = try ScreenListener(path: path)
    // A new listener takes the path over; the old one closing leaves it be.
    let listener = try ScreenListener(path: path)
    old.close()
    XCTAssertTrue(FileManager.default.fileExists(atPath: path))
    let ext = try ScreenSocket.connect(path: path)
    let app = try XCTUnwrap(listener.accept(within: 2))
    app.timeouts(send: 2, receive: 2)
    let junk = [UInt8](repeating: 0xAB, count: 64)
    try junk.withUnsafeBytes { try ext.send($0) }
    XCTAssertThrowsError(try ScreenFrameReader().next(from: app))
    // A header with no picture after it: the read times out, and that's the end.
    var raw = [UInt8](repeating: 0, count: ScreenWire.Header.size)
    raw.withUnsafeMutableBytes {
      ScreenWire.Header(format: .nv12Full, width: 64, height: 64, rotation: 0, timeNs: 0).write(to: $0.baseAddress!)
    }
    let ext2 = try ScreenSocket.connect(path: path)
    let app2 = try XCTUnwrap(listener.accept(within: 2))
    app2.timeouts(send: 1, receive: 0.3)
    try raw.withUnsafeBytes { try ext2.send($0) }
    XCTAssertNil(try ScreenFrameReader().next(from: app2))
    _ = ext
    listener.close()
  }

  func testSocketPathsMustFit() {
    XCTAssertNotNil(ScreenWire.socketPath(in: URL(fileURLWithPath: "/private/var/mobile/Containers/Shared/AppGroup/0A1B2C3D-4E5F-6789-ABCD-EF0123456789")))
    XCTAssertNil(ScreenWire.socketPath(in: URL(fileURLWithPath: "/" + String(repeating: "x", count: 100))))
    XCTAssertNil(ScreenWire.socketPath(group: nil))
    XCTAssertNil(ScreenWire.socketPath(group: "$(SG_APP_GROUP)"))
  }
}
