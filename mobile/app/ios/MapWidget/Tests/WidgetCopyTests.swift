import XCTest

@testable import WidgetCopy

final class WidgetCopyTests: XCTestCase {
  /// As core writes it (friend_map/widget.rs), with what this doesn't read.
  private let json = """
    {"state":"friends","title":"","body":"","demo":false,"words":{"buzz":"Buzz","gone":"Not on your map now"},
     "friends":[{"aci":"a/../b","name":"Ada","line":"At home","aside":null,"distance":"1.2 km away","at":1000000,"can_buzz":true,"lat":1.0,"lon":2.0,"zoom":14.5},
                {"aci":"g","name":"Grace","line":"Walking","distance":null,"at":0,"can_buzz":false,"lat":null,"lon":null,"zoom":14.5}],
     "ages":[[0,"just now"],[45000,"as of 1 min ago"],[90000,"as of 2 min ago"]]}
    """.data(using: .utf8)!

  private func folder() -> URL {
    let d = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    addTeardownBlock { try? FileManager.default.removeItem(at: d) }
    return d
  }

  func testWhatIsWrittenIsRead() throws {
    let root = folder()
    XCTAssertNil(WidgetCopy.read(root))
    try WidgetCopy.write(root, json: json, pictures: [("a/../b", "face", Data([1])), ("g", "day", Data([2]))])
    let c = try XCTUnwrap(WidgetCopy.read(root))
    XCTAssertEqual(c.friends.map(\.name), ["Ada", "Grace"])
    XCTAssertEqual(c.friend(nil)?.name, "Ada")
    XCTAssertEqual(c.friend("g")?.name, "Grace")
    XCTAssertNil(c.friend("gone"))
    let face = WidgetCopy.file(root, "a/../b", "face")
    XCTAssertEqual(face.deletingLastPathComponent().path, root.path)
    XCTAssertEqual(try Data(contentsOf: face), Data([1]))
    // The next copy's pictures only.
    try WidgetCopy.write(root, json: json, pictures: [("g", "day", Data([3]))])
    XCTAssertFalse(FileManager.default.fileExists(atPath: face.path))
  }

  func testAges() throws {
    let c = try JSONDecoder().decode(WidgetCopy.self, from: json)
    let ada = c.friends[0]
    XCTAssertEqual(c.age(ada, at: Date(timeIntervalSince1970: 1000)), "just now")
    XCTAssertEqual(c.age(ada, at: Date(timeIntervalSince1970: 1050)), "as of 1 min ago")
    XCTAssertEqual(c.age(ada, at: Date(timeIntervalSince1970: 0)), "just now", "a clock behind")
    let m = WidgetCopy.moments(from: Date())
    XCTAssertEqual(m, m.sorted())
    XCTAssertLessThan(m.count, 60)
  }

  func testLinksOnlyOpenTheMap() {
    XCTAssertEqual(WidgetCopy.friend(of: WidgetCopy.link("a b&c")), "a b&c")
    XCTAssertEqual(WidgetCopy.friend(of: WidgetCopy.link("")), "")
    XCTAssertNil(WidgetCopy.friend(of: URL(string: "sigcord://share")!))
  }

  func testABuzzIsTakenOnceAndFresh() {
    let name = UUID().uuidString
    let d = UserDefaults(suiteName: name)!
    addTeardownBlock { d.removePersistentDomain(forName: name) }
    WidgetCopy.leaveBuzz(d, "ada")
    XCTAssertEqual(WidgetCopy.takeBuzz(d), "ada")
    XCTAssertNil(WidgetCopy.takeBuzz(d))
    WidgetCopy.leaveBuzz(d, "ada", now: Date(timeIntervalSinceNow: -120))
    XCTAssertNil(WidgetCopy.takeBuzz(d))
  }
}
