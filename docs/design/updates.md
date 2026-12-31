## Android updates through a Signal group (`lib/updates.dart`, `Updater.kt`)

Testers' phones update from a Signal group the publisher posts APKs to.
There's no server of our own, and a group is the one channel that already
reaches every tester end to end encrypted, from a sender Signal
authenticates.

* **Config** (`mobile/app/assets/update.json`): the update group's invite
  link and the publishers' ACIs. It's a JSON asset rather than a
  dart-define because it goes into every build with no flag to remember: a
  build made without it would strand whoever installs it, since they'd
  never hear of the next one. `mobile/publish-update.sh` refuses an APK
  whose config is empty for the same reason. Empty, the feature is off and
  invisible: nothing is joined or shown. Half filled in or malformed counts
  as empty, and says so in the log. The link and the ACIs are in the
  source and in every APK, so keep the group's link on approval.
* **Joining.** With a linked account (never the demo), on Android, the app
  uses the link at each start. It joins, or asks to when the link needs
  approval, and the publisher lets testers in from their Signal app.
  Already in, presage answers from its store with no network. The
  watcher (in core, below) then sets the group's notifications on this
  device to Nothing, muted for good, so it never notifies or counts as
  unread, and makes it one of the app's own groups, which no list shows.
  The bridge's invite preview carries the group's id (never its master
  key), so core can tell which group is the update group.
* **The trade-off:** groups belong to the account, not the app. The update
  group shows in the person's official Signal apps (phone and desktop)
  like any other group (not in ours), and notifies there unless they mute
  it. Leaving it there makes the app join again at its next start,
  because it's how updates arrive.
* **What counts as an update:** a post from a publisher's ACI, with a line
  `sigcord update 1.2.3 (2045)` and an .apk. The .apk is recognised
  by its type (`application/vnd.android.package-archive`) or its name,
  because Signal Desktop may send it as `application/octet-stream`. Its
  versionCode must be above ours. The number is the APK's versionCode,
  which is what Android compares. A split-per-ABI build adds 1000 × the
  ABI's number to the build number, which `./dev apk` sets from the time
  and never lowers (arm64: 2000 + n), so publish the
  same kind of build each time. `mobile/publish-update.sh` reads it from
  the APK (aapt) and prints the post; it never sends anything. The highest
  version wins, and of a version posted twice, the later post. Signal gives
  new members nothing from before they joined, so a tester sees only posts
  from after they were let in. Signal's servers keep a file for a limited
  time, and disappearing messages would remove the post, so post the build
  again for anyone who comes late, and keep the group's timer off. An
  update is offered as a banner above the chat and one notification per
  version (its own Updates channel), whose tap installs.
* **Installing.** Core downloads the attachment with the usual fetch into
  the updater's folder in the app's private cache (`Updater.kt`'s `dir`),
  at once when installing by itself, else when Install is tapped. Then
  `Updater.kt` checks it before Android
  sees it. The package name must be ours, and its versionCode above ours
  and equal to the post's. Its signing certificates must equal the
  installed app's: SHA-256 of each of `apkContentsSigners`, or of
  `signatures` before Android 9 or when a file's `signingInfo` is missing.
  Then it goes through a PackageInstaller session. The first time, Android
  needs "Install unknown apps" for us (REQUEST_INSTALL_PACKAGES): the app
  opens that setting and carries on when the person comes back. Then
  Android asks "Update this app?" itself, unless the app installs it by
  itself (below), where Android allows that. Android also refuses an update
  signed with another key; checking first means junk never reaches its
  installer, and the person is told why. The permission is in the direct
  build's manifest even with an empty config, so the app is listed (off)
  under "Install unknown apps" either way.
* **Afterwards.** Android ends the app as it replaces it, with its
  notifications, and leaves the person on the home screen. So, as
  Signal's own APK does ("Signal successfully updated",
  `ApkUpdateNotifications.showUpdateSuccess`), the new version posts
  "sigcord updated to 1.2.3" in the Updates channel, and its tap opens
  the app. It comes from the same trigger as Signal's: PackageInstaller's
  success for our session reaches `UpdateReceiver` in the new version,
  which Android starts for it. Only our own session's answer comes there,
  so an install by adb or a store says nothing. Before committing, we
  note the versionCode being installed, and the new version speaks only
  if it is that one, and once.
* **Signing is the trust root.** The publisher's ACI decides what's
  offered; the APK's key decides what installs. Release builds were signed
  with the Mac's debug keystore, whose password is the well-known
  `android`, so the file alone could sign an update phones accept. They're
  now signed with an app signing key of our own (`./dev keys new`,
  `scripts/signing.sh`: a PKCS12 keystore outside the repo, its password
  in the macOS Keychain, handed to one build at a time). Google Play signs
  its installs with a key of Google's instead (docs/release/google-play.md,
  Signing), so a Play install and a direct one can't update each other. The first such build is also a new package, `com.noblejury.sigcord`, so
  it can't update a debug-key install at all: the old app moves people to
  it (The move, below).
  Any other key is still refused: within a package, only its own signer;
  across, only the move.
* **Only the direct build.** Google Play forbids an app from updating
  itself any other way, so the updater is the `direct` flavour's
  (`src/direct`: `Updater.kt`, `UpdateReceiver`,
  REQUEST_INSTALL_PACKAGES). The `play` flavour has none of it, and
  `UpdateWatcher.start` returns at once there (`appFlavor`), so it never
  joins the group.
