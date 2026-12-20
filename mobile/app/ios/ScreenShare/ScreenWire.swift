import Accelerate
import CoreVideo
import Darwin
import Foundation

/// Sharing the iPhone's screen into a call: what the ScreenShare broadcast
/// extension (SampleHandler.swift) and the app (Runner/ScreenShare.swift)
/// agree on. Both compile this file; so does the Mac test package beside it
/// (Package.swift, `swift test`), which checks it without ReplayKit.
///
/// The app listens on a Unix socket in the app group's container while a
/// share has been asked for in a call. The extension connects and the app
/// answers one byte (`Reply`): `accept`, or why not. Then the extension
/// sends frames, each a 32-byte `Header` and the picture right after it,
/// tightly packed: NV12 (Y rows, then interleaved CbCr rows) as ReplayKit
/// gives it, or BGRA. A frame is ReplayKit's picture scaled down to fit
/// 1920x1080 (1080x1920 standing up) at about 15 fps, as the desktop sends,
/// never turned: its `rotation` says how far clockwise it must turn to stand
/// up, and WebRTC carries that as it does for a camera. The app can later
/// send another `Reply` (stopped, the call ended) and close; either side
/// closing ends the share. Nothing is queued: a frame that comes while the
/// last one is still going is dropped.
enum ScreenWire {
  /// Frames per second sent, and the most pixels on each side.
  static let fps = 15
  static let maxLong = 1920
  static let maxShort = 1080

  /// The Info.plist key (in both bundles) naming the app group.
  static let groupKey = "SGAppGroup"
  /// The app's socket in the group's container.
  static let socketName = "screen.sock"

  /// `dir`'s socket path, if it fits a sockaddr_un (104 bytes with its NUL).
  static func socketPath(in dir: URL) -> String? {
    let p = dir.appendingPathComponent(socketName).path
    return p.utf8.count < MemoryLayout.size(ofValue: sockaddr_un().sun_path) ? p : nil
  }

