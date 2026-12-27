// The friend map with the phone's location (Location.swift), on the demo:
// the questions asked step by step (ours, iOS's "While Using", our
// background disclosure, iOS's "Change to Always Allow"), our pin following
// the simulated location while the app is open, and an On My Way trip that
// arrives with the app put away and suspended. (A phone wakes it only for
// the significant changes under a trip; the simulator also wakes it for
// standard updates, so that passes without them too. If iOS ends the app
// meanwhile, only they relaunch it.)
// `./dev itest ios location` (scripts/device-itest.sh), which erases the
// simulator first, so nothing has been allowed yet. The locations are in
// San Francisco's Marina, where the demo's recorded map tiles are
// (crates/guild-map/tests/fixtures).
import CoreLocation
import XCTest

final class LocationUITests: DemoUITestCase {
  override var shotPrefix: String { "itest-ios-location" }

  /// 220 m east of where the demo puts You (by the Palace of Fine Arts'
  /// lagoon), so the pin visibly moves to the phone's location.
  let start = (37.80200, -122.44520)
  /// 300 m north of `start`.
  let north = (37.80470, -122.44520)

  func move(to p: (Double, Double)) {
    XCUIDevice.shared.location = XCUILocation(location: CLLocation(latitude: p.0, longitude: p.1))
    print("SGLOC moved to \(p.0),\(p.1)")
  }

  /// The pin we're in, alone or beside a friend, by its identifier
  /// (map_pins.dart), not its words.
  var pin: XCUIElement { app.descendants(matching: .any).matching(identifier: "map-me").firstMatch }

  /// Waits until our pin's centre has gone from `from` as `far` says; returns
  /// where it is. (It shifts a little by itself: the demo's Ada walks past,
  /// and shares our pin while she's near.)
  func pinMoves(from: CGPoint, timeout: TimeInterval = 30, far: (CGPoint) -> Bool) -> CGPoint {
    let deadline = Date().addingTimeInterval(timeout)
    var at = from
    while Date() < deadline {
      if pin.exists {
        let f = pin.frame
        at = CGPoint(x: f.midX, y: f.midY)
        if far(at) { break }
      }
      sleep(1)
    }
    print("SGLOC pin \(from) -> \(at)")
    return at
  }

  func alertButton(_ name: String, timeout: TimeInterval = 10) -> Bool {
    let b = springboard.alerts.buttons[name]
    guard b.waitForExistence(timeout: timeout) else { return false }
    b.tap()
    return true
  }