* Tests: the Dart side (offer → check → install, refusals, the banner)
  against a fake of core's watcher and a fake `Updater.kt`
  (`test/updates_test.dart`); the watcher itself in core (below). On the
  emulator,
  `./dev itest android update` (`scripts/update-itest.sh`) does it for
  real on the demo's own update group (`lib/update_demo.dart`, guild-ffi's
  `update_demo.rs`, debug and profile builds only): 1.0.0 (2001)
  installed, newer APKs posted. Refused before Android is asked (no
  install session made): 1.0.1 signed with a throwaway key, another app's
  APK signed with ours, and 1.0.0 posted as 1.0.1. Not offered: posts at
  or below ours. Then the install itself: banner and notification,
  Install, "Install unknown apps" allowed in Settings, Cancel on Android's
  question, Install again from the notification, Update; "sigcord updated
  to 1.0.1" appears, and its tap opens 1.0.1 with the app's files,
  settings and first install time kept. An adb install over it says
  nothing. 1.0.1 signed with the new key over 1.0.0 on the debug key is
  refused too. Then the move (below).
  Then installing by itself, and Android asking anyway (below).
  Untried: a release build (R8, and not debuggable, so the test can't hand
  it files), a real update group and account, a real phone.

### One watcher, in core (`crates/guild-core/src/updates.rs`)

