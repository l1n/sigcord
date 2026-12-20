import AVFoundation
import Flutter
import UIKit

/// The "signal_guilds/player" channel (lib/player.dart; DESIGN.md, Videos
/// and GIFs): our own video player, AVPlayer decoding (on its own threads)
/// into an AVPlayerItemVideoOutput whose BGRA frames a Flutter texture
/// shows. Only files in our own container (the core's play/ folder).
///
/// "create" {path, loop, muted, play} → texture id; "play", "pause",
/// "seek" {ms}, "mute" {on}, "release" by {id}; "state" {id} →
/// {ready, failed, playing, ended, muted, position_ms, duration_ms}.
/// "probe" {path, max} → {png (the first frame, at most max px), width,
/// height (upright), duration_ms}, read off the main thread.
final class PlayerChannel: NSObject {
  private let registry: FlutterTextureRegistry
  private var players: [Int64: PlayerTexture] = [:]
  private var link: CADisplayLink?

  init(messenger: FlutterBinaryMessenger, textures: FlutterTextureRegistry) {
    registry = textures
    super.init()
    FlutterMethodChannel(name: "signal_guilds/player", binaryMessenger: messenger).setMethodCallHandler { [weak self] call, result in
      self?.handle(call, result)
    }
  }

  /// A file in this app's own container, not one another app handed us.
  private static func ours(_ path: String) -> Bool {
    let p = URL(fileURLWithPath: path).standardizedFileURL.resolvingSymlinksInPath().path
    let home = URL(fileURLWithPath: NSHomeDirectory()).standardizedFileURL.resolvingSymlinksInPath().path
    return p.hasPrefix(home + "/") && FileManager.default.fileExists(atPath: p)
  }

  private func handle(_ call: FlutterMethodCall, _ result: @escaping FlutterResult) {
    let args = call.arguments as? [String: Any] ?? [:]
    let p = (args["id"] as? NSNumber).flatMap { players[$0.int64Value] }
    switch call.method {
    case "create":
      guard let path = args["path"] as? String, PlayerChannel.ours(path) else {
        result(FlutterError(code: "not_ours", message: "only our own files play here", details: nil))
        return
      }
      let t = PlayerTexture(url: URL(fileURLWithPath: path), loop: args["loop"] as? Bool ?? false, muted: args["muted"] as? Bool ?? false)
      t.id = registry.register(t)
      players[t.id] = t
      if args["play"] as? Bool == true { t.play() }
      tick()
      result(t.id)
    case "play": p?.play(); tick(); result(nil)
    case "pause": p?.pause(); result(nil)
    case "seek": p?.seek(ms: (args["ms"] as? NSNumber)?.doubleValue ?? 0); tick(); result(nil)
    case "mute": p?.player.isMuted = args["on"] as? Bool ?? false; result(nil)
    case "release":
      if let id = (args["id"] as? NSNumber)?.int64Value, let t = players.removeValue(forKey: id) {
        t.stop()
        registry.unregisterTexture(id)
      }
      tick()
      result(nil)
    case "state": result(p?.state())
    case "probe":
      guard let path = args["path"] as? String, PlayerChannel.ours(path) else {
        result(FlutterError(code: "not_ours", message: "only our own files play here", details: nil))
        return
      }
      let max = (args["max"] as? NSNumber)?.doubleValue ?? 640
      DispatchQueue.global(qos: .userInitiated).async {
        let out = PlayerChannel.probe(URL(fileURLWithPath: path), max: max)
        DispatchQueue.main.async {
          result(out ?? FlutterError(code: "probe", message: "can't read this video", details: nil))
        }
      }
    default:
      result(FlutterMethodNotImplemented)
    }
  }

