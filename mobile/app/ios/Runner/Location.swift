import AudioToolbox
import CoreLocation
import Flutter
import UIKit

/// The friend map's half on iOS ("signal_guilds/location", see
/// lib/friend_map.dart and Location.kt for Android): CoreLocation, the
/// battery, and a buzz's vibration. Dart says how much to capture (core's
/// Capture: off, foreground, background, live) and gets fixes back; nothing
/// runs while the map is off, or in the demo until it's allowed there.
///
/// Sharing with the app closed uses significant-change monitoring, which
/// needs "Always" but no background mode: iOS wakes (or relaunches) the app
/// for a few seconds after a move of roughly 500 m. Live updates (a friend
/// is looking, or On My Way) only run while the app is open, since hearing
/// that someone is looking needs the app running anyway; so no `location`
/// background mode, and no blue indicator keeping the app alive. Live keeps
/// the significant changes going too, so a trip put away in the background
/// still gets there (and says so).
final class LocationChannel: NSObject, CLLocationManagerDelegate {
  private let channel: FlutterMethodChannel
  private let manager = CLLocationManager()
  private var mode = "off"
  /// A fix that came before Dart was listening (a relaunch by a move).
  private var early: [String: Any]?
  private var dartReady = false
  private var asking: FlutterResult?
  private var askingAlways = false
  private static let kept = "sgMapCapture"

  init(messenger: FlutterBinaryMessenger) {
    channel = FlutterMethodChannel(name: "signal_guilds/location", binaryMessenger: messenger)
    super.init()
    manager.delegate = self
    UIDevice.current.isBatteryMonitoringEnabled = true
    channel.setMethodCallHandler { [weak self] call, result in self?.handle(call, result) }
    // Relaunched in the background for a significant change: keep
    // monitoring (iOS delivers the move to a manager started now) until
    // Dart is up and says what it wants.
    if ["background", "live"].contains(UserDefaults.standard.string(forKey: LocationChannel.kept)) {
      mode = "background"
      manager.startMonitoringSignificantLocationChanges()
    }
  }

  private var allowed: Bool { [.authorizedAlways, .authorizedWhenInUse].contains(manager.authorizationStatus) }

  private func handle(_ call: FlutterMethodCall, _ result: @escaping FlutterResult) {
    let args = call.arguments as? [String: Any] ?? [:]
    if !dartReady {
      dartReady = true
      if let f = early { channel.invokeMethod("fix", arguments: f) }
      early = nil
    }
    switch call.method {
    case "state":
      result([
        "precise": allowed && manager.accuracyAuthorization == .fullAccuracy,
        "coarse": allowed,
        "background": manager.authorizationStatus == .authorizedAlways,
      ])
    case "ask":
      ask(args["which"] as? String ?? "", result)
    case "capture":
      capture(args["mode"] as? String ?? "off")
      result(nil)
    case "vibrate":
      AudioServicesPlaySystemSound(kSystemSoundID_Vibrate)
      result(nil)
    default:
      result(FlutterMethodNotImplemented)
    }
  }

  /// One step at a time: while using the app first, then (separately, and
  /// iOS shows it only once) always.
  private func ask(_ which: String, _ result: @escaping FlutterResult) {
    let status = manager.authorizationStatus
    switch which {
    case "foreground":
      guard status == .notDetermined else { return result(allowed) }
      finishAsking()
      (asking, askingAlways) = (result, false)
      manager.requestWhenInUseAuthorization()
    case "background":
      guard status == .authorizedWhenInUse else { return result(status == .authorizedAlways) }
      finishAsking()
      (asking, askingAlways) = (result, true)
      manager.requestAlwaysAuthorization()
      // iOS asks for "Always" only once and says nothing if it won't ask
      // again: answer when the app is active again with nothing changed.
      settle(after: 1.0)
    default:
      result(FlutterError(code: "args", message: "which: foreground or background", details: nil))
    }
  }

  private func settle(after: Double) {
    DispatchQueue.main.asyncAfter(deadline: .now() + after) { [weak self] in
      guard let self, self.asking != nil else { return }
      if UIApplication.shared.applicationState == .active { self.finishAsking() } else { self.settle(after: 0.5) }
    }
  }

  private func finishAsking() {
    let r = asking
    asking = nil
    r?(askingAlways ? manager.authorizationStatus == .authorizedAlways : allowed)
  }

  func locationManagerDidChangeAuthorization(_ manager: CLLocationManager) {
    if manager.authorizationStatus != .notDetermined { finishAsking() }
    // Allowed just now: start what was wanted before.
    let m = mode
    mode = ""
    capture(m)
  }

  private func capture(_ want: String) {
    UserDefaults.standard.set(want, forKey: LocationChannel.kept)
    if want == mode { return }
    mode = want
    manager.stopUpdatingLocation()
    manager.stopMonitoringSignificantLocationChanges()
    guard want != "off", allowed else { return }
    switch want {
    case "live":
      manager.desiredAccuracy = kCLLocationAccuracyBest
      manager.distanceFilter = 5
      manager.startUpdatingLocation()
      // Standard updates stop once iOS suspends the app; these wake it.
      manager.startMonitoringSignificantLocationChanges()
    case "foreground":
      manager.desiredAccuracy = kCLLocationAccuracyHundredMeters
      manager.distanceFilter = 25
      manager.startUpdatingLocation()
    default:
      // Background sharing: significant changes, and while the app is
      // open a cheap standard fix now and then for a fresher pin.
      manager.startMonitoringSignificantLocationChanges()
      if UIApplication.shared.applicationState == .active {
        manager.desiredAccuracy = kCLLocationAccuracyHundredMeters
        manager.distanceFilter = 100
        manager.startUpdatingLocation()
      }
    }
  }

  func locationManager(_ manager: CLLocationManager, didUpdateLocations locations: [CLLocation]) {
    guard let l = locations.last, l.horizontalAccuracy >= 0 else { return }
    let device = UIDevice.current
    let level = device.batteryLevel
    var fix: [String: Any] = [
      "lat": l.coordinate.latitude,
      "lon": l.coordinate.longitude,
      "acc": l.horizontalAccuracy,
      "at": Int64(l.timestamp.timeIntervalSince1970 * 1000),
      "charging": device.batteryState == .charging || device.batteryState == .full,
    ]
    if l.speed >= 0 { fix["speed"] = l.speed }
    if l.course >= 0 { fix["heading"] = l.course }
    if level >= 0 { fix["battery"] = Int((level * 100).rounded()) }
    if dartReady { channel.invokeMethod("fix", arguments: fix) } else { early = fix }
  }

  func locationManager(_ manager: CLLocationManager, didFailWithError error: Error) {
    DebugLog.w("SGLocation", "friend map location: \(error.localizedDescription)")
  }
}