Each app had its own copy of the updater (the Mac's in Rust, Android's and
iOS's in Dart), and the same fix had to be made twice. Now what decides
lives once in core, and each app only checks and installs.

* **In core:** reading `update.json` (`Config`, the developer's ACI too),
  reading posts (each platform's line: Android's, the Mac's with its
  `sig=`, iOS's with its page) and which offer wins, and the watcher
  (`updates/watcher.rs`). It joins the group through its link, retrying a
  failed join on a reconnect after a minute; quiets it; and makes it one
  of the app's own groups (`Client::set_app_groups`), which Home and its
  badge, the inbox, search, the quick switcher, groups in common, share
  targets and notifications all leave out. They're saved with the state,
  so after a restart the group is hidden from the first view, before the
  watcher has joined again; a build whose `update.json` is empty or wrong
  lists it again (`updates::off`), so it can't stay hidden for good. It looks at the group when a
  post arrives there (once a burst settles), on reconnecting, and every
  half hour by the clock even when nothing arrives (a post missed while
  asleep, a download that gave up). The best offer it hasn't been told to
  skip is the one. It downloads into the app's folder (at once on the Mac,
  and on Android when installing by itself; else when the app asks),
  keeps a finished download across a restart, gives up on one still going
  after 30 minutes, and tries a failed one again at the next look. It
  clears downloads of builds already reached.
* **In each app:** the folder, checking what was downloaded (the Mac's
  Ed25519 signature, its unzip and bundle; Android's package, version and
  signer, and the move to `com.noblejury.sigcord`), installing it, and whether now
  is a safe moment. When its checks refuse an offer the app says so
  (`refuse`), and core never offers that one again this run but offers
  the next best: the Mac moves straight on; Android's banner keeps the
  refusal until it's closed, unless something newer comes, and Try again
  checks the refused one again.
* **The apps see** the watcher's state, `{phase, group, offer, path,
  error}`: the desktop directly, the phone as `{"type":"update"}` changes
  from guild-ffi's `updates.rs` (`update_watch`, `update_fetch` on an
  isolate of its own, `update_refuse`, `update_auto`).
* **Old builds** read the same posts and `update.json`, so the formats
  didn't change, only where they're read. Core reads each line exactly as
  that platform's own parser did (Dart's line ends and whitespace for
  Android and iOS, and Dart's `Uri` for the install page; Rust's for the
  Mac), and `tests/vectors/update_post.json` and `update_config.json` pin
  it: before the old parsers went, both ran against those cases and gave
  core's answers, but for two configs with a BOM or U+0085 in the link,
  where the old Mac and phone already disagreed and core follows the
  phone. The shipped file has neither.
* Tests: unit tests beside it (the lines, the config, choosing, clearing
  old downloads), the policy on the mock network
  (`crates/guild-core/tests/it/updates.rs`: newest wins and is kept across a
  restart, a stalled download given up and tried again by the clock, a
  failed one again on reconnecting, refusals, downloading only when
  asked, iOS's page), and in `stages.rs` the group hidden from Home, the
  inbox, search, the switcher, groups in common and notifications while
  its posts become the offer, and hidden from the first view after a
  restart until updates are off. guild-ffi's tests run it on the demo's
  update group.

### Installing by itself (`AutoUpdate.kt`)

Updates install with no tap wherever Android allows it. Settings → Install
updates automatically, on by default; off, it's all as above.

* **What Android allows.** From Android 12, an app may update itself with
  no question (`SessionParams.setRequireUserAction(USER_ACTION_NOT_REQUIRED)`)
  when it holds REQUEST_INSTALL_PACKAGES ("Install unknown apps" on),
  declares UPDATE_PACKAGES_WITHOUT_USER_ACTION (a normal permission, in the
  direct manifest), the new APK targets a recent enough SDK (AOSP: 29 on
  Android 12, 31 on 14, 33 in main today; we target 36), and no other
  installer owns the app's updates (Android 14+, `setRequestUpdateOwnership`). Being installer of
  record isn't needed: Android counts an app updating itself
  (`isSelfUpdate` in AOSP's `PackageInstallerSession`), so an install by
  adb, a browser or a file manager updates by itself too (seen on the
  emulator). Android also asks if one installer updated the same app
  silently in the last 30 s (`SilentUpdatePolicy`), and the target SDK bar
  rises with each Android.
* **When it asks anyway**, the session comes back STATUS_PENDING_USER_ACTION.
  `UpdateReceiver` drops it (abandons the session) rather than put Android's
  question in front of whoever is using the phone, and the offer goes back
  to the flow above: the banner's Install and the "Update available"
  notification, whose tap installs and Android asks. Not tried by itself
  again until the next start. The same when "Install unknown apps" isn't on
  yet (the first update is the person's) and before Android 12, where the
  setting is greyed out.
* **Before, in the background.** As soon as a post is seen (the app
  running, or kept running by Stay connected), it's downloaded and checked,
  every check as above, before anything else. A refusal shows on the
  banner, and the move's new app shows as the move: neither is installed.
  What passes is held in the downloads folder: a restart finds it and
  checks it again rather than downloading it, and a download that failed
  offline goes again on reconnecting. No notification while it can go by
  itself; the banner says "sigcord 1.2.3 installs by itself when you're not
  using the app", with Install now (as above: Android asks).
* **When.** Android ends the app as it installs, so only when nobody loses
  anything: not while the app is on screen, nor a screen it opened (a
  picker, the share sheet: `Updater.kt` looks at our task too), nor in a
  call (ringing or under way), nor while one of our messages uploads. The
  screen off counts as not on screen. It's tried 5 s after the app leaves
  the screen (a glance at another app costs nothing), when a call changes,
  when an upload may have finished, and every minute while it waits, so a
  quick install happens on leaving the app even without Stay connected,
  before Android freezes the process. Started without a window (Stay
  connected at boot), it goes as soon as it's checked.
* **Waiting too long.** A wait has no end of its own: a call can last
  hours, and a call state that's wrong lasts until the app restarts. On
  2026-12-21 a phone's 1:1 ring stayed up in the app for five hours (its
  end was lost; core now lets a ring go after 65 s), and two releases
  waited, downloaded and checked, with nothing to see outside the app and
  nothing in its log. So, checked an hour ago and still held with the app
  off screen, the person is told: the "Update available" notification
  (once per version), whose tap installs and Android asks. It still goes
  by itself as soon as it can. On screen there's no notification: the
  banner says it. Why it waits (on screen, a call, an upload, a screen of
  ours) goes in the debug log when that changes, not at every look, with
  the offer, the check, the install and Android's answer.
* **Afterwards**, as above: "sigcord updated to 1.2.3", from our session's
  success. Stay connected comes back by itself (`BootReceiver` takes
  MY_PACKAGE_REPLACED, which also lets a foreground service start for 20 s).
  If the friend map was sharing in the background when we installed (its
  `LocationShareService` running), the new version starts that service again
  through its own `start` and starts the app without a window, so the map
  carries on sharing, or stops it (`ReplacedReceiver`; Location.kt stops
  the service on Dart's first word if that's "off").
* **Update ownership: not requested.** `setRequestUpdateOwnership` only
  counts on a first install, and our only first install is the move, where
  it would make the old package own `com.noblejury.sigcord`'s updates: every update
  `com.noblejury.sigcord` then installs itself would ask ("update owner reminder").
  It wouldn't block adb (`install -r` from the shell is exempt), but it
  buys nothing either, since updating ourselves needs no ownership.
  `setInstallerPackageName` is left alone too: it's the caller already, and
  only INSTALL_PACKAGES holders may name another.
* Tests: `test/updates_test.dart` (checked at once, held while on screen,
  no window, calls, held past the hour (told once, still by itself after;
  never while on screen; the log's lines), uploads, Android asking anyway, in front after all,
  "Install unknown apps" off, refusals and the move never installed, a failed download checked once core has it, the setting off and
  back on, Android 11, the banner and the setting). On the emulator, `./dev
  itest android update`: C offered to B (installed by its own session) with
  Stay connected on: checked at once, nothing while on screen, installed
  with no question once the app left the screen, "sigcord updated to 1.0.2",
  Stay connected back in a new process, data kept. Then B installed by adb
  with its updates owned by another installer: Android wants the person, the
  session is dropped with nothing on screen, then the notification and the
  banner's Install, Android's question, updated (and Android drops the other
  installer's ownership once the person says yes). The refusals and the move run with the setting on.
  `./dev itest android location` ends with the friend map's side: the
  version noted, the same APK installed over it with the map off since,
  and the service the new version starts again then stopping.
  Untried: a real phone, Android 12, 13 and 15 to 17 (the emulator is 14),
  the friend map's sharing coming back (the demo restarts with nothing
  shared in the background), a real update group.

### The move (`Move.kt`, `lib/move.dart`)

Testers' installs are `org.signalguilds.signal_guilds` on the debug key;
sigcord is now `com.noblejury.sigcord` on its own key (docs/release/google-play.md,
Moving testers, for why and the order of builds). To Android that's another
app, installed beside the old one. The last build of the old package, the
bridge (`./dev apk bridge`), moves people over. The new app may come from
the update group or from Google Play, whichever is there first. The old
app's side is the direct build's (`src/direct`: `Move.kt`); the new app's
is in both builds (`src/main`: `Moving.kt`, `MoveIn.kt`), since Play's is
the new app too.

* **Whom the old app trusts** (`MoveTrust.kt`, no Android in it, so its
  tests run on the Mac: `./dev test-kotlin`). The new package's current
  signers must all be pinned, and be either exactly our certificate
  (`app-signing-cert.sha256`) or only Google's
  (`play-signing-certs.sha256`). Google's are three, and any of them will
  do, alone or together: Android 17 sees the post-quantum one as the only
  signer (measured on a phone), older ones should see the deployment one
  (from the scheme's documentation; not measured), and the current
  signers never include a key's past, which is why Android's older
  `signatures` (the *oldest* past one) isn't asked. A stranger's beside
  one of Google's is refused. Google's key only ever counts for a sigcord
  that's installed already: what the updater installs is ours alone, and
  Play's build posted in the group is refused.
* **Whom the new app trusts.** The copy comes only from
  `org.signalguilds.signal_guilds`, signed with the debug certificate it
  always had (`old-signing-cert.sha256`). Whoever had that key's file (one
  Mac's; its password is no secret) could pass for the old app, as they
  could for its updates. Any app can start the new one's window with the
  same extras, so it also asks Android whether it was let read the one file
  the old app serves for this, which only the old app can allow; otherwise
  nothing happens. A backup of another account is refused.
* **What they say to each other** goes through a provider each has
  (`MoveProvider`: "state", "want", "moved", "refused"). It's exported,
  since the two are signed with different keys, and answers only the other
  package, trusted as above, by the caller's uid (Android's word). Anyone
  else gets nothing. Each calls the other with an unstable client: with an
  ordinary one Android ends the caller too if the other dies before it has
  answered, so a new app killed at the wrong moment took the old one along. "State" says whether an account is open, or linked and
  waiting; which account it is isn't said, only whether it's the caller's.
* **Two prompts, no post needed.** The old app looks for the new one at
  start, on coming back and when it's installed meanwhile, and says "The
  new sigcord is on this phone" (`lib/move_offer.dart`). Later is for a
  day; Settings keeps "Move to the new sigcord". While it's there, the
  group's own offer of the move is left out. The new app's first screen
  says "Welcome back!" and "Bring everything over" in place of its usual
  words (`guild_core::entry`, `Old`), and links first (below), or "Start
  fresh instead". Both sides
  say whether they know the move in their manifest
  (`org.signalguilds.move`), not by a version number, so one that's too old
  is told to update first.
* **Link first, then copy.** From the moment the new app is linked, Signal
  keeps what comes for it, as for any device. So a copy the old one makes
  after that, together with what Signal kept, is everything, however long
  either takes. A backup made *before* linking misses what came between.
  1. The new app is installed (done already if it's here; else a
     PackageInstaller session with
     `setAppPackageName("com.noblejury.sigcord")`; only an install of our own
     package counts as "updated"), opened and linked. The old one goes on
     as ever.
  2. Linked, it asks what to start with before it takes anything from
     Signal ("Bring everything over?", `RestoreScreen`). The question is a
     file beside its data from before linking until it's answered
     (guild-core's `linking::restore`), so an app that ends asks again at
     its next start, also when Android started it in the background. It
     never opens on an empty history by itself.
  3. "Bring everything over" asks the old one ("want", with the account)
     and opens it. The old one checks it's its own account, asks about
     scheduled and unsent messages, which stay behind, and covers itself
     ("Bringing everything over…", `bring_over.dart`), so nothing changes
     here that the copy doesn't have. It connects anew and waits until
     what Signal still held for it is in (`Client::catch_up`: it may have
     been closed for days, and that never comes to the new one); if Signal
     can't be reached it says so and asks. Then it makes the copy and opens
     the new one with it, and goes on receiving.
  4. The new one takes the copy in, restores it, tells the old one
     ("moved"), and starts receiving. What came since step 1 is in the copy
     and comes again from Signal: it's the same message, reaction, edit,
     vote or server change by author and sent time, so it counts once.
* **One moment.** The old one may be receiving while the copy is made. The
  engine's state and what it has still to write are taken together, that is
  written, and the message store is copied from one read transaction begun
  before anything else can be (`Client::moment`). The copy also doesn't say
  how far the old one's connection had got: that's each install's own.
* **The handover.** The old app starts `com.noblejury.sigcord`'s launch intent
  with the copy, moved to its `AttachmentProvider`'s shared folder, as one
  `content://` URI with a read grant, plus the recovery key and the account
  (ACI) as extras, once the new one has said it's linked, waiting and of
  the same account. It's the launcher intent with extras, not an action of
  our own, so stricter rules for explicit intents leave it alone. Each
  handover has an id and is taken once: Android opens a window from Recents
  with the intent it first had. Both check the room first and say how much
  is missing.
* **The recovery key is in no file**, on either side: in memory, and in
  that one intent. So a new app that ends before it has restored has lost
  its copy's key: it deletes the copy and asks again, and the old one makes
  another (`MoveBox.kt`).
* **Killed anywhere.** Until the new one has restored, the old one has
  everything and works. A restore is put in place by renames once it's
  whole and checked, and finished or undone at the next start. Killed after
  that and before the old one heard, the new one says "moved" at its next
  start (it noted that it owes it).
* **A copy from an old app of before this order** (a build that hands over
  before the new one is linked) is still taken: "Moving in", link, and the
  restore screen says what came since isn't in it.
* **If the new app is set up already**, the copy can't go in: it only goes
  into a sigcord that was just linked. The new one refuses before copying
  anything and tells the old one (`MoveProvider`, "refused"), which also
  asks it beforehand ("state"). One that was updated and not opened since
  answers by its files: the engine's data, not Signal's database, which
  showing the code to link makes already. Both say the two ways on: keep the new one
  and stop the old, or start the new one over (App info, Storage, Clear
  storage) and move after all. The new one, with the old one still running
  beside it, says so over the chat until that's closed.
* **Each Android user and work profile** moves by itself: an app sees only
  the apps of its own, so nothing is offered across them.
* **What the copy carries.** What a backup does
  (`Client::export_backup`): `about.json` (the account, when, the client),
  the engine's state (servers, groups, contacts, pins, notification and
  other settings) and the message history. And, as the old app is then
  uninstalled, what a backup leaves out (`Client::export_move`,
  `linking/along.rs`): saved GIFs and the GIF search key, sticker drafts,
  the stickers and emoji used last and the quick reactions, a moderator's
  reports, the apps we installed, and the friend map with its places and
  visits. Those never leave the device, and here they don't: it's the same
  phone. A test fails when an account keeps a new file and nobody said
  which of these it is. Never presage's database or any
  Signal key: the new app links as a new device, so the two never share
  one device's identity. It only goes into a just-linked install of
  the same account (guild-core refuses another account's backup, and any
  folder with data already). Not in it, and said beside the button in both
  apps: scheduled and unsent messages, what's typed and not sent, and App
  lock. The theme goes in the handover's intent. So does whether App lock
  was on: turning it on takes the phone's own check, so the new app doesn't
  do it by itself, but says over the chat that it's off until it's on or the
  person leaves it off.
  A scheduled one goes from the old copy if it's due before that stops, and
  otherwise doesn't go: the person is told before the copy is made, to send
  it now or schedule it anew. It's never in both.