  /// The socket in `group`'s container (nil: not entitled to that group).
  static func socketPath(group: String?) -> String? {
    guard let g = group, !g.isEmpty, !g.hasPrefix("$("),
      let dir = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: g)
    else { return nil }
    return socketPath(in: dir)
  }

  /// What the app tells the extension (one byte).
  enum Reply: UInt8 {
    /// Sharing into the call: send frames.
    case accept = 0x41
    /// Stopped in the app (Stop, or the camera instead).
    case stopped = 0x53
    /// The call ended.
    case ended = 0x45
    /// No call is waiting for a share.
    case noCall = 0x4E
    /// Another broadcast is already sharing.
    case busy = 0x42

    /// Why the broadcast ended, for iOS to show.
    var message: String {
      switch self {
      case .accept: return ""
      case .stopped: return "Screen sharing stopped."
      case .ended: return "The call ended, so screen sharing stopped."
      case .noCall: return "There's no call to share into. In a call in Signal Guilds, tap Share Screen."
      case .busy: return "Signal Guilds is already sharing your screen."
      }
    }
  }

  /// How a frame's picture is laid out.
  enum Format: UInt16 {
    /// NV12, full range (what ReplayKit gives).
    case nv12Full = 1
    /// NV12, video range.
    case nv12Video = 2
    /// BGRA.
    case bgra = 3

    init?(pixelFormat: OSType) {
      switch pixelFormat {
      case kCVPixelFormatType_420YpCbCr8BiPlanarFullRange: self = .nv12Full
      case kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange: self = .nv12Video
      case kCVPixelFormatType_32BGRA: self = .bgra
      default: return nil
      }
    }

    var pixelFormat: OSType {
      switch self {
      case .nv12Full: return kCVPixelFormatType_420YpCbCr8BiPlanarFullRange
      case .nv12Video: return kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange
      case .bgra: return kCVPixelFormatType_32BGRA
      }
    }

    /// A picture's bytes, packed (sizes are even).
    func bytes(_ w: Int, _ h: Int) -> Int {
      self == .bgra ? w * h * 4 : w * h + (w / 2) * (h / 2) * 2
    }
  }

  struct WireError: Error, CustomStringConvertible {
    let description: String
    init(_ s: String) { description = s }
  }

  /// A frame's header: 32 bytes, little-endian.
  ///
  ///     0 magic "SGSF"   4 version (1)   6 format   8 width   12 height
  ///     16 rotation      18 reserved     20 picture bytes      24 time (ns)
  struct Header: Equatable {
    static let size = 32
    static let magic: UInt32 = 0x4653_4753  // "SGSF" in memory
    static let version: UInt16 = 1

    var format: Format
    var width: Int
    var height: Int
    /// 0, 90, 180 or 270: how far clockwise the picture turns to stand up.
    var rotation: Int
    /// When ReplayKit captured it (host time, ns), for the record.
    var timeNs: Int64

    var bytes: Int { format.bytes(width, height) }

    func write(to p: UnsafeMutableRawPointer) {
      p.storeBytes(of: Header.magic.littleEndian, toByteOffset: 0, as: UInt32.self)
      p.storeBytes(of: Header.version.littleEndian, toByteOffset: 4, as: UInt16.self)
      p.storeBytes(of: format.rawValue.littleEndian, toByteOffset: 6, as: UInt16.self)
      p.storeBytes(of: UInt32(width).littleEndian, toByteOffset: 8, as: UInt32.self)
      p.storeBytes(of: UInt32(height).littleEndian, toByteOffset: 12, as: UInt32.self)
      p.storeBytes(of: UInt16(rotation).littleEndian, toByteOffset: 16, as: UInt16.self)
      p.storeBytes(of: UInt16(0), toByteOffset: 18, as: UInt16.self)
      p.storeBytes(of: UInt32(bytes).littleEndian, toByteOffset: 20, as: UInt32.self)
      p.storeBytes(of: timeNs.littleEndian, toByteOffset: 24, as: Int64.self)
    }

    /// A header as sent, checked: nothing the app wouldn't make room for.
    static func read(_ p: UnsafeRawPointer) throws -> Header {
      func u16(_ o: Int) -> UInt16 { UInt16(littleEndian: p.loadUnaligned(fromByteOffset: o, as: UInt16.self)) }
      func u32(_ o: Int) -> UInt32 { UInt32(littleEndian: p.loadUnaligned(fromByteOffset: o, as: UInt32.self)) }
      guard u32(0) == magic else { throw WireError("not a screen frame") }
      guard u16(4) == version else { throw WireError("screen frame version \(u16(4))") }
      guard let format = Format(rawValue: u16(6)) else { throw WireError("screen frame format \(u16(6))") }
      let w = Int(u32(8))
      let h = Int(u32(12))
      guard w >= 2, h >= 2, w % 2 == 0, h % 2 == 0, max(w, h) <= maxLong, w * h <= maxLong * maxShort else {
        throw WireError("screen frame size \(w)x\(h)")
      }
      let rotation = Int(u16(16))
      guard [0, 90, 180, 270].contains(rotation) else { throw WireError("screen frame rotation \(rotation)") }
      let header = Header(
        format: format, width: w, height: h, rotation: rotation,
        timeNs: Int64(littleEndian: p.loadUnaligned(fromByteOffset: 24, as: Int64.self)))
      guard Int(u32(20)) == header.bytes else { throw WireError("screen frame length \(u32(20))") }
      return header
    }
  }

  /// A `width`x`height` picture's size once it fits 1920x1080 (1080x1920
  /// standing up), shape kept, never enlarged; even (as 4:2:0 wants).
  static func fit(width w: Int, height h: Int) -> (width: Int, height: Int) {
    guard w > 0, h > 0 else { return (0, 0) }
    let (maxW, maxH) = w >= h ? (maxLong, maxShort) : (maxShort, maxLong)
    let scale = min(1, Double(maxW) / Double(w), Double(maxH) / Double(h))
    let ow = min(maxW, Int((Double(w) * scale).rounded()))
    let oh = min(maxH, Int((Double(h) * scale).rounded()))
    return (max(2, ow & ~1), max(2, oh & ~1))
  }

  /// ReplayKit's `RPVideoSampleOrientationKey` (a CGImagePropertyOrientation)
  /// as how far clockwise the picture turns to stand up. `right` (6): its
  /// first row is the picture's right side, so a quarter turn clockwise;
  /// `left` (8): three quarters. Mirrored ones count as their plain twins.
  static func rotation(orientation: UInt32?) -> Int {
    switch orientation {
    case 3, 4: return 180
    case 6, 7: return 90
    case 5, 8: return 270
    default: return 0
    }
  }
}

/// The extension's side: a picture (ReplayKit's NV12, or BGRA) scaled to
/// fit and packed after its header, in one buffer kept for every frame (no
/// pixel buffers of our own, so the extension stays small).
final class ScreenPacker {
  private var buffer: UnsafeMutableRawPointer?
  private var capacity = 0
  private var temp: UnsafeMutableRawPointer?
  private var tempCapacity = 0

