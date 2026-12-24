import Foundation
import XCTest

@testable import ShareInbox

/// The share inbox on the Mac: what the extension writes (manifest and
/// files), what the app takes from it, Android's limits, and the
/// extension's activation rule. Everything happens in a temporary folder
/// standing in for the app group's container.
final class ShareInboxTests: XCTestCase {
  private var tmp: URL!
  private var root: URL { tmp.appendingPathComponent("group/ShareInbox", isDirectory: true) }
  private var outgoing: URL { tmp.appendingPathComponent("app/tmp/outgoing", isDirectory: true) }
  private let fm = FileManager.default

  override func setUpWithError() throws {
    tmp = fm.temporaryDirectory.appendingPathComponent("sg-share-\(UUID().uuidString)", isDirectory: true)
    try fm.createDirectory(at: tmp, withIntermediateDirectories: true)
  }

  override func tearDownWithError() throws {
    try? fm.removeItem(at: tmp)
  }

  /// A file of `bytes` in the test folder, as a provider's temporary copy.
  private func source(_ name: String, _ bytes: Data) throws -> URL {
    let dir = tmp.appendingPathComponent("src/\(UUID().uuidString)", isDirectory: true)
    try fm.createDirectory(at: dir, withIntermediateDirectories: true)
    let url = dir.appendingPathComponent(name)
    try bytes.write(to: url)
    return url
  }

  private func inboxEntries() -> [String] { (try? fm.contentsOfDirectory(atPath: root.path)) ?? [] }

  // MARK: writing and taking

  func testTheInboxStaysOutOfBackupsEvenMadeAgain() throws {
    func out(_ u: URL) throws -> Bool? {
      try URL(fileURLWithPath: u.path).resourceValues(forKeys: [.isExcludedFromBackupKey]).isExcludedFromBackup
    }
    for _ in 0..<2 {
      _ = try ShareWriter(root: root)
      XCTAssertEqual(try out(root), true)
      try fm.removeItem(at: root)
      try fm.createDirectory(at: root, withIntermediateDirectories: true)
      XCTAssertEqual(try out(root), false)
    }
    XCTAssertTrue(ShareInbox.noBackup(tmp.appendingPathComponent("new/data")))
  }

  func testWrittenShareIsTakenWithItsTextAndFiles() throws {
    let photo = Data([0x89, 0x50, 0x4E, 0x47, 1, 2, 3])
    let pdf = try source("Report.pdf", Data(repeating: 7, count: 2048))
    let w = try ShareWriter(root: root, now: Date(timeIntervalSince1970: 1_765_800_000))
    // Items load in any order; the share keeps the order they were shared in.
    XCTAssertTrue(w.addFile(pdf, order: 2, name: "Report.pdf", mime: "application/pdf"))
    w.addText("https://example.org/page", order: 1)
    XCTAssertTrue(w.addData(photo, order: 0, name: "IMG_0001.png", mime: "image/png"))
    w.addText("Look at this", order: 3)
    XCTAssertEqual(inboxEntries(), [".tmp-" + w.id], "nothing is in the inbox until it's committed")
    XCTAssertEqual(ShareInbox.waiting(root: root), [])

    let m = try XCTUnwrap(try w.commit())
    XCTAssertEqual(inboxEntries(), [w.id])
    XCTAssertEqual(ShareInbox.waiting(root: root), [w.id])
    XCTAssertTrue(w.id.hasPrefix("1765800000000-"))
    XCTAssertEqual(m.files.map(\.name), ["IMG_0001.png", "Report.pdf"])
    XCTAssertEqual(m.text, "https://example.org/page\nLook at this")

    // The manifest's format: what the app reads (and a newer app must too).
    let json = try JSONSerialization.jsonObject(
      with: Data(contentsOf: root.appendingPathComponent(w.id).appendingPathComponent("manifest.json"))) as? [String: Any]
    XCTAssertEqual(json?["v"] as? Int, 1)
    XCTAssertEqual(json?["created"] as? Int64, 1_765_800_000_000)
    XCTAssertEqual(json?["failed"] as? Int, 0)
    XCTAssertEqual(json?["text"] as? String, "https://example.org/page\nLook at this")
    let files = try XCTUnwrap(json?["files"] as? [[String: Any]])
    XCTAssertEqual(files.map { $0["path"] as? String }, ["0/IMG_0001.png", "2/Report.pdf"])
    XCTAssertEqual(files.map { $0["mime"] as? String }, ["image/png", "application/pdf"])
    XCTAssertEqual(files.map { $0["size"] as? Int }, [photo.count, 2048])

    let taken = try XCTUnwrap(ShareInbox.take(root: root, outgoing: outgoing))
    XCTAssertEqual(taken.text, "https://example.org/page\nLook at this")
    XCTAssertEqual(taken.failed, 0)
    XCTAssertEqual(taken.files.map(\.name), ["IMG_0001.png", "Report.pdf"])
    XCTAssertEqual(taken.files.map(\.mime), ["image/png", "application/pdf"])
    XCTAssertEqual(taken.files.map(\.size), [Int64(photo.count), 2048])
    for f in taken.files {
      XCTAssertTrue(f.path.hasPrefix(outgoing.path + "/"), "moved into the app's outgoing cache, as a picked file")
    }
    XCTAssertEqual(try Data(contentsOf: URL(fileURLWithPath: taken.files[0].path)), photo)
    XCTAssertEqual(try Data(contentsOf: URL(fileURLWithPath: taken.files[1].path)), Data(repeating: 7, count: 2048))
    XCTAssertEqual(inboxEntries(), [], "the inbox is emptied as the app takes it")
    XCTAssertNil(ShareInbox.take(root: root, outgoing: outgoing), "taken once")
  }