* **How the old app learns it's done.** The new app, after a successful
  restore, calls the old one's `MoveProvider` ("moved", with the account).
  The old app believes it only from `com.noblejury.sigcord` (the caller's uid,
  which Android vouches for), trusted as above, about the
  account it handed over. Then it writes its own flag, lets what's still on
  its way out go first (or the person stops it: `LastSendsScreen`; a minute
  at most without a window), turns Stay connected
  off for good, and Dart stops the account and shows only `MovedScreen`.
  A flag the new app wrote couldn't reach the old app's storage, and
  "`com.noblejury.sigcord` is installed" says nothing about it being set up. If the
  new app is set up some other way, the move screen's "Stop this copy now"
  does the same, after asking.
* **Stopped for good.** At every start the old app checks its flag before
  any account opens (also when Android starts it in the background), so
  nothing more is sent or received there. It says "sigcord moved: open the
  new app, then uninstall this one", with Open App info (Uninstall) and
  Open the new sigcord; the new one offers "Uninstall the old sigcord"
  too (App info: uninstalling is Android's to do). Signal still lists it
  under Linked devices until removed: the screen says so. Only with the new
  app gone from the phone, or with no account in it, is there "Use this
  copy again", since then all there was is here.
* **After it**, a sigcord from Google Play is updated by Play alone;
  Settings' Updates says so and opens its page there.
* **Only Android's package changed.** The Kotlin package and Gradle
  `namespace` (so class names, the `org.signalguilds.*` intent actions and
  meta-data), the data folders' names (`appDataDir()` reads the package at
  run time), the control marker, the backup format and the key-derivation
  labels keep the old name (CLAUDE.md). The FileProvider authority follows
  the package (`${applicationId}.files`).
