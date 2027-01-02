// App lock (docs/design/app-lock.md) with the simulator's own Face ID, on
// the demo (`./dev itest ios lock`, scripts/device-itest.sh, which enrols a
// face first): turned on in Settings, then what's there to see and to read
// while it's locked: at a start, come back to, in the app switcher, from a
// notification, and with a call ringing.
import XCTest

final class LockUITests: DemoUITestCase {
  override var shotPrefix: String { "itest-ios-lock" }

  /// The simulator's Face ID looks at a face: the one enrolled, or not.
  func face(_ ours: Bool) {
    sleep(2)
    let name = "com.apple.BiometricKit_Sim.pearl.\(ours ? "match" : "nomatch")"
    CFNotificationCenterPostNotification(CFNotificationCenterGetDarwinNotifyCenter(), CFNotificationName(name as CFString), nil, nil, true)
    sleep(2)
  }

  /// The demo's people and places: none may be found while it's locked.
  let chats = ["general", "memes", "Night Owls", "Ada", "Grace", "Linus", "Message #"]

  var lock: XCUIElement { having("sigcord is locked") }

  func onlyTheLock(_ when: String, but: [String] = []) {
    XCTAssertTrue(lock.waitForExistence(timeout: 20), "\(when): not locked\n\(app.debugDescription)")
    let tree = app.debugDescription
    for word in chats where !but.contains(word) {
      XCTAssertFalse(tree.contains(word), "\(when): \(word) in\n\(tree)")
    }
  }

  func open(_ when: String) {
    face(true)
    let gone = NSPredicate(format: "exists == false")
    expectation(for: gone, evaluatedWith: lock)
    waitForExpectations(timeout: 15) { XCTAssertNil($0, "\(when): still locked\n\(self.app.debugDescription)") }
  }

  /// Home, and back from there: locked, as it's set to "At once".
  func leaveAndComeBack() {
    XCUIDevice.shared.press(.home)
    sleep(2)
    app.activate()
  }

  /// The demo, App lock on and locking at once.
  func start(_ scene: String = "") {
    launch(scene)
    if !lock.waitForExistence(timeout: 5) {
      turnOn()
      // From Settings to the scene, whichever test is the first.
      launch(scene)
    }
    onlyTheLock("at the start")
    open("at the start")
  }

  /// Settings, Privacy & Safety.
  func privacyPage() {
    tapSettled(having("Open navigation menu"), timeout: 30)
    tapSettled(labelled(app, "label == 'Settings'"))
    let privacy = having("Privacy & Safety")
    for _ in 0..<6 where !(privacy.exists && privacy.isHittable) { app.swipeUp(velocity: .slow) }
    tapSettled(privacy)
  }

  /// By hand, which asks for the face.
  func turnOn() {
    privacyPage()
    let on = app.switches.matching(NSPredicate(format: "label CONTAINS 'App lock'")).firstMatch
    XCTAssertTrue(on.waitForExistence(timeout: 10), app.debugDescription)
    shot("settings-off")
    on.tap()
    // iOS's own question, once.
    let allow = springboard.alerts.buttons.matching(NSPredicate(format: "label == 'Allow' OR label == 'OK'")).firstMatch
    if allow.waitForExistence(timeout: 5) { allow.tap() }
    XCTAssertFalse(having("Lock by itself").exists, "on without the face")
    face(true)
    tapSettled(having("Lock by itself"))
    tapSettled(labelled(app, "label == 'At once'"))
    sleep(1)
    shot("settings-on")
  }

  func testAStartAndBack() {
    start()
    privacyPage()
    leaveAndComeBack()
    onlyTheLock("back")
    face(false)
    shot("not-ours")
    let cancel = springboard.buttons["Cancel"].firstMatch
    if cancel.waitForExistence(timeout: 3) { cancel.tap() }
    onlyTheLock("another face")
    sleep(1)
    shot("locked")
    app.buttons["Unlock"].tap()
    open("the button")
    XCTAssertTrue(having("Lock sigcord").exists, "as it was left\n\(app.debugDescription)")
    tapSettled(having("Lock sigcord"))
    onlyTheLock("Lock sigcord")

    app.terminate()
    app.launch()
    onlyTheLock("a start")
    shot("start")
    open("a start")
    XCTAssertTrue(inChat("general", timeout: 30), app.debugDescription)
    shot("open")
  }

