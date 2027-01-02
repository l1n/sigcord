## Debug log (`crates/guild-log`, `lib/debug_log.dart`, `app/debug_log.rs`)

Testers' phones are out of reach: a log they choose to share is the only
way to see what went wrong. Signal's apps settled this with a debug log
anyone can send from Settings, so we do the same, on all three apps.

* **One setup, in Rust** (`crates/guild-log`). Everything that matters
  happens in the core, and every app already loads it, so the log is a
  `tracing` subscriber there rather than one per platform. Lines go to a
  rolling file in the app's own folder: `sigcord.log` and `sigcord.1.log`,
  5 MB each, so at most 10 MB, times in UTC so a tester's lines line up
  with ours. On Android each line also goes to logcat (tag `sigcord`), on
  iOS to the unified log (Xcode's console). The level is `info`, and
  `debug` for our own crates (`guild_*`). Panics are logged with their
  backtrace before the process goes. The dependencies are the
  `tracing-subscriber` every workspace already had; the file, logcat and
  syslog writers are ours, a few lines each.
* **Started first.** Android starts it in `Native.engine` (before Dart, and
  before TLS setup); iOS first thing in `didFinishLaunching`; the desktop
  in `main`, before anything else. Linking and connecting trouble is the
  most likely thing a tester will need to share, so it has to be in it.
* **Where.** Android: `no_backup/logs` (left out of Google's backups).
  iOS: `Library/Caches/Logs/sigcord`. macOS: `~/Library/Logs/sigcord`,
  where Console.app looks. The desktop still logs to the terminal as well
  (with `RUST_LOG`), and the screenshots log to a temporary folder.
* **Kotlin, Swift and Dart** log into the same file: `DebugLog.kt` and
  `DebugLog.swift` call `sg_log(level, tag, msg)`; Dart's uncaught errors
  go in as their type, first line and top frames (a later line could quote
  what someone typed). RingRTC's warnings go in; its info lines, many in a
  call, stay in the system log. In logcat their lines are under `sigcord`
  too, as `native: <their tag>: …` (`adb logcat -s sigcord`).
* **Sharing.** Settings → Debug log (on Android and iOS also on the start
  screen, before linking, and a shake anywhere; on the desktop at the
  bottom of Privacy & Safety, and Help → Debug Log or Ctrl/⌘+Shift+L:
  Shake to open, below) shows the size and the last lines. Share writes
  `sigcord-debug-<UTC date>.txt` and opens the share sheet, after saying
  what's in it. Copy takes the newest 200 KB. The file starts with a
  header: app version and build, OS version, device model, and the
  backend (demo, Signal, or not linked yet: never the number). The
  desktop has Open Log Folder and Copy Log instead of Share.
* **Send to developer.** When `assets/update.json` names a `developer`
  (an ACI), a button sends the log, after asking, as an ordinary 1:1
  Signal message with the file attached and one line,
  `sigcord debug log <version> (<build>) <platform>`. It goes through
  core's usual send (`Client::send_debug_log`), so it's end to end
  encrypted like anything else, and the tester sees it in that chat.
  Empty, there's no button. The demo never shows it: it would send
  nothing real, and a button that does nothing is worse than none.

### Shake to open (`lib/shake.dart`, `Shake.kt`, `AppDelegate.swift`)

A tester who has just hit a bug wants the log then, not after finding
Settings. Discord's mobile app opens its bug report on a shake; ours opens
Debug log.

* **Telling a shake, with nothing new.** Android: the accelerometer
  (`Shake.kt`), with the test Square's Seismic uses for their own shake
  to report: over the last half second, at least a quarter of a second of
  samples, three in four of them stronger than 13 m/s² (about 1.3 g,
  gravity included). A bump, a step or a phone put down is that strong for
  a moment, never that long, and walking stays near 1 g. One shake counts
  once, then a second's quiet. The sensor runs only while the window is
  resumed and the setting is on (about 50 samples a second, next to no
  power), and a shake while the window has lost focus (the notification
  shade, a system dialog) says nothing. iOS has the gesture already:
  `motionEnded(.motionShake)`, caught by the app's window: the
  application keeps the event for shake to undo, so it never reaches the
  app delegate. Nothing while a system screen is presented over the app
  (a share sheet, a picker, the spam check). No package such
  as sensors_plus: two small native pieces say "shake" on one channel.
* **When it opens nothing.** One set of rules, in Dart, for both phones
  (`ShakeToOpen.whyNot`): the setting is off; Debug log is already open
  (from a shake or Settings); a call is placed, answered or ringing us
  (1:1 or a group's ring), or its screen is still up after it ends,
  because the phone moves at an ear or in a waving hand and the call's
  buttons must stay in reach (and our only camera and screen sharing are
  a call's); a dialog, sheet or menu is on top, waiting for an answer;
  a text box has the keyboard up (on iPhone a shake there is iOS's Undo).
  Otherwise it opens from wherever the app is, the start screen before
  linking included.
* **No question first.** Discord asks "report a bug?"; we open Debug log
  at once. It's only a page: it shows the log and sends nothing, Back
  closes it, and Share and Send to developer still ask. A question would
  cost every wanted shake a tap, and an unwanted one the same tap as Back.
  The page says a shake opened it, with Turn off beside that: before
  linking there's no Settings to turn it off in.
* **The setting.** Settings → Shake to open debug log, under Debug log,
  on by default. It belongs to the phone, not an account: `shake.json`
  beside `appearance.json`, read at start, before there's an account to
  keep it in. Off, Android's sensor stops.
* **The desktop has no shake.** Help → Debug Log, and Ctrl/⌘+Shift+L from
  anywhere in the window (in the shortcuts list), open the same log in a
  dialog of its own; not over another dialog. Before linking there's no
  main window, and the menu opens the log's folder.

### Scrubbing

The log leaves the phone, so it must not say who anyone is or what they
wrote. Our own code logs ids, counts and stages, never message bodies,
attachment or file names, profile names, numbers, emails, group titles,
keys or tokens. Under that, every line goes through
`guild_log::scrub` before it's written anywhere, file or system log,
because third-party crates, error texts and panics quote what they like.
In order, repeated until nothing changes:

* URLs keep their scheme and host only. A signal.org path stays (which
  API failed); invite links, contact links and link previews keep nothing
  after the host.
* Emails become `[email]`.
* UUIDs (ACIs, PNIs, our ids) become `…a1b`: the last 3 characters tell
  lines about the same person apart without saying who.
* Byte arrays as Rust prints them, 8 numbers or more, become `[… N bytes]`.
* IPv4 and IPv6 addresses become `[ip]`.
* Phone numbers become `[phone]`: `+` and 7 to 15 digits with spaces,
  dots, dashes or brackets between groups, and the North American forms
  ((555) 123-4567, 555-123-4567, 555.123.4567, 555 123 4567).
* Hex longer than 16 characters, and base64 or base64url longer than 20
  that ends in base64's padding or looks random (digits mixed with
  letters, or many capitals, or two pairs of letters that words don't
  have, or changing kind often), become `…a1b`. Random 16-byte keys
  without padding get through 5 times in a million (83 before the pairs
  of letters); 24 bytes and more, none in a million tries.
  Some long identifiers in plain words (a target triple, a long crate
  path) are cut too: too much is better than too little.

It's tested on examples and with property tests: random numbers, emails,
UUIDs and padded keys in random text never survive, and scrubbing never
panics and settles. For keys without padding a test counts the same
100,000 each time, and lets 1 through at most. Reqwest's errors quote the
URL they fetched (a GIF search, a place for the weather, a link someone
sent), so `http_get` drops it before the error goes anywhere.
