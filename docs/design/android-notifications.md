## Notifications on Android (`Notify.kt`, `lib/notify.dart`)

- A chat's notification is a conversation, as Signal's are:
  MessagingStyle with its last eight notified messages, each with its
  sender's photo (or their initial on their colour), the chat's name for
  groups, and a long-lived conversation shortcut on Android 11+ so the
  system shows the photo large with our icon as a badge.
- Mark read and Reply work without opening the app. A press reaches Dart
  as "action"; if Dart isn't listening yet (the process was started for
  the press), Kotlin keeps it until Dart asks (`takeActions`). Reply
  shows the sent text in the notification at once (Android expects that)
  and marks the chat read, as Signal does. Reply is left off where it
  can't work: message requests and announcement-only channels (core's
  `Notification.can_send`).

## Presses after a restart, and chats open in the background (both phones)

- A press can come after the app is gone: Android kills a background
  process when it likes, and iOS terminates apps. Android then runs Dart
  without a window (`Native.engine`); iOS launches us in the background,
  with a background task for the press (`Notify.swift`). The account
  opens by itself and `Notifier` takes the queued presses.
- The demo is a new world at each start, under new ids, so a press from
  before names a chat that isn't there. Each world keeps its chats' names
  in its folder (`places.json`), and `demo_chat` finds the chat of the same
  name in the next one (`guild_core::demo::chats`), as `carry_sends` does
  for unsent texts. A real account's ids don't change. On Android the
  demo's folder is the cache one the window's files channel names; a
  windowless start answers that too (`Native.engine`), or the new world
  went elsewhere and the last one wasn't found.
- A chat open while the app isn't in front (Home pressed, Stay connected,
  or a background start, which opens the first channel) isn't being read:
  what comes there stays unread, sends no read receipts and notifies,
  until the app is in front again, when it's read (`GuildStore.inFront`,
  `backInFront`). It used to read everything that came, silently.
- "Couldn't send your reply" has an id of its own: under the chat's, its
  next message replaced it at once.
- Android: a press that starts the process answers its notification at
  once too (`Notify.press`); a Reply left unanswered spins in it.
- Checked by pressing the system's own buttons on the demo:
  `./dev itest android notify` (adb and uiautomator, the process killed
  with `am kill`) and `./dev itest ios notify` (an XCUITest bundle that
  drives SpringBoard, `mobile/app/ios/NotifyUITests`), in
  `scripts/notify-itest.sh`. The demo's bots post every few seconds, so
  the iOS test long-presses banners as they come (Notification Center's
  cells take no long press from XCUITest), and taps in the app only once
  no banner covers its top.
