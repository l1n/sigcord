import Foundation

/// The debug log (docs/design/debug-log.md). Rust's guild-log writes it,
/// scrubbed, to Library/Caches/Logs/sigcord, and hands each line to the
/// unified log too (Xcode's console). Started first thing (AppDelegate),
/// before Dart, linking or the Signal connection, so their trouble is in
/// it. Swift's warnings go in through here; if it couldn't start, to the
/// system log alone, as before.
enum DebugLog {
  private static var on = false

  static func start() {
    if on { return }
    let caches = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask).first
      ?? URL(fileURLWithPath: NSTemporaryDirectory())
    let dir = caches.appendingPathComponent("Logs/sigcord", isDirectory: true)
    let info = Bundle.main.infoDictionary ?? [:]
    let app = "\(info["CFBundleShortVersionString"] as? String ?? "?") (\(info["CFBundleVersion"] as? String ?? "?"))"
    guard let data = try? JSONSerialization.data(withJSONObject: ["dir": dir.path, "app": app]),
          let config = String(data: data, encoding: .utf8)
    else { return }
    on = sg_log_init(config)
    if !on { NSLog("sigcord: no debug log") }
  }

  static func e(_ tag: String, _ msg: String) { log(1, tag, msg) }
  static func w(_ tag: String, _ msg: String) { log(2, tag, msg) }
  static func i(_ tag: String, _ msg: String) { log(3, tag, msg) }

  private static func log(_ level: Int32, _ tag: String, _ msg: String) {
    if on {
      sg_log(level, tag, msg)
    } else {
      NSLog("%@: %@", tag, msg)
    }
  }
}
