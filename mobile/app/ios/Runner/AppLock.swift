import Flutter
import Intents
import LocalAuthentication
import UIKit

/// App lock and hiding sigcord in the app switcher, iOS's part
/// (docs/design/app-lock.md). Core decides (guild_core::app_lock, one for
/// the process, asked through sg_pure); the "signal_guilds/app_lock" channel
/// is Dart's (lib/app_lock.dart), which draws the lock. Here:
///
/// - core hears when the app goes to the background and comes back;
/// - the phone's own check is raised: Face ID, Touch ID, or its passcode;
/// - a blank page of ours stands over the app when iOS takes its picture
///   for the app switcher, and over a locked app coming back until Dart has
///   drawn the lock: what it showed last was a chat;
/// - what's open over the app (a picker, a file's preview) goes when it
///   locks.
///
/// Main thread only, but for `on`.
final class AppLock: NSObject {
  static let shared = AppLock()

  /// App lock is on: also asked where notifications are made (Notify.swift).
  var on: Bool { flag.withLock { isOn } }
  private var isOn = false
  private let flag = NSLock()

  /// Turned on or off (Notify.swift: its buttons).
  var turned: (() -> Void)?
  /// Before what's open over the app is closed: whoever waits for its
  /// answer gets one.
  var closing: [() -> Void] = []

  private let core: ([String: Any]) -> [String: Any]?
  private var view: [String: Any] = [:]
  /// Core has opened it: `view` is its own.
  private var opened = false
  /// Core gave no answer when it was last asked: to open it, or (`missed`)
  /// to something that happened with App lock on.
  private var refused = false
  private var missed = false
  private var channel: FlutterMethodChannel?
  private var root: () -> UIViewController? = { nil }
  private var inSight = false
  private var inCall = false
  private var cover: UIWindow?
  private var colour = UIColor.systemBackground
  /// Dart's lock is what's drawn: it needs no page over it.
  private var lockDrawn = false
  private var up: (id: Int, context: LAContext)?

  var locked: Bool { view["locked"] as? Bool ?? false }

  /// `core` answers, unless a test does.
  init(core: @escaping ([String: Any]) -> [String: Any]? = AppLock.pure) {
    self.core = core
    super.init()
  }