  deinit {
    buffer?.deallocate()
    temp?.deallocate()
  }

  /// The message for `px` (header and picture), good until the next call;
  /// nil for a format we don't send.
  func pack(_ px: CVPixelBuffer, rotation: Int, timeNs: Int64) -> UnsafeRawBufferPointer? {
    guard let format = ScreenWire.Format(pixelFormat: CVPixelBufferGetPixelFormatType(px)) else { return nil }
    let (w, h) = ScreenWire.fit(width: CVPixelBufferGetWidth(px), height: CVPixelBufferGetHeight(px))
    guard w > 0 else { return nil }
    let header = ScreenWire.Header(format: format, width: w, height: h, rotation: rotation, timeNs: timeNs)
    let total = ScreenWire.Header.size + header.bytes
    if capacity < total {
      buffer?.deallocate()
      buffer = UnsafeMutableRawPointer.allocate(byteCount: total, alignment: 64)
      capacity = total
    }
    guard let base = buffer else { return nil }
    header.write(to: base)
    let out = base + ScreenWire.Header.size
    CVPixelBufferLockBaseAddress(px, .readOnly)
    defer { CVPixelBufferUnlockBaseAddress(px, .readOnly) }
    let ok: Bool
    if format == .bgra {
      guard let src = CVPixelBufferGetBaseAddress(px) else { return nil }
      ok = place(
        src: plane(src, CVPixelBufferGetWidth(px), CVPixelBufferGetHeight(px), CVPixelBufferGetBytesPerRow(px)),
        dst: out, w, h, pixel: 4)
    } else {
      guard CVPixelBufferGetPlaneCount(px) == 2, let y = CVPixelBufferGetBaseAddressOfPlane(px, 0),
        let c = CVPixelBufferGetBaseAddressOfPlane(px, 1)
      else { return nil }
      ok =
        place(
          src: plane(y, CVPixelBufferGetWidthOfPlane(px, 0), CVPixelBufferGetHeightOfPlane(px, 0), CVPixelBufferGetBytesPerRowOfPlane(px, 0)),
          dst: out, w, h, pixel: 1)
        && place(
          src: plane(c, CVPixelBufferGetWidthOfPlane(px, 1), CVPixelBufferGetHeightOfPlane(px, 1), CVPixelBufferGetBytesPerRowOfPlane(px, 1)),
          dst: out + w * h, w / 2, h / 2, pixel: 2)
    }
    return ok ? UnsafeRawBufferPointer(start: base, count: total) : nil
  }

  /// One plane into `dst` (`w`x`h` pixels of `pixel` bytes, rows packed):
  /// copied if it's that size already (or a pixel over, from an odd size),
  /// else scaled (Lanczos).
  private func place(src: vImage_Buffer, dst: UnsafeMutableRawPointer, _ w: Int, _ h: Int, pixel: Int) -> Bool {
    var s = src
    var d = vImage_Buffer(data: dst, height: vImagePixelCount(h), width: vImagePixelCount(w), rowBytes: w * pixel)
    if Int(s.width) - w <= 1 && Int(s.height) - h <= 1 && Int(s.width) >= w && Int(s.height) >= h {
      for row in 0..<h {
        memcpy(dst + row * w * pixel, s.data + row * s.rowBytes, w * pixel)
      }
      return true
    }
    func scale(_ t: UnsafeMutableRawPointer?, _ flags: vImage_Flags) -> vImage_Error {
      switch pixel {
      case 1: return vImageScale_Planar8(&s, &d, t, flags)
      case 2: return vImageScale_CbCr8(&s, &d, t, flags)
      default: return vImageScale_ARGB8888(&s, &d, t, flags)
      }
    }
    let need = scale(nil, vImage_Flags(kvImageGetTempBufferSize))
    if need > tempCapacity {
      temp?.deallocate()
      temp = UnsafeMutableRawPointer.allocate(byteCount: need, alignment: 64)
      tempCapacity = need
    }
    return scale(temp, vImage_Flags(kvImageNoFlags)) == kvImageNoError
  }
}

private func plane(_ data: UnsafeMutableRawPointer, _ w: Int, _ h: Int, _ rowBytes: Int) -> vImage_Buffer {
  vImage_Buffer(data: data, height: vImagePixelCount(h), width: vImagePixelCount(w), rowBytes: rowBytes)
}

