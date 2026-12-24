import Foundation

/// The share inbox: how the Share extension hands what was shared to the
/// app (see DESIGN.md, Sharing in from other apps). An extension can't run
/// the app's Flutter engine, or Signal, so it only copies the items into
/// the app group's container, a folder per share:
///
///     ShareInbox/<ms>-<uuid>/manifest.json
///     ShareInbox/<ms>-<uuid>/<n>/<file name>
///
/// It writes the folder as `.tmp-<ms>-<uuid>` and renames it when it's
/// complete, so the app never sees half a share. When the app comes to the
/// front it takes every share waiting: their files move into its own
/// outgoing cache (where a picked file goes), the folders are deleted, and
/// Dart's share picker gets the text, the files and how many couldn't come,
/// as Android's ShareActivity hands them over.
///
/// Foundation only: the extension, the app and `swift test` compile it.
enum ShareInbox {
  /// The Info.plist key (in both bundles) naming the app group.
  static let groupKey = "SGAppGroup"
  /// Android's limits (ShareActivity.kt): ten files, 100 MB each.
  static let maxFiles = 10
  static let maxBytes: Int64 = 100 * 1024 * 1024
  static let folder = "ShareInbox"
  static let manifestName = "manifest.json"
  /// A `.tmp-` folder this old was left by an extension that died.
  static let staleAfter: TimeInterval = 3600
  /// What the extension opens the app with (Runner's CFBundleURLTypes).
  /// It carries nothing: the share itself waits in the inbox.
  static let openURL = URL(string: "sigcord://share")!

