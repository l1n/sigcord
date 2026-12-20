// A chat notification's Mark read and Reply, pressed for real in SpringBoard
// on the simulator, with the app in the background and after it was
// terminated (iOS then starts it in the background for the press). Run by
// scripts/notify-itest.sh (`./dev itest ios notify`), on the demo
// (SG_AUTODEMO) with SG_OPEN=notify-actions or notify-fail (lib/home.dart).
//
// Notification Center's cells take no long press from XCUITest on iOS 26,
// so the buttons come from long-pressing a banner: the app posts one for
// each new message in #general while #announcements is open, and keeps
// running for a while once it's in the background.
import XCTest

final class NotifyUITests: XCTestCase {
  let app = XCUIApplication(bundleIdentifier: "app.sigcord")
  let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
  var shots: String { ProcessInfo.processInfo.environment["SG_SHOTS"] ?? NSTemporaryDirectory() }

  override func setUp() {
    continueAfterFailure = false
  }

  override func tearDown() {
    app.terminate()
  }

  // MARK: helpers

  func shot(_ name: String) {
    let url = URL(fileURLWithPath: shots).appendingPathComponent("itest-ios-notify-\(name).png")
    try? XCUIScreen.main.screenshot().pngRepresentation.write(to: url)
    print("SGITEST shot \(url.path)")
  }

  func labelled(_ root: XCUIElement, _ format: String, _ args: CVarArg...) -> XCUIElement {
    root.descendants(matching: .any).matching(NSPredicate(format: format, argumentArray: args)).firstMatch
  }

  /// Our app on the demo, opened with SG_OPEN, notifications allowed.
  func launch(_ open: String) {
    app.launchEnvironment["SG_OPEN"] = open
    app.launch()
    let allow = springboard.alerts.buttons["Allow"]
    if allow.waitForExistence(timeout: 20) { allow.tap() }
    // notify-actions opens #announcements, so #general's messages notify.
    XCTAssertTrue(labelled(app, "label CONTAINS 'Message #announcements'").waitForExistence(timeout: 30), app.debugDescription)
    print("SGNOTIFY launched: pid \(pid)")
  }

  var banners: XCUIElementQuery {
    springboard.descendants(matching: .any).matching(NSPredicate(format: "identifier == 'NotificationShortLookView'"))
  }

  /// Long-presses the next banner of `chat` (whose text also matches
  /// `matching`, a regular expression) until its buttons show; returns its
  /// title and its whole text ("SIGCORD, now, <title>, <body>").
  @discardableResult
  func expandBanner(_ chat: String, matching: String = ".*", timeout: TimeInterval = 120) -> (title: String, text: String) {
    let read = springboard.buttons["Mark read"]
    let deadline = Date().addingTimeInterval(timeout)
    let p = NSPredicate(format: "identifier == 'NotificationShortLookView' AND label CONTAINS %@ AND label MATCHES %@", chat, "(?s)" + matching)
    while Date() < deadline {
      let banner = springboard.descendants(matching: .any).matching(p).firstMatch
      guard banner.waitForExistence(timeout: 10) else { continue }
      let text = banner.label
      banner.press(forDuration: 1.5)
      // A banner replaced under the finger takes the press as a tap, which
      // opens the app: back out and wait for the next one.
      if app.state == .runningForeground {
        print("SGNOTIFY opened the app by mistake; again")
        XCUIDevice.shared.press(.home)
        continue
      }
      if read.waitForExistence(timeout: 4) {
        let title = springboard.buttons["NotificationTitle"].firstMatch.label
        print("SGNOTIFY expanded: \(title) | \(text)")
        return (title, text)
      }
    }
    XCTFail("no banner of \(chat) matching \(matching) to expand:\n\(springboard.debugDescription)")
    return ("", "")
  }

  /// Reply's field: types `text` and sends it. `meanwhile` runs between
  /// the field showing and the typing (to terminate the app).
  func reply(_ text: String, meanwhile: () -> Void = {}) {
    springboard.buttons["Reply"].tap()
    // The keyboard's first-time tip, on a fresh simulator.
    let tip = springboard.buttons["Continue"]
    if tip.waitForExistence(timeout: 3) { tip.tap() }
    let field = labelled(springboard, "placeholderValue == 'Message'")
    XCTAssertTrue(field.waitForExistence(timeout: 5), springboard.debugDescription)
    shot("reply-field")
    meanwhile()
    springboard.typeText(text)
    springboard.buttons["Send"].tap()
  }

