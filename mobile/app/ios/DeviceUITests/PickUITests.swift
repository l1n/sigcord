// The system's photo picker, opened by an on-device Flutter test (`./dev
// itest ios`, integration_test/media_pick_test.dart) that waits for its
// answer: this picks the picture or the video in it and leaves the app
// running. Flutter's tests can't reach the PHPicker (another process's UI);
// scripts/itest-pick.sh runs this when a test asks ("SGITEST pick photo").
// SG_PICK says which: photo or video, the newest of its kind (the script
// puts ours in Photos just before).
import XCTest

final class PickUITests: XCTestCase {
  override func setUp() {
    continueAfterFailure = false
  }

  func testPick() {
    let what = ProcessInfo.processInfo.environment["SG_PICK"] ?? "photo"
    let app = XCUIApplication(bundleIdentifier: "app.sigcord")
    // Not launched: the test's app, already showing the picker.
    app.activate()
    let kind = what == "video" ? "Video" : "Photo"
    let items = app.images.matching(NSPredicate(format: "identifier == 'PXGGridLayout-Info' AND label BEGINSWITH %@", kind))
    XCTAssertTrue(items.firstMatch.waitForExistence(timeout: 30), "no \(kind) in the PHPicker\n\(app.debugDescription)")
    sleep(1)
    // Out of process: not "hittable" to XCUITest, so tapped where they are.
    // The newest by the date in its label ("Photo, December 22, 2:28 AM";
    // an earlier year is spelled out), not by its place in the grid.
    let shown = items.allElementsBoundByIndex.filter { $0.frame.width > 0 && $0.frame.minY > 100 && $0.frame.maxY < app.frame.maxY - 40 }
    print("SGPICK \(kind): \(shown.map { $0.label })")
    guard let newest = shown.max(by: { taken($0.label) < taken($1.label) }), taken(newest.label) > .distantPast else {
      return XCTFail("no dated \(kind) on screen in the PHPicker\n\(app.debugDescription)")
    }
    print("SGPICK chose \(newest.label)")
    newest.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).tap()
    // One to choose: the picker closes with it.
    let gone = NSPredicate(format: "exists == false")
    expectation(for: gone, evaluatedWith: items.firstMatch)
    waitForExpectations(timeout: 15)
  }

  /// When a picker cell's label says it was taken; distantPast if it
  /// doesn't say.
  private func taken(_ label: String) -> Date {
    let re = try! NSRegularExpression(pattern: #"([A-Z][a-z]+ \d{1,2})(?:, (\d{4}))?, (\d{1,2}:\d{2}\s?[AP]M)"#)
    let ns = label as NSString
    guard let m = re.firstMatch(in: label, range: NSRange(location: 0, length: ns.length)) else { return .distantPast }
    let day = ns.substring(with: m.range(at: 1))
    let year = m.range(at: 2).location == NSNotFound ? String(Calendar.current.component(.year, from: Date())) : ns.substring(with: m.range(at: 2))
    let time = ns.substring(with: m.range(at: 3)).replacingOccurrences(of: "\u{202F}", with: " ")
    let f = DateFormatter()
    f.locale = Locale(identifier: "en_US_POSIX")
    f.dateFormat = "MMMM d, yyyy, h:mm a"
    return f.date(from: "\(day), \(year), \(time)") ?? .distantPast
  }
}
