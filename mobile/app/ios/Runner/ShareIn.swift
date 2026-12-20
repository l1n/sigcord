import Flutter
import UIKit

/// Shares from other apps on iOS (DESIGN.md, Sharing in from other apps).
/// The Share extension leaves them in the app group's share inbox
/// (Share/ShareInbox.swift) and opens us with sigcord://share. Whenever we
/// come to the front (launch included) with one waiting, Dart hears
/// "shareReady" on the files channel and asks for it with takeShare, which
/// FilesChannel answers from here: the same calls Android's MainActivity
/// answers, so the share lands in the same picker (lib/share_in.dart).
/// Until an account or the demo is open nobody asks, and it waits.
final class ShareInChannel: NSObject {
  /// The files channel, only to call Dart: FilesChannel answers its calls.
  private let channel: FlutterMethodChannel
  /// Takes run one at a time: the home screen asks at start and on
  /// shareReady, and only one of them may get the share.
  private static let queue = DispatchQueue(label: "sigcord.share-in")

  init(messenger: FlutterBinaryMessenger) {
    channel = FlutterMethodChannel(name: "signal_guilds/files", binaryMessenger: messenger)
    super.init()
    NotificationCenter.default.addObserver(
      self, selector: #selector(active), name: UIApplication.didBecomeActiveNotification, object: nil)
  }

  private static var root: URL? {
    ShareInbox.root(group: Bundle.main.object(forInfoDictionaryKey: ShareInbox.groupKey) as? String)
  }

  /// Back at the front (or just launched): tell Dart if a share waits. At
  /// launch Dart isn't listening yet; the home screen asks when it opens.
  @objc private func active() {
    ShareInChannel.queue.async { [weak self] in
      guard let root = ShareInChannel.root, !ShareInbox.waiting(root: root).isEmpty else { return }
      DispatchQueue.main.async { self?.channel.invokeMethod("shareReady", arguments: nil) }
    }
  }

  /// takeShare: every share waiting, its files moved into tmp/outgoing
  /// (where a picked file goes, so sending treats them alike) and the inbox
  /// emptied; nil if none. Dart deletes the files if the picker is closed.
  static func take(_ result: @escaping FlutterResult) {
    queue.async {
      var taken: [String: Any]?
      if let root = root {
        let outgoing = URL(fileURLWithPath: NSTemporaryDirectory()).appendingPathComponent("outgoing", isDirectory: true)
        let t = ShareInbox.take(root: root, outgoing: outgoing)
        if let t = t { DebugLog.i("SGShare", "took a share: \(t.files.count) file(s), \(t.failed) failed") }
        taken = t?.channelValue
      }
      DispatchQueue.main.async { result(taken) }
    }
  }
}
