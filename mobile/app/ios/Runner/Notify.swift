import Flutter
import Intents
import UIKit
import UserNotifications

/// The "signal_guilds/notify" channel (see lib/notify.dart): local
/// notifications for new messages, which guild-core has already filtered by
/// the user's settings. Tapping one tells Dart which chat ("opened"). Nothing
/// leaves the device.
///
/// A chat's notification is grouped by chat (threadIdentifier) and has Mark
/// As Read, and Reply where we can post, as on Android (Notify.kt). The
/// presses reach Dart as "action" {kind, group, id, text}, queued until
/// Dart calls "takeActions". iOS starts the app in the background for a
/// press: a background task keeps it running until Dart has sent the reply
/// or marked the chat read (saved, and told to our other devices and the
/// senders) and says so ("actionsDone", or the answer to "action").
///
/// It is also a communication notification (iOS 15+): the sender's photo,
/// or their coloured initial, with our icon as a badge. That needs the
/// Communication Notifications entitlement, which free (personal) teams
/// can't sign (see RunnerCommunication.entitlements); without it iOS shows
/// the plain notification.
final class NotifyChannel: NSObject, UNUserNotificationCenterDelegate {
  static let readAction = "read"
  static let replyAction = "reply"
  /// A chat's notification: Mark read only, or with Reply.
  static let chatCategory = "sg-chat"
  static let replyCategory = "sg-chat-reply"

  private let channel: FlutterMethodChannel
  /// Loads the Flutter view, which starts Dart (and Dart opens the account).
  private let wake: () -> Void
  /// A tap that launched the app, before Dart was listening.
  private var launchTarget: [String: Any]?
  /// Dart has asked for it, and hears of taps itself from then on.
  private var listening = false
  /// Dart has its "action" handler (it asked for [pending]).
  private var dartReady = false
  /// Presses from before Dart was listening, by press number.
  private var pending: [(press: Int, action: [String: Any])] = []
  /// Presses Dart has taken but not yet finished.
  private var taken: [Int] = []
  /// Each unfinished press's completion handler: iOS may suspend us once
  /// they have all run and the background task has ended.
  private var waiting: [Int: () -> Void] = [:]
  private var presses = 0
  private var task = UIBackgroundTaskIdentifier.invalid
  /// While Dart holds a notification back.
  private var holding: Hold?
  /// Since we were last in front, the background time has run out: iOS ends
  /// an app that begins a task then.
  private var spent = false
  /// Notifications are made, posted and taken down here, in order. On the
  /// main thread, the sender's photo (`updating(from:)`, a synchronous call
  /// into Intents, and the picture drawn) took seconds each under load, and
  /// held up everything else there.
  private let posting = DispatchQueue(label: "sigcord.notify.posting", qos: .userInitiated)

  init(messenger: FlutterBinaryMessenger, wake: @escaping () -> Void) {
    channel = FlutterMethodChannel(name: "signal_guilds/notify", binaryMessenger: messenger)
    self.wake = wake
    super.init()
    let center = UNUserNotificationCenter.current()
    // Set before launch finishes, so a press that launched us arrives.
    center.delegate = self
    center.setNotificationCategories(NotifyChannel.categories().union(NotifyChannel.askCategories()))
    AppLock.shared.turned = {
      center.setNotificationCategories(NotifyChannel.categories().union(NotifyChannel.askCategories()))
    }
    NotificationCenter.default.addObserver(forName: UIApplication.willEnterForegroundNotification, object: nil, queue: .main) { [weak self] _ in
      self?.spent = false
    }
    channel.setMethodCallHandler { [weak self] call, result in self?.handle(call, result) }
  }