  /// Pull frames 30 times a second while any player exists; stop after.
  private func tick() {
    if players.isEmpty {
      link?.invalidate()
      link = nil
      return
    }
    guard link == nil else { return }
    let l = CADisplayLink(target: self, selector: #selector(frame))
    l.preferredFramesPerSecond = 30
    l.add(to: .main, forMode: .common)
    link = l
  }

  @objc private func frame() {
    for (id, t) in players where t.pull() {
      registry.textureFrameAvailable(id)
    }
  }

  private static func probe(_ url: URL, max: Double) -> [String: Any]? {
    let asset = AVURLAsset(url: url)
    guard let track = asset.tracks(withMediaType: .video).first else { return nil }
    let s = track.naturalSize.applying(track.preferredTransform)
    var out: [String: Any] = [
      "width": Int(abs(s.width).rounded()),
      "height": Int(abs(s.height).rounded()),
      "duration_ms": asset.duration.isNumeric ? Int(asset.duration.seconds * 1000) : 0,
    ]
    let gen = AVAssetImageGenerator(asset: asset)
    gen.appliesPreferredTrackTransform = true
    gen.maximumSize = CGSize(width: max, height: max)
    if let img = try? gen.copyCGImage(at: .zero, actualTime: nil), let png = UIImage(cgImage: img).pngData() {
      out["png"] = FlutterStandardTypedData(bytes: png)
    }
    return out
  }
}

/// One video: its player, and the newest frame for Flutter.
final class PlayerTexture: NSObject, FlutterTexture {
  var id: Int64 = 0
  let player: AVPlayer
  private let item: AVPlayerItem
  private let output: AVPlayerItemVideoOutput
  private let loop: Bool
  private var ended = false
  private var latest: CVPixelBuffer?
  private let lock = NSLock()
  private var endWatch: NSObjectProtocol?

  init(url: URL, loop: Bool, muted: Bool) {
    let asset = AVURLAsset(url: url)
    item = AVPlayerItem(asset: asset)
    // Upright, as a player's layer would show a phone's sideways video.
    if let t = asset.tracks(withMediaType: .video).first, !t.preferredTransform.isIdentity {
      item.videoComposition = AVVideoComposition(propertiesOf: asset)
    }
    output = AVPlayerItemVideoOutput(pixelBufferAttributes: [
      kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA,
      kCVPixelBufferIOSurfacePropertiesKey as String: [String: Any](),
    ])
    item.add(output)
    player = AVPlayer(playerItem: item)
    player.isMuted = muted
    player.actionAtItemEnd = .pause
    // A GIF in the chat doesn't keep the screen on.
    player.preventsDisplaySleepDuringVideoPlayback = !loop
    self.loop = loop
    super.init()
    endWatch = NotificationCenter.default.addObserver(forName: .AVPlayerItemDidPlayToEndTime, object: item, queue: .main) { [weak self] _ in
      guard let self else { return }
      if self.loop {
        self.player.seek(to: .zero)
        self.player.play()
      } else {
        self.ended = true
      }
    }
  }

  func play() {
    if ended {
      ended = false
      player.seek(to: .zero)
    }
    player.play()
  }

  func pause() { player.pause() }

  func seek(ms: Double) {
    ended = false
    player.seek(to: CMTime(seconds: ms / 1000, preferredTimescale: 600), toleranceBefore: .zero, toleranceAfter: .zero)
  }

  func stop() {
    player.pause()
    player.replaceCurrentItem(with: nil)
    if let w = endWatch { NotificationCenter.default.removeObserver(w) }
  }

  func state() -> [String: Any] {
    let d = item.duration
    return [
      "ready": item.status == .readyToPlay,
      "failed": item.status == .failed,
      "playing": player.rate != 0,
      "ended": ended,
      "muted": player.isMuted,
      "position_ms": player.currentTime().isNumeric ? Int(player.currentTime().seconds * 1000) : 0,
      "duration_ms": d.isNumeric ? Int(d.seconds * 1000) : 0,
    ]
  }

  /// Take the newest frame if one's come: true when Flutter should redraw.
  func pull() -> Bool {
    let t = output.itemTime(forHostTime: CACurrentMediaTime())
    guard output.hasNewPixelBuffer(forItemTime: t), let b = output.copyPixelBuffer(forItemTime: t, itemTimeForDisplay: nil) else { return false }
    lock.lock()
    latest = b
    lock.unlock()
    return true
  }

  func copyPixelBuffer() -> Unmanaged<CVPixelBuffer>? {
    lock.lock()
    defer { lock.unlock() }
    return latest.map { Unmanaged.passRetained($0) }
  }
}
