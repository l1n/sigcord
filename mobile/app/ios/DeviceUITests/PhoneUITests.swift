// What only iOS's own UI can show, on the demo (`./dev itest ios phone`,
// scripts/device-itest.sh): the number on the app's icon (Notify.swift's
// setBadgeCount, lib/app_badge.dart), several photos from the PHPicker and
// several files from the documents picker waiting above the composer and
// sent (AppDelegate.swift's FilesChannel, lib/staging.dart), Paste image
// from the field's menu (iOS's own paste question), into a thread's
// composer and into an edit (lib/paste.dart, lib/composer_notice.dart),
// the viewer's Save: into Photos, and the share sheet when Photos is
// refused; and someone from the phone's contacts for a contact card
// (ContactPicker.swift, lib/share_contact.dart). The script puts pictures in Photos and files in Files first.
import XCTest

final class PhoneUITests: DemoUITestCase {
  override var shotPrefix: String { "itest-ios-phone" }

  /// The app's whole tree, beside the screenshots, for when a test fails.
  func dump(_ name: String, _ root: XCUIApplication? = nil) {
    let url = URL(fileURLWithPath: shots).appendingPathComponent("\(shotPrefix)-\(name).txt")
    try? (root ?? app).debugDescription.write(to: url, atomically: true, encoding: .utf8)
  }

  /// The number on our icon on the home screen (0: none).
  func iconBadge() -> Int {
    XCUIDevice.shared.press(.home)
    let icon = springboard.icons["sigcord"]
    XCTAssertTrue(icon.waitForExistence(timeout: 10), springboard.debugDescription)
    sleep(2)
    let value = (icon.value as? String) ?? ""
    print("SGPHONE icon value: \(value)")
    return Int(value.components(separatedBy: CharacterSet.decimalDigits.inverted).joined()) ?? 0
  }

  /// A system alert's button, in our app or SpringBoard, if one shows.
  @discardableResult
  func alertButton(_ label: String, timeout: TimeInterval = 10) -> Bool {
    let end = Date().addingTimeInterval(timeout)
    while Date() < end {
      // SpringBoard first: while iOS asks, our app may not answer.
      for root in [springboard, app] {
        let b = root.alerts.buttons[label]
        if b.exists {
          b.tap()
          return true
        }
      }
      usleep(300_000)
    }
    return false
  }

  /// What matches `format` and shows whole between the header and the
  /// composer (Flutter keeps rows just off screen, at no size).
  func onScreen(_ format: String) -> XCUIElement? {
    app.descendants(matching: .any).matching(NSPredicate(format: format)).allElementsBoundByIndex.first {
      $0.frame.height > 0 && $0.frame.minY > 170 && $0.frame.maxY < 770
    }
  }