/// One end of the app's socket: a blocking Unix stream socket that never
/// raises SIGPIPE. `shutdown` may come from any thread (it wakes the others);
/// the descriptor closes when this goes.
final class ScreenSocket {
  let fd: Int32

  init(fd: Int32) {
    self.fd = fd
    var on: Int32 = 1
    setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &on, socklen_t(MemoryLayout<Int32>.size))
  }

  deinit { Darwin.close(fd) }

  static func connect(path: String) throws -> ScreenSocket {
    let fd = socket(AF_UNIX, SOCK_STREAM, 0)
    guard fd >= 0 else { throw ScreenWire.WireError("socket: \(errno)") }
    let s = ScreenSocket(fd: fd)
    var addr = try sockaddr_un(path)
    let r = withUnsafePointer(to: &addr) {
      $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { Darwin.connect(fd, $0, socklen_t(MemoryLayout<sockaddr_un>.size)) }
    }
    guard r == 0 else { throw ScreenWire.WireError("connect: \(String(cString: strerror(errno)))") }
    return s
  }

  /// How long a send or a receive may wait before it fails.
  func timeouts(send: Double, receive: Double) {
    for (opt, t) in [(SO_SNDTIMEO, send), (SO_RCVTIMEO, receive)] {
      var tv = timeval(tv_sec: Int(t), tv_usec: Int32((t - Double(Int(t))) * 1_000_000))
      setsockopt(fd, SOL_SOCKET, opt, &tv, socklen_t(MemoryLayout<timeval>.size))
    }
  }

  /// All of `bytes`, or throws.
  func send(_ bytes: UnsafeRawBufferPointer) throws {
    guard var p = bytes.baseAddress else { return }
    var left = bytes.count
    while left > 0 {
      let n = Darwin.send(fd, p, left, 0)
      if n < 0 {
        if errno == EINTR { continue }
        throw ScreenWire.WireError("send: \(String(cString: strerror(errno)))")
      }
      p += n
      left -= n
    }
  }

  func send(_ reply: ScreenWire.Reply) throws {
    var b = reply.rawValue
    try withUnsafeBytes(of: &b) { try send($0) }
  }

  /// Whether there's something to read (or the other side went) within
  /// `timeout` seconds.
  func readable(within timeout: Double) -> Bool {
    var p = pollfd(fd: fd, events: Int16(POLLIN), revents: 0)
    return poll(&p, 1, Int32(timeout * 1000)) > 0
  }

  /// Exactly `count` bytes into `p`: false if the other side went (or a
  /// read timed out) first.
  func read(into p: UnsafeMutableRawPointer, count: Int) -> Bool {
    var got = 0
    while got < count {
      let n = recv(fd, p + got, count - got, 0)
      if n > 0 {
        got += n
      } else if n < 0 && errno == EINTR {
        continue
      } else {
        return false
      }
    }
    return true
  }

  /// One byte (a `Reply`), waiting up to `timeout`; nil if none came or
  /// the other side went.
  func readByte(within timeout: Double) -> UInt8? {
    guard readable(within: timeout) else { return nil }
    var b: UInt8 = 0
    return read(into: &b, count: 1) ? b : nil
  }

  /// No more either way: wakes whoever waits on it.
  func shutdown() {
    Darwin.shutdown(fd, SHUT_RDWR)
  }
}

extension sockaddr_un {
  fileprivate init(_ path: String) throws {
    self.init()
    sun_family = sa_family_t(AF_UNIX)
    let bytes = Array(path.utf8)
    let room = MemoryLayout.size(ofValue: sun_path)
    guard bytes.count < room else { throw ScreenWire.WireError("socket path too long") }
    withUnsafeMutableBytes(of: &sun_path) { raw in
      raw.copyBytes(from: bytes)
      raw[bytes.count] = 0
    }
    sun_len = UInt8(MemoryLayout<sockaddr_un>.size)
  }
}

/// The app's listening socket at `path` (any old one there goes first).
/// Closing removes the file, unless another listener has taken the path
/// since.
final class ScreenListener {
  let path: String
  private let fd: Int32
  private var node: (dev_t, ino_t) = (0, 0)
  private var closed = false