  /// Neither button opens the app: both are done in the background. Their
  /// words are core's, as every app's notifications say them: asked of the
  /// library directly, as this runs before Dart does.
  static func categories() -> Set<UNNotificationCategory> {
    let words = coreButtons()
    // With App lock on, a button first has the phone unlocked.
    let first: UNNotificationActionOptions = AppLock.shared.on ? [.authenticationRequired] : []
    let read = UNNotificationAction(identifier: readAction, title: words["mark_read"] ?? "", options: first)
    let reply = UNTextInputNotificationAction(
      identifier: replyAction, title: words["reply"] ?? "", options: first, textInputButtonTitle: words["send"] ?? "",
      textInputPlaceholder: words["reply_placeholder"] ?? "")
    return [
      UNNotificationCategory(identifier: chatCategory, actions: [read], intentIdentifiers: [], options: []),
      UNNotificationCategory(identifier: replyCategory, actions: [read, reply], intentIdentifiers: [], options: []),
    ]
  }

  /// A friend map ask's answers are its buttons, in core's words, a
  /// category for each kind of ask. iOS wants each category known whenever
  /// the notification is looked at, so the last ones said are kept for the
  /// next start: {kind: [{id, label, opens}]}.
  static let askKey = "notify_asks"
  static let answerPrefix = "answer:"

  static func askCategories() -> Set<UNNotificationCategory> {
    let kept = UserDefaults.standard.dictionary(forKey: askKey) as? [String: [[String: Any]]] ?? [:]
    return Set(
      kept.map { kind, answers in
        UNNotificationCategory(
          identifier: "sg-ask-\(kind)",
          actions: answers.map {
            UNNotificationAction(
              identifier: answerPrefix + ($0["id"] as? String ?? ""), title: $0["label"] as? String ?? "",
              options: $0["opens"] as? Bool == true ? [.foreground] : [])
          }, intentIdentifiers: [], options: [])
      })
  }

  /// The category for an ask with these answers, made known if it's new.
  /// On `posting`.
  private static func askCategory(_ kind: String, _ answers: [[String: Any]]) -> String {
    var kept = UserDefaults.standard.dictionary(forKey: askKey) as? [String: [[String: Any]]] ?? [:]
    if !NSArray(array: kept[kind] ?? []).isEqual(to: answers) {
      kept[kind] = answers
      UserDefaults.standard.set(kept, forKey: askKey)
      UNUserNotificationCenter.current().setNotificationCategories(categories().union(askCategories()))
    }
    return "sg-ask-\(kind)"
  }

  /// The buttons' words from core (guild_core::notify_buttons, through
  /// sg_pure: Pure.h): {mark_read, reply, send, reply_placeholder}.
  static func coreButtons() -> [String: String] {
    guard let out = sg_pure(#"{"method":"notify_buttons"}"#) else { return [:] }
    defer { sg_free(out) }
    guard let data = String(cString: out).data(using: .utf8),
      let answer = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
      let words = answer["ok"] as? [String: String]
    else {
      DebugLog.w("notify", "core gave no notification buttons")
      return [:]
    }
    return words
  }

  private func handle(_ call: FlutterMethodCall, _ result: @escaping FlutterResult) {
    let args = call.arguments as? [String: Any] ?? [:]
    let center = UNUserNotificationCenter.current()
    switch call.method {
    // Another language was chosen in our Settings: the buttons, in it.
    case "words":
      center.setNotificationCategories(NotifyChannel.categories().union(NotifyChannel.askCategories()))
      result(nil)
    case "request":
      var options: UNAuthorizationOptions = [.alert, .sound, .badge]
      // The notification itests ask without sound (scripts/notify-itest.sh,
      // through the launch environment), so the Mac running them stays quiet.
      // Kept: iOS starts the app for a press without that environment, and
      // asking again with sound would turn it back on.
      let quiet = UserDefaults.standard
      if ProcessInfo.processInfo.environment["SG_NOTIFY_QUIET"] != nil { quiet.set(true, forKey: "notify_quiet") }
      if quiet.bool(forKey: "notify_quiet") { options.remove(.sound) }
      center.requestAuthorization(options: options) { granted, _ in
        DispatchQueue.main.async { result(granted) }
      }
    case "show":
      if args["away"] as? Bool == true, UIApplication.shared.applicationState == .active { return result(nil) }
      posting.async { NotifyChannel.show(args) }
      result(nil)
    // The last run's, of which Dart knows nothing (App lock).
    case "hush":
      let text = args["text"] as? String ?? ""
      let map = (args["map_title"] as? String ?? "", args["map_text"] as? String ?? "")
      posting.async { NotifyChannel.hush(text, map: map) }
      result(nil)
    case "cancel":
      let id = "sg-\(args["id"] as? Int ?? 0)"
      posting.async { center.removeDeliveredNotifications(withIdentifiers: [id]) }
      result(nil)
    // One is held back, or (0) none is any more: until it's up, iOS mustn't
    // suspend us, or it would come when we're next in front.
    case "hold":
      if let ms = args["ms"] as? Int, ms > 0 {
        hold(ms)
      } else if let done = holding {
        // Once it's up.
        holding = nil
        posting.async { done.end() }
      }
      result(nil)
    // What the system has up of ours, for the on-device tests.
    case "up":
      posting.async {
        let up = NotifyChannel.up().map { ["id": $0.request.content.userInfo["id"] as? Int ?? 0, "body": $0.request.content.body] as [String: Any] }
        DispatchQueue.main.async { result(up) }
      }
    // The icon's number: core's count (lib/app_badge.dart).
    case "setBadge":
      let n = args["count"] as? Int ?? 0
      if #available(iOS 16.0, *) {
        center.setBadgeCount(n) { _ in }
      } else {
        UIApplication.shared.applicationIconBadgeNumber = n
      }
      result(nil)
    case "launchTarget":
      listening = true
      result(launchTarget)
      launchTarget = nil
    // Mark read and Reply presses from before Dart was listening.
    // No account here any more: nothing says whom it knew (lib/shut.dart).
    case "forget":
      posting.async { center.removeAllDeliveredNotifications() }
      INInteraction.deleteAll(completion: nil)
      result(nil)
    case "takeActions":
      dartReady = true
      result(pending.map { $0.action })
      taken += pending.map { $0.press }
      pending.removeAll()
    // Dart has handled what "takeActions" gave it.
    case "actionsDone":
      let done = taken
      taken.removeAll()
      finish(done)
      result(nil)
    default:
      result(FlutterMethodNotImplemented)
    }
  }

