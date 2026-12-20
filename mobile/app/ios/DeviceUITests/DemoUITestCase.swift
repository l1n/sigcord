// What LocationUITests and BackSwipeUITests share: the app on the demo
// (SG_AUTODEMO), SpringBoard for the system's alerts, labels found through
// Flutter's semantics, and screenshots the script collects. Run by
// scripts/device-itest.sh (`./dev itest ios location`, `./dev itest ios
// back`), on a simulator of its own.
import XCTest

class DemoUITestCase: XCTestCase {
  let app = XCUIApplication(bundleIdentifier: "app.sigcord")
  let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
  var shots: String { ProcessInfo.processInfo.environment["SG_SHOTS"] ?? NSTemporaryDirectory() }
  /// The screenshots' names start with this ("itest-ios-location").
  var shotPrefix: String { "itest-ios" }

  override func setUp() {
    continueAfterFailure = false
  }

  override func tearDown() {
    app.terminate()
  }

  func shot(_ name: String) {
    let url = URL(fileURLWithPath: shots).appendingPathComponent("\(shotPrefix)-\(name).png")
    try? XCUIScreen.main.screenshot().pngRepresentation.write(to: url)
    print("SGITEST shot \(url.path)")
  }

  func labelled(_ root: XCUIElement, _ format: String, _ args: CVarArg...) -> XCUIElement {
    root.descendants(matching: .any).matching(NSPredicate(format: format, argumentArray: args)).firstMatch
  }

  /// The first element whose label contains `text`.
  func having(_ text: String) -> XCUIElement { labelled(app, "label CONTAINS %@", text) }

  /// Our app on the demo, opened with SG_OPEN (none: #general, and the
  /// question about notifications, allowed).
  func launch(_ open: String = "") {
    if !open.isEmpty { app.launchEnvironment["SG_OPEN"] = open }
    app.launch()
    if open.isEmpty || open.hasPrefix("notify-") {
      let allow = springboard.alerts.buttons["Allow"]
      if allow.waitForExistence(timeout: 20) { allow.tap() }
    }
  }

  /// The chat on screen, by its composer ("Message #general").
  func inChat(_ channel: String, timeout: TimeInterval = 15) -> Bool {
    having("Message #\(channel)").waitForExistence(timeout: timeout)
  }

  /// A swipe from the screen's left edge to the right, as iOS's back.
  func edgeSwipe() {
    let from = app.coordinate(withNormalizedOffset: CGVector(dx: 0, dy: 0.5)).withOffset(CGVector(dx: 3, dy: 0))
    let to = app.coordinate(withNormalizedOffset: CGVector(dx: 0.8, dy: 0.5))
    from.press(forDuration: 0.05, thenDragTo: to, withVelocity: .fast, thenHoldForDuration: 0)
    sleep(1)
  }

  /// Taps `e` once its frame stops moving (a sheet or tray still sliding
  /// would take the tap somewhere else).
  func tapSettled(_ e: XCUIElement, timeout: TimeInterval = 10) {
    XCTAssertTrue(e.waitForExistence(timeout: timeout), "no \(e) in\n\(app.debugDescription)")
    var last = e.frame
    for _ in 0..<10 {
      usleep(300_000)
      if e.frame == last { break }
      last = e.frame
    }
    e.tap()
  }
}
