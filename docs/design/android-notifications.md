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
  and marks the chat read, as Signal does; it stays up so until the
  chat's next message or its opening. Reply is left off where it
  can't work: message requests and announcement-only channels (core's
  `Notification.can_send`).
- While App lock is on there's no shortcut (the launcher and the share
  sheet would name the chat), and the buttons need the phone unlocked; while
  it's locked, no words and no buttons ([App lock](app-lock.md)).
- Reactions to your messages have a channel of their own, without a badge,
  so Android's settings can turn them down apart. One that only says more
  is soundless by its group's alert behaviour, as NotificationCompat's
  `setSilent` does it: a channel's importance can't be changed per post.

## Presses after a restart, and chats open in the background (both phones)

- A press can come after the app is gone: Android kills a background
  process when it likes, and iOS terminates apps. Android then runs Dart
  without a window (`Native.engine`); iOS launches us in the background,
  with a background task for the press (`Notify.swift`). The account
  opens by itself and `Notifier` takes the queued presses.
- **A window may be new to an old app.** While we stay connected, the app
  outlives its window: swiped away and opened again it's the same Dart with a
  new `MainActivity`. What that was opened for (a notification, a link, a
  share, a widget) comes to `onCreate`, not `onNewIntent`, and Dart had long
  asked for its launch target, so a tap went to the chat last open. Both now
  go one way (`arrived`), told to Dart if it listens and kept for it if it
  doesn't yet.
- **Once.** Android remakes a window it ended (or starts one from Recents)
  with the intent that first opened it: a share already sent was offered
  again. Such an intent asks for nothing (`LAUNCHED_FROM_HISTORY`, or a saved
  state).
- **One window.** A link or a share while a picker of ours is open can't be
  given to the window under it, so Android starts another. There's one
  Flutter engine, which goes with the newest window: the older one closes,
  and its picker with it, or Back would lead to an empty window.
- iOS keeps a launching tap for Dart to ask for (`launchTarget`), and one
  while Dart runs is told at once, never both: it was followed twice.
- iOS suspends us once the press is done, and may end us there unwoken,
  so a press is done only once core has done its part: Mark As Read (and
  the read after a Reply) is `mark_read_reported`, which returns with the
  read on disk and our other devices and the senders told. `mark_read`
  saves at the next tick and tells them from a task of its own; a press
  answered on it could come back unread at the next start, unheard by
  Signal's apps.
- Both phones hold the process from the press until Dart says it's done
  (the answer to "action", or "actionsDone" for presses it took), one Dart
  path. iOS holds it with a background task (about 30 s). Android, which
  held it for a fixed 9 s whatever Dart was doing, holds it with a short
  foreground service (`PressHold.kt`, shortService on 14+): a notification's
  button may start one from the background, it may run about 3 minutes,
  and its notice shows only if a press takes over 10 s (Android 12+). The
  press's broadcast can't be the hold: a button's is a foreground one
  (`FLAG_RECEIVER_FOREGROUND`, seen on Android 14), which Android gives
  10 s counting the cold start, and while it's held Android sends us no
  other broadcast, so a second press waited on the first; a Reply alone
  may wait 25 s to go. WorkManager would add a dependency to keep a process
  that Dart already works in, and would retry a press on its own, which iOS
  doesn't. Each press lets go after 2 minutes if Dart never says (a hung
  send). In an app restricted in the background Android quietly won't make
  the service a foreground one, so there the broadcast holds the press, for
  9 s.
- Both phones make and post notifications off the main thread, in order
  with taking them down: the sender's photo (iOS's `updating(from:)`, a
  synchronous call into Intents; Android's photo decoding and conversation
  shortcut) held it up, for seconds under load.
- The demo is a new world at each start, under new ids, so a press from
  before names a chat that isn't there. Each world keeps its chats' names
  in its folder (`places.json`), and `demo_chat` finds the chat of the same
  name in the next one (`guild_core::demo::chats`), as `carry_sends` does
  for unsent texts. A real account's ids don't change. On Android the
  demo's folder is the cache one the window's files channel names; a
  windowless start answers that too (`Native.engine`), or the new world
  went elsewhere and the last one wasn't found.
  A tap on reactions names a message too: the demo asks one question in
  Book Club, and a new world asks it again (`demo_ours`), so a tap that
  starts the app has somewhere to land.
- The demo (`SG_AUTODEMO`, as the itests build it) opens at once, as a
  linked account does, not after the first frame: a start for a press
  may draw none (Android's doesn't), so the press waited until the app
  was opened, and the itests, which open it to look, passed anyway.
- A chat open while the app isn't in front (Home pressed, Stay connected,
  or a background start, which opens the first channel) isn't being read:
  what comes there stays unread, sends no read receipts and notifies,
  until the app is in front again, when it's read (`GuildStore.inFront`,
  `backInFront`). It used to read everything that came, silently.
- "Couldn't send your reply" has an id of its own: under the chat's, its
  next message replaced it at once.
- Android: a press that starts the process answers its notification at
  once too (`Notify.press`); a Reply left unanswered spins in it.
- One that goes as its chat is read on another device (notifications.md,
  Read somewhere else) is looked for in the system's own list by the same
  runs, with the app in the background: the demo's phone reads a chat
  again and again (`notify_away_demo.dart`), so a step missed on a slow
  machine comes round. Reactions to a message of ours go round the same
  way (`SG_OPEN=notify-reactions`; iOS's tests only).
- Checked by pressing the system's own buttons on the demo:
  `./dev itest android notify` (adb and uiautomator, the process killed
  with `am kill`) and `./dev itest ios notify` (an XCUITest bundle that
  drives SpringBoard, `mobile/app/ios/NotifyUITests`), in
  `scripts/notify-itest.sh`. On Android it waits, with a deadline, for
  the app's own word that the press is done (its log), then looks; it
  used to sleep a fixed time. The demo's bots post every few seconds, so
  the iOS test long-presses banners as they come (Notification Center's
  cells take no long press from XCUITest), and taps in the app only once
  no banner covers its top. In the background the simulator runs the app
  at background priority, which a busy Mac can starve for a minute, until
  runningboard may end it (a banner shown with the app in front goes with
  Home, so the banner has to come from the background). So the tests that
  terminate the app start it again if it was ended before its banner
  came, and after the press give it a while in the background, then check
  in front, not wait for a bot's banner. A reply has gone by then, so it's
  looked for a few screens back. State 2 there is only what iOS
  would do: the simulator doesn't suspend an app with background audio.
  Launched with `SG_NOTIFY_QUIET`, the app asks for notifications without
  sound, so the runs don't beep on the Mac. It keeps that (in its
  defaults), since iOS starts it for a press without the test's
  environment, and asking again with sound turns sound back on.