  /// At launch, before Dart and before anything's drawn.
  func start() {
    open()
    let center = NotificationCenter.default
    func on(_ name: Notification.Name, _ what: @escaping (AppLock) -> Void) {
      center.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in if let self { what(self) } }
    }
    on(UIApplication.willEnterForegroundNotification) { $0.came() }
    on(UIApplication.didBecomeActiveNotification) {
      // A start of the app has no "will enter the foreground".
      $0.came()
      $0.settle()
      $0.raise()
    }
    on(UIApplication.willResignActiveNotification) {
      // Behind the phone's own question isn't leaving.
      if $0.up == nil { $0.hide() }
    }
    on(UIApplication.didEnterBackgroundNotification) {
      $0.inSight = false
      $0.tell(["do": "out_of_sight"])
      // iOS takes the picture once this returns.
      $0.hide()
    }
  }

  /// Has core open it, unless it has. Refused, it counts as locked, as it
  /// may be on, and core is asked again at every turn. (Settings that can't
  /// be read don't refuse it: that's core's lock too, with its words. This
  /// is core itself not to be reached.)
  func open() {
    guard !opened else { return }
    let dir = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first?.appendingPathComponent("signal-guilds").path
    var answer = core(["method": "app_lock_start", "dir": dir ?? NSNull(), "os": "ios", "missed": missed])
    // Told in vain before. No answer again matters with App lock on.
    if let opens = answer, refused, inSight {
      answer = core(["method": "app_lock", "do": "in_sight", "call": inCall]) ?? (opens["on"] as? Bool == false ? opens : nil)
    }
    guard let v = answer else {
      refused = true
      view = AppLock.unopened
      flag.withLock { isOn = true }
      return
    }
    let again = refused
    (opened, refused, missed) = (true, false, false)
    follow(v)
    if again { say(v) }
  }

  /// How it counts while core hasn't opened it.
  private static let unopened: [String: Any] = ["on": true, "locked": true, "hide_switcher": true, "block_shots": true]

  func attach(messenger: FlutterBinaryMessenger, root: @escaping () -> UIViewController?) {
    self.root = root
    let channel = FlutterMethodChannel(name: "signal_guilds/app_lock", binaryMessenger: messenger)
    self.channel = channel
    channel.setMethodCallHandler { [weak self] call, result in
      guard let self else { return result(nil) }
      // Refused before, Dart may have had it opened since.
      self.open()
      let args = call.arguments as? [String: Any] ?? [:]
      switch call.method {
      // Dart told core something: our part of what follows.
      case "follow": if let v = self.ask(["do": "look"]) { self.follow(v) }
      // There's a call: its buttons are on the lock.
      case "call": self.inCall = args["on"] as? Bool ?? false
      // The lock is on the glass.
      case "drawn":
        self.lockDrawn = self.locked
        self.settle()
      case "colour":
        if let c = args["colour"] as? Int { self.colour = AppLock.colour(c) }
      // Android's Back.
      case "away": break
      default: return result(FlutterMethodNotImplemented)
      }
      result(nil)
    }
  }

  private func came() {
    guard !inSight else { return }
    inSight = true
    // The phone may have been given a passcode, or lost it, in Settings.
    _ = ask(["do": "able", "able": AppLock.secured() ? "yes" : "not_set_up"])
    tell(["do": "in_sight", "call": inCall])
  }

  // MARK: core

  private func ask(_ what: [String: Any]) -> [String: Any]? {
    open()
    let v = core(what.merging(["method": "app_lock"]) { a, _ in a })
    if v == nil, opened, on { shut() }
    return v
  }

  /// Core gave no answer to something that happened with App lock on. It may
  /// have been that we were left, and core still think it's open: so it
  /// counts as locked from now on, as one it didn't open (`open`), and is
  /// locked before core's word counts again. (With it off, all stays as it
  /// was: nobody's locked out by a fault that isn't about them.)
  private func shut() {
    let was = locked
    view = AppLock.unopened
    (opened, refused, missed) = (false, true, true)
    if !was { closeSheets() }
    settle()
    // No question of ours stays up.
    raise()
    say(["missed": true])
  }

  /// Something happened: do our part of what core says, and give Dart its.
  func tell(_ what: [String: Any]) {
    guard let v = ask(what) else { return }
    follow(v)
    say(v)
  }

  private func say(_ v: [String: Any]) {
    if let data = try? JSONSerialization.data(withJSONObject: v), let json = String(data: data, encoding: .utf8) {
      channel?.invokeMethod("view", arguments: json)
    }
  }

  private func follow(_ v: [String: Any]) {
    let was = locked, wasOn = isOn
    view = v
    flag.withLock { isOn = v["on"] as? Bool ?? false }
    if locked {
      if !was { closeSheets() }
    } else {
      lockDrawn = false
    }
    settle()
    raise()
    guard isOn != wasOn else { return }
    // iOS's suggestions name nobody, either (Notify.swift).
    if isOn { INInteraction.deleteAll(completion: nil) }
    turned?()
  }

  private static func pure(_ request: [String: Any]) -> [String: Any]? {
    guard let data = try? JSONSerialization.data(withJSONObject: request), let text = String(data: data, encoding: .utf8), let out = sg_pure(text) else { return nil }
    defer { sg_free(out) }
    let answer = String(cString: out).data(using: .utf8).flatMap { try? JSONSerialization.jsonObject(with: $0) as? [String: Any] }
    if let err = answer?["err"] { DebugLog.w("SGAppLock", "core refused: \(err)") }
    return answer?["ok"] as? [String: Any]
  }

  // MARK: the page over the app

  /// Over the app, if its picture is to be blank, or it's locked and
  /// something else is drawn.
  private func hide() {
    guard cover == nil, view["hide_switcher"] as? Bool ?? false, !lockDrawn, let bounds = root()?.view.window?.bounds else { return }
    let w = UIWindow(frame: bounds)
    w.windowScene = root()?.view.window?.windowScene
    // Over alerts and the keyboard, too.
    w.windowLevel = UIWindow.Level(rawValue: UIWindow.Level.alert.rawValue + 100)
    let page = UIViewController()
    page.view.backgroundColor = colour
    page.view.accessibilityViewIsModal = true
    w.rootViewController = page
    w.isHidden = false
    cover = w
    // VoiceOver would still find the chat behind it.
    root()?.view.accessibilityElementsHidden = true
  }

  /// Takes it away again, once there's nothing to hide: in front, and open
  /// or with the lock drawn.
  private func settle() {
    guard cover != nil, inSight, !locked || lockDrawn, UIApplication.shared.applicationState != .background else { return }
    cover?.isHidden = true
    cover = nil
    root()?.view.accessibilityElementsHidden = false
  }

  private func closeSheets() {
    guard let root = root(), root.presentedViewController != nil else { return }
    closing.forEach { $0() }
    root.dismiss(animated: false)
  }

  private static func colour(_ argb: Int) -> UIColor {
    UIColor(red: CGFloat((argb >> 16) & 0xFF) / 255, green: CGFloat((argb >> 8) & 0xFF) / 255, blue: CGFloat(argb & 0xFF) / 255, alpha: 1)
  }

  // MARK: the phone's own check

  /// The phone has a passcode. Anything else that stops a check isn't "no
  /// lock".
  private static func secured() -> Bool {
    var error: NSError?
    return LAContext().canEvaluatePolicy(.deviceOwnerAuthentication, error: &error) || error?.code != LAError.passcodeNotSet.rawValue
  }

  /// Raise the check core wants, once, with the app in front; take ours
  /// down when it wants none.
  private func raise() {
    let want = view["ask"] as? [String: Any]
    let id = want?["id"] as? Int
    if let up, up.id != id {
      self.up = nil
      up.context.invalidate()
    }
    guard let id, up == nil, UIApplication.shared.applicationState == .active else { return }
    let context = LAContext()
    up = (id, context)
    context.evaluatePolicy(.deviceOwnerAuthentication, localizedReason: want?["reason"] as? String ?? "") { [weak self] ok, error in
      DispatchQueue.main.async {
        guard let self else { return }
        // Still "up" till core has the next view: it isn't raised twice.
        self.tell(["do": "answer", "id": id, "answer": ok ? "yes" : AppLock.answer(error)])
      }
    }
  }

  private static func answer(_ error: Error?) -> String {
    guard let code = (error as? LAError)?.code else { return "later" }
    DebugLog.i("SGAppLock", "the check: \(code.rawValue)")
    switch code {
    case .userCancel, .appCancel, .systemCancel, .userFallback, .authenticationFailed, .invalidContext: return "no"
    case .passcodeNotSet: return "not_set_up"
    default: return "later"
    }
  }
}
