## App lock, hiding sigcord, the incognito keyboard (`app_lock.rs`, guild-ffi `app_lock.rs`, `lib/app_lock.dart`, `AppLock.kt`, `AppLock.swift`, desktop `app_lock.rs`)

Three settings of one device, all off at first, in Privacy & Safety: Signal's
"Screen lock", "Screen security" and "Incognito keyboard". Core
(`guild_core::app_lock`) decides everything and has every word: when it's
locked, when the check is raised, what waits, what each system's setting is
called and what it can't do. The apps hand it what happened (`Do`), and do
what the answer (`View`) says: draw the lock, raise the system's check, hide
the windows. They keep nothing of it themselves.

* **A gate on the screen, not encryption.** The setting says so. The files
  are as they were ([Encryption at rest](encryption-at-rest.md)); whoever can
  read the device's files, or debug the app, isn't stopped.
* **The system's own check.** Fingerprint, face, or the device's PIN,
  pattern or password: Android's `BiometricPrompt` (before 11, the system's
  own PIN screen), iOS's and macOS's LocalAuthentication, Windows Hello. No
  PIN of ours, and nothing secret kept: only `privacy.json` in the app's data
  folder, which has the four choices. It's read before an account opens, so
  it can't be in the encrypted store.
* **What can't be read counts as on.** If `privacy.json` is there and can't
  be read, sigcord is locked and everything is on; the lock screen says why,
  and the check opens it, so nobody is locked out for good. It's read again
  whenever somebody comes to sigcord and at Unlock, and counts once it can
  be: an iPhone that hasn't been
  unlocked since it was switched on keeps it from an app started in the
  background, and with App lock off that one opens by itself. A start that
  fails is the same (guild-ffi never refuses `app_lock_start`). An app that
  gets no answer at all takes itself for locked, and asks again at every
  turn and at the lock's button.
* **No answer later** counts as locked too, if App lock was on: it may have
  been that the app was left, and core would still take it for open. So the
  app starts it again with `missed`, which locks it before anything shows.
  With App lock off nothing changes: a fault locks nobody out.
* **Not on Linux or in the browser.** There, no one way to ask who's there
  works across desktops: polkit needs a policy installed by root and an agent
  running, and says nothing useful when either is missing. A setting that
  can't be relied on isn't shown; a line says why.
