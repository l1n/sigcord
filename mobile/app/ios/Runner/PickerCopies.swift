import Foundation

/// The Files picker's own copies (see docs/design/sending-files.md, Our own
/// copy of the files). iOS puts what's chosen in `tmp/<bundle id>-Inbox/`
/// for us to take, and leaves it there for good, a photo's with where it
/// was taken. So we move it on from there (FilesChannel.takeIn), and one we
/// don't take goes too. Core clears what's left at a start (client/picked.rs).
enum PickerCopies {
  static var dir: URL {
    URL(fileURLWithPath: NSTemporaryDirectory()).appendingPathComponent("\(Bundle.main.bundleIdentifier ?? "app")-Inbox", isDirectory: true)
  }

  /// `url` is one: right in that folder. Anywhere else it's the person's
  /// own file, only lent to us.
  static func has(_ url: URL, in dir: URL = PickerCopies.dir) -> Bool {
    let at = url.standardizedFileURL
    guard url.isFileURL, at.path != "/" else { return false }
    func real(_ u: URL) -> String { u.resolvingSymlinksInPath().standardizedFileURL.path }
    return real(at.deletingLastPathComponent()) == real(dir)
  }

  static func drop(_ url: URL, in dir: URL = PickerCopies.dir) {
    guard has(url, in: dir) else { return }
    do {
      try FileManager.default.removeItem(at: url)
    } catch CocoaError.fileNoSuchFile {
      // Taken.
    } catch {
      DebugLog.w("SGFiles", "the picker's copy stayed: \((error as NSError).code)")
    }
  }
}