  /// Scrolls the chat until something matching `format` shows (towards the
  /// newest first, then back through older messages), and taps its middle.
  func revealAndTap(_ format: String, _ what: String) {
    // Short steps, slow and held at the end (no fling), with time after
    // each: a picture shown for the first time since the install loads
    // after its row is built, and has no label until then.
    for swipeUp in [true, false] {
      for _ in 0..<30 where onScreen(format) == nil {
        let from = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: swipeUp ? 0.65 : 0.35))
        let to = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: swipeUp ? 0.5 : 0.5))
        from.press(forDuration: 0.05, thenDragTo: to, withVelocity: .slow, thenHoldForDuration: 0.3)
        usleep(800_000)
      }
    }
    sleep(1)
    guard let e = onScreen(format) else {
      XCTFail("no \(what)\n\(app.debugDescription)")
      return
    }
    e.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).tap()
  }

  /// In the PHPicker: the first `n` photos, then Done (Add before iOS 26).
  func pickPhotos(_ n: Int) {
    let grid = app.images.matching(NSPredicate(format: "identifier == 'PXGGridLayout-Info' AND label BEGINSWITH 'Photo'"))
    XCTAssertTrue(grid.firstMatch.waitForExistence(timeout: 15), "no PHPicker\n\(app.debugDescription)")
    sleep(1)
    // Out of process: not "hittable" to XCUITest, so by where they are.
    let photos = grid.allElementsBoundByIndex.filter { $0.frame.minY > 150 && $0.frame.maxY < 800 && $0.frame.width > 0 }
    XCTAssertGreaterThanOrEqual(photos.count, n, "fewer than \(n) photos in the picker\n\(app.debugDescription)")
    for p in photos.prefix(n) {
      p.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).tap()
      usleep(500_000)
    }
    shot("phpicker-\(n)-chosen")
    for label in ["Done", "Add"] where app.buttons[label].exists && app.buttons[label].isEnabled {
      app.buttons[label].tap()
      return
    }
    XCTFail("no Done or Add in the PHPicker\n\(app.debugDescription)")
  }

  /// The composer's Send (not the keyboard's send key).
  func tapSend() {
    let keys = app.keyboards.firstMatch
    let top = keys.exists ? keys.frame.minY : .greatestFiniteMagnitude
    let send = app.buttons.matching(NSPredicate(format: "label == 'Send'")).allElementsBoundByIndex.first { $0.frame.maxY <= top }
    XCTAssertNotNil(send, "no Send\n\(app.debugDescription)")
    tapSettled(send!)
  }

  /// The composer's text field ("Message #general", "Message snack logistics").
  func composer(_ hint: String) -> XCUIElement { labelled(app, "label BEGINSWITH %@ OR placeholderValue BEGINSWITH %@", hint, hint) }

  /// The composer's field, whatever its hint ("Add a caption" once a
  /// file waits): the lowest text field.
  func bottomField() -> XCUIElement {
    let fields = app.textFields.allElementsBoundByIndex.filter { $0.exists && $0.frame.height > 0 }
    XCTAssertFalse(fields.isEmpty, "no text field\n\(app.debugDescription)")
    return fields.max { $0.frame.minY < $1.frame.minY }!
  }

  /// Paste image, from the field's menu, answering iOS's paste question.
  func pasteImage(into field: XCUIElement) {
    tapSettled(field)
    sleep(1)
    field.press(forDuration: 1.2)
    let paste = labelled(app, "label == 'Paste image'")
    if !paste.waitForExistence(timeout: 5) {
      // A second press brings the menu on a field that has the focus.
      field.tap()
      sleep(1)
    }
    XCTAssertTrue(paste.waitForExistence(timeout: 5), "no Paste image in the menu\n\(app.debugDescription)")
    shot("paste-menu")
    paste.tap()
    alertButton("Allow Paste")
  }

  /// A picture on the pasteboard, as another app copies one.
  func copyPicture(_ color: UIColor) {
    let size = CGSize(width: 320, height: 240)
    let img = UIGraphicsImageRenderer(size: size).image { ctx in
      color.setFill()
      ctx.fill(CGRect(origin: .zero, size: size))
      UIColor.white.setFill()
      ctx.fill(CGRect(x: 120, y: 80, width: 80, height: 80))
    }
    UIPasteboard.general.setData(img.pngData()!, forPasteboardType: "public.png")
  }

  // MARK: the badge

  func testAppBadge() {
    launch()
    XCTAssertTrue(inChat("general", timeout: 30), app.debugDescription)
    // The demo's unread chats (Family, Grace's, Linus's request) and the
    // mention in #general that's read once shown.
    // Once the count is still: the demo's extras come in at the start.
    sleep(6)
    var before = iconBadge()
    for _ in 0..<6 {
      app.activate()
      sleep(5)
      let again = iconBadge()
      if again == before { break }
      before = again
    }
    shot("badge-home")
    XCTAssertGreaterThan(before, 0, "no number on the icon")
    // Reading Family (one unread) takes one off.
    app.activate()
    XCTAssertTrue(inChat("general", timeout: 15), app.debugDescription)
    tapSettled(app.buttons["Open navigation menu"])
    tapSettled(having("Find or start a conversation"))
    let field = app.textFields["Where would you like to go?"]
    XCTAssertTrue(field.waitForExistence(timeout: 5), app.debugDescription)
    field.tap()
    app.typeText("Family")
    tapSettled(labelled(app, "label BEGINSWITH 'Family'"))
    XCTAssertTrue(having("dinner on sunday").waitForExistence(timeout: 15), app.debugDescription)
    // How many were new there ("3 new messages since …").
    let bar = having("new message")
    XCTAssertTrue(bar.waitForExistence(timeout: 5), app.debugDescription)
    let read = Int(bar.label.components(separatedBy: " ").first ?? "") ?? 0
    XCTAssertGreaterThan(read, 0, bar.label)
    shot("badge-family-read")
    sleep(3)
    let after = iconBadge()
    shot("badge-home-after")
    XCTAssertEqual(after, before - read, "the icon didn't follow Family's \(read) being read")
  }

  // MARK: several files

  func testSeveralPhotos() {
    launch()
    XCTAssertTrue(inChat("general", timeout: 30), app.debugDescription)
    tapSettled(app.buttons["Attach a file or start a poll"])
    tapSettled(having("From your photos"))
    // The PHPicker: three photos, then Done.
    sleep(2)
    dump("phpicker")
    shot("phpicker-open")
    pickPhotos(3)
    XCTAssertTrue(having("3 files").waitForExistence(timeout: 20), "three didn't wait above the composer\n\(app.debugDescription)")
    shot("photos-waiting")
    tapSend()
    XCTAssertTrue(having("3 files").waitForNonExistence(timeout: 20), "still waiting after Send")
    sleep(6)
    shot("photos-sent")
  }

  // MARK: a contact card

  /// iOS's own contacts list, opened without asking for the contacts
  /// (ContactPicker.swift): the one picked is in the form, nothing of
  /// theirs ticked, and only what's ticked is on the card. Kate Bell is one
  /// of the simulator's own.
  func testContact() {
    launch()
    XCTAssertTrue(inChat("general", timeout: 30), app.debugDescription)
    tapSettled(app.buttons["Attach a file or start a poll"])
    tapSettled(having("Someone's name"))
    tapSettled(having("sigcord sees only the one you pick"))
    let kate = labelled(app, "label CONTAINS 'Kate'")
    XCTAssertTrue(kate.waitForExistence(timeout: 15), "no contacts list\n\(app.debugDescription)")
    XCTAssertFalse(springboard.alerts.firstMatch.exists, "iOS asked for something")
    sleep(1)
    dump("contacts")
    shot("contacts-open")
    // Out of process, as the PHPicker is.
    kate.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).tap()
    XCTAssertTrue(having("Choose what to share").waitForExistence(timeout: 15), app.debugDescription)
    XCTAssertTrue(having("Choose at least one way").exists, "something of hers was ticked\n\(app.debugDescription)")
    shot("contact-form")
    // Her number: (555) 564-8583.
    tapSettled(having("564"))
    XCTAssertTrue(having("Choose at least one way").waitForNonExistence(timeout: 5), app.debugDescription)
    shot("contact-ticked")
    tapSettled(app.buttons["Send contact"])
    XCTAssertTrue(having("Choose what to share").waitForNonExistence(timeout: 15), app.debugDescription)
    XCTAssertTrue(inChat("general"), app.debugDescription)
    // Text that can be selected has its words as its value.
    let said = { (s: String) in self.labelled(self.app, "label CONTAINS %@ OR value CONTAINS %@", s, s) }
    XCTAssertTrue(said("564").waitForExistence(timeout: 15), "no card\n\(app.debugDescription)")
    for other in ["@mac.com", "555-3695", "Creative Consulting", "Davis Street"] {
      XCTAssertFalse(said(other).exists, "\(other) went, unticked")
    }
    sleep(1)
    shot("contact-sent")
  }

  func testSeveralFiles() {
    launch()
    XCTAssertTrue(inChat("general", timeout: 30), app.debugDescription)
    tapSettled(app.buttons["Attach a file or start a poll"])
    tapSettled(having("Any files"))
    sleep(3)
    dump("docpicker")
    shot("docpicker-open")
    // Browse › On My iPhone, where the script put two files.
    let browse = app.buttons["Browse"]
    if browse.exists { browse.tap(); sleep(1) }
    let local = labelled(app, "label == 'On My iPhone'")
    if local.waitForExistence(timeout: 5) { local.tap(); sleep(2) }
    dump("docpicker-local")
    // Select, where there is one: iOS 26's picker that takes several
    // opens already choosing (a circle under each file).
    let select = app.buttons["Select"]
    if select.waitForExistence(timeout: 3) {
      select.tap()
      sleep(1)
    }
    for name in ["itest-notes", "itest-owl"] {
      let f = app.cells.matching(NSPredicate(format: "label BEGINSWITH %@", name)).firstMatch
      XCTAssertTrue(f.waitForExistence(timeout: 10), "no \(name)\n\(app.debugDescription)")
      f.tap()
      usleep(500_000)
    }
    shot("docpicker-two")
    tapSettled(app.buttons["Open"])
    XCTAssertTrue(having("2 files").waitForExistence(timeout: 20), "two didn't wait above the composer\n\(app.debugDescription)")
    shot("files-waiting")
    tapSend()
    XCTAssertTrue(having("2 files").waitForNonExistence(timeout: 20), "still waiting after Send")
    XCTAssertTrue(having("itest-notes").waitForExistence(timeout: 20), "the text file isn't in the chat")
    sleep(4)
    shot("files-sent")
  }

  // MARK: Paste image

  func testPasteImageWaitsBesidePicks() {
    copyPicture(.systemTeal)
    launch()
    XCTAssertTrue(inChat("general", timeout: 30), app.debugDescription)
    let field = composer("Message #general")
    pasteImage(into: field)
    XCTAssertTrue(having("pasted-").waitForExistence(timeout: 10), "the pasted picture isn't waiting\n\(app.debugDescription)")
    // A second paste waits beside it: two files.
    copyPicture(.systemOrange)
    pasteImage(into: bottomField())
    XCTAssertTrue(having("2 files").waitForExistence(timeout: 10), "the second paste didn't wait beside the first\n\(app.debugDescription)")
    shot("paste-two-waiting")
    tapSend()
    XCTAssertTrue(having("2 files").waitForNonExistence(timeout: 20))
    sleep(5)
    shot("paste-sent")
  }

  func testThreadComposerTakesFiles() {
    copyPicture(.systemPurple)
    launch("thread")
    let field = composer("Message snack logistics")
    XCTAssertTrue(field.waitForExistence(timeout: 40), "the thread didn't open\n\(app.debugDescription)")
    shot("thread-open")
    // A pasted picture, then two photos from the +.
    pasteImage(into: field)
    XCTAssertTrue(having("pasted-").waitForExistence(timeout: 10), "the paste isn't waiting in the thread\n\(app.debugDescription)")
    tapSettled(app.buttons["Attach a file"])
    tapSettled(having("From your photos"))
    pickPhotos(2)
    XCTAssertTrue(having("3 files").waitForExistence(timeout: 20), "three didn't wait in the thread\n\(app.debugDescription)")
    shot("thread-waiting")
    tapSend()
    XCTAssertTrue(having("3 files").waitForNonExistence(timeout: 20))
    sleep(6)
    shot("thread-sent")
  }

  func testPasteIntoAnEdit() {
    copyPicture(.systemPink)
    launch()
    XCTAssertTrue(inChat("general", timeout: 30), app.debugDescription)
    let field = composer("Message #general")
    tapSettled(field)
    app.typeText("a text to edit")
    tapSend()
    let mine = having("a text to edit")
    XCTAssertTrue(mine.waitForExistence(timeout: 15))
    sleep(2)
    mine.press(forDuration: 1.0)
    tapSettled(labelled(app, "label == 'Edit message'"))
    sleep(1)
    let editing = bottomField()
    XCTAssertEqual(editing.value as? String, "a text to edit", "not editing\n\(app.debugDescription)")
    pasteImage(into: editing)
    let notice = having("Edits can only change text")
    XCTAssertTrue(notice.waitForExistence(timeout: 10), "no notice above the composer\n\(app.debugDescription)")
    shot("edit-paste-notice")
    XCTAssertTrue(having("pasted-").exists, "the picture isn't waiting below the edit")
    XCTAssertTrue(app.buttons["Save edit"].exists, "the edit closed")
  }

  // MARK: Save

  /// The viewer's Save with Photos refused: the share sheet, whose Save
  /// Image or Save to Files can.
  func testSaveFallsBackToShareSheet() {
    // Photos asks afresh (iOS keeps a refusal, or a yes, from a test before).
    app.resetAuthorizationStatus(for: .photos)
    launch()
    XCTAssertTrue(inChat("general", timeout: 30), app.debugDescription)
    revealAndTap("label == 'Image photo.png'", "the owl cam's picture in #general")
    sleep(1)
    dump("viewer")
    let save = app.buttons["Save"]
    tapSettled(save)
    XCTAssertTrue(alertButton("Don’t Allow") || alertButton("Don't Allow"), "Photos didn't ask\n\(springboard.debugDescription)")
    sleep(3)
    dump("share-sheet")
    shot("save-fallback-share")
    let sheet = labelled(app, "identifier == 'ActivityListView' OR label == 'Save Image' OR label == 'Save to Files'")
    XCTAssertTrue(sheet.waitForExistence(timeout: 10), "no share sheet after Photos was refused\n\(app.debugDescription)")
  }

  /// The GIF in #memes into Photos, moving (Photos asks first).
  func testSaveGifToPhotos() {
    app.resetAuthorizationStatus(for: .photos)
    launch()
    XCTAssertTrue(inChat("general", timeout: 30), app.debugDescription)
    tapSettled(app.buttons["Open navigation menu"])
    tapSettled(labelled(app, "label BEGINSWITH 'memes'"))
    XCTAssertTrue(inChat("memes"), app.debugDescription)
    dump("memes")
    revealAndTap("label BEGINSWITH 'Image ' AND label CONTAINS '.gif'", "a GIF in #memes")
    sleep(1)
    tapSettled(app.buttons["Save"])
    alertButton("Allow")
    XCTAssertTrue(having("Saved to Photos").waitForExistence(timeout: 15), "not saved\n\(app.debugDescription)")
    shot("save-gif-saved")
    // In Photos, as the newest.
    let photos = XCUIApplication(bundleIdentifier: "com.apple.mobileslideshow")
    photos.activate()
    sleep(3)
    // Photos' first-run "What's New".
    let next = photos.buttons["Continue"]
    if next.exists { next.tap(); sleep(3) }
    shot("save-gif-in-photos")
  }

  /// The app opened on the map, and closed: awake a little longer, it'd
  /// fill its widgets before we've looked.
  func ranOnce() {
    launch("friend-map")
    XCTAssertTrue(having("Sharing").waitForExistence(timeout: 40), app.debugDescription)
    sleep(3)
    app.terminate()
  }

  /// The home screen's gallery at our widgets. iOS lists a new app's only
  /// once it's been run, and a while after ("No Results" till then), so it's
  /// run and looked for again until it does.
  func openGallery() {
    let ours = springboard.cells["sigcord"].firstMatch
    let end = Date().addingTimeInterval(120)
    repeat {
      XCUIDevice.shared.press(.home)
      sleep(1)
      springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.72)).press(forDuration: 2.5)
      tapSettled(springboard.buttons["Edit"])
      tapSettled(springboard.buttons["Add Widget"])
      let search = springboard.searchFields.firstMatch
      tapSettled(search)
      search.typeText("sigcord")
      if ours.waitForExistence(timeout: 5) { return tapSettled(ours) }
      XCTAssertTrue(labelled(springboard, "label BEGINSWITH 'No Results'").exists, springboard.debugDescription)
      print("SGPHONE iOS doesn't list our widgets yet")
      ranOnce()
    } while Date() < end
    XCTFail("iOS never listed our widgets\n\(springboard.debugDescription)")
  }

  /// The friend map's widgets (MapWidget/MapWidget.swift), put on the home
  /// screen from iOS's own gallery: they show the demo's friends, and a tap
  /// opens the map. Left there, to look at after.
  func testMapWidgetsOnTheHomeScreen() {
    ranOnce()
    for kind in ["Friends", "Friend"] {
      openGallery()
      sleep(2)
      if kind == "Friends" {
        // Friend's two sizes come first.
        for _ in 0..<2 { springboard.swipeLeft(); sleep(1) }
      }
      shot("widget-gallery-\(kind)")
      dump("widget-gallery-\(kind)", springboard)
      tapSettled(labelled(springboard, "elementType == 9 AND label CONTAINS 'Add Widget'"))
      sleep(1)
      XCUIDevice.shared.press(.home)
      sleep(2)
      if kind == "Friends" {
        // Until the app is opened it says to open it.
        XCTAssertTrue(labelled(springboard, "label CONTAINS 'Open the app'").waitForExistence(timeout: 10), springboard.debugDescription)
        shot("widget-new")
      }
    }
    app.launch()
    XCTAssertTrue(having("Sharing").waitForExistence(timeout: 40), app.debugDescription)
    // The words come at once; time for the pictures too, to look at.
    sleep(25)
    XCUIDevice.shared.press(.home)
    let ada = labelled(springboard, "label CONTAINS 'Ada'")
    XCTAssertTrue(ada.waitForExistence(timeout: 20), "no Ada on the home screen\n\(springboard.debugDescription)")
    sleep(2)
    shot("widgets")
    dump("widgets", springboard)
    ada.tap()
    XCTAssertTrue(app.wait(for: .runningForeground, timeout: 10), "the widget's tap didn't open the app")
    XCTAssertTrue(having("Message Ada").waitForExistence(timeout: 15), app.debugDescription)
    shot("widget-tap")
  }
}
