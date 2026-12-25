import Flutter
import UIKit
import WidgetKit

/// The "signal_guilds/widgets" channel (lib/map_widgets.dart): leaves the
/// home screen's widgets what they show (MapWidget/WidgetCopy.swift) and
/// brings their taps to Dart, as Android's MapWidgets.kt.
final class MapWidgetsChannel: NSObject {
  private let channel: FlutterMethodChannel
  private var ready = false
  private var pending: [(String, [String: Any])] = []

  private static let group = Bundle.main.object(forInfoDictionaryKey: WidgetCopy.groupKey) as? String
  /// A build without the extension (scripts/ios-adhoc.sh, SG_IOS_WIDGET)
  /// has no widgets to offer.
  private static let none = Bundle.main.builtInPlugInsURL.map { !FileManager.default.fileExists(atPath: $0.appendingPathComponent("MapWidget.appex").path) } ?? true
  private static var root: URL? { WidgetCopy.root(group: group) }
  private static var defaults: UserDefaults? { group.flatMap { UserDefaults(suiteName: $0) } }

  init(messenger: FlutterBinaryMessenger) {
    channel = FlutterMethodChannel(name: "signal_guilds/widgets", binaryMessenger: messenger)
    super.init()
    // Left by a demo that's gone with its process.
    if let root = Self.root, WidgetCopy.read(root)?.demo == true { clear() }
    channel.setMethodCallHandler { [weak self] call, result in self?.handle(call, result) }
    NotificationCenter.default.addObserver(
      self, selector: #selector(active), name: UIApplication.didBecomeActiveNotification, object: nil)
  }

  private func handle(_ call: FlutterMethodCall, _ result: @escaping FlutterResult) {
    let a = call.arguments as? [String: Any] ?? [:]
    switch call.method {
    case "ready":
      ready = true
      result(nil)
      let waiting = pending
      pending = []
      for (m, args) in waiting { channel.invokeMethod(m, arguments: args) }
    case "state":
      guard let root = Self.root else { return result(["count": 0, "none": Self.none]) }
      let empty = WidgetCopy.read(root) == nil
      WidgetCenter.shared.getCurrentConfigurations { r in
        let count = (try? r.get().count) ?? 0
        DispatchQueue.main.async {
          // Which friends they're for is only the widget's to know: the
          // first few get a map.
          result(["count": count, "acis": [String](), "maps": 4, "empty": empty, "none": Self.none, "locked": Self.defaults?.bool(forKey: WidgetCopy.lockedKey) ?? false, "add": false])
        }
      }
    case "put":
      put(a)
      result(nil)
    case "clear":
      clear()
      result(nil)
    case "locked":
      Self.defaults?.set(a["on"] as? Bool ?? false, forKey: WidgetCopy.lockedKey)
      WidgetCenter.shared.reloadAllTimelines()
      result(nil)
    // The app is open: it shows what became of a buzz itself.
    case "add", "buzzed": result(nil)
    default: result(FlutterMethodNotImplemented)
    }
  }

  private func put(_ a: [String: Any]) {
    guard let root = Self.root, let json = (a["json"] as? String)?.data(using: .utf8) else { return }
    var pictures: [(aci: String, kind: String, data: Data)] = []
    for (aci, face) in a["faces"] as? [String: FlutterStandardTypedData] ?? [:] { pictures.append((aci, "face", face.data)) }
    for (aci, looks) in a["maps"] as? [String: [String: FlutterStandardTypedData]] ?? [:] {
      for (look, png) in looks { pictures.append((aci, look, png.data)) }
    }
    do {
      try WidgetCopy.write(root, json: json, pictures: pictures)
      _ = ShareInbox.noBackup(root)
      WidgetCenter.shared.reloadAllTimelines()
    } catch {
      DebugLog.e("SGWidget", "couldn't leave the widgets' copy: \(error)")
    }
  }

  private func clear() {
    guard let root = Self.root else { return }
    try? FileManager.default.removeItem(at: root)
    WidgetCenter.shared.reloadAllTimelines()
  }

  private func send(_ method: String, _ args: [String: Any]) {
    if ready { channel.invokeMethod(method, arguments: args) } else { pending.append((method, args)) }
  }

  /// A widget's link: the map, on a friend. False if it isn't one.
  func opened(_ url: URL) -> Bool {
    guard let aci = WidgetCopy.friend(of: url) else { return false }
    send("open", ["aci": aci])
    return true
  }

  /// A widget's Buzz opened us. It may be left a moment after we're in front.
  @objc private func active() {
    takeBuzz()
    DispatchQueue.main.asyncAfter(deadline: .now() + 1) { [weak self] in self?.takeBuzz() }
  }

  private func takeBuzz() {
    guard let d = Self.defaults, let aci = WidgetCopy.takeBuzz(d) else { return }
    send("open", ["aci": aci])
    send("buzz", ["aci": aci])
  }
}