* **When it locks.** At every start (a crash's and an update's too), once out
  of sight for as long as was chosen, at "Lock sigcord", and on a computer
  when its screen locks, it sleeps, or somebody else's session comes up. Out
  of sight is the app in the background on a phone, and another app in front
  on a computer. The waits are Signal-iOS's (at once to 1 hour); it starts at
  1 minute on a phone (Signal-Android's) and 15 on a computer, where looking
  something up in a browser is "out of sight".
* **The clock** is the system's since it started, sleep included
  (`CLOCK_BOOTTIME`, Apple's `CLOCK_MONOTONIC_RAW`, `GetTickCount64`):
  setting the date changes nothing. Should it go back, it locks.
* **The check raises itself once** for each time somebody comes to it.
  Cancelled, it waits for Unlock, so it never loops. "Lock sigcord" doesn't
  raise it, and nor does coming for a call that rings: the call's buttons
  would be under it.
* **Turning it on or off asks for the check**, and so does a longer wait
  while it's on (Signal-iOS's rule), as that weakens it.
* **A device whose own lock was taken off** can't check anybody. It lets in,
  and says why, as Signal-Android does: nobody is locked out for good and
  nothing is deleted. Only the system's own "there's no passcode" counts; any
  other trouble leaves it locked, to try again.

### What's drawn while it's locked

Nothing of the app: not under a cover, and not to a screen reader. The
lock's own words are read out, and who's calling. (GPUI tells a screen reader
of no text by itself, so on the computer the lock says each: `said`.)

* **Phones.** The lock is the first thing in the app's widget tree
  (`AppLockGate`), and the app behind it is neither painted, in the semantics
  tree, nor focusable, and its animations stop. It's kept, so a half written
  message and an open sheet are there after. Started locked, the home screen
  isn't built until it's open. Dart hears "inactive" rather than "resumed"
  meanwhile, so nothing counts as read.
* **Computers.** A plugin of the window's root returns the lock instead of
  the app's view (`app_lock/gate.rs`), which then isn't drawn at all: no
  accessibility nodes, no listeners, no text input. Our key handlers stop at
  the lock; only Quit, Hide, Tab and Enter do anything. What had the keyboard
  as it locked has it again after: a dialog takes it from a box of its own
  that's no longer drawn.
* **No frame of a chat at the return.** What a window showed last is what
  the system shows first. Android covers the window with a plain view as it
  starts, iOS puts a window of ours over the app before the system takes its
  picture, and the Mac puts a plain view over the content (and our icon in
  place of a minimised window's picture); each goes when the lock is on the
  glass. On Android, dialogs of ours close; on iOS what's presented over the
  app does.
* **What was asked for waits**: a notification's chat, a link, a share. The
  newest alone, and it opens once after unlocking. A file pressed before it
  locked and fetched only after does too: another app's window or the share
  sheet would come over the lock. On Android another app's screen is part of
  our own window's task, so it was what sigcord's icon brought back, with no
  check: with App lock on, a file, a link or the share sheet gets a task of
  its own. It's that app's then, and stays in it. Home screen widgets show
  "Hidden by App lock" for as long as App lock is on, as they're drawn by the
  launcher, which can't be told in time.

* **The system's file picker.** Android's is another app: looking through it
  for longer than the wait locks sigcord, and what was picked is there once
  it's unlocked. The iPhone's is over our own window, which stays in front:
  picking takes as long as it takes. Left for another app until it locks, it
  closes with nothing picked, as all that's presented there does.
* **What was typed is never dropped.** A locked notification has no Reply,
  but one from before it could be told may. Such a reply isn't sent for
  whoever holds the device: at the unlock it's in its own chat's draft, after
  what's there, whatever was pressed since and whatever opens. Core keeps it
  until then (`engine/waiting_replies.rs`), saved before the press is
  answered: the press may have started the app, and the system may end it
  before anybody unlocks it. Then it's there after the next start and unlock.
  From the unlock on it's a draft, and lasts as long as the app runs. A
  share that something newer replaces is gone, as without App lock.
* **A voice message being recorded** stops as it locks, and waits in its chat
  ([Recording voice messages](voice-recording.md)), as Signal's does.

### Notifications

As Signal-Android's: who, not what ("Ada: Locked message"), and no buttons.
Core's fold does it (`notify_fold/locked.rs`), so what's up is said again,
quietly, as it locks and as it opens. While App lock is on and it's open,
buttons need the phone unlocked (Android 12 and iOS), and there are no
conversation shortcuts or Siri suggestions, which would name chats in the
launcher and the share sheet. The friend map's say who in the title, so
theirs becomes "Friend map: Something new from a friend". A computer takes the
map's down instead, and the Mac an event's reminder: GPUI posts those there,
and can't change one quietly.

After a crash or a kill, a phone's notifications stay as they were, in full,
until sigcord next starts: nothing of ours runs to change them. Signal's do
the same.

### Calls

A ringing call can be answered without unlocking, as it can over the phone's
own lock screen: the lock shows core's call screen (`calls/screen.rs`), with
who it is and its buttons, and nothing else. Answered, the call goes on
there. A question that's up as it rings goes away, as Android's covers the
whole screen, buttons included; the lock's own button asks again.

### Hiding sigcord

| | App switcher | Screenshots, recordings, shared screens |
|---|---|---|
| Android 13+ | `setRecentsScreenshotEnabled`, and a cover of ours | `FLAG_SECURE` |
| Android 7 to 12 | `FLAG_SECURE`, both at once, and the cover | |
| iPhone | our blank page | no app can: the text says so |
| Mac | (none: Mission Control shows windows) | `NSWindow.sharingType`; from macOS 15 ScreenCaptureKit ignores it, and the text says so |
| Windows | | `SetWindowDisplayAffinity` |
| Linux | | no way: not shown |

Android's flags are about the picture it keeps of an app. Opened straight
from the app, the switcher shows the window itself, live, until another app
is chosen, and there both flags leave the chat readable (Android 14). So as
Android says that the switcher opens (`ACTION_CLOSE_SYSTEM_DIALOGS`,
"recentapps", by the button or the start of a swipe) every window of ours
gets a blank view, until it has the keyboard again. A launcher that doesn't
say so shows the window until it's left.

App lock hides the app switcher's picture by itself; on Android 12 and older
that means screenshots too. A [view-once photo](view-once.md) hides the
window whatever the setting: the two are kept apart and either is enough, so
closing the photo doesn't show what the setting hides. Sharing our own screen
in a call still works, and says that the others don't see sigcord.

### The incognito keyboard

Android 8 and up. `IME_FLAG_NO_PERSONALIZED_LEARNING` on every text field:
Flutter has it as a setting of each field, so it's put into the message that
opens the keyboard, for all of them at once (`IncognitoMessenger`). It's a
request, and the setting says that a keyboard may ignore it.

### Tests

Core's rules have property tests: whatever order starts, taps, calls, clock
changes, answers and settings come in, locked gives nothing out, and what
waited opens once (`app_lock/tests.rs`), with settings that can't be read
too. The apps' tests look for a chat's
words in what's drawn and in the accessibility tree
(`mobile/app/test/app_lock_test.dart`, `clicks_ui_tests/locking.rs`). A
refused start is tested in Dart and Swift (`RunnerTests`); Kotlin has no
tests of its own. The
check itself is behind a trait on the desktop: tests, the demo and the
screenshots have a made-up one, and never raise Touch ID or a password.
