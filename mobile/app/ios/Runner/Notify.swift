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
/// read, and Reply where we can post, as on Android (Notify.kt). The
/// presses reach Dart as "action" {kind, group, id, text}, queued until
/// Dart calls "takeActions". iOS starts the app in the background for a
/// press: a background task keeps it running until Dart has sent the reply
/// (or marked the chat read) and says so ("actionsDone", or the answer to
/// "action").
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

  init(messenger: FlutterBinaryMessenger, wake: @escaping () -> Void) {
    channel = FlutterMethodChannel(name: "signal_guilds/notify", binaryMessenger: messenger)
    self.wake = wake
    super.init()
    let center = UNUserNotificationCenter.current()
    // Set before launch finishes, so a press that launched us arrives.
    center.delegate = self
    center.setNotificationCategories(NotifyChannel.categories())
    channel.setMethodCallHandler { [weak self] call, result in self?.handle(call, result) }
  }

  /// Neither button opens the app: both are done in the background.
  static func categories() -> Set<UNNotificationCategory> {
    let read = UNNotificationAction(identifier: readAction, title: "Mark read", options: [])
    let reply = UNTextInputNotificationAction(
      identifier: replyAction, title: "Reply", options: [], textInputButtonTitle: "Send", textInputPlaceholder: "Message")
    return [
      UNNotificationCategory(identifier: chatCategory, actions: [read], intentIdentifiers: [], options: []),
      UNNotificationCategory(identifier: replyCategory, actions: [read, reply], intentIdentifiers: [], options: []),
    ]
  }

  private func handle(_ call: FlutterMethodCall, _ result: @escaping FlutterResult) {
    let args = call.arguments as? [String: Any] ?? [:]
    let center = UNUserNotificationCenter.current()
    switch call.method {
    case "request":
      center.requestAuthorization(options: [.alert, .sound, .badge]) { granted, _ in
        DispatchQueue.main.async { result(granted) }
      }
    case "show":
      show(args)
      result(nil)
    case "cancel":
      center.removeDeliveredNotifications(withIdentifiers: ["sg-\(args["id"] as? Int ?? 0)"])
      result(nil)
    case "launchTarget":
      result(launchTarget)
      launchTarget = nil
    // Mark read and Reply presses from before Dart was listening.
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

  private func show(_ args: [String: Any]) {
    let content = UNMutableNotificationContent()
    content.title = args["title"] as? String ?? ""
    content.body = args["body"] as? String ?? ""
    content.sound = .default
    let id = args["id"] as? Int ?? 0
    let group = args["group"] as? String
    // One stack per chat in Notification Center.
    if let g = group { content.threadIdentifier = g }
    content.userInfo = [
      "id": id, "group": group ?? "", "server": args["server"] as? String ?? "", "event": args["event"] as? String ?? "",
    ]
    var shown: UNNotificationContent = content
    if let g = group, let chat = Chat(args) {
      content.categoryIdentifier = chat.canReply ? NotifyChannel.replyCategory : NotifyChannel.chatCategory
      shown = NotifyChannel.communication(content, group: g, chat: chat)
    }
    UNUserNotificationCenter.current().add(UNNotificationRequest(identifier: "sg-\(id)", content: shown, trigger: nil)) { _ in }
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
  /// for its suggestions; it carries the sender and chat, not the text.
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
    interaction.donate(completion: nil)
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
    if let id = action["id"] as? Int {
      UNUserNotificationCenter.current().removeDeliveredNotifications(withIdentifiers: ["sg-\(id)"])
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
    for k in keys { waiting.removeValue(forKey: k)?() }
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
    if #available(iOS 14.0, *) {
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
    let event = info["event"] as? String ?? ""
    if kind == UNNotificationDefaultActionIdentifier && (!group.isEmpty || !event.isEmpty) {
      let target: [String: Any] = ["group": group, "server": info["server"] as? String ?? "", "event": event]
      launchTarget = target
      channel.invokeMethod("opened", arguments: target)
    }
    completionHandler()
  }
}