  /// Straight from the app, and from Home: a blank card, and the chat back
  /// after choosing it. (What's on it is for the pictures: the switcher is
  /// SpringBoard's.)
  func testSwitcher() {
    start("dm")
    XCTAssertTrue(having("Message @Ada").waitForExistence(timeout: 30), app.debugDescription)
    shot("switcher-before")
    let bottom = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.998))
    let middle = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.55))
    bottom.press(forDuration: 0.05, thenDragTo: middle, withVelocity: .slow, thenHoldForDuration: 1)
    sleep(2)
    shot("switcher")
    XCTAssertFalse(springboard.debugDescription.contains("Message @Ada"))
    // The first only closes the switcher, back to the app: not away. After
    // the second the Home Screen's there before iOS says that we've gone.
    for _ in 0..<2 {
      XCUIDevice.shared.press(.home)
      sleep(2)
    }
    let away = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in self.app.state != .runningForeground }, object: nil)
    XCTAssertEqual(XCTWaiter.wait(for: [away], timeout: 20), .completed, "still in the switcher or the app")
    app.activate()
    onlyTheLock("from the switcher")
  }

  /// In iOS's file picker we're still in front, so it isn't away however
  /// long that takes. Left open and locked, it's gone: nothing was picked,
  /// and it opens again.
  func testFilePicker() {
    start()
    let browse = app.buttons["Browse"].firstMatch
    func pick() {
      tapSettled(app.buttons["Attach a file or start a poll"], timeout: 30)
      tapSettled(having("Upload a File"))
      XCTAssertTrue(browse.waitForExistence(timeout: 20), "no picker\n\(app.debugDescription)")
    }
    pick()
    sleep(5)
    XCTAssertFalse(lock.exists, "locked while picking")
    shot("picker")
    leaveAndComeBack()
    onlyTheLock("left with the picker open")
    XCTAssertFalse(browse.exists, app.debugDescription)
    open("left with the picker open")
    pick()
  }

  /// The notification says nothing of the message, and its tap goes to its
  /// chat once it's unlocked, not before.
  func testNotification() {
    start("notify-actions")
    XCUIDevice.shared.press(.home)
    let banner = springboard.descendants(matching: .any).matching(NSPredicate(format: "identifier == 'NotificationShortLookView' OR label CONTAINS 'Locked message'")).firstMatch
    XCTAssertTrue(banner.waitForExistence(timeout: 60), springboard.debugDescription)
    let said = banner.label
    print("SGITEST banner: \(said)")
    shot("banner")
    XCTAssertTrue(said.contains("Locked message"), said)
    banner.tap()
    onlyTheLock("from a notification")
    shot("from-a-notification")
    open("from a notification")
    let chat = said.contains("#memes") ? "memes" : "general"
    if said.contains("#") { XCTAssertTrue(inChat(chat), "\(said)\n\(app.debugDescription)") }
    shot("its-chat")
  }

  /// Ada calls with it locked and the question up: who it is and her
  /// buttons, nothing else, and answered there it's still locked.
  func testCall() {
    start("ring-later")
    leaveAndComeBack()
    onlyTheLock("before the call")
    XCTAssertTrue(having("Accept").waitForExistence(timeout: 60), app.debugDescription)
    sleep(1)
    onlyTheLock("ringing", but: ["Ada"])
    shot("ringing")
    app.buttons["Accept"].tap()
    let mic = springboard.alerts.buttons.matching(NSPredicate(format: "label == 'Allow' OR label == 'OK'")).firstMatch
    if mic.waitForExistence(timeout: 5) { mic.tap() }
    XCTAssertTrue(having("Connected").waitForExistence(timeout: 20), app.debugDescription)
    onlyTheLock("in the call", but: ["Ada"])
    shot("in-the-call")
    app.buttons["Hang Up"].tap()
    // "Call ended" stands there a moment.
    let gone = NSPredicate(format: "exists == false")
    expectation(for: gone, evaluatedWith: having("Ada"))
    waitForExpectations(timeout: 15)
    onlyTheLock("after the call")
  }
}
