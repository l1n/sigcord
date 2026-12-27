// A chat notification's Mark read and Reply, pressed for real in SpringBoard
// on the simulator, with the app in the background and after it was
// terminated (iOS then starts it in the background for the press). Run by
// scripts/notify-itest.sh (`./dev itest ios notify`), on the demo
// (SG_AUTODEMO) with SG_OPEN=notify-actions or notify-fail, or others of
// lib/home.dart's.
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

  /// The app again, on `open`, and Home, if iOS ended it in the background.
  /// Each is said, and scripts/notify-itest.sh counts them. It also looks
  /// for crash reports: a crash looks the same from here.
  @discardableResult
  func relaunchIfEnded(_ open: String) -> Bool {
    guard app.state == .notRunning else { return false }
    print("SGNOTIFY the app was ended in the background; again")
    launch(open)
    XCUIDevice.shared.press(.home)
    return true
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
      if restart { relaunchIfEnded("notify-actions") }
      let banner = springboard.descendants(matching: .any).matching(p).firstMatch
      guard banner.waitForExistence(timeout: 10), let text = hold(banner) else { continue }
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
      // It had gone, and Home took the press: put away what that opened.
      XCUIDevice.shared.press(.home)
    }
    XCTFail("no banner of \(chat) matching \(matching) to expand:\n\(springboard.debugDescription)")
    return ("", "")
  }

  /// Long-presses a banner, and says what it said. Nil if it has gone:
  /// asked for its label, or pressed itself, it would fail the test.
  func hold(_ banner: XCUIElement) -> String? {
    guard let b = try? banner.snapshot() else { return nil }
    springboard.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: b.frame.midX, dy: b.frame.midY)).press(forDuration: 1.5)
    return b.label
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

  /// The channel list's row for `channel`, by what a screen reader says of
  /// it: its name, then its count if any ("memes, 4 unread messages, text
  /// channel", "general, 1 mention, …"); not the chat's header.
  func row(_ channel: String) -> XCUIElement {
    labelled(app, "label MATCHES %@", "\(channel), .*")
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
      let n = row.label.range(of: #"\d+(?= (unread message|mention))"#, options: .regularExpression)
      return n.flatMap { Int(row.label[$0]) } ?? 0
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
    // iOS holds a new notification to rank it, and on a busy simulator gives
    // up on that only after seconds ("inferenceTimedOut" in its log; 18 s
    // seen from our posting it). Then its banner may go at once for another
    // chat's (0.3 s seen). So it's looked for often, and for long.
    let failed = banners.matching(NSPredicate(format: "label CONTAINS 'send your reply'")).firstMatch
    let deadline = Date().addingTimeInterval(240)
    var said = false
    while !said && Date() < deadline {
      said = failed.exists
      usleep(100_000)
    }
    print("SGNOTIFY failure: \(said ? (try? failed.snapshot().label) ?? "gone again" : "none")")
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
    // Reading the chat leaves the notification, in a stack of its own: the
    // chat's next message comes beside it, not over it.
    _ = unreadInList("announcements")
    openChannel("announcements")
    XCUIDevice.shared.press(.home)
    var was: String?
    let beside = inCenter {
      guard cell("send your reply").exists, let says = try? cell("#general").snapshot().label,
        let text = says.range(of: "#general").map({ String(says[$0.lowerBound...]) })
      else { return false }
      was = was ?? text
      return text != was
    }
    shot("bg-reply-failed-beside")
    XCTAssertTrue(beside, "it's under the chat's next message")
    // Its tap opens the chat, though another was open.
    tapListed(cell("send your reply"))
    let opened = labelled(app, "label CONTAINS 'Message #general'").waitForExistence(timeout: 30)
    shot("bg-reply-failed-tapped")
    XCTAssertTrue(opened, "the tap didn't open #general")
    // It was this one: the chat's own opens the chat too, and leaves this.
    XCUIDevice.shared.press(.home)
    XCTAssertTrue(inCenter { cell("Night Owls").exists && !cell("send your reply").exists }, "another one was tapped")
  }

  // MARK: a friend's ask, from the map

  /// The demo's friend asks six seconds on (SG_OPEN=map-play-away-ask-…,
  /// lib/map_play/shown.dart), with the app at Home by then; its banner's
  /// answers, shown.
  func ask(_ kind: String, _ words: String, answer: String) -> XCUIElement {
    // Allowed first: the map's demo states don't ask.
    launch("notify-actions")
    app.launchEnvironment["SG_OPEN"] = "map-play-away-ask-\(kind)"
    let banner = banners.matching(NSPredicate(format: "label CONTAINS %@", words)).firstMatch
    for n in 1...3 {
      app.launch()
      XCTAssertTrue(labelled(app, "label CONTAINS 'Message #'").waitForExistence(timeout: 30), app.debugDescription)
      XCUIDevice.shared.press(.home)
      if banner.waitForExistence(timeout: 60) { break }
      // On a busy simulator iOS may end the app before the friend asks.
      XCTAssertTrue(n < 3 && app.state == .notRunning, "no banner saying \(words)")
      print("SGNOTIFY the app was ended in the background; again")
    }
    XCTAssertNotNil(hold(banner), "it had gone: \(words)")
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

  /// Notification Center, down over the Home Screen, with something in it.
  /// A banner up there takes the drag instead: so it's flicked away first
  /// (it stays in the list), and all again till it's down.
  func openNotificationCenter() {
    let top = springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.3, dy: 0.005))
    for _ in 0..<10 where !centerDown {
      XCUIDevice.shared.press(.home)
      sleep(1)
      if banners.count > 0 {
        let at = { (y: CGFloat) in self.springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: y)) }
        at(0.12).press(forDuration: 0.05, thenDragTo: at(0.01))
        for _ in 0..<4 where banners.count > 0 { usleep(250_000) }
      }
      top.press(forDuration: 0.1, thenDragTo: springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.3, dy: 0.9)))
      for _ in 0..<6 where !centerDown { usleep(500_000) }
    }
    XCTAssertTrue(centerDown, springboard.debugDescription)
    unfold()
  }

  /// It has cells, which a banner isn't, and none of Home's icons.
  var centerDown: Bool {
    let all = springboard.descendants(matching: .any)
    return all.matching(identifier: "ListCell").firstMatch.exists && !all.matching(identifier: "Home screen icons").firstMatch.exists
  }

  /// The app in the background gets processor time last, once its half
  /// minute there is over: on a busy Mac none for minutes, or so little
  /// before that iOS ends it, not done in time. So again, on `open`; or in
  /// front for a moment, for another half minute.
  func keepGoing(_ open: String?) {
    if let open, relaunchIfEnded(open) { return }
    if app.state == .runningBackgroundSuspended {
      print("SGNOTIFY the app was suspended; in front for a moment")
      app.activate()
      XCUIDevice.shared.press(.home)
    }
  }

  /// Waits until Notification Center has it so, twice in a row (it changes
  /// one by one). Opened anew now and then, as its newest are at the top:
  /// drawing the list back down to them opens Search.
  func inCenter(_ open: String? = nil, _ ok: () -> Bool) -> Bool {
    let deadline = Date().addingTimeInterval(240)
    var held = 0
    while Date() < deadline {
      keepGoing(open)
      if !centerDown {
        openNotificationCenter()
        // Folded with another app's ("+3 from sigcord and Settings"), it
        // doesn't say so; drawn up once, the newest are listed either way.
        drawUp()
      }
      for _ in 0..<20 where held < 2 {
        if folded { unfold() }
        held = centerDown && !folded && ok() ? held + 1 : 0
        usleep(500_000)
      }
      if held == 2 { return true }
      XCUIDevice.shared.press(.home)
    }
    return false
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

  /// Notification Center's own, not a banner; of a stack, the top one.
  func cell(_ text: String) -> XCUIElement {
    labelled(springboard, "identifier == 'ListCell' AND label CONTAINS %@", text)
  }

  /// Opens a notification from the list. iOS may only move it aside at the
  /// tap, and show its Open. And it may have a chat's stacked ("SIGCORD,
  /// Grouped, now, Book Club, …"), as we give them all the chat's thread: a
  /// tap then only spreads them out, and a person taps twice too.
  func tapListed(_ one: XCUIElement) {
    if one.label.contains(", Grouped,") {
      print("SGNOTIFY a stack, to spread first: \(one.label)")
      one.tap()
      let alone = XCTNSPredicateExpectation(predicate: NSPredicate(format: "exists == true AND NOT label CONTAINS ', Grouped,'"), object: one)
      guard XCTWaiter.wait(for: [alone], timeout: 15) == .completed else {
        return XCTFail("the stack never spread at a tap:\n\(springboard.debugDescription)")
      }
      print("SGNOTIFY spread: \(one.label)")
    }
    one.tap()
    let open = labelled(springboard, "label == 'Open'")
    if open.waitForExistence(timeout: 3) {
      print("SGNOTIFY iOS asks: Open")
      open.tap()
    }
  }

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
    let family = listed("or lunch"), left = listed("left from before")
    let whole = labelled(springboard, "label CONTAINS 'or lunch' AND label CONTAINS '(+1 more)'")
    // Twice in a row, with every one of ours in sight: a list that's moving
    // or folded can lack one for a moment that's still there.
    func wait(_ what: String, _ ok: () -> Bool) {
      let deadline = Date().addingTimeInterval(180)
      var held = 0, tries = 0
      while held < 2 {
        if relaunchIfEnded("notify-away") { openNotificationCenter() }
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
      if relaunchIfEnded("notify-away") { alerted = [] }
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

  // MARK: reactions to a message of ours

  /// The demo's people react to what we wrote in Book Club, round after
  /// round (lib/notify_away_demo.dart): one notification says it all, less
  /// once one is taken back, and goes with the last, or with the chat read
  /// on the demo's phone.
  func testReactionsFoldAndGo() {
    launch("notify-reactions")
    XCUIDevice.shared.press(.home)
    let one = listed("reacted")
    /// `said` in the list (nil: none of them), beside the other chats'.
    func wait(_ what: String, _ said: String?) {
      if !inCenter("notify-reactions", { listed("Night Owls").exists && (said.map { listed($0).exists } ?? !one.exists) }) {
        shot("reactions-missing")
        XCTFail("never \(what):\n\(springboard.debugDescription)")
        return
      }
      print("SGNOTIFY \(what): \(said == nil ? "none" : (try? one.snapshot().label) ?? "?")")
      // Never two of them.
      XCTAssertLessThanOrEqual(cells("reacted"), 1)
    }
    wait("one", "Ada reacted 👍 to “who has chapter 3?”")
    shot("reactions-one")
    wait("both in one", "Ada and Linus reacted 👍 ❤️ to “who has chapter 3?”")
    shot("reactions-both")
    wait("one taken back", ", Linus reacted ❤️ to “who has chapter 3?”")
    shot("reactions-back")
    wait("none left", nil)
    wait("a new one", "Ada reacted 🎉 to “who has chapter 3?”")
    wait("the chat read on the phone", nil)
    shot("reactions-gone")

    // At Home, where one that alerts comes down as a banner: the first
    // does, what's more or less of it never. (One still up is rewritten
    // where it is, which is no alert: so only one that wasn't there counts.)
    XCUIDevice.shared.press(.home)
    let banner = banners.matching(NSPredicate(format: "label CONTAINS 'reacted'")).firstMatch
    var alerted = 0, up = true
    let deadline = Date().addingTimeInterval(600)
    while alerted < 3 && Date() < deadline {
      if relaunchIfEnded("notify-reactions") { alerted = 0 }
      let label = banner.exists ? try? banner.snapshot().label : nil
      if let label, !up {
        print("SGNOTIFY banner: \(label)")
        XCTAssertTrue(label.contains("Book Club, Ada reacted "), "it only says more, or less: \(label)")
        alerted += 1
      }
      up = label != nil
      usleep(300_000)
    }
    XCTAssertEqual(alerted, 3, "each round's first ones alert")
  }

  /// How many different notifications in the system's list say `text`.
  func cells(_ text: String) -> Int {
    let all = springboard.descendants(matching: .any)
      .matching(NSPredicate(format: "identifier BEGINSWITH 'NotificationShortLookView' AND label CONTAINS %@", text))
    return Set((0..<all.count).compactMap { try? all.element(boundBy: $0).snapshot().label }).count
  }

  /// Book Club, open at our message: it's on screen, and the answers under
  /// it go on past the bottom, where a chat opened at its newest would be.
  func atOurMessage(_ name: String) {
    XCTAssertTrue(app.wait(for: .runningForeground, timeout: 30))
    let there = labelled(app, "label CONTAINS 'Message Book Club'").waitForExistence(timeout: 60)
    let ours = labelled(app, "label CONTAINS 'who has chapter 3?'")
    let seen = ours.waitForExistence(timeout: 20)
    sleep(2)
    shot(name)
    XCTAssertTrue(there && seen, app.debugDescription)
    let window = app.windows.firstMatch.frame
    XCTAssertTrue(window.contains(CGPoint(x: ours.frame.midX, y: ours.frame.midY)), "\(ours.frame) in \(window)")
    let last = labelled(app, "label CONTAINS 'not me 30'")
    XCTAssertFalse(last.exists && last.isHittable, "at the newest message")
    print("SGNOTIFY at our message: \(ours.frame) in \(window)")
  }

  /// A tap, with the app in the background.
  func testReactionTapInBackground() {
    launch("notify-reactions")
    XCUIDevice.shared.press(.home)
    let banner = banners.matching(NSPredicate(format: "label CONTAINS 'reacted'")).firstMatch
    // Tapped where it was seen, at once: a banner is up for some seconds,
    // and the demo takes its own back, while an element's tap first waits
    // for the home screen to settle and looks for it again. If it had gone
    // all the same, the next one.
    let deadline = Date().addingTimeInterval(240)
    var opened = false
    while !opened && Date() < deadline {
      guard banner.waitForExistence(timeout: 60), let b = try? banner.snapshot() else {
        keepGoing("notify-reactions")
        continue
      }
      springboard.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: b.frame.midX, dy: b.frame.midY)).tap()
      print("SGNOTIFY tapped: \(b.label)")
      opened = app.wait(for: .runningForeground, timeout: 5)
      if !opened { XCUIDevice.shared.press(.home) }
    }
    XCTAssertTrue(opened, springboard.debugDescription)
    atOurMessage("reaction-tap")
  }

  /// A tap once the app was ended, which starts it afresh. The demo's new
  /// world asks the same question again (FFI demo_ours).
  func testReactionTapAfterTerminated() {
    launch("notify-reactions")
    XCUIDevice.shared.press(.home)
    let one = listed("reacted")
    XCTAssertTrue(inCenter("notify-reactions") { one.exists }, springboard.debugDescription)
    terminate()
    sleep(1)
    XCTAssertTrue(centerDown && one.exists, "still listed, though the app has gone")
    print("SGNOTIFY tapped: \(one.label)")
    tapListed(one)
    atOurMessage("reaction-tap-killed")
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

  // MARK: scheduled messages (Later.swift)

  /// The reminder of the message notify-scheduled has for #general, which
  /// names the chat and never says the message.
  var reminder: XCUIElement { listed("Open sigcord to send it to #general") }

  /// #general is open, and the message has gone.
  func sentAtItsTime(_ name: String) {
    XCTAssertTrue(app.wait(for: .runningForeground, timeout: 30))
    XCTAssertTrue(labelled(app, "label CONTAINS 'Message #general'").waitForExistence(timeout: 60), app.debugDescription)
    toPresent()
    XCTAssertTrue(inChat("sent at its time"), "it isn't in #general:\n\(app.debugDescription)")
    shot(name)
  }

  /// iOS runs no app at a set time: ended before it, the app is opened from
  /// the reminder, and sends it.
  func testScheduledReminderAfterTerminated() {
    launch("notify-scheduled")
    sleep(8)
    XCUIDevice.shared.press(.home)
    sleep(1)
    terminate()
    XCTAssertTrue(reminder.waitForExistence(timeout: 120), springboard.debugDescription)
    let said = reminder.label
    print("SGNOTIFY reminded: \(said)")
    sleep(1)
    shot("scheduled-reminder")
    XCTAssertTrue(said.contains("Scheduled message"), said)
    XCTAssertFalse(said.contains("sent at its time"), said)
    XCTAssertEqual(app.state, .notRunning)
    XCTAssertTrue(inCenter { self.reminder.exists }, springboard.debugDescription)
    tapListed(reminder)
    sentAtItsTime("scheduled-killed")
  }

  /// In the background: sent if iOS still lets the app run by then, else
  /// the reminder opens its chat.
  func testScheduledInBackground() {
    launch("notify-scheduled")
    sleep(8)
    XCUIDevice.shared.press(.home)
    // The banner itself: looking in the list has the app in front now and
    // then (keepGoing), which sends the message and takes the reminder down.
    let banner = banners.matching(NSPredicate(format: "label CONTAINS 'Open sigcord to send it to #general'")).firstMatch
    let reminded = banner.waitForExistence(timeout: 120)
    print("SGNOTIFY in the background: \(reminded ? "reminded" : "no reminder") (state \(app.state.rawValue))")
    if reminded {
      banner.tap()
    } else {
      _ = unreadInList("general")
      openChannel("general")
    }
    sentAtItsTime("scheduled-background")
    XCUIDevice.shared.press(.home)
    openNotificationCenter()
    XCTAssertFalse(reminder.exists, "the reminder stayed though the message has gone")
  }

  /// In front, it goes by itself, and nothing reminds of it.
  func testScheduledInFront() {
    launch("notify-scheduled")
    XCTAssertFalse(reminder.waitForExistence(timeout: 90), "reminded over the open app")
    _ = unreadInList("general")
    openChannel("general")
    sentAtItsTime("scheduled-front")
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