  /// The inbox in `group`'s container; nil when this build isn't entitled
  /// to the group (simulator builds made without signing, for one).
  static func root(group: String?) -> URL? {
    guard let g = group, !g.isEmpty, !g.hasPrefix("$("),
      let dir = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: g)
    else { return nil }
    return dir.appendingPathComponent(folder, isDirectory: true)
  }

  /// Keep `dir`, made if it isn't there, and all in it out of iCloud's and
  /// Finder's backups (docs/design/encryption-at-rest.md, The phones' own
  /// backups). The mark is the folder's own, so one made again has lost
  /// it: marked at every start. Whether it took, read back.
  @discardableResult
  static func noBackup(_ dir: URL) -> Bool {
    var marked = URLResourceValues()
    marked.isExcludedFromBackup = true
    var url = dir
    try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    try? url.setResourceValues(marked)
    let now = try? URL(fileURLWithPath: dir.path).resourceValues(forKeys: [.isExcludedFromBackupKey])
    return now?.isExcludedFromBackup == true
  }

  /// A file name that stays in its folder (the same rules as the app's
  /// FilesChannel.safeName).
  static func safeName(_ name: String) -> String {
    var n = name.replacingOccurrences(of: "/", with: "_").replacingOccurrences(of: "\0", with: "_")
      .trimmingCharacters(in: .whitespacesAndNewlines)
    while n.hasPrefix(".") { n.removeFirst() }
    return n.isEmpty ? "file" : String(n.prefix(120))
  }

  /// Texts of one share in order, each once, a line each: a link that a
  /// text already holds ("Look: https://…" and the same link as an item)
  /// isn't repeated.
  static func joinText(_ parts: [String]) -> String {
    func isLink(_ s: String) -> Bool { s.contains("://") && !s.contains(where: \.isWhitespace) }
    var kept: [String] = []
    for p in parts.map({ $0.trimmingCharacters(in: .whitespacesAndNewlines) }) where !p.isEmpty {
      if kept.contains(where: { $0 == p || (isLink(p) && $0.contains(p)) }) { continue }
      kept.removeAll { isLink($0) && p.contains($0) }
      kept.append(p)
    }
    return kept.joined(separator: "\n")
  }

  /// The complete shares waiting, oldest first.
  static func waiting(root: URL) -> [String] {
    let fm = FileManager.default
    let names = (try? fm.contentsOfDirectory(atPath: root.path)) ?? []
    return names.filter { name in
      !name.hasPrefix(".") && fm.fileExists(atPath: root.appendingPathComponent(name).appendingPathComponent(manifestName).path)
    }.sorted()
  }

  /// Every share waiting, merged: texts joined, files moved into
  /// `outgoing/<uuid>/` (at most ten in all; the rest count as failed),
  /// and the inbox emptied. Nil if nothing was waiting.
  static func take(root: URL, outgoing: URL, now: Date = Date()) -> ShareTaken? {
    let fm = FileManager.default
    sweep(root: root, now: now)
    let ids = waiting(root: root)
    guard !ids.isEmpty else { return nil }
    var texts: [String] = []
    var files: [ShareTaken.File] = []
    var failed = 0
    for id in ids {
      let dir = root.appendingPathComponent(id, isDirectory: true)
      defer { try? fm.removeItem(at: dir) }
      guard let data = try? Data(contentsOf: dir.appendingPathComponent(manifestName)),
        let m = try? JSONDecoder().decode(ShareManifest.self, from: data), m.v == ShareManifest.version
      else {
        failed += 1
        continue
      }
      texts.append(m.text)
      failed += max(0, m.failed)
      for f in m.files {
        guard files.count < maxFiles, let src = inside(dir, f.path), let size = regularFileSize(src), size <= maxBytes else {
          failed += 1
          continue
        }
        let out = outgoing.appendingPathComponent(UUID().uuidString, isDirectory: true)
          .appendingPathComponent(safeName(f.name))
        do {
          try fm.createDirectory(at: out.deletingLastPathComponent(), withIntermediateDirectories: true)
          try fm.moveItem(at: src, to: out)
        } catch {
          failed += 1
          continue
        }
        files.append(ShareTaken.File(path: out.path, name: out.lastPathComponent, size: size, mime: f.mime))
      }
    }
    let text = texts.map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }.filter { !$0.isEmpty }.joined(separator: "\n")
    if text.isEmpty && files.isEmpty && failed == 0 { return nil }
    return ShareTaken(text: text, files: files, failed: failed)
  }

  /// Remove `.tmp-` folders older than an hour: an extension that was
  /// killed while copying leaves one behind.
  static func sweep(root: URL, now: Date) {
    let fm = FileManager.default
    for name in (try? fm.contentsOfDirectory(atPath: root.path)) ?? [] where name.hasPrefix(".tmp-") {
      let ms = Double(name.dropFirst(5).prefix { $0.isNumber }) ?? 0
      if now.timeIntervalSince1970 - ms / 1000 > staleAfter {
        try? fm.removeItem(at: root.appendingPathComponent(name))
      }
    }
  }

  /// `path` (from a manifest) inside `dir`, or nil if it would leave it.
  static func inside(_ dir: URL, _ path: String) -> URL? {
    guard !path.isEmpty, !path.hasPrefix("/"), !path.split(separator: "/").contains("..") else { return nil }
    let base = dir.resolvingSymlinksInPath().standardizedFileURL.path + "/"
    let url = dir.appendingPathComponent(path).resolvingSymlinksInPath().standardizedFileURL
    return url.path.hasPrefix(base) ? url : nil
  }

  /// The size of a plain file (not a folder or a link), or nil.
  static func regularFileSize(_ url: URL) -> Int64? {
    guard let a = try? FileManager.default.attributesOfItem(atPath: url.path),
      a[.type] as? FileAttributeType == .typeRegular
    else { return nil }
    return (a[.size] as? NSNumber)?.int64Value
  }
}

/// A share's manifest.json.
struct ShareManifest: Codable, Equatable {
  static let version = 1
  var v = ShareManifest.version
  /// When it was shared (ms since 1970).
  var created: Int64
  var text: String
  var files: [File]
  /// Items the extension couldn't take (over 100 MB, past the tenth,
  /// unreadable).
  var failed: Int

  struct File: Codable, Equatable {
    /// Relative to the share's folder: "<n>/<name>".
    var path: String
    var name: String
    var mime: String
    var size: Int64
  }
}

/// What the app takes from the inbox, for Dart's takeShare (the same shape
/// as Android's: text, files as the file picker answers, failed).
struct ShareTaken: Equatable {
  struct File: Equatable {
    var path: String
    var name: String
    var size: Int64
    var mime: String
  }
  var text: String
  var files: [File]
  var failed: Int

  var channelValue: [String: Any] {
    [
      "text": text,
      "files": files.map { ["path": $0.path, "name": $0.name, "size": $0.size, "mime": $0.mime] as [String: Any] },
      "failed": failed,
    ]
  }
}

/// The extension's side: one share, built up as its items load (on
/// whatever queues the item providers call back on) and committed once.
final class ShareWriter {
  let id: String
  private let root: URL
  private let tmp: URL
  private let created: Int64
  private let lock = NSLock()
  private var files: [(order: Int, file: ShareManifest.File)] = []
  private var texts: [(order: Int, text: String)] = []
  private var failures = 0
  private var done = false