* Tests: whom to trust with the real pins (`MoveTrustTest.kt`); the key in
  no file at any stage, and what a new start leaves (`MoveBoxTest.kt`); the
  screens, both prompts and every order of the above against a fake native
  side (`test/updates_test.dart`, `test/move_test.dart`,
  `test/move_offer_test.dart`, `test/bring_over_test.dart`,
  `test/move_in_test.dart`); something of every kind sent before linking,
  between that and the copy, and after it, there once afterwards, and a
  copy of one moment while messages come (guild-core's `tests/it/moving.rs`,
  with a control: a backup from before linking misses some); the
  question outliving the app, and a restore into an install "linked" as the
  demo's account (guild-ffi's `linking.rs`, `move_demo.rs`). On the
  emulator, `./dev itest android update` builds the
  old package knowing a throwaway new key, and checks it refuses
  `com.noblejury.sigcord` signed with a stranger's key and with its own debug key,
  and itself signed with a stranger's key, with no install session for any.
  Then the move for real, as posted in the group, and again with Play's
  build, installed as the store does, on a
  throwaway key that stands for Google's (a manifest line only debug and
  profile builds have; a release build with it set fails to build, and
  `./dev apk release`, `bridge` and `aab` check what they made). The new
  app is really killed at each step: linked and not answered, started by
  Android in the background, while the old one makes the copy, with the
  copy and no restore, at growing delays into the restore, and restored
  with the old one not told. Messages sent in the old one before linking
  and after it are there once, no file has the key, a stranger's calls get
  nothing. In a test the new app is linked to a stand-in for Signal of its
  own, so what Signal keeps for it meanwhile is tried in guild-core only.
  Untried: Google's own signature on
  a phone before Android 17, a real relink of a real account, a work
  profile, the real update group.

## Mac updates through the same group (`apps/desktop/src/updates/`, `publish-update.sh`)

The Mac app updates from the same update group as Android, like Signal
Desktop and Discord update themselves: no server of our own.

* **Same group, same publishers.** The desktop bakes in Android's
  `mobile/app/assets/update.json` at build time, and a second file,
  `apps/desktop/update-key.pub`. Either one empty, and updates are off and
  invisible, as on Android. It joins with a linked presage account only
  (never the demo or the screenshots), and only when running from
  sigcord.app: `cargo run` and `./dev ui` never update. Joining,
  quieting, hiding the group, choosing and downloading are core's watcher
  (One watcher, in core), as on Android.