  func testChannelValueHasAndroidsShape() throws {
    let t = ShareTaken(text: "hi", files: [.init(path: "/tmp/outgoing/x/a.jpg", name: "a.jpg", size: 3, mime: "image/jpeg")], failed: 2)
    let v = t.channelValue
    XCTAssertEqual(v["text"] as? String, "hi")
    XCTAssertEqual(v["failed"] as? Int, 2)
    let f = try XCTUnwrap((v["files"] as? [[String: Any]])?.first)
    XCTAssertEqual(f["path"] as? String, "/tmp/outgoing/x/a.jpg")
    XCTAssertEqual(f["name"] as? String, "a.jpg")
    XCTAssertEqual(f["size"] as? Int64, 3)
    XCTAssertEqual(f["mime"] as? String, "image/jpeg")
  }

  func testTextAloneIsAShare() throws {
    let w = try ShareWriter(root: root)
    w.addText("  just words \n", order: 0)
    XCTAssertEqual(try w.commit()?.text, "just words")
    let t = try XCTUnwrap(ShareInbox.take(root: root, outgoing: outgoing))
    XCTAssertEqual(t.text, "just words")
    XCTAssertEqual(t.files, [])
  }

  func testNothingToShareLeavesNothingBehind() throws {
    let w = try ShareWriter(root: root)
    w.addText("   ", order: 0)
    w.fail()
    XCTAssertNil(try w.commit())
    XCTAssertEqual(w.failed, 1)
    XCTAssertEqual(inboxEntries(), [])
    XCTAssertNil(ShareInbox.take(root: root, outgoing: outgoing))
  }

  func testDiscardedShareNeverArrives() throws {
    let w = try ShareWriter(root: root)
    XCTAssertTrue(w.addData(Data([1]), order: 0, name: "a.bin", mime: ""))
    w.discard()
    // An item that finishes loading after Cancel doesn't bring it back.
    XCTAssertFalse(w.addData(Data([2]), order: 1, name: "b.bin", mime: ""))
    XCTAssertNil(try w.commit())
    XCTAssertEqual(inboxEntries(), [])
  }

  // MARK: Android's limits

  func testFilesOver100MBAreRefusedAndCounted() throws {
    // A sparse file: 100 MB + 1 byte without writing them.
    let big = tmp.appendingPathComponent("big.mov")
    XCTAssertTrue(fm.createFile(atPath: big.path, contents: nil))
    let h = try FileHandle(forWritingTo: big)
    try h.truncate(atOffset: UInt64(ShareInbox.maxBytes) + 1)
    try h.close()
    let exact = tmp.appendingPathComponent("exact.mov")
    XCTAssertTrue(fm.createFile(atPath: exact.path, contents: nil))
    let h2 = try FileHandle(forWritingTo: exact)
    try h2.truncate(atOffset: UInt64(ShareInbox.maxBytes))
    try h2.close()

    let w = try ShareWriter(root: root)
    XCTAssertFalse(w.addFile(big, order: 0, name: "big.mov", mime: "video/quicktime"))
    XCTAssertTrue(w.addFile(exact, order: 1, name: "exact.mov", mime: "video/quicktime"), "100 MB itself is allowed")
    XCTAssertFalse(w.addFile(tmp.appendingPathComponent("missing.jpg"), order: 2, name: "missing.jpg", mime: "image/jpeg"))
    XCTAssertFalse(w.addFile(tmp, order: 3, name: "folder", mime: ""), "a folder isn't a file")
    let m = try XCTUnwrap(try w.commit())
    XCTAssertEqual(m.files.map(\.name), ["exact.mov"])
    XCTAssertEqual(m.failed, 3)
    let t = try XCTUnwrap(ShareInbox.take(root: root, outgoing: outgoing))
    XCTAssertEqual(t.files.map(\.size), [ShareInbox.maxBytes])
    XCTAssertEqual(t.failed, 3, "Dart's picker says how many couldn't come")
  }