  init(root: URL, now: Date = Date()) throws {
    created = Int64(now.timeIntervalSince1970 * 1000)
    id = String(format: "%013lld-%@", created, UUID().uuidString)
    self.root = root
    // Perhaps before the app ever ran.
    ShareInbox.noBackup(root)
    tmp = root.appendingPathComponent(".tmp-" + id, isDirectory: true)
    try FileManager.default.createDirectory(at: tmp, withIntermediateDirectories: true)
  }

  /// How many items couldn't be taken so far.
  var failed: Int {
    lock.lock()
    defer { lock.unlock() }
    return failures
  }

  /// Copy the file at `url` in as item `order` (its place in the share).
  /// A provider's file is gone once its callback returns, so this copies
  /// at once. False, counted as failed, if it's over 100 MB, not a plain
  /// file, or unreadable.
  @discardableResult
  func addFile(_ url: URL, order: Int, name: String, mime: String) -> Bool {
    guard let size = ShareInbox.regularFileSize(url), size <= ShareInbox.maxBytes else { return fail() }
    return store(order: order, name: name, mime: mime, size: size) { try FileManager.default.copyItem(at: url, to: $0) }
  }

  /// Bytes a provider handed over in memory (a picture, a text file).
  @discardableResult
  func addData(_ data: Data, order: Int, name: String, mime: String) -> Bool {
    guard Int64(data.count) <= ShareInbox.maxBytes else { return fail() }
    return store(order: order, name: name, mime: mime, size: Int64(data.count)) { try data.write(to: $0) }
  }

  func addText(_ text: String, order: Int) {
    let t = text.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !t.isEmpty else { return }
    lock.lock()
    texts.append((order, t))
    lock.unlock()
  }

  /// An item that couldn't be read at all.
  @discardableResult
  func fail() -> Bool {
    lock.lock()
    failures += 1
    lock.unlock()
    return false
  }

  private func store(order: Int, name: String, mime: String, size: Int64, write: (URL) throws -> Void) -> Bool {
    lock.lock()
    let over = done
    lock.unlock()
    // Cancelled, or committed already: a late item doesn't count.
    if over { return false }
    let safe = ShareInbox.safeName(name)
    let rel = "\(order)/\(safe)"
    let dst = tmp.appendingPathComponent(rel)
    do {
      try FileManager.default.createDirectory(at: dst.deletingLastPathComponent(), withIntermediateDirectories: true)
      try write(dst)
    } catch {
      return fail()
    }
    lock.lock()
    files.append((order, ShareManifest.File(path: rel, name: safe, mime: mime, size: size)))
    lock.unlock()
    return true
  }

  /// Write the manifest and put the share in the inbox under its own
  /// name. Past ten files, the rest are dropped and counted as failed.
  /// Nil (and nothing left behind) when there's no text and no file.
  func commit() throws -> ShareManifest? {
    lock.lock()
    defer { lock.unlock() }
    guard !done else { return nil }
    done = true
    let fm = FileManager.default
    let sorted = files.sorted { $0.order < $1.order }
    let kept = sorted.prefix(ShareInbox.maxFiles).map(\.file)
    for extra in sorted.dropFirst(ShareInbox.maxFiles) {
      try? fm.removeItem(at: tmp.appendingPathComponent(extra.file.path))
    }
    let m = ShareManifest(
      created: created,
      text: ShareInbox.joinText(texts.sorted { $0.order < $1.order }.map(\.text)),
      files: Array(kept),
      failed: failures + max(0, sorted.count - ShareInbox.maxFiles))
    if m.text.isEmpty && m.files.isEmpty {
      try? fm.removeItem(at: tmp)
      return nil
    }
    do {
      let enc = JSONEncoder()
      enc.outputFormatting = [.sortedKeys]
      try enc.encode(m).write(to: tmp.appendingPathComponent(ShareInbox.manifestName), options: .atomic)
      try fm.moveItem(at: tmp, to: root.appendingPathComponent(id, isDirectory: true))
    } catch {
      try? fm.removeItem(at: tmp)
      throw error
    }
    return m
  }

  /// Give up on this share (cancelled): nothing reaches the inbox.
  func discard() {
    lock.lock()
    done = true
    lock.unlock()
    try? FileManager.default.removeItem(at: tmp)
  }
}
