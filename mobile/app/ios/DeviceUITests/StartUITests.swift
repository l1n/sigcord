// The app linked as a release is (`./dev itest ios start`,
// scripts/device-itest.sh): what nothing in the app itself calls is stripped
// from it, as on a real iPhone. The simulator's usual build keeps
// everything, so it never showed that Dart looked up a function every
// release had lost, and both of the first screen's buttons only went grey.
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
    press("Just look around, no account needed", "demo") {
      let allow = springboard.alerts.buttons["Allow"]
      if allow.waitForExistence(timeout: 20) { allow.tap() }
      return inChat("general", timeout: 30)
    }
    shot("demo")
  }

  /// The library, the account's files and Signal's client all start before
  /// this step is there. It asks Signal for a code, which nobody scans;
  /// without a network it says so instead. Never neither.
  func testLinkAsksForACode() {
    press("Start with Signal", "link") { having("Which other screen do you have here?").waitForExistence(timeout: 30) }
    shot("which")
    // The simulator has no Signal, so another phone's comes first.
    tapSettled(having("My Signal is on another phone"))
    // guild_core::entry's words for the code, and for no way to get one.
    let code = having("The code, for the other phone"), no = having("Can’t reach Signal")
    for _ in 0..<60 where !code.exists && !no.exists { sleep(1) }
    shot("link")
    XCTAssertTrue(code.exists || no.exists, "neither a code nor why not\n\(app.debugDescription)")
    print("SGITEST link: \(code.exists ? "a code came" : "no code, and it says why")")
  }
}