* **The post:** the publisher sends a zip of sigcord.app with
  `sigcord update mac 0.1.1 (20261216.0900)` and, on the next line,
  `sig=` and the base64 Ed25519 signature of the zip's bytes.
  `apps/desktop/publish-update.sh` builds the app as `./dev install` does
  (into `target-signal/update/`, never /Applications), zips it with
  ditto, signs it and prints both lines; it never sends anything. The
  signature rides in the text rather than as a second attachment, so a
  post is one file, sendable from a phone. The number in brackets is
  CFBundleVersion, which `bundle.sh` sets to the build time (up to three
  numbers with dots, compared as numbers), so every build is newer than
  the last; the name is Cargo.toml's version. Android's line can't be
  read as this one (a version can't hold a space) and the zip isn't an
  .apk; the Mac's wants the word `mac`, so neither reads the other's.
* **Trust: our own key, not codesign.** The build is signed ad hoc, which
  says the bundle is intact but not who made it. So the app trusts one
  Ed25519 public key, `update-key.pub`, and only zips signed by its
  private half install, and only from a publisher's ACI. The private key
  is `~/.config/sigcord/update-ed25519` (mode 600, made by
  `publish-update.sh` the first time), outside the repo. Like Android's
  debug keystore, losing it strands every installed copy: back it up.
  `ed25519-dalek` checks signatures strictly.
* **Before it's offered**, in the background: core downloads it (into
  `~/Library/Caches/signal-guilds/updates`); then the app verifies the
  signature over the exact bytes, then unpack. We read the zip ourselves
  (`unzip.rs`) rather than with ditto, refusing absolute paths, `..`,
  backslashes, duplicate names (APFS ignores case), anything but files,
  folders and symlinks, symlinks leading out of the bundle (also checked
  for real once made, for chains), entries inside a symlink, zip64,
  encryption and bad CRCs, and capping the size. Then the app inside must
  have our CFBundleIdentifier, a build above ours and equal to the post's,
  its executable, and an intact code signature (`codesign --verify
  --strict`, so macOS will open it). A quarantine mark on our download or
  what we unpacked (there shouldn't be one) comes off what we unpacked
  only. The highest build wins, the later post of a build posted twice;
  a post that fails is skipped for the next best.
* **Then** a card at the bottom of the sidebar, "sigcord 0.1.1 is
  available" with Restart to update and Later, and one system
  notification per build (not on Do Not Disturb). The swap moves the
  unpacked app next to the running one, renames the running
  `sigcord.app` to `sigcord.app.backup`, renames the new one into place,
  and renames the old one back if that fails. A running app keeps its
  open files, so this is safe while it runs. If the bundle's folder
  can't be written, or macOS runs a translocated copy (opened where it
  was downloaded), the card says so and offers the zip in Finder instead.