  init(path: String) throws {
    self.path = path
    unlink(path)
    fd = socket(AF_UNIX, SOCK_STREAM, 0)
    guard fd >= 0 else { throw ScreenWire.WireError("socket: \(errno)") }
    var addr = try sockaddr_un(path)
    let bound = withUnsafePointer(to: &addr) {
      $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { bind(fd, $0, socklen_t(MemoryLayout<sockaddr_un>.size)) }
    }
    guard bound == 0, listen(fd, 2) == 0 else {
      let why = String(cString: strerror(errno))
      closed = true
      Darwin.close(fd)
      throw ScreenWire.WireError("listen at \(path): \(why)")
    }
    var st = stat()
    if stat(path, &st) == 0 { node = (st.st_dev, st.st_ino) }
  }

  deinit { close() }

  /// The next connection, if one comes within `timeout` seconds.
  func accept(within timeout: Double) -> ScreenSocket? {
    var p = pollfd(fd: fd, events: Int16(POLLIN), revents: 0)
    guard !closed, poll(&p, 1, Int32(timeout * 1000)) > 0 else { return nil }
    let c = Darwin.accept(fd, nil, nil)
    return c >= 0 ? ScreenSocket(fd: c) : nil
  }

  func close() {
    if closed { return }
    closed = true
    Darwin.close(fd)
    var st = stat()
    if stat(path, &st) == 0 && (st.st_dev, st.st_ino) == node { unlink(path) }
  }
}

/// The app's side of the frames: each one read whole into a pixel buffer
/// (from a pool of its size), the buffer for the picture kept and reused.
final class ScreenFrameReader {
  private var buffer: UnsafeMutableRawPointer?
  private var capacity = 0
  private var pool: CVPixelBufferPool?
  private var poolKey: (ScreenWire.Format, Int, Int)?

  deinit { buffer?.deallocate() }

  /// The next frame from `socket`; nil when it ends (closed, or a read
  /// timed out). Throws on anything that isn't a frame of ours.
  func next(from socket: ScreenSocket) throws -> (CVPixelBuffer, ScreenWire.Header)? {
    var raw = [UInt8](repeating: 0, count: ScreenWire.Header.size)
    let got = raw.withUnsafeMutableBytes { socket.read(into: $0.baseAddress!, count: ScreenWire.Header.size) }
    guard got else { return nil }
    let h = try raw.withUnsafeBytes { try ScreenWire.Header.read($0.baseAddress!) }
    if capacity < h.bytes {
      buffer?.deallocate()
      buffer = UnsafeMutableRawPointer.allocate(byteCount: h.bytes, alignment: 64)
      capacity = h.bytes
    }
    guard let data = buffer, socket.read(into: data, count: h.bytes) else { return nil }
    guard let px = take(h) else { throw ScreenWire.WireError("no pixel buffer for \(h.width)x\(h.height)") }
    CVPixelBufferLockBaseAddress(px, [])
    defer { CVPixelBufferUnlockBaseAddress(px, []) }
    func rows(_ plane: Int?, from: UnsafeRawPointer, rowBytes: Int, count: Int) {
      let to: UnsafeMutableRawPointer?
      let stride: Int
      if let i = plane {
        to = CVPixelBufferGetBaseAddressOfPlane(px, i)
        stride = CVPixelBufferGetBytesPerRowOfPlane(px, i)
      } else {
        to = CVPixelBufferGetBaseAddress(px)
        stride = CVPixelBufferGetBytesPerRow(px)
      }
      guard let to = to else { return }
      for r in 0..<count { memcpy(to + r * stride, from + r * rowBytes, rowBytes) }
    }
    if h.format == .bgra {
      rows(nil, from: data, rowBytes: h.width * 4, count: h.height)
    } else {
      rows(0, from: data, rowBytes: h.width, count: h.height)
      rows(1, from: data + h.width * h.height, rowBytes: h.width, count: h.height / 2)
    }
    return (px, h)
  }

  private func take(_ h: ScreenWire.Header) -> CVPixelBuffer? {
    if pool == nil || poolKey.map({ $0 != (h.format, h.width, h.height) }) ?? true {
      let attrs: [String: Any] = [
        kCVPixelBufferPixelFormatTypeKey as String: h.format.pixelFormat,
        kCVPixelBufferWidthKey as String: h.width,
        kCVPixelBufferHeightKey as String: h.height,
        kCVPixelBufferIOSurfacePropertiesKey as String: [String: Any](),
      ]
      var p: CVPixelBufferPool?
      CVPixelBufferPoolCreate(nil, nil, attrs as CFDictionary, &p)
      pool = p
      poolKey = (h.format, h.width, h.height)
    }
    guard let pool = pool else { return nil }
    var b: CVPixelBuffer?
    CVPixelBufferPoolCreatePixelBuffer(nil, pool, &b)
    return b
  }
}
