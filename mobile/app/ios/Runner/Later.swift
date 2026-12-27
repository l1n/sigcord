import Flutter
import UserNotifications

/// The "signal_guilds/later" channel (lib/scheduled_alarms.dart): a
/// reminder for each scheduled message, as core sends one only while it
/// runs, and iOS runs no app at a time of its choosing
/// (docs/design/scheduled-messages.md). iOS shows it at the time, whether
/// we run or not: "Scheduled message" and the chat, never what it says, in
/// core's words. Opened from it, or within the hour, core sends the message.
///
/// With the app in front core sends it itself, so nothing shows then
/// (Notify.swift's willPresent).
final class LaterChannel {
  static let prefix = "sg-later-"

  /// iOS keeps an app's 64 soonest; ours leave room.
  private static let most = 40

  private let channel: FlutterMethodChannel
  private var round = 0

  init(messenger: FlutterBinaryMessenger) {
    channel = FlutterMethodChannel(name: "signal_guilds/later", binaryMessenger: messenger)
    channel.setMethodCallHandler { [weak self] call, result in
      switch call.method {
      case "set":
        self?.set((call.arguments as? [String: Any])?["items"] as? [[String: Any]] ?? [])
        result(nil)
      // Whether a reminder would show.
      case "allowed":
        UNUserNotificationCenter.current().getNotificationSettings { s in
          let on = s.authorizationStatus != .denied && s.authorizationStatus != .notDetermined
          DispatchQueue.main.async { result(on) }
        }
      default: result(FlutterMethodNotImplemented)
      }
    }
  }

  /// What waits now, soonest first: {id, at, remind, title, body, group,
  /// server}. `remind`: its time, or later for one that's due and hasn't
  /// gone, should the app be left now (over an app in front none shows).
  private func set(_ all: [[String: Any]]) {
    round += 1
    let mine = round
    let items = all.prefix(LaterChannel.most).map { (id: LaterChannel.prefix + "\($0["id"] as? Int ?? 0)", item: $0) }
    let center = UNUserNotificationCenter.current()
    center.getPendingNotificationRequests { pending in
      center.getDeliveredNotifications { up in
        DispatchQueue.main.async { [weak self] in
          // Newer ones were said while iOS answered.
          guard let self, mine == self.round else { return }
          let kept = Set(items.map { $0.id })
          let gone = { (id: String) in id.hasPrefix(LaterChannel.prefix) && !kept.contains(id) }
          // Sent, put off or deleted: nothing to remind of.
          center.removePendingNotificationRequests(withIdentifiers: pending.map { $0.identifier }.filter(gone))
          center.removeDeliveredNotifications(withIdentifiers: up.map { $0.request.identifier }.filter(gone))
          for i in items { LaterChannel.add(i.id, i.item) }
        }
      }
    }
  }

  private static func add(_ id: String, _ item: [String: Any]) {
    let at = Date(timeIntervalSince1970: Double(item["remind"] as? Int ?? 0) / 1000)
    guard at > Date() else { return }
    let content = UNMutableNotificationContent()
    content.title = item["title"] as? String ?? ""
    content.body = item["body"] as? String ?? ""
    content.sound = .default
    content.threadIdentifier = "scheduled"
    // A tap opens the chat, as a message's does (Notify.swift).
    content.userInfo = ["group": item["group"] as? String ?? "", "server": item["server"] as? String ?? "", "event": ""]
    // A moment, not a wall time: in UTC, the clock or the time zone may
    // change in between.
    var utc = Calendar(identifier: .gregorian)
    utc.timeZone = TimeZone(secondsFromGMT: 0)!
    var when = utc.dateComponents([.year, .month, .day, .hour, .minute, .second], from: at)
    when.calendar = utc
    when.timeZone = utc.timeZone
    let trigger = UNCalendarNotificationTrigger(dateMatching: when, repeats: false)
    // Without permission to notify, iOS drops it: the list still says.
    UNUserNotificationCenter.current().add(UNNotificationRequest(identifier: id, content: content, trigger: trigger)) { error in
      if let error { DebugLog.w("SGLater", "no reminder: \(error.localizedDescription)") }
    }
  }
}