* **It installs itself** (`auto.rs`), with "Install updates
  automatically" on (Privacy & Safety → Updates, on by default, kept in
  `updates.json` beside the app's data; off, it's only offered, as
  before). Two ways, at most once per build between them (the build is
  noted in the cache's `auto-tried` first), so a swap that fails, or a
  build that didn't start, never loops; the card stays for Restart to
  update:
  * **As the app quits** (⌘Q, or the Mac logging out or shutting down:
    both end in `applicationWillTerminate`, GPUI's quit hook), it swaps
    the update in and doesn't reopen: the next launch is the new build.
  * **By restarting** when nobody needs the app, looked at every half
    minute: no call on or ringing (1:1 or group, nor a group's ring);
    the window not key, or no keyboard, mouse or trackpad input on the
    Mac for ten minutes (`CGEventSourceSecondsSinceLastEventType`, the
    HID system's count, which needs no permission); none of our messages
    still going (`Client::sends_going`) and no attachment being saved;
    no text in a composer or thread composer, no message being edited,
    no files staged, no dialog open. The desktop's drafts, each chat's
    own, aren't saved, so unsent text in any chat holds it. The relaunch doesn't take the focus unless the
    window was in front (`open -g`), and starts hidden if the app was.
    The window comes back where it was (frame, zoomed or full screen)
    and the chat and thread that were open come back too.
  A clicked Restart to update reopens in front, with the same window and
  chat.
* **The first minute** (`guard.rs`). The swap leaves a record,
  `swap.json`, in the update cache. The new build's first start says
  "sigcord updated to 0.1.1" on the same card, once, for any of the
  three ways in. Each start of it counts itself there (before its store
  opens, once it holds the account) and leaves its pid; a clean quit
  takes the count back, and after a minute's run the record and the
  backup go. So a start that finds an earlier one neither quit nor ran a
  minute knows it crashed: it moves itself aside as `sigcord.app.failed`,
  puts the backup back and opens it. The old build says "It was
  installed but didn't start" on its card and never installs that build
  by itself again. After a restart, the relaunch (a detached shell that
  waits for our process to end) also watches: if macOS won't open the
  new build at all, it puts the backup back and opens that; if the new
  build dies in its first minute and a half, it opens it once more, and
  that start puts the old one back. A build that crashes before it gets
  to count itself (before our code runs) isn't caught: its backup stays,
  never deleted, to move back by hand. Encrypting what's on disk waits for
  this: the old build has to be able to open it (encryption-at-rest.md,
  Moving a store over).
* **Untested for real:** no real post has gone through yet, nor a real
  swap of /Applications/sigcord.app, nor a real quit, logout or
  relaunch. macOS's App Management protection might refuse an ad-hoc
  signed app renaming its own bundle; that error lands on the same
  "can't write there, here's the zip" card.
* Tests (`cargo test`, `apps/desktop`): a post core read checking against
  the key, the shipped config, signatures (good, wrong key, changed,
  truncated, none), the unzip's refusals,
  bundle and version checks, the swap and its rollback, the relaunch
  waiting for our process, and the whole join → post → ready → install
  flow on the mock network with core's watcher (the group out of Home); the restart rules, the tried mark, the
  first minute (a clean quit, a crash and the way back, a backup just
  made kept), and the relaunch's watch (macOS refusing the new build, a
  new build dying, a healthy one and a clean quit) with a stand-in
  `open`; all on fake apps in temp folders. Core's tests check Android
  ignores Mac posts.

### Linux and Windows from the same group (`folder.rs`, `relaunch.rs`, `idle.rs`, `publish-update-desktop.sh`)

Linux and Windows builds update the Mac's way, through the same code: the
same group, publishers and key, the same unzip, checks, card, rules,
swap record, first minute and way back. Only what the OS does differently
is theirs.

* **Posts.** `sigcord update linux 0.1.1 (20261216.0900)` and
  `sigcord update windows …`, each with its `sig=` over the zip, read by
  core like the Mac's (`Platform::Linux`, `Platform::Windows`). Each build
  takes only its own: a Mac never reads a Windows post, nor Android a
  Linux one, nor the reverse (`update_post.json` checks every pairing).
* **The package: a zip of one folder, `sigcord/`**: the program, Twemoji
  and Remove background's model beside it, and `sigcord-build.json`
  (`{"id", "name", "build", "exe", "files"}`), which says what Info.plist
  says on a Mac, and lists every file the package holds (`listing.rs`),
  itself included. A zip rather than a tarball so the Mac's hardened
  reader unpacks it with the same refusals; an AppImage or an installer
  would each need their own updater, and a folder needs none. The build
  number is the build's time, as on the Mac. A copy runs as its own
  folder wherever it's put; a program with no manifest beside it
  (`cargo run`, `./dev ui`) never updates. `./dev linux package` and
  `./dev windows package` build the release with real Signal into that
  folder on the build server; `publish-update-desktop.sh linux|windows`
  zips it with `sigcord-update-sign pack`, which writes the list into the
  zip's manifest (the same bytes every time; an empty folder or a link is
  refused, as no list could hold it), signs it, checks the key and config
  are in the program as `publish-update.sh` does, and prints the post. It
  sends nothing.
* **The checks** are the Mac's, less the code signature (there is none):
  our id, newer than ours and the post's build, a plain program name, a
  program of that system's kind (ELF or `MZ`, so a Linux build posted as
  Windows' is refused) that can run. And the list: exactly what the
  package holds, nothing more or less, each path plain (relative, `/`
  between names, no `.`, `..`, `\`, `:` or control characters), none twice.
* **The swap moves only what a package listed.** A Mac's sigcord.app
  holds only what we put there; the app's folder here is wherever the
  person unzipped it: `sigcord/` with their own things saved in it, or
  Downloads itself, the entries dragged out. So the folder never moves.
  The old build's files (its manifest's list) go into `sigcord.backup`
  beside it, then the new build's into their places, a folder whole when
  all it holds is listed, else what's listed in it one by one; anything
  else, a link included, stays where it is, even inside our own
  `twemoji/`. The same on Linux and Windows (which wouldn't rename the
  folder anyway while its .exe runs, but renames the .exe). If anything
  not ours is where the new build would put something, or a
  `sigcord.backup` we didn't make is there, nothing moves and the card
  says what's in the way. A failure part way moves back what moved. The
  way back after a crash moves the new build's files (its list) into
  `sigcord.failed` and the backup's back. Each folder an update makes
  beside the app (`sigcord.backup`, `sigcord.failed`, `.sigcord.incoming`)
  gets `sigcord-swap.json` first, listing what will go in it; clearing one
  removes only those files, then the folders that leaves empty, then the
  folder if it's empty, and logs what else it left. A folder by one of
  those names without that list isn't ours and is never touched. A folder
  the app can't write is the Mac's "can't write there" card, with the zip
  shown in Files or Explorer instead of Finder.
* **The relaunch** has no `open` to lean on, so it's the old build itself
  (`relaunch.rs`): after the swap, the copy of the old program in the
  backup starts with `--sigcord-relaunch` and a job, detached, before
  anything else in `main`. It waits for the app to end, starts the new
  program with the app's own arguments (if it can't, the old one goes
  back and starts), and watches the first minute as the Mac's shell does:
  a new build that dies with its pid file left is started once more, and
  that start puts the old one back. On Windows the backup can't be
  deleted while that helper runs, so its removal after the first minute
  tries a few times.
* **Nobody's there** (`idle.rs`): X11 asks the X server (XScreenSaver's
  `ms_since_user_input`, any client's input, no permission); Windows asks
  `GetLastInputInfo`. Wayland has no such question for an ordinary
  client (`ext-idle-notify` only tells a client that asked beforehand,
  and GPUI doesn't), and XWayland's count misses input to Wayland
  windows, sigcord's own included: so under Wayland the idle time is
  unknown, which counts as busy, and an update restarts the app only
  while its window isn't in front, or installs as it quits. A relaunched
  window that wasn't in front doesn't take the focus.
* **The rule** for when it installs itself (`may_install`,
  `may_restart_now`) moved to core (`guild_core::updates::desktop`), one
  for the three desktops; the app only gathers what it asks.
* **Tried end to end** on the build server (`./dev linux update`,
  `./dev windows update`, `apps/desktop/update-e2e.sh`): real packages of
  a demo build, a test key made for the run, and the update demo
  (`updates/demo.rs`, `screenshot` builds only: `SIGCORD_UPDATE_DEMO`
  posts them in the demo's own update group). Build 1 refuses a bad
  signature, another app and a package older than its post, takes 2,
  swaps and restarts into it, and the backup goes after a minute; build
  2 takes 3, which dies on its first start, and goes back to 2, which
  doesn't try 3 by itself again; on Linux, a folder it can't write is
  left alone. All of it runs from a Downloads of someone's own things (a
  file, a folder, a file in the package's own folder), which stay where
  they were throughout. Unit tests do the rest on fake folders, on every
  system: the swap and its failure at each step, a name in the way, a
  `sigcord.backup` not ours, the way back, the clearing, the list's
  checks, the helper's waits.
* **Untested for real:** a real desktop (a window manager, Wayland, a
  real Windows rather than Wine, SmartScreen), and a real post.

## iOS: a notice, not an install (`lib/updates_ios.dart`, `scripts/ios-adhoc.sh`)

iPhones get Ad Hoc builds (docs/release/ios-ad-hoc.md), and iOS won't let
an app install one, so the iOS app only notices a newer build and opens
its install page.

* **Same group, same publishers**, watched by core as on Android, with
  nothing to download. Only builds made by `./dev ios-adhoc`
  look: it passes the build number as `SG_ADHOC_BUILD`, and without it
  `UpdateNative.installed` is null on iOS, as before, so simulator and
  Xcode builds never join. A dart-define rather than reading
  CFBundleVersion natively, because it's exactly the builds that are
  meant to hear of the next one.
* **The post** is text only: `sigcord update ios 1.2.3 (612193923)` and,
  on a line of its own, the https install page (`scripts/ios-adhoc.sh`
  prints the `./dev bot announce` line). The number is CFBundleVersion,
  the same build number `./dev apk` uses (an APK's versionCode adds
  2000). Android's line can't be read as it (a version can't hold a
  space) and the Mac's wants `mac`; core's tests check each platform
  reads only its own.
* **The link** must be https with a host and no user or password (as
  Dart's `Uri` read it, which core follows); the first such line wins. The banner shows its host ("install it from
  example.org") and Install opens it with the files channel's `openUrl`
  (http and https only), so Safari, then iOS, asks. Opening an
  `itms-services:` link from the app directly would skip the page that
  says which build it is and what to do when the device isn't in it. A
  publisher's post is trusted to name a page, as on Android it's trusted
  to name an APK; iOS itself refuses a build not signed for the device.
* Tests: core's (reading the post, the three platforms kept apart, the
  page offered with nothing downloaded), and `test/updates_ios_test.dart`
  (core asked for iOS's posts, Install opening the page, a page that
  won't open, the banner), against a fake of core's watcher and the
  native side. Untried: a real post, a real Ad Hoc install.

## The developer bot (`scripts/bot.sh`, `bot-remote.sh`, guild-admind `--devbot`)

The bot posts builds to the update group, lets testers in, posts
announcements and takes in the debug logs testers send it. It's a Signal
account of its own (the bridge's number), its phone the primary device.

* **One linked device, on the server.** The Discord bridge (guild-admind
  on the server) and `./dev bot` used to be two linked devices; now
  they're one, which lives on the server: the bridge has to be online all
  the time, and the Mac reaches the server over ssh (`SG_BOT_REMOTE` in
  `.dev.local`). Without it, `./dev bot` uses signal-cli on the Mac as
  before.
* **Never copy the device's data.** signal-cli's folder holds the device's
  keys and the state of every session (ratchets, sender keys). Two copies
  move apart: each gets messages the other can't decrypt, and sessions
  reset with everyone. Moving it is fine; copying isn't. So only one
  process ever uses it: with `SG_BOT_REMOTE` set, `./dev bot` refuses to
  run while the Mac still has a copy, and `pair` refuses on the Mac.
* **Two states, found at each run** with one ssh. If guild-admind's
  control socket answers, it holds the account, and the bot's actions go
  through it (`guild-admind ctl`). If some other process uses the data
  (guild-admind without `--devbot`, another `./dev bot`), it refuses and
  says which. Otherwise it runs signal-cli on the server, a command at a
  time, as it did on the Mac. Should guild-admind start in the middle of
  one, signal-cli's own lock makes it wait, so a `receive --follow` left
  running holds up the bridge.
* **The control socket** (`<data>/devbot.sock`, mode 600, this user only,
  JSON lines) does just the bot's part, each one signal-cli call through
  the daemon's own: send to a group (text, and a file already on the
  server), a group's info (join requests), approve or refuse, make the
  update group (in its one shape), disappearing messages off, the device
  list. Anything else is refused. It's another way into the account, so
  it stays this small.
* **Debug logs.** With `--devbot`, guild-admind keeps each attachment of a
  1:1 message that starts `sigcord debug log` (Send to developer) in
  `<data>/debug-logs/`: mode 600 in a 700 folder, named
  `<UTC date>-<sender's ACI, first 8>-<name>.txt`, capped in size, never
  opened. Nothing else from 1:1 messages is kept or logged, and the
  backend's events still leave them out. `./dev bot receive` copies over
  the ones the Mac hasn't got (by name). Without guild-admind it fetches
  as before, the logs coming back to the Mac and the other attachments
  deleted on the server.
* **Files** for `publish` go up with scp into a fresh private folder on
  the server, their SHA-256 checked at both ends, are sent from there and
  then removed; logs coming back are checked the same way.
* **Mac builds** go out with `./dev publish --mac --yes`: it builds the
  app (`publish-update.sh`, never into /Applications), zips and signs it,
  checks the build is above the last one published with the same key,
  and posts it. Nothing in it asks anything, so it runs unattended after
  each merge, and every Mac with the update installs it by itself.
* **ssh**: every connection a command makes shares one master
  (ControlMaster, ControlPersist 60 s, its socket in
  `~/.config/sigcord/devbot/ssh`, mode 700), since the server lets few
  new ones in (6 in 30 s).
* **iPhone sign-ups** (with `<data>/ios-signup.json`): one open page on
  the bridge's web half (members who message the bot "iphone" get its
  link), and the Mac's `./dev ios-adhoc sync` takes the queue through the
  same socket (`signup-*` ops) and the same ssh master. See ios-signup.md.
* Tests: `./dev bot test` runs both states on a fake server (stand-in
  ssh, scp, signal-cli and guild-admind), and the real
  `publish-update.sh` on a stand-in app with a throwaway key, with no
  terminal; guild-admind's `devbot` tests
  and `tests/devbot.rs` run the real daemon and `ctl` on guild-signalcli's
  fake signal-cli. None of it has run against the real account.