  /// A background task of its own for each, so none is ever old: iOS ends an
  /// app that's still in one when its time is up, and a starved main thread
  /// may not get to it. So each also ends by itself, off the main thread.
  ///
  /// Only with time for all of the wait (and the few seconds iOS keeps for
  /// its warning); with less, what's held is shown now. "Unlimited" once
  /// the time was spent means something else keeps us running, a call's
  /// audio say, and the wait needs nothing from us.
  private func hold(_ ms: Int) {
    let app = UIApplication.shared
    if app.applicationState == .background {
      let left = app.backgroundTimeRemaining
      let unlimited = left > 86400
      if !unlimited && left < Double(ms) / 1000 + 8 { spent = true }
      if spent {
        holding?.end()
        holding = nil
        if !unlimited { channel.invokeMethod("showHeld", arguments: nil) }
        return
      }
    }
    let before = holding
    let mine = Hold()
    mine.task = app.beginBackgroundTask(withName: "Notification held back") { [weak self] in
      self?.spent = true
      // iOS's time is up (about 30 s in the background): show it now. Dart
      // says when it has ("hold" 0), and iOS waits only a moment.
      self?.channel.invokeMethod("showHeld", arguments: nil)
      DispatchQueue.global(qos: .userInitiated).asyncAfter(deadline: .now() + 2) { mine.end() }
    }
    holding = mine
    before?.end()
    DispatchQueue.global(qos: .userInitiated).asyncAfter(deadline: .now() + .milliseconds(ms + 3000)) { mine.end() }
  }

  /// One background task, ended once, from any thread.
  private final class Hold {
    var task = UIBackgroundTaskIdentifier.invalid
    private let lock = NSLock()

    func end() {
      lock.lock()
      defer { lock.unlock() }
      if task != .invalid { UIApplication.shared.endBackgroundTask(task) }
      task = .invalid
    }
  }

