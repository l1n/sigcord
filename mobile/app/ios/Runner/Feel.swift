import CoreHaptics
import Flutter
import UIKit

/// What the friend map feels like ("signal_guilds/feel", see
/// lib/map_play/feel.dart): a tap of some strength, a hum while a buzz is
/// held, and the rise and thump of two phones meeting. Core Haptics keeps to
/// the phone's own System Haptics setting, and plays nothing with the app
/// in the background. iOS tells an app nothing of a Focus unless it's asked
/// for and allowed, so a friend's is felt here with one on, as the banner of
/// an app in front is still shown.
final class FeelChannel {
  private let channel: FlutterMethodChannel
  private var engine: CHHapticEngine?
  private var humming: CHHapticPatternPlayer?

  init(messenger: FlutterBinaryMessenger) {
    channel = FlutterMethodChannel(name: "signal_guilds/feel", binaryMessenger: messenger)
    channel.setMethodCallHandler { [weak self] call, result in
      let args = call.arguments as? [String: Any] ?? [:]
      switch call.method {
      case "tap":
        let s = Float(min(1, max(0, args["strength"] as? Double ?? 0.5)))
        _ = self?.play([Self.thump(0.3 + 0.7 * s, sharp: 0.7 - 0.3 * s, at: 0)])
      case "hum":
        let secs = Double(min(60_000, max(20, args["ms"] as? Int ?? 1_000))) / 1000
        self?.still()
        // iOS holds one event for 30 s at most.
        self?.humming = self?.play(stride(from: 0.0, to: secs, by: 30).map { Self.hum(0.85, at: $0, for: min(30, secs - $0)) })
      case "still":
        self?.still()
      case "meet":
        _ = self?.play([
          Self.hum(0.25, at: 0, for: 0.08), Self.hum(0.45, at: 0.08, for: 0.08), Self.hum(0.7, at: 0.16, for: 0.08),
          Self.thump(1, sharp: 0.3, at: 0.33),
        ])
      default:
        return result(FlutterMethodNotImplemented)
      }
      result(nil)
    }
  }

  private static func thump(_ strength: Float, sharp: Float, at: Double) -> CHHapticEvent {
    CHHapticEvent(
      eventType: .hapticTransient,
      parameters: [.init(parameterID: .hapticIntensity, value: strength), .init(parameterID: .hapticSharpness, value: sharp)],
      relativeTime: at)
  }

  private static func hum(_ strength: Float, at: Double, for secs: Double) -> CHHapticEvent {
    CHHapticEvent(
      eventType: .hapticContinuous,
      parameters: [.init(parameterID: .hapticIntensity, value: strength), .init(parameterID: .hapticSharpness, value: 0.4)],
      relativeTime: at, duration: secs)
  }

  private func still() {
    try? humming?.stop(atTime: CHHapticTimeImmediate)
    humming = nil
  }

  private func play(_ events: [CHHapticEvent]) -> CHHapticPatternPlayer? {
    guard CHHapticEngine.capabilitiesForHardware().supportsHaptics else { return nil }
    do {
      if engine == nil {
        let e = try CHHapticEngine()
        e.playsHapticsOnly = true
        // Ends by itself when nothing's played for a while; a call taking
        // the hardware ends it too. Started again for the next.
        e.isAutoShutdownEnabled = true
        e.resetHandler = { [weak self] in DispatchQueue.main.async { self?.engine = nil } }
        engine = e
      }
      try engine?.start()
      let player = try engine?.makePlayer(with: CHHapticPattern(events: events, parameters: []))
      try player?.start(atTime: CHHapticTimeImmediate)
      return player
    } catch {
      engine = nil
      return nil
    }
  }
}
