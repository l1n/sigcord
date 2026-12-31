import Flutter
import UIKit

/// Linking, the parts only the phone can do ("signal_guilds/linking", see
/// lib/link_native.dart; docs/design/linking.md): whether Signal's app is
/// here, opening it, sharing the code, and staying awake while a code is
/// out. iOS suspends an app soon after another comes to the front, which is
/// just when Signal scans ours: a background task gives us about half a
/// minute more. We let go of it before that's up, as iOS ends an app that
/// is a moment late, and the person would come back to the first screen.
/// What Signal sends after that waits in the connection, if iOS leaves it
/// open, until they do.
final class LinkingChannel {
  private let channel: FlutterMethodChannel
  private let root: () -> UIViewController?
  /// A code is out.
  private var holding = false
  private var task = UIBackgroundTaskIdentifier.invalid
  /// Of the 30 seconds or so there are.
  private static let stay: TimeInterval = 25
  private var enough: Timer?
  private var watching: [NSObjectProtocol] = []

  init(messenger: FlutterBinaryMessenger, root: @escaping () -> UIViewController?) {
    self.root = root
    channel = FlutterMethodChannel(name: "signal_guilds/linking", binaryMessenger: messenger)
    channel.setMethodCallHandler { [weak self] call, result in self?.handle(call, result) }
    let center = NotificationCenter.default
    watching = [
      center.addObserver(forName: UIApplication.didEnterBackgroundNotification, object: nil, queue: .main) { [weak self] _ in self?.hold() },
      center.addObserver(forName: UIApplication.willEnterForegroundNotification, object: nil, queue: .main) { [weak self] _ in self?.letGo() },
    ]
  }

  deinit {
    watching.forEach(NotificationCenter.default.removeObserver)
  }

  private func handle(_ call: FlutterMethodCall, _ result: @escaping FlutterResult) {
    let args = call.arguments as? [String: Any] ?? [:]
    switch call.method {
    case "signal":
      // Info.plist's LSApplicationQueriesSchemes lets us ask.
      result(URL(string: "sgnl://linkdevice").map(UIApplication.shared.canOpenURL) ?? false)
    case "open":
      guard let url = (args["url"] as? String).flatMap(URL.init(string:)), url.scheme == "sgnl" else { return result(false) }
      UIApplication.shared.open(url, options: [:]) { result($0) }
    case "share":
      share(text: args["text"] as? String, picture: args["picture"] as? String, result)
    case "hold":
      holding = args["on"] as? Bool == true
      if !holding { letGo() }
      result(nil)
    default:
      result(FlutterMethodNotImplemented)
    }
  }

  /// iOS's share sheet, where Signal is one of the apps. Whether it was
  /// shared: closing the sheet leaves the person where they were.
  private func share(text: String?, picture: String?, _ result: @escaping FlutterResult) {
    var items: [Any] = []
    if let picture { items.append(URL(fileURLWithPath: picture)) }
    if let text, !text.isEmpty { items.append(text) }
    var top = root()
    while let over = top?.presentedViewController { top = over }
    guard !items.isEmpty, let top else {
      return result(FlutterError(code: "no_window", message: "There’s nothing to show the share sheet on.", details: nil))
    }
    let sheet = UIActivityViewController(activityItems: items, applicationActivities: nil)
    sheet.completionWithItemsHandler = { _, shared, _, error in
      if let error {
        DebugLog.e("SGLinking", "sharing the code failed: \(error)")
        result(FlutterError(code: "share", message: error.localizedDescription, details: nil))
      } else {
        result(shared)
      }
    }
    // An iPad shows it as a popover, which needs a place.
    if let pop = sheet.popoverPresentationController {
      pop.sourceView = top.view
      pop.sourceRect = CGRect(x: top.view.bounds.midX, y: top.view.bounds.midY, width: 0, height: 0)
      pop.permittedArrowDirections = []
    }
    top.present(sheet, animated: true)
  }

  private func hold() {
    guard holding, task == .invalid else { return }
    task = UIApplication.shared.beginBackgroundTask(withName: "Waiting for Signal to link") { [weak self] in
      // Before anything else: a line in the log already took too long.
      self?.letGo()
      DebugLog.i("SGLinking", "iOS's time was up")
    }
    enough = Timer.scheduledTimer(withTimeInterval: Self.stay, repeats: false) { [weak self] _ in
      self?.letGo()
      DebugLog.i("SGLinking", "let go: iOS may stop us now")
    }
    DebugLog.i("SGLinking", "held by a background task")
  }

  private func letGo() {
    enough?.invalidate()
    enough = nil
    guard task != .invalid else { return }
    UIApplication.shared.endBackgroundTask(task)
    task = .invalid
  }
}