  /// On `posting`.
  private static func show(_ args: [String: Any]) {
    let content = UNMutableNotificationContent()
    content.title = args["title"] as? String ?? ""
    content.body = args["body"] as? String ?? ""
    content.sound = .default
    // No content.badge: SpringBoard applies a notification's number when
    // its banner is done (seconds later, or when we go to the background),
    // over a newer count from setBadge; the icon then stayed wrong, as
    // AppBadge sets only changes. setBadge alone keeps it (app_badge.dart).
    let id = args["id"] as? Int ?? 0
    // Less of the one that's up, in its place: into the list, with no sound
    // or banner. Nothing where none is (the user swept it away).
    if args["quiet"] as? Bool == true {
      guard up().contains(where: { $0.request.identifier == "sg-\(id)" }) else { return }
      content.sound = nil
      content.interruptionLevel = .passive
    }
    // News, but not worth either: into the list, whatever is up.
    if args["silent"] as? Bool == true {
      content.sound = nil
      content.interruptionLevel = .passive
    }
    let group = args["group"] as? String
    // One stack per chat in Notification Center, but for core's own.
    if let s = args["stack"] as? String ?? group { content.threadIdentifier = s }
    content.userInfo = [
      "id": id, "group": group ?? "", "server": args["server"] as? String ?? "", "event": args["event"] as? String ?? "",
    ]
    if let message = args["message"] as? Int { content.userInfo["message"] = message }
    if let map = args["map"] as? [String: Any], let aci = map["aci"] as? String {
      content.userInfo["map"] = aci
      content.threadIdentifier = "map-\(aci)"
      if let ask = map["ask"] as? String, let answers = map["answers"] as? [[String: Any]] {
        content.userInfo["ask"] = ask
        content.categoryIdentifier = askCategory(ask, answers)
      }
    }
    var shown: UNNotificationContent = content
    if let g = group, let chat = Chat(args) {
      // Locked: no buttons.
      content.categoryIdentifier = args["locked"] as? Bool == true ? "" : chat.canReply ? NotifyChannel.replyCategory : NotifyChannel.chatCategory
      shown = NotifyChannel.communication(content, group: g, chat: chat)
    }
    // Up before the next: taken down as soon as it's asked for, it could
    // still be on its way, and stay.
    waitFor { done in
      UNUserNotificationCenter.current().add(UNNotificationRequest(identifier: "sg-\(id)", content: shown, trigger: nil)) { _ in done(()) }
    }
  }

  /// Whatever is up says `text`, without buttons: posted before this
  /// process started, it can't be posted again by what's in it.
  private static func hush(_ text: String, map: (title: String, text: String)) {
    for n in up() {
      // A scheduled message's reminder says which chat, and no more.
      if n.request.identifier.hasPrefix(LaterChannel.prefix) { continue }
      guard let content = n.request.content.mutableCopy() as? UNMutableNotificationContent else { continue }
      content.body = text
      // The friend map's say it all in the title.
      if content.userInfo["map"] != nil { (content.title, content.body) = map }
      content.categoryIdentifier = ""
      content.sound = nil
      content.interruptionLevel = .passive
      waitFor { done in
        UNUserNotificationCenter.current().add(UNNotificationRequest(identifier: n.request.identifier, content: content, trigger: nil)) { _ in done(()) }
      }
    }
  }

  /// Ours that are up. On `posting`.
  private static func up() -> [UNNotification] {
    waitFor { UNUserNotificationCenter.current().getDeliveredNotifications(completionHandler: $0) } ?? []
  }

  /// What the center answers, on another queue; nil if it doesn't soon.
  @discardableResult
  private static func waitFor<T>(_ ask: (@escaping (T) -> Void) -> Void) -> T? {
    let done = DispatchSemaphore(value: 0)
    var answer: T?
    ask {
      answer = $0
      done.signal()
    }
    return done.wait(timeout: .now() + 5) == .success ? answer : nil
  }

  /// One message line of a chat's notification (lib/notify.dart's
  /// Notifier.conversation); an empty author is us.
  struct Msg {
    let author: String
    let name: String
    let initial: String
    let color: UInt32
    let avatar: Data?
  }

  /// What a chat's notification shows.
  struct Chat {
    let name: String
    let groupChat: Bool
    let canReply: Bool
    /// Its newest message from someone else, whose picture it shows.
    let sender: Msg?

