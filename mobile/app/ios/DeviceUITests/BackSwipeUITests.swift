// iOS's back: a swipe from the screen's left edge, checked against what
// Android's back does in the chat (lib/trays.dart, chatBack): it closes
// pushed screens and the member list, and in a chat the quick switcher or a
// notification jumped to, it returns once to the chat we were in; after
// that (or in a chat opened by hand) it opens the channel list, as a swipe
// anywhere in the chat does. `./dev itest ios back` (scripts/device-itest.sh).
import XCTest

final class BackSwipeUITests: DemoUITestCase {
  override var shotPrefix: String { "itest-ios-back" }

  /// The channel list is out (it's only built while it shows).
  var channelList: XCUIElement { having("Find or start a conversation") }

  func openMenu() {
    tapSettled(app.buttons["Open navigation menu"])
    XCTAssertTrue(channelList.waitForExistence(timeout: 5))
  }

  /// Back in `channel`, with the channel list shut.
  func assertBackIn(_ channel: String, _ why: String) {
    XCTAssertTrue(inChat(channel, timeout: 10), "\(why): not in #\(channel)\n\(app.debugDescription)")
    sleep(1)
    XCTAssertFalse(channelList.exists, "\(why): the channel list opened instead")
  }

  func testClosesScreensAndTrays() {
    launch()
    XCTAssertTrue(inChat("general", timeout: 30), app.debugDescription)

    // The member list (from the header's button).
    tapSettled(app.buttons["Members"])
    XCTAssertTrue(having("Invite").waitForExistence(timeout: 5))
    shot("members-open")
    edgeSwipe()
    XCTAssertFalse(having("Invite").exists, "the member list is still out")
    XCTAssertFalse(channelList.exists, "the swipe went on into the channel list")

    // A pushed screen: the friend map.
    openMenu()
    tapSettled(having("Friend Map"))
    XCTAssertTrue(having("Sharing").waitForExistence(timeout: 15))
    shot("map-open")
    edgeSwipe()
    XCTAssertFalse(having("Sharing").waitForExistence(timeout: 2), "the friend map is still open")
    // Back where it was opened from: the channel list.
    XCTAssertTrue(channelList.exists)

    // The quick switcher's screen.
    tapSettled(channelList)
    XCTAssertTrue(app.textFields["Where would you like to go?"].waitForExistence(timeout: 5))
    edgeSwipe()
    XCTAssertFalse(app.textFields["Where would you like to go?"].waitForExistence(timeout: 2),
                   "the quick switcher is still open")

    // Shut the list (a tap on the chat's edge), then, in a chat opened by
    // hand, the swipe opens the channel list.
    app.coordinate(withNormalizedOffset: CGVector(dx: 0.97, dy: 0.5)).tap()
    sleep(1)
    XCTAssertFalse(channelList.exists)
    edgeSwipe()
    XCTAssertTrue(channelList.waitForExistence(timeout: 3), "the swipe didn't open the channel list")
    shot("list-by-swipe")
  }

  func testReturnsAfterQuickSwitcher() {
    launch()
    XCTAssertTrue(inChat("general", timeout: 30), app.debugDescription)
    openMenu()
    tapSettled(channelList)
    let field = app.textFields["Where would you like to go?"]
    XCTAssertTrue(field.waitForExistence(timeout: 5), app.debugDescription)
    field.tap()
    app.typeText("memes")
    tapSettled(labelled(app, "label BEGINSWITH 'memes'"))
    XCTAssertTrue(inChat("memes"), app.debugDescription)
    shot("switched")
    edgeSwipe()
    assertBackIn("general", "the first swipe after the quick switcher")
    shot("switcher-back")
    edgeSwipe()
    XCTAssertTrue(channelList.waitForExistence(timeout: 3), "the second swipe didn't open the channel list")
    // Its message box isn't said behind the open list; its row is, as the
    // chosen one.
    let row = labelled(app, "label BEGINSWITH 'general, '")
    XCTAssertTrue(row.waitForExistence(timeout: 1) && row.isSelected, "the second swipe changed the chat\n\(app.debugDescription)")
  }

  func testReturnsAfterNotification() {
    // #announcements open, so #general's posts notify.
    launch("notify-actions")
    XCTAssertTrue(inChat("announcements", timeout: 30), app.debugDescription)
    XCUIDevice.shared.press(.home)
    let banner = labelled(springboard, "identifier == 'NotificationShortLookView' AND label CONTAINS '#general'")
    XCTAssertTrue(banner.waitForExistence(timeout: 90), "no notification from #general")
    banner.tap()
    XCTAssertTrue(inChat("general", timeout: 20), "the notification didn't open #general\n\(app.debugDescription)")
    shot("from-notification")
    edgeSwipe()
    assertBackIn("announcements", "the first swipe after the notification")
    shot("notification-back")
    edgeSwipe()
    XCTAssertTrue(channelList.waitForExistence(timeout: 3), "the second swipe didn't open the channel list")
  }
}