  /// No "Couldn't send your reply" for `seconds`.
  func noFailure(_ seconds: TimeInterval = 10) {
    let failed = banners.matching(NSPredicate(format: "label CONTAINS 'send your reply'")).firstMatch
    XCTAssertFalse(failed.waitForExistence(timeout: seconds), "the reply failed: \(failed.label)")
  }

  /// Taps `e` in the app once no banner is up: one over the top of the
  /// screen takes the tap (and opens its chat).
  func tapClear(_ e: XCUIElement) {
    for _ in 0..<20 where banners.count > 0 { sleep(1) }
    e.tap()
  }

  /// The app's process, from XCUITest's description of it ("pid: 123").
  var pid: String {
    let d = app.debugDescription
    guard let r = d.range(of: #"pid: \d+"#, options: .regularExpression) else { return "?" }
    return String(d[r].dropFirst(5))
  }

  /// The channel list's row for `channel`: its name, then its count if
  /// any ("memes\n4", "general\n@1"); not the chat's header.
  func row(_ channel: String) -> XCUIElement {
    labelled(app, "label MATCHES %@", "\(channel)(\n@?[0-9]+)?")
  }

  /// Back to the app; the channel list's unread count for `channel` (0: none
  /// shown). With `atMost`, waits up to `wait` seconds for it to get there.
  func unreadInList(_ channel: String, atMost: Int = .max, wait: TimeInterval = 0) -> Int {
    let was = app.state.rawValue
    app.activate()
    print("SGNOTIFY in front: pid \(pid) (state was \(was))")
    let menu = app.buttons["Open navigation menu"]
    let row = row(channel)
    // The list may be open already; a tap while the chat settles can miss.
    let deadline = Date().addingTimeInterval(30)
    while !row.exists && Date() < deadline {
      if menu.exists { tapClear(menu) }
      _ = row.waitForExistence(timeout: 4)
    }
    if !row.exists { shot("no-row-\(channel)") }
    XCTAssertTrue(row.exists, app.debugDescription)
    func count() -> Int {
      let parts = row.label.split(separator: "\n")
      return parts.count < 2 ? 0 : Int(parts[1].trimmingCharacters(in: CharacterSet(charactersIn: "@"))) ?? 0
    }
    let until = Date().addingTimeInterval(wait)
    var n = count()
    while n > atMost && Date() < until {
      sleep(1)
      n = count()
    }
    print("SGNOTIFY row: \(row.label.replacingOccurrences(of: "\n", with: " | "))")
    return n
  }

  func openChannel(_ channel: String) {
    tapClear(row(channel))
    XCTAssertTrue(labelled(app, "label CONTAINS %@", "Message #\(channel)").waitForExistence(timeout: 10))
    toPresent()
  }

  /// A chat opened unread starts at its NEW line; newer (our reply) is further down.
  func toPresent() {
    let jump = labelled(app, "label CONTAINS 'Jump to present'")
    if jump.waitForExistence(timeout: 2) { tapClear(jump) }
  }

  /// #general gets a bot's message every ten seconds or so: a few unread
  /// first, so a chat read after is told apart.
  func letUnreadPileUp() { sleep(35) }

  func token(_ what: String) -> String { "\(what)-\(Int(Date().timeIntervalSince1970) % 100000)" }

  // MARK: the app in the background

  func testReplyInBackground() {
    launch("notify-actions")
    XCUIDevice.shared.press(.home)
    letUnreadPileUp()
    let shown = expandBanner("#general")
    // The plain notification (no communication entitlement): the chat
    // ("@ " first when it mentions you), then who said what.
    XCTAssertTrue(shown.title.hasSuffix("#general · Night Owls"), shown.title)
    XCTAssertNotNil(shown.text.range(of: #"Night Owls, [A-Z][a-z]+: .+"#, options: .regularExpression), shown.text)
    shot("bg-expanded")
    let text = token("bg-reply")
    reply(text)
    noFailure(5)
    // Read by the reply; a bot posts every few seconds, so a new one or two.
    XCTAssertLessThanOrEqual(unreadInList("general"), 2, "read once replied")
    openChannel("general")
    XCTAssertTrue(labelled(app, "label CONTAINS %@", text).waitForExistence(timeout: 10), "the reply isn't in #general")
    shot("bg-reply-in-chat")
  }

  func testMarkReadInBackground() {
    launch("notify-actions")
    XCUIDevice.shared.press(.home)
    letUnreadPileUp()
    expandBanner("#general")
    springboard.buttons["Mark read"].tap()
    sleep(2)
    XCTAssertLessThanOrEqual(unreadInList("general"), 1, "read (a bot may have posted since)")
    shot("bg-read-list")
  }

  func testFailedReplySaysSo() {
    launch("notify-fail")
    XCUIDevice.shared.press(.home)
    expandBanner("#general")
    let text = token("bg-fail")
    reply(text)
    let failed = banners.matching(NSPredicate(format: "label CONTAINS 'send your reply'")).firstMatch
    let said = failed.waitForExistence(timeout: 30)
    print("SGNOTIFY failure: \(said ? failed.label : "none")")
    shot("bg-reply-failed")
    // It waits in the chat, failed, to retry.
    _ = unreadInList("general")
    openChannel("general")
    let row = labelled(app, "label CONTAINS %@", text)
    let there = row.waitForExistence(timeout: 10)
    shot("bg-reply-failed-in-chat")
    XCTAssertTrue(said, "no failure notification")
    XCTAssertTrue(there, "the failed reply isn't in #general")
    print("SGNOTIFY in the chat: \(row.label.replacingOccurrences(of: "\n", with: " | "))")
    XCTAssertTrue(labelled(app, "label CONTAINS 'Couldn’t send'").exists, "it isn't marked failed")
  }

  // MARK: the app terminated: iOS starts it in the background for the press

  func waitForBackgroundLaunch() {
    let started = XCTNSPredicateExpectation(
      predicate: NSPredicate(format: "state == %d OR state == %d", XCUIApplication.State.runningBackground.rawValue,
                             XCUIApplication.State.runningBackgroundSuspended.rawValue), object: app)
    _ = XCTWaiter.wait(for: [started], timeout: 20)
    XCTAssertNotEqual(app.state, .notRunning, "iOS didn't start the app for the press")
    print("SGNOTIFY started in the background: state \(app.state.rawValue), pid \(pid)")
  }

  /// The app, started for a press, runs the account in the background: its
  /// notifications come (as #general's in the demo's new world).
  func waitForBannerInBackground(_ seconds: TimeInterval = 45) {
    let any = banners.matching(NSPredicate(format: "label CONTAINS 'Night Owls'")).firstMatch
    XCTAssertTrue(any.waitForExistence(timeout: seconds), "nothing from the app in the background (state \(app.state.rawValue))")
    XCTAssertNotEqual(app.state, .runningForeground)
    print("SGNOTIFY in the background: \(any.label)")
  }

  func terminate() {
    app.terminate()
    XCTAssertEqual(app.state, .notRunning)
  }

  func testReplyAfterTerminated() {
    launch("notify-actions")
    XCUIDevice.shared.press(.home)
    expandBanner("#general")
    let text = token("killed-reply")
    reply(text, meanwhile: terminate)
    waitForBackgroundLaunch()
    waitForBannerInBackground()
    noFailure(5)
    shot("killed-reply-sent")
    // A new demo world (as after any restart), where #general opens first.
    app.activate()
    XCTAssertTrue(labelled(app, "label CONTAINS 'Message #general'").waitForExistence(timeout: 20), app.debugDescription)
    toPresent()
    XCTAssertTrue(labelled(app, "label CONTAINS %@", text).waitForExistence(timeout: 10), "the reply isn't in #general")
    shot("killed-reply-in-chat")
  }

  func testMarkReadAfterTerminated() {
    launch("notify-actions")
    XCUIDevice.shared.press(.home)
    // #memes: not the channel a fresh start opens, and with unread posts from the start.
    expandBanner("#memes")
    terminate()
    sleep(2)
    springboard.buttons["Mark read"].tap()
    waitForBackgroundLaunch()
    waitForBannerInBackground()
    // The new world's #memes starts with 4 unread. In the demo the press
    // can wait behind the world's own setup calls (one FFI worker), so give
    // it a moment more.
    let n = unreadInList("memes", atMost: 1, wait: 30)
    shot("killed-read-list")
    XCTAssertLessThanOrEqual(n, 1, "read (a bot may have posted since)")
  }
}