    init?(_ args: [String: Any]) {
      guard let msgs = args["messages"] as? [[String: Any]] else { return nil }
      name = args["conversation"] as? String ?? ""
      groupChat = args["groupChat"] as? Bool ?? false
      canReply = args["canReply"] as? Bool ?? false
      sender = msgs.last { !($0["author"] as? String ?? "").isEmpty }.map {
        Msg(
          author: $0["author"] as? String ?? "",
          name: $0["name"] as? String ?? "",
          initial: $0["initial"] as? String ?? "?",
          color: UInt32(truncatingIfNeeded: ($0["color"] as? NSNumber)?.int64Value ?? 0xFF58_65F2),
          avatar: ($0["avatar"] as? FlutterStandardTypedData)?.data)
      }
    }
  }

  /// The sender's picture on the notification, with our icon as a badge:
  /// an incoming INSendMessageIntent. iOS keeps the donation on the device
  /// for its suggestions; it carries the sender and chat, not the text (and
  /// there's none with App lock on: they'd name them outside the app).
  /// Without the entitlement iOS refuses the update, or ignores it, and the
  /// plain notification shows.
  static func communication(_ content: UNMutableNotificationContent, group: String, chat: Chat) -> UNNotificationContent {
    guard let m = chat.sender else { return content }
    let image = INImage(imageData: face(m))
    let sender = INPerson(
      personHandle: INPersonHandle(value: m.author, type: .unknown), nameComponents: nil,
      displayName: m.name.isEmpty ? "Someone" : m.name, image: image, contactIdentifier: nil,
      customIdentifier: m.author, isMe: false, suggestionType: .none)
    let me = INPerson(
      personHandle: INPersonHandle(value: "me", type: .unknown), nameComponents: nil, displayName: "You", image: nil,
      contactIdentifier: nil, customIdentifier: "me", isMe: true, suggestionType: .none)
    // iOS shows a group's name only with more than one recipient.
    let intent = INSendMessageIntent(
      recipients: chat.groupChat ? [me, sender] : nil, outgoingMessageType: .outgoingMessageText, content: nil,
      speakableGroupName: chat.groupChat && !chat.name.isEmpty ? INSpeakableString(spokenPhrase: chat.name) : nil,
      conversationIdentifier: group, serviceName: nil, sender: sender, attachments: nil)
    intent.setImage(image, forParameterNamed: \.sender)
    let interaction = INInteraction(intent: intent, response: nil)
    interaction.direction = .incoming
    if !AppLock.shared.on { interaction.donate(completion: nil) }
    return (try? content.updating(from: intent)) ?? content
  }

  /// Their photo, or their initial on their colour (as Android draws it).
  static func face(_ m: Msg) -> Data {
    if let photo = m.avatar, UIImage(data: photo) != nil { return photo }
    let side: CGFloat = 128
    let format = UIGraphicsImageRendererFormat.default()
    format.scale = 1
    let c = m.color
    let color = UIColor(
      red: CGFloat((c >> 16) & 0xFF) / 255, green: CGFloat((c >> 8) & 0xFF) / 255, blue: CGFloat(c & 0xFF) / 255, alpha: 1)
    return UIGraphicsImageRenderer(size: CGSize(width: side, height: side), format: format).pngData { _ in
      color.setFill()
      UIBezierPath(ovalIn: CGRect(x: 0, y: 0, width: side, height: side)).fill()
      let attrs: [NSAttributedString.Key: Any] = [
        .font: UIFont.systemFont(ofSize: side * 0.45, weight: .semibold), .foregroundColor: UIColor.white,
      ]
      let text = m.initial as NSString
      let size = text.size(withAttributes: attrs)
      text.draw(at: CGPoint(x: (side - size.width) / 2, y: (side - size.height) / 2), withAttributes: attrs)
    }
  }

  // MARK: presses

