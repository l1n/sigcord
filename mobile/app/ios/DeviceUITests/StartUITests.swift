// The app linked as a release is (`./dev itest ios start`,
// scripts/device-itest.sh): what nothing in the app itself calls is stripped
// from it, as on a real iPhone. The simulator's usual build keeps
// everything, so it never showed that Dart looked up a function every
// release had lost, and both of these buttons only went grey.
import XCTest

final class StartUITests: DemoUITestCase {
  override var shotPrefix: String { "itest-ios-start" }

  /// Presses `button`, and waits for `came`. What's there if it doesn't come
  /// is in the "-stuck" picture.
  func press(_ button: String, _ name: String, _ came: () -> Bool) {
    app.launch()
    tapSettled(app.buttons[button], timeout: 60)
    if !came() {
      shot("\(name)-stuck")
      XCTFail("\(button): nothing came of it\n\(app.debugDescription)")
    }
  }

  func testDemoOpens() {
    press("Try the demo server", "demo") {
      let allow = springboard.alerts.buttons["Allow"]
      if allow.waitForExistence(timeout: 20) { allow.tap() }
      return inChat("general", timeout: 30)
    }
    shot("demo")
  }

  /// The library, the account's files and Signal's client all start before
  /// this screen is there. It asks Signal for a code, which nobody scans;
  /// without a network it says so instead. Never neither.
  func testLinkAsksForACode() {
    press("Link your Signal account", "link") { labelled(app, "label == 'Link Signal'").waitForExistence(timeout: 30) }
    let code = having("then scan this code"), again = app.buttons["Try again"]
    for _ in 0..<60 where !code.exists && !again.exists { sleep(1) }
    shot("link")
    XCTAssertTrue(code.exists || again.exists, "neither a code nor an error\n\(app.debugDescription)")
    print("SGITEST link: \(code.exists ? "a code came" : "no code, and it says why")")
  }
}