  func testPermissionsPinAndTripInBackground() {
    move(to: start)
    launch()
    XCTAssertTrue(inChat("general", timeout: 30), app.debugDescription)
    tapSettled(app.buttons["Open navigation menu"])
    tapSettled(having("Friend Map"))
    XCTAssertTrue(having("Sharing").waitForExistence(timeout: 20), app.debugDescription)
    // The demo's own You, before anything is allowed.
    XCTAssertTrue(pin.waitForExistence(timeout: 10), "no pin of our own\n\(app.debugDescription)")
    let demoYou = CGPoint(x: pin.frame.midX, y: pin.frame.midY)
    shot("before")

    // Sharing with Ada again asks, one step at a time.
    tapSettled(having("Sharing"))
    tapSettled(labelled(app, "label CONTAINS 'Ada' AND label CONTAINS 'Precise'"))
    tapSettled(having("Stop sharing"))
    tapSettled(having("Sharing"))
    tapSettled(having("Share with someone"))
    tapSettled(labelled(app, "label CONTAINS 'Ada' AND label CONTAINS '555'"))
    tapSettled(having("Precise"))
    tapSettled(having("Share precisely with Ada"))
    XCTAssertTrue(having("Your location, while you use the app").waitForExistence(timeout: 10), app.debugDescription)
    shot("ask-ours")
    tapSettled(app.buttons["Continue"])
    XCTAssertTrue(alertButton("Allow While Using App"), "iOS didn't ask for while-in-use\n\(springboard.debugDescription)")
    XCTAssertTrue(having("Location in the background").waitForExistence(timeout: 10), "no background disclosure\n\(app.debugDescription)")
    XCTAssertTrue(having("Change to Always Allow").exists, "the disclosure doesn't say what iOS will ask")
    shot("disclosure")
    tapSettled(app.buttons["Continue"])
    XCTAssertTrue(alertButton("Change to Always Allow"), "iOS didn't offer Always\n\(springboard.debugDescription)")
    // The map again.
    XCTAssertTrue(having("Where I am").waitForExistence(timeout: 10))

    // Our pin goes to the phone's location (east of the demo's), then
    // follows it north.
    let east = pinMoves(from: demoYou) { $0.x - demoYou.x > 30 }
    XCTAssertGreaterThan(east.x - demoYou.x, 30, "the pin didn't go east to the phone's location")
    shot("pin-phone")
    move(to: north)
    let up = pinMoves(from: east) { east.y - $0.y > 40 }
    XCTAssertGreaterThan(east.y - up.y, 40, "the pin didn't follow the phone north")
    shot("pin-moved")

    // On My Way to a spot about 1.5 km away (zoomed out a step).
    // (The map's controls are tooltips, not buttons, to XCUITest.)
    tapSettled(labelled(app, "label == 'Zoom out'"))
    sleep(1)
    app.coordinate(withNormalizedOffset: CGVector(dx: 0.8, dy: 0.25)).press(forDuration: 1.2)
    let card = labelled(app, "label MATCHES %@", "-?[0-9]+\\.[0-9]+, -?[0-9]+\\.[0-9]+")
    XCTAssertTrue(card.waitForExistence(timeout: 5), "no card for the spot\n\(app.debugDescription)")
    let parts = card.label.split(separator: ",").map { Double($0.trimmingCharacters(in: .whitespaces)) ?? 0 }
    let spot = (parts[0], parts[1])
    print("SGLOC spot \(spot.0),\(spot.1)")
    tapSettled(having("On my way here"))
    // More people than the list has room for: she's searched for.
    tapSettled(app.textFields["Search people"])
    app.typeText("Ada")
    tapSettled(labelled(app, "label CONTAINS 'Ada' AND label CONTAINS '555'"))
    tapSettled(app.buttons["Start"])
    let bar = having("On my way to a spot on the map")
    XCTAssertTrue(bar.waitForExistence(timeout: 10), app.debugDescription)
    print("SGLOC trip: \(bar.label)")
    shot("trip")

    // The app put away; the phone gets there; iOS wakes the app for the
    // move, which ends the trip.
    XCUIDevice.shared.press(.home)
    // Until iOS suspends it, after the grace it gives any app.
    let suspended = app.wait(for: .runningBackgroundSuspended, timeout: 90)
    let ended = app.state == .notRunning
    print("SGLOC before the move: app state \(app.state.rawValue) (suspended: \(suspended))")
    move(to: spot)
    if ended {
      // iOS ended it meanwhile, as it may any suspended app. Only the
      // significant changes under the trip bring it back for the move (it
      // has no location background mode); the demo then starts afresh,
      // without the trip, so there's no arrival to see.
      let back = app.wait(for: .runningBackgroundSuspended, timeout: 120) || app.state == .runningBackground
      print("SGLOC ended in the background, relaunched for the move: \(back) (app state \(app.state.rawValue))")
      shot("relaunched")
      XCTAssertTrue(back, "iOS ended the app and didn't relaunch it for the move")
      return
    }
    let arrived = labelled(springboard, "identifier == 'NotificationShortLookView' AND label CONTAINS 'arrived'")
    let woke = arrived.waitForExistence(timeout: 120)
    print("SGLOC arrival in the background: \(woke ? arrived.label : "none") (app state \(app.state.rawValue))")
    shot("arrived")
    app.activate()
    XCTAssertTrue(having("Sharing").waitForExistence(timeout: 10))
    XCTAssertTrue(woke, "no arrival with the app in the background")
    XCTAssertFalse(bar.waitForExistence(timeout: 3), "the trip didn't end")

    // Turning the map off stops it all.
    tapSettled(having("Sharing"))
    tapSettled(having("Turn off the friend map"))
    XCTAssertTrue(having("See where your friends are").waitForExistence(timeout: 10), app.debugDescription)
    shot("off")
  }
}