  /// A Mark read or Reply press: to Dart now, or once it's listening.
  private func press(_ action: [String: Any], done: @escaping () -> Void) {
    presses += 1
    let n = presses
    waiting[n] = done
    if task == .invalid {
      // About 30 s: enough to start Dart, open the account and send.
      task = UIApplication.shared.beginBackgroundTask(withName: "Notification action") { [weak self] in
        self?.finish(nil)
      }
    }
    // As Android says it (PressHold.kt), for the itests and the debug log.
    DebugLog.i("SGNotify", "press \(n) held by a background task")
    if let id = action["id"] as? Int {
      posting.async { UNUserNotificationCenter.current().removeDeliveredNotifications(withIdentifiers: ["sg-\(id)"]) }
    }
    if dartReady {
      channel.invokeMethod("action", arguments: action) { [weak self] _ in self?.finish([n]) }
    } else {
      pending.append((n, action))
      wake()
    }
  }

  /// These presses are done (nil: all of them, as time is up).
  private func finish(_ done: [Int]?) {
    let keys = done ?? Array(waiting.keys)
    for k in keys {
      guard let handler = waiting.removeValue(forKey: k) else { continue }
      handler()
      DebugLog.i("SGNotify", done == nil ? "press \(k) let go undone: iOS's time is up" : "press \(k) done")
    }
    if waiting.isEmpty && task != .invalid {
      UIApplication.shared.endBackgroundTask(task)
      task = .invalid
    }
  }

  // Dart already skips the chat on screen, so show the rest while open too.
  func userNotificationCenter(
    _ center: UNUserNotificationCenter, willPresent notification: UNNotification,
    withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void
  ) {
    // We're in front, so core sends that message now (Later.swift).
    if notification.request.identifier.hasPrefix(LaterChannel.prefix) { return completionHandler([]) }
    if notification.request.content.interruptionLevel == .passive {
      completionHandler([.list])
    } else if #available(iOS 14.0, *) {
      completionHandler([.banner, .list, .sound])
    } else {
      completionHandler([.alert, .sound])
    }
  }

  func userNotificationCenter(
    _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse,
    withCompletionHandler completionHandler: @escaping () -> Void
  ) {
    let info = response.notification.request.content.userInfo
    let group = info["group"] as? String ?? ""
    let kind = response.actionIdentifier
    if kind == NotifyChannel.readAction || kind == NotifyChannel.replyAction {
      let text = (response as? UNTextInputNotificationResponse)?.userText.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
      guard !group.isEmpty, kind == NotifyChannel.readAction || !text.isEmpty else {
        completionHandler()
        return
      }
      var action: [String: Any] = ["kind": kind, "group": group, "id": info["id"] as? Int ?? 0]
      if kind == NotifyChannel.replyAction { action["text"] = text }
      DispatchQueue.main.async { self.press(action, done: completionHandler) }
      return
    }
    if let aci = info["map"] as? String {
      let ask = info["ask"] as? String ?? ""
      let answer = kind.hasPrefix(NotifyChannel.answerPrefix) ? String(kind.dropFirst(NotifyChannel.answerPrefix.count)) : nil
      let kept = UserDefaults.standard.dictionary(forKey: NotifyChannel.askKey) as? [String: [[String: Any]]] ?? [:]
      let opens = kept[ask]?.first { $0["id"] as? String == answer }?["opens"] as? Bool ?? false
      if let answer, !opens {
        let action: [String: Any] = ["kind": "map", "aci": aci, "ask": ask, "answer": answer, "id": info["id"] as? Int ?? 0]
        DispatchQueue.main.async { self.press(action, done: completionHandler) }
        return
      }
      if kind != UNNotificationDismissActionIdentifier {
        var map: [String: Any] = ["aci": aci, "ask": ask]
        if let answer { map["answer"] = answer }
        open(["map": map])
      }
      completionHandler()
      return
    }
    let event = info["event"] as? String ?? ""
    if kind == UNNotificationDefaultActionIdentifier && (!group.isEmpty || !event.isEmpty) {
      var target: [String: Any] = ["group": group, "server": info["server"] as? String ?? "", "event": event]
      if let message = info["message"] as? Int { target["message"] = message }
      open(target)
    }
    completionHandler()
  }

  private func open(_ target: [String: Any]) {
    // Once: both ways, the tap that launched us was told twice (Flutter
    // keeps the first message for a listener that comes later).
    if listening { channel.invokeMethod("opened", arguments: target) } else { launchTarget = target }
  }
}