  func testOnlyTenFilesGoThrough() throws {
    let w = try ShareWriter(root: root)
    for i in (0..<12).reversed() {
      XCTAssertTrue(w.addData(Data([UInt8(i)]), order: i, name: "f\(i).txt", mime: "text/plain"))
    }
    let m = try XCTUnwrap(try w.commit())
    XCTAssertEqual(m.files.map(\.name), (0..<10).map { "f\($0).txt" }, "the first ten, in the order shared")
    XCTAssertEqual(m.failed, 2)
    XCTAssertFalse(fm.fileExists(atPath: root.appendingPathComponent(w.id).appendingPathComponent("10").appendingPathComponent("f10.txt").path))
  }

  func testWaitingSharesAreMergedOldestFirstUpToTen() throws {
    let older = try ShareWriter(root: root, now: Date(timeIntervalSince1970: 100))
    older.addText("first", order: 0)
    for i in 0..<6 { older.addData(Data([1]), order: i + 1, name: "a\(i).jpg", mime: "image/jpeg") }
    let newer = try ShareWriter(root: root, now: Date(timeIntervalSince1970: 200))
    newer.addText("second", order: 0)
    for i in 0..<6 { newer.addData(Data([2]), order: i + 1, name: "b\(i).jpg", mime: "image/jpeg") }
    newer.fail()
    // Committed newest first: the order comes from when they were shared.
    XCTAssertNotNil(try newer.commit())
    XCTAssertNotNil(try older.commit())
    XCTAssertEqual(ShareInbox.waiting(root: root), [older.id, newer.id])

    let t = try XCTUnwrap(ShareInbox.take(root: root, outgoing: outgoing))
    XCTAssertEqual(t.text, "first\nsecond")
    XCTAssertEqual(t.files.map(\.name), (0..<6).map { "a\($0).jpg" } + (0..<4).map { "b\($0).jpg" })
    XCTAssertEqual(t.failed, 1 + 2, "the newer share's failure, and the two past the tenth")
    XCTAssertEqual(inboxEntries(), [], "the ones past the tenth are deleted too")
  }

  // MARK: what the app won't take

  func testHalfWrittenSharesWaitAndStaleOnesAreSwept() throws {
    let now = Date()
    let fresh = try ShareWriter(root: root, now: now.addingTimeInterval(-60))
    fresh.addText("still copying", order: 0)
    let dead = try ShareWriter(root: root, now: now.addingTimeInterval(-2 * 3600))
    dead.addData(Data([1]), order: 0, name: "x.jpg", mime: "image/jpeg")
    XCTAssertNil(ShareInbox.take(root: root, outgoing: outgoing, now: now))
    XCTAssertEqual(inboxEntries(), [".tmp-" + fresh.id], "an extension still copying keeps its folder; a dead one's is swept")
    XCTAssertNotNil(try fresh.commit())
    XCTAssertEqual(ShareInbox.take(root: root, outgoing: outgoing, now: now)?.text, "still copying")
  }

  func testManifestPathsCantLeaveTheirShare() throws {
    let dir = root.appendingPathComponent("0000000000001-AAAA", isDirectory: true)
    try fm.createDirectory(at: dir.appendingPathComponent("0"), withIntermediateDirectories: true)
    try Data([1]).write(to: dir.appendingPathComponent("0/ok.jpg"))
    let secret = tmp.appendingPathComponent("secret.txt")
    try Data("keep".utf8).write(to: secret)
    try fm.createSymbolicLink(at: dir.appendingPathComponent("0/link.txt"), withDestinationURL: secret)
    let m = ShareManifest(
      created: 1, text: "",
      files: [
        .init(path: "0/ok.jpg", name: "ok.jpg", mime: "image/jpeg", size: 1),
        .init(path: "../../secret.txt", name: "a.txt", mime: "text/plain", size: 4),
        .init(path: secret.path, name: "b.txt", mime: "text/plain", size: 4),
        .init(path: "0/link.txt", name: "c.txt", mime: "text/plain", size: 4),
        .init(path: "0/missing.jpg", name: "d.jpg", mime: "image/jpeg", size: 1),
      ],
      failed: 0)
    try JSONEncoder().encode(m).write(to: dir.appendingPathComponent("manifest.json"))
    let t = try XCTUnwrap(ShareInbox.take(root: root, outgoing: outgoing))
    XCTAssertEqual(t.files.map(\.name), ["ok.jpg"])
    XCTAssertEqual(t.failed, 4)
    XCTAssertEqual(try String(contentsOf: secret, encoding: .utf8), "keep", "nothing outside the share was moved")
    XCTAssertEqual(inboxEntries(), [])
  }

