// A chat notification's Mark read and Reply, pressed for real in SpringBoard
// on the simulator, with the app in the background and after it was
// terminated (iOS then starts it in the background for the press). Run by
// scripts/notify-itest.sh (`./dev itest ios notify`), on the demo
// (SG_AUTODEMO) with SG_OPEN=notify-actions or notify-fail (lib/home.dart).
//
// Notification Center's cells take no long press from XCUITest on iOS 26,
// so the buttons come from long-pressing a banner: the app posts one for
// each new message in #general while #announcements is open, and keeps
// running for a while once it's in the background. There the simulator runs
// it at background priority, which a busy Mac can starve for a minute, and
// then runningboard may end it: the tests that terminate it anyway start it
// again then. (A banner shown with the app in front goes with Home.)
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
    // Notifications without sound (scripts/notify-itest.sh): they'd beep on the Mac.
    if let q = ProcessInfo.processInfo.environment["SG_NOTIFY_QUIET"] { app.launchEnvironment["SG_NOTIFY_QUIET"] = q }
    app.launch()
    let allow = springboard.alerts.buttons["Allow"]
    if allow.waitForExistence(timeout: 20) {
      // A tap while the question is still coming up misses it, and leaving
      // for Home then puts it away unanswered: nothing would ever show.
      for _ in 0..<5 {
        allow.tap()
        if allow.waitForNonExistence(timeout: 3) { break }
      }
      XCTAssertFalse(allow.exists, "notifications weren't allowed")
    }
    // notify-actions opens #announcements, so #general's messages notify.
    XCTAssertTrue(labelled(app, "label CONTAINS 'Message #announcements'").waitForExistence(timeout: 30), app.debugDescription)
    print("SGNOTIFY launched: pid \(pid)")
  }

  var banners: XCUIElementQuery {
    springboard.descendants(matching: .any).matching(NSPredicate(format: "identifier == 'NotificationShortLookView'"))
  }

  /// Long-presses the next banner of `chat` (whose text also matches
  /// `matching`, a regular expression) until its buttons show; returns its
  /// title and its whole text ("SIGCORD, now, <title>, <body>"). With
  /// `restart`, an app that runningboard ended meanwhile (starved in the
  /// background, it missed its background task's end) is started again.
  @discardableResult
  func expandBanner(_ chat: String, matching: String = ".*", timeout: TimeInterval = 120, restart: Bool = false) -> (title: String, text: String) {
    let read = springboard.buttons["Mark As Read"]
    let deadline = Date().addingTimeInterval(timeout)
    let p = NSPredicate(format: "identifier == 'NotificationShortLookView' AND label CONTAINS %@ AND label MATCHES %@", chat, "(?s)" + matching)
    while Date() < deadline {
      if restart && app.state == .notRunning {
        print("SGNOTIFY the app was ended in the background; again")
        launch("notify-actions")
        XCUIDevice.shared.press(.home)
      }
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
    // The list may be open already; a drag while the chat settles can miss.
    // Dragged in from the edge, not by its button: the bots' banners cover
    // that nearly all the time, and one took the tap.
    let deadline = Date().addingTimeInterval(30)
    while !row.exists && Date() < deadline {
      if menu.exists {
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.01, dy: 0.5))
          .press(forDuration: 0.05, thenDragTo: app.coordinate(withNormalizedOffset: CGVector(dx: 0.8, dy: 0.5)))
      }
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
    let jump = labelled(app, "label CONTAINS 'Jump To Present'")
    if jump.waitForExistence(timeout: 2) { tapClear(jump) }
  }

  /// `text` in the open chat, at the present or a few screens back: a
  /// reply pressed in the background has gone before we look, and the bots
  /// post every few seconds (XCUITest may wait a minute for the app to
  /// settle once in front).
  func inChat(_ text: String) -> Bool {
    let e = labelled(app, "label CONTAINS %@", text)
    if e.waitForExistence(timeout: 10) { return true }
    for _ in 0..<6 {
      app.swipeDown()
      if e.waitForExistence(timeout: 2) { return true }
    }
    return false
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
    XCTAssertTrue(inChat(text), "the reply isn't in #general")
    shot("bg-reply-in-chat")
  }

  func testMarkReadInBackground() {
    launch("notify-actions")
    XCUIDevice.shared.press(.home)
    letUnreadPileUp()
    expandBanner("#general")
    springboard.buttons["Mark As Read"].tap()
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
    // Core's word for a failed send (SendingView's label), as the chat draws it.
    XCTAssertTrue(labelled(app, "label CONTAINS %@", "Couldn't send").exists, "it isn't marked failed")
  }

  // MARK: a friend's ask, from the map

  /// The demo's friend asks six seconds on (SG_OPEN=map-play-away-ask-…,
  /// lib/map_play/shown.dart), with the app at Home by then; its banner's
  /// answers, shown.
  func ask(_ kind: String, _ words: String, answer: String) -> XCUIElement {
    // Allowed first: the map's demo states don't ask.
    launch("notify-actions")
    app.launchEnvironment["SG_OPEN"] = "map-play-away-ask-\(kind)"
    app.launch()
    XCTAssertTrue(labelled(app, "label CONTAINS 'Message #'").waitForExistence(timeout: 30), app.debugDescription)
    XCUIDevice.shared.press(.home)
    let banner = banners.matching(NSPredicate(format: "label CONTAINS %@", words)).firstMatch
    XCTAssertTrue(banner.waitForExistence(timeout: 60), "no banner saying \(words)")
    banner.press(forDuration: 1.5)
    let button = springboard.buttons[answer]
    XCTAssertTrue(button.waitForExistence(timeout: 5), springboard.debugDescription)
    shot("ask-\(kind)")
    return button
  }

  /// Answered where it is: the app stays away.
  func testAskAnsweredInBackground() {
    ask("hang", "wants to hang out", answer: "I'm in").tap()
    sleep(5)
    XCTAssertNotEqual(app.state, .runningForeground, "it's answered without opening the app")
    XCTAssertFalse(springboard.buttons["I'm in"].exists)
    shot("ask-hang-answered")
  }

  /// Yes to our location shares nothing yet: it opens the choice.
  func testAskForLocationOpensTheChoice() {
    ask("location", "asks to see you on the map", answer: "Choose what to share…").tap()
    XCTAssertTrue(app.wait(for: .runningForeground, timeout: 20))
    let choice = labelled(app, "label CONTAINS 'Sharing with Linus'")
    let there = choice.waitForExistence(timeout: 30)
    shot("ask-location-choice")
    XCTAssertTrue(there, app.debugDescription)
  }

  // MARK: the chat read on another device

  /// Notification Center, down over whatever's in front.
  func openNotificationCenter() {
    let top = springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.3, dy: 0.005))
    top.press(forDuration: 0.1, thenDragTo: springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.3, dy: 0.9)))
    unfold()
  }

  /// It opens with ours folded in a stack ("+2 from sigcord"), whose lower
  /// ones XCUITest doesn't see, though they're there: drawn up, it's a list.
  func unfold() {
    for _ in 0..<5 where folded { drawUp() }
  }

  func drawUp() {
    let at = { (y: CGFloat) in self.springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: y)) }
    at(0.8).press(forDuration: 0.05, thenDragTo: at(0.35))
  }

  var folded: Bool { listed("from sigcord").exists }

  /// The notification in the system's list whose words match `format`.
  func listed(_ text: String) -> XCUIElement { labelled(springboard, "label CONTAINS %@", text) }

  /// Family's notification, with the app in the background: up, then with
  /// what's left when the demo's phone has read part of the chat, then gone
  /// when it has read the rest, as is one the app's last run would have left
  /// up. Nothing is pressed, and the server's chats keep theirs. The app
  /// goes round and round (lib/notify_away_demo.dart), so a step missed on
  /// a slow machine comes again.
  func testReadOnAnotherDevice() {
    launch("notify-away")
    XCUIDevice.shared.press(.home)
    openNotificationCenter()
    /// The app again, if runningboard ended it in the background.
    func again() -> Bool {
      guard app.state == .notRunning else { return false }
      print("SGNOTIFY the app was ended in the background; again")
      launch("notify-away")
      XCUIDevice.shared.press(.home)
      return true
    }
    let family = listed("or lunch"), left = listed("left from before")
    let whole = labelled(springboard, "label CONTAINS 'or lunch' AND label CONTAINS '(+1 more)'")
    // Twice in a row, with every one of ours in sight: a list that's moving
    // or folded can lack one for a moment that's still there.
    func wait(_ what: String, _ ok: () -> Bool) {
      let deadline = Date().addingTimeInterval(180)
      var held = 0, tries = 0
      while held < 2 {
        if again() { openNotificationCenter() }
        if folded { unfold() }
        // Pressed together at the bottom it doesn't say it's folded.
        tries += 1
        if tries % 8 == 0 { drawUp() }
        held = !folded && listed("Night Owls").exists && ok() ? held + 1 : 0
        if Date() > deadline {
          shot("away-missing")
          XCTFail("never \(what):\n\(springboard.debugDescription)")
          return
        }
        usleep(500_000)
      }
      print("SGNOTIFY \(what)")
    }
    wait("up, both") { whole.exists && left.exists }
    shot("away-up")
    wait("saying what's left") { family.exists && !whole.exists }
    shot("away-part")
    wait("gone, both") { !family.exists && !left.exists }
    shot("away-gone")

    // On the Home Screen, where one that alerts comes down as a banner:
    // from one round's to the next's, what's left in between never does.
    // (Nor does a round begin before iOS itself has neither listed.)
    XCUIDevice.shared.press(.home)
    let banner = banners.matching(NSPredicate(format: "label CONTAINS 'or lunch'")).firstMatch
    var alerted: [String] = []
    let deadline = Date().addingTimeInterval(600)
    while alerted.count < 2 && Date() < deadline {
      if again() { alerted = [] }
      // (Its label, if it's still there: asked of one that's gone, XCUITest fails the test.)
      if banner.exists, let label = try? banner.snapshot().label, let from = label.range(of: "Linus:"),
        case let said = String(label[from.lowerBound...]), alerted.last != said {
        print("SGNOTIFY banner: \(said)")
        XCTAssertTrue(said.contains("(+1 more)"), "less of it is no news: \(said)")
        alerted.append(said)
      }
      usleep(300_000)
    }
    XCTAssertEqual(alerted.count, 2, "each round's first one alerts")
  }

  /// With the demo's phone in use, and the app in the background: a message
  /// read there within five seconds is never up, and one that isn't comes,
  /// as loud as any. The app looks at iOS's own list all the while and says
  /// in a notification if either goes wrong (lib/notify_away_demo.dart);
  /// here the banners are watched. Three times, the app started afresh each
  /// time: it has about 30 s in the background, and a round takes half.
  func testWaitsForAnotherDevice() {
    let banner = banners.matching(NSPredicate(format: "label CONTAINS 'slow ' OR label CONTAINS 'quick ' OR label CONTAINS 'SGWAIT'")).firstMatch
    for round in 1...3 {
      launch("notify-wait")
      XCUIDevice.shared.press(.home)
      var came = ""
      let deadline = Date().addingTimeInterval(120)
      while came.isEmpty && Date() < deadline {
        if banner.exists, let label = try? banner.snapshot().label { came = label }
        usleep(300_000)
      }
      print("SGNOTIFY round \(round) came: \(came)")
      XCTAssertTrue(came.contains("slow 1"), came)
      XCTAssertNotEqual(app.state, .notRunning, "iOS ended the app")
      app.terminate()
    }
  }

  // MARK: the app terminated: iOS starts it in the background for the press

  func waitForBackgroundLaunch() {
    let started = XCTNSPredicateExpectation(
      predicate: NSPredicate(format: "state == %d OR state == %d", XCUIApplication.State.runningBackground.rawValue,
                             XCUIApplication.State.runningBackgroundSuspended.rawValue), object: app)
    _ = XCTWaiter.wait(for: [started], timeout: 20)
    XCTAssertNotEqual(app.state, .notRunning, "iOS didn't start the app for the press")
    // No pid: asking the app for it waits on its main thread, starved here.
    print("SGNOTIFY started in the background: state \(app.state.rawValue)")
  }

  /// Gives the press a while in the background: the app says it's done
  /// once core has saved and sent what it asked for, and iOS would suspend
  /// it then (state 2; the simulator only says so, as the app has background
  /// audio). Not asserted: a busy Mac can starve a background start past its
  /// time, until runningboard ends it with the press still queued; in front,
  /// the app takes it. What the press did is checked there.
  func givePressTime(_ seconds: TimeInterval = 20) {
    let done = XCTNSPredicateExpectation(
      predicate: NSPredicate(format: "state == %d", XCUIApplication.State.runningBackgroundSuspended.rawValue), object: app)
    let t0 = Date()
    let r = XCTWaiter.wait(for: [done], timeout: seconds)
    print("SGNOTIFY press done in the background: \(r == .completed) after \(Int(Date().timeIntervalSince(t0)))s (state \(app.state.rawValue))")
  }

  func terminate() {
    app.terminate()
    XCTAssertEqual(app.state, .notRunning)
  }

  func testReplyAfterTerminated() {
    launch("notify-actions")
    XCUIDevice.shared.press(.home)
    expandBanner("#general", timeout: 240, restart: true)
    let text = token("killed-reply")
    reply(text, meanwhile: terminate)
    waitForBackgroundLaunch()
    givePressTime()
    noFailure(5)
    shot("killed-reply-sent")
    // A new demo world (as after any restart), where #general opens first.
    app.activate()
    XCTAssertTrue(labelled(app, "label CONTAINS 'Message #general'").waitForExistence(timeout: 20), app.debugDescription)
    toPresent()
    XCTAssertTrue(inChat(text), "the reply isn't in #general")
    shot("killed-reply-in-chat")
  }

  func testMarkReadAfterTerminated() {
    launch("notify-actions")
    XCUIDevice.shared.press(.home)
    // #memes: not the channel a fresh start opens, and with unread posts from the start.
    expandBanner("#memes", timeout: 240, restart: true)
    terminate()
    sleep(2)
    springboard.buttons["Mark As Read"].tap()
    waitForBackgroundLaunch()
    givePressTime()
    // The new world's #memes starts with 4 unread. A start the simulator
    // starved may reach the press only once in front: give it a moment.
    let n = unreadInList("memes", atMost: 1, wait: 30)
    shot("killed-read-list")
    XCTAssertLessThanOrEqual(n, 1, "read (a bot may have posted since)")
  }
}