  func testUnreadableManifestCountsAsOneFailureAndIsCleared() throws {
    let dir = root.appendingPathComponent("0000000000001-BBBB", isDirectory: true)
    try fm.createDirectory(at: dir, withIntermediateDirectories: true)
    try Data("{not json".utf8).write(to: dir.appendingPathComponent("manifest.json"))
    let newer = root.appendingPathComponent("0000000000002-CCCC", isDirectory: true)
    try fm.createDirectory(at: newer, withIntermediateDirectories: true)
    try Data(#"{"v":99,"created":2,"text":"from the future","files":[],"failed":0}"#.utf8)
      .write(to: newer.appendingPathComponent("manifest.json"))
    let t = try XCTUnwrap(ShareInbox.take(root: root, outgoing: outgoing))
    XCTAssertEqual(t.failed, 2)
    XCTAssertEqual(t.text, "")
    XCTAssertEqual(inboxEntries(), [])
  }

  // MARK: small rules

  func testTextIsJoinedWithoutRepeatingALink() {
    XCTAssertEqual(ShareInbox.joinText(["Look: https://a.example/x", "https://a.example/x"]), "Look: https://a.example/x")
    XCTAssertEqual(ShareInbox.joinText(["https://a.example/x", "Look: https://a.example/x"]), "Look: https://a.example/x")
    XCTAssertEqual(ShareInbox.joinText(["Title", "https://a.example/x", "Title"]), "Title\nhttps://a.example/x")
    XCTAssertEqual(ShareInbox.joinText(["ok", "ok then"]), "ok\nok then", "only links are folded into a text")
    XCTAssertEqual(ShareInbox.joinText(["", "  "]), "")
  }

  func testSafeNames() {
    XCTAssertEqual(ShareInbox.safeName("IMG_0001.HEIC"), "IMG_0001.HEIC")
    XCTAssertEqual(ShareInbox.safeName("../../etc/passwd"), "_.._etc_passwd")
    XCTAssertEqual(ShareInbox.safeName(".hidden"), "hidden")
    XCTAssertEqual(ShareInbox.safeName("  "), "file")
    XCTAssertEqual(ShareInbox.safeName(String(repeating: "a", count: 300)).count, 120)
  }

  func testNoGroupMeansNoInbox() {
    XCTAssertNil(ShareInbox.root(group: nil))
    XCTAssertNil(ShareInbox.root(group: ""))
    XCTAssertNil(ShareInbox.root(group: "$(SG_APP_GROUP)"), "an unexpanded build setting")
  }

  // MARK: the activation rule

  /// The rule in Info.plist, as iOS evaluates it against what's shared.
  private func activationRule() throws -> NSPredicate {
    let plist = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
      .appendingPathComponent("Info.plist")
    let info = try XCTUnwrap(NSDictionary(contentsOf: plist))
    let ext = try XCTUnwrap(info["NSExtension"] as? [String: Any])
    let attrs = try XCTUnwrap(ext["NSExtensionAttributes"] as? [String: Any])
    return NSPredicate(format: try XCTUnwrap(attrs["NSExtensionActivationRule"] as? String))
  }

  private func offered(_ rule: NSPredicate, _ attachments: [[String]]) -> Bool {
    rule.evaluate(with: ["extensionItems": [["attachments": attachments.map { ["registeredTypeIdentifiers": $0] }]]])
  }

  func testActivationRuleTakesWhatAndroidTakesUpToTen() throws {
    let rule = try activationRule()
    // Android's filters: text/*, image/*, video/*, audio/*, application/*.
    XCTAssertTrue(offered(rule, [["public.plain-text"]]), "text")
    XCTAssertTrue(offered(rule, [["public.url"]]), "a link")
    XCTAssertTrue(offered(rule, [["public.heic", "public.jpeg"]]), "a photo")
    XCTAssertTrue(offered(rule, [["com.apple.quicktime-movie"]]), "a video")
    XCTAssertTrue(offered(rule, [["com.apple.m4a-audio"]]), "audio")
    XCTAssertTrue(offered(rule, [["public.mp3"]]), "audio")
    XCTAssertTrue(offered(rule, [["com.adobe.pdf"]]), "a document")
    XCTAssertTrue(offered(rule, [["public.zip-archive"]]), "any other file")
    XCTAssertTrue(offered(rule, [["public.url"], ["public.plain-text"]]), "a page and its title")
    XCTAssertTrue(offered(rule, Array(repeating: ["public.jpeg"], count: 10)), "ten photos")
    XCTAssertTrue(offered(rule, Array(repeating: ["public.jpeg"], count: 5) + Array(repeating: ["public.mpeg-4"], count: 5)))
    XCTAssertFalse(offered(rule, Array(repeating: ["public.jpeg"], count: 11)), "past ten, as Android's limit")
    XCTAssertFalse(offered(rule, []), "nothing")
  }
}
