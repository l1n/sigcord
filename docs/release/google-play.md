# sigcord on Google Play

What's ready on our side, what Play's policies ask of an app like sigcord,
and the steps that need you (a Play Console account, the release keys,
the declarations). The step-by-step list is at the end, in
[Checklist](#checklist). Store listing drafts are in
[`play-listing/`](play-listing/).

## Two builds

Android builds come in two flavours (`productFlavors` in
`mobile/app/android/app/build.gradle`), and every Android build names one
(`--flavor direct|play`; `./dev` does it):

* **direct**: today's app. The APKs testers install and update from the
  update group (`./dev apk release` → `build/out/sigcord-release.apk`,
  `./dev publish`). It has the updater: `Updater.kt`, its
  `UpdateReceiver` and `REQUEST_INSTALL_PACKAGES`, all in `src/direct`.
* **play**: for Google Play (`./dev aab` → `build/out/sigcord-play.aab`;
  `./dev apk release play` gives an APK of the same build to try). Play
  updates it. Its `Flavour.kt` (`src/play`) has no updater, so there's no
  `signal_guilds/update` channel, no receiver and no install permission,
  and `UpdateWatcher` looks for none (`guild_core::flavour`: what a
  store's build shows, for Apple's too), so it never joins the update
  group or shows its banner or notifications.

Why: Play's Device and Network Abuse policy says an app from Play may not
modify, replace or update itself by any means but Play's own update
mechanism, nor download executable code from elsewhere. And
`REQUEST_INSTALL_PACKAGES` needs a declaration whose allowed uses (app
stores, file managers, browsers and the like) don't include updating
yourself.

Both have the same package but not the same signature: Google signs Play's
installs with its own key, we sign the direct ones (see
[Signing](#signing)). So neither installs over the other: changing a
`com.noblejury.sigcord` from one to the other is a backup, an uninstall,
linking again and a restore. The old package is another app, so it moves to
either, with no uninstall first ([Moving testers](#moving-testers)).
`./dev aab` gives the bundle the arm64 APK's versionCode for the same build
(2000 + n). It's the UTC time (`scripts/mobile.sh`, set_build_number), so
Play warned that it's high for a first release; it stays under Play's limit
of 2,100,000,000 until the end of 2040, and could count up by one from
there.

`./dev aab` checks the bundle before calling it done: signed with the
upload key, no `REQUEST_INSTALL_PACKAGES` or `UpdateReceiver` in its
manifest, native code for arm64-v8a only, every native library aligned
for 16 KB pages, and no update group (below). (An old x86_64
`libguild_ffi.so` in `jniLibs` used to slip in, with no Flutter engine
beside it: Play would have offered x86_64 devices a build that crashes.
The play flavour now leaves x86_64 out, as the direct APK always has.)

Both flavours bundle `assets/update.json`, but the play build's has no
update group: its `invite_link` and `publishers` are blanked as the
bundle is put together (`PlayUpdateConfigTask` in `app/build.gradle`, a
transform of the play variants' merged assets), so the group's link,
which anyone who unpacks a bundle could read and use to join, isn't in
it. The play build only uses the file's `developer` (Settings › Debug log
› Send to developer), which stays. The build fails if the file isn't
where the task looks, and `./dev aab` checks the bundle's copy and
searches the whole bundle for an invite link (`scripts/store_check.py`,
as Apple's builds do: `signal.group/#` and a key; the bare host is in the
manifest's link filter and the code). Direct
APKs keep the link: their updater needs it.

## Signing

Release builds used to be signed with this Mac's debug key
(`~/.android/debug.keystore`, password `android`). Play refuses
debug-signed uploads, and anyone with that file can sign an update phones
accept. Now there are two keys of our own, made by `./dev keys new`
(`scripts/signing.sh`):

| Key | File (default `~/.config/sigcord/android-signing/`, mode 700) | Signs |
|---|---|---|
| App signing key | `app-signing.p12`, alias `sigcord` | direct release APKs only; Play signs its installs with Google's keys |
| Upload key | `upload.p12`, alias `upload` | the AAB sent to Play (Play checks it, then re-signs with Google's keys) |

Both are PKCS12, RSA 4096, valid 30 years (Play wants validity past 2033,
and an app signing key is for the app's lifetime: changing it means a
reinstall, or key rotation, which only Android 9+ (13+ through Play)
understands). The
passwords are random and go straight into the login Keychain ("sigcord
android app signing key", "sigcord android upload key"), through
`security -i`'s stdin, so never on a command line; nothing prints them.
`SG_ANDROID_KEYS` in `.dev.local` moves the folder. `./dev keys new`
refuses to make a key over an existing one, writes the upload key's
certificate (`upload_certificate.pem`, which Play asks for) and the app
key's certificate fingerprint to `mobile/app/android/app-signing-cert.sha256`
(public; commit it), and ends with a backup reminder. `./dev keys status`
shows what's set up, by fingerprint.

Gradle never sees a password in a file. A release build through `./dev`
(`apk release`, `aab`) runs under `scripts/signing.sh exec`, which reads
the Keychain and passes the keystores to that one build in its
environment (`SG_APP_*`, `SG_UPLOAD_*`). What signs what:

| Build | Signed with |
|---|---|
| direct debug and profile (tests, `./dev itest`) | debug key, as before |
| direct release, `com.noblejury.sigcord` | app signing key; the debug key if there's none yet, or with `SG_SIGN=debug` |
| direct release, the old package (the default until the move, and the bridge) | debug key always: its installs take no update signed with another |
| play debug and profile | debug key |
| play release (`./dev aab`, `./dev apk release play`) | upload key; without one the debug key, which `./dev aab` refuses |

### Google's app signing key, quantum-ready (decided 2026-12-27)

Play App Signing is required for new apps, and the key can be Google's or
ours. It's Google's, because that's the only choice Play offered as
quantum-ready: older phones check a classical key, Android 17 and later a
classical and an ML-DSA one together (APK signature scheme v3.2).

| Google's key | SHA-256 starts |
|---|---|
| deployment (older phones; what other services call the app's fingerprint) | `A4:B5:48:70:BD:77` |
| hybrid, classical half | `47:08:4A:1F:D1:76` |
| hybrid, post-quantum half (ML-DSA) | `46:4E:C3:98:C2:52` |

We did try ours first. Play took it (PEPK), but then wanted every upload
signed with it, and refused our upload certificate in a second save ("the
upload key must be different to the deployment key", which it was). Play's
help describes an "Upgrade key" that might have added a quantum-ready pair
to ours, but there's no such button before a release. Changing back means
giving the PEPK zip and the upload certificate in one save (not tried), and
everyone who installed from Play reinstalls; after open testing or
production a key can only be upgraded, not changed.

What it costs:

* **Two signatures.** Changing between Play's `com.noblejury.sigcord` and
  the direct one is a reinstall. The move from the old package leads to
  either: it pins Google's three certificates too
  (`mobile/app/android/play-signing-certs.sha256`, public;
  [Moving testers](#moving-testers)). If Google ever changes them, that file
  has to follow, or old installs stop offering the move to Play's.
  Measured on Android 17: the post-quantum certificate is the app's only
  current signer, the other two its past. Before Android 17 it should be the
  deployment one alone: phones without v3.2 skip its block and check the
  classical signature
  ([APK Signature Scheme v3.2](https://source.android.com/docs/security/features/apksigning/v3-2)).
* **Android developer verification.** Google is rolling out a rule that
  apps installed on certified Android devices, sideloaded ones too, come
  from a registered developer, by package name and signing key (first in
  a few countries from September 2026, more from 2027). Our own key isn't
  Play's, so direct APKs may need it registered too: check in Play Console.

What it saves: Google keeps the key, so losing this Mac doesn't end Play's
updates. Direct installs still depend on `app-signing.p12`: lose it and no
update reaches them, leak it and anyone can sign an APK that installs over
them.

Play also turned on "automatic protection" for our bundles (its default).
Translation of the app's text and "optimized APKs" are off.

## Uploading

`./dev play upload` sends `build/out/sigcord-play.aab` to internal testing
with the notes from `play-listing/release-notes.txt`; `./dev play check` says
what each track has and changes nothing (`scripts/play-upload.py`).
`./dev play listing [--dry-run]` puts the store page there from
`play-listing/` ([its README](play-listing/README.md)), sending what differs;
`--dry-run` has Play check it and throws the edit away. A changed page goes
to review by itself: asked to wait with it (`changesNotSentForReview`), Play
refuses, "Changes are sent for review automatically".

These two commands only ever touch internal testing and the store page. No
command here releases to closed testing or to production, whatever the
account may do, and the first public release is a step the owner is asked
about.

It signs in as a service account of a Google Cloud project with the Google
Play Developer API turned on, invited in the Console (Users and permissions)
for this app with "View app information" and "Release apps to testing
tracks", and for the store page "Manage store presence" and "Edit and delete
draft apps" (an app only in internal testing still counts as a draft; without
it, validating a changed page is a 403). It's allowed "Release to production"
too, since 2026-12-27, by the owner's choice: nothing here needs that right or
uses it, so what keeps us out of production is these commands (a test holds
them to it), not Play. There's no key file: gcloud's own sign-in may stand
in for the account (`roles/iam.serviceAccountTokenCreator`) and gets a pass
for an hour. `~/.config/sigcord/play.json` names the account and the gcloud
configuration.

The first upload of an app, and every form with something to agree to, only
work in the Console. Google keeps one open edit an account, and a new one
deletes it: two of these commands at once, `check` and `--dry-run` too, or a
change in the Console meanwhile, end the first. It says so and publishes
nothing: run it again.

## Moving testers

Testers' installs (and your phone's) are the old package,
`org.signalguilds.signal_guilds`, signed with the debug key. sigcord is now
`com.noblejury.sigcord` (both flavours; [The package id](#the-name-and-signal-in-the-package-id)),
signed with the app signing key. To Android that's another app: it installs
beside the old one, no uninstall first, and the two share nothing. Changing
the package and the key together means testers move once, not twice. The
old app walks them through it (`Move.kt`, `lib/move.dart`;
docs/design/updates.md, The move).

**How the old app knows.** Every direct build bakes in the app signing
key's certificate, SHA-256, from `app-signing-cert.sha256` (a manifest
meta-data, `org.signalguilds.app_signer`), and Google's from
`play-signing-certs.sha256` (`org.signalguilds.play_signers`). There are two
ways to the move:

* **From Google Play** (or the new app installed any other way): the old
  app finds `com.noblejury.sigcord` on the phone, signed with our key or
  Google's, and says "The new sigcord is on this phone. Move your servers
  and history to it." The new app's first screen offers it as well. No post
  in the group. Both need builds that know this: the old package's, and
  Play's from the first upload after 2026-12-27.
* **From the update group**: `Updater.kt` takes exactly one other package,
  `com.noblejury.sigcord` signed with only our certificate. It answers
  `move` instead of refusing, and the banner says "sigcord 1.2.3 is a new
  app. Move to it, with your servers and history".

"Show me" opens the move:

1. **Install the new app**: a PackageInstaller session for `com.noblejury.sigcord`
   (`setAppPackageName`), after the same checks again; Android asks, and
   installs it beside this one. Done already if it's here.
2. **Link it**: open it and link it as a new device. It asks before it
   starts receiving. The old one keeps working.
3. **Bring everything over**: the new app asks for it and opens the old one,
   which catches up with Signal, makes a copy (a backup: servers, settings,
   history, encrypted) and hands it to the new one: a read grant on one
   `content://` URI of its own provider, the copy's key and the account. It
   checks before that `com.noblejury.sigcord` is signed with a pinned key and
   linked to the same account. The new one puts it in place by itself. In
   this order no message is missed in between (docs/design/updates.md, Link
   first, then copy).
4. **The old app stops**: once restored, the new app tells it, and it
   stops for good: "sigcord moved: open the new app, then uninstall this
   one", with Open App info; the new one offers to uninstall it too. People
   uninstall it themselves.

Anything else in the group is refused before Android is asked:
`com.noblejury.sigcord` signed with any other key (a stranger's, the debug key,
or Google's: Play installs its own), the old package
signed with another key, and any other package. The pin matters: a
publisher's post decides what's offered, the key decides what installs,
and without the pin anyone who could post in the group could talk testers
into installing a stranger's APK.

**The order** (the keys exist first, because the bridge build has to know
the new key):

1. `./dev keys new`; back up the two keystores and passwords offline.
2. Commit `mobile/app/android/app-signing-cert.sha256`.
3. The bridge: `./dev apk bridge` (the old package, release, the debug key,
   knowing the new key; it refuses while the pin is empty) →
   `build/out/sigcord-bridge.apk`; `./dev publish build/out/sigcord-bridge.apk`.
   `./dev publish` refuses an old-package APK that doesn't know the key.
4. Give testers a few days to update to it.
5. `SG_APP_ID=com.noblejury.sigcord ./dev apk release` (`com.noblejury.sigcord`, the app key;
   direct builds stay the old package by default until the move, so
   routine updates still reach old installs), `./dev publish`. Then flip
   the default in `app/build.gradle` to `com.noblejury.sigcord`. `./dev publish`. It
   allows the change of package and signer only from the old package to
   `com.noblejury.sigcord` signed with the pinned key, says when it's the move, and
   records the package (`build/published.json`). Never back.
   Someone who has the new app from Play already needs only step 3's build
   of the old one, and an update of the new one from Play.
6. Anyone who skipped the bridge is refused ("is another app"): tell them
   (`./dev bot announce`) to install the new app from the group by hand
   and restore a backup there.
7. Your phone: `./dev phone build/out/sigcord-bridge.apk` updates the old
   app; then move on the phone itself, as testers do. `./dev phone` takes
   either package; `SG_PHONE_PACKAGE` in `.dev.local` pins one. Never
   uninstall the old app from here: it holds the link until the move.

**Not chosen: key rotation.** APK Signature Scheme v3 can carry a lineage
from the debug key to the new one (`apksigner rotate`, then `sign
--lineage`), and Android 9+ installs that as an update. It can't change
the package, though, and the debug key's password is public, the
lineage keeps vouching for it, Android 7 and 8 would still reinstall, and
Play's handling of a lineage we made adds its own questions.

**Tested** (`./dev itest android update`, emulator, demo): the old package
(1.0.0, debug key, knowing a throwaway "new" key) refuses `com.noblejury.sigcord`
signed with a stranger's key or the debug key, and itself signed with a
stranger's key, with no install session. Offered `com.noblejury.sigcord` 1.0.1 signed
with that key: the banner, Show me, Install
(one session, for `com.noblejury.sigcord`; Android installs it beside the old one,
signed with the new key, installer the old package), Open the new sigcord;
the new app is linked to the old one's demo account (a stand-in: no test
can link a real one), asks for everything, and has it; the old one stops,
after a restart
too ("sigcord moved", Open App info, Open the new sigcord); then
uninstalled, the new app runs on its own. The same with Play's build on a
throwaway key that stands for Google's: offered by both apps with no post,
put off for a day, nothing given while it's set up already or linked to
another account, then moved, the new app killed at every step. Not tried:
Google's own signature on a phone before Android 17, a real relink, the
real update group, a release-signed (R8) build of the screens.

## Policy audit

From the merged manifest of the play AAB (`./dev aab`, read back with
aapt2) and the code. Quotes of Play policy are paraphrased; the Console's
own wording wins.

### The name, and "signal" in the package id

* **App name: fine.** "sigcord" on the launcher and in the listing; the
  listing drafts never put "Signal" in the title or icon, say "works with
  Signal groups" in the description, and carry a not-affiliated line. The
  icon (coral rings) looks nothing like Signal's.
* **The package id was the risk, so it's now `com.noblejury.sigcord`** (both
  flavours; it was `org.signalguilds.signal_guilds`, then for a while
  `app.sigcord`, as the iPhone app still is: the app was made in Play
  Console under this one, and no build of `app.sigcord` had reached anyone
  on Android). The id is public
  (the listing's URL is `play.google.com/store/apps/details?id=...`).
  Play's Impersonation and Intellectual Property policies forbid implying
  an affiliation that doesn't exist or using someone's trademark in a
  misleading way, across the listing and the app. "Signal" is Signal's
  trademark, and Signal has objected before to a third-party client using
  the name and its servers (the LibreSignal discussion, 2016; well-known
  forks such as Molly use other names and aren't on Play). Review itself
  looks mostly at title, icon, description and developer name, so the id
  alone is unlikely to fail review. The danger is a later trademark
  complaint: Play can remove the app, and **a package id can never be
  changed, nor reused** once published. The only fix then would have been
  a new listing under a new id, everyone reinstalling.
* Both flavours are `com.noblejury.sigcord`, so Play and direct installs still update
  each other (one app, one key). Testers move from the old package once,
  with the key change ([Moving testers](#moving-testers)). Only the
  Android package changed: the Kotlin package and Gradle `namespace`, the
  data folders, the backup format and the rest keep the old name
  (CLAUDE.md). The developer name must not say Signal either.
* Separate from Play: sigcord is a third-party client on Signal's servers.
  A Play listing makes it far more visible, and Signal could object to
  that whatever the package is called.

### targetSdk 36

* Play: since 31 August 2026, new apps and app updates must target
  Android 16, **API 36** (API 35 was the 2025 rule; the extensions ran
  out on 1 November 2026). An AAB targeting less is rejected at upload.
* Both flavours target 36 (`targetSdk` in `app/build.gradle`).
  What that changed (edge to edge, predictive back, foreground service
  and launch rules, 16 KB pages) and what we did:
  `docs/design/android-target-sdk.md`. Checked on the API 34 emulators;
  still worth a look on an Android 15+ phone before production.

### Permissions (play build)

| Permission | Why | Play Console |
|---|---|---|
| `INTERNET` | Signal's servers, CDN, calls | none |
| `ACCESS_NETWORK_STATE` | WebRTC's network watch; reconnecting | none |
| `POST_NOTIFICATIONS` | messages, calls (asked at first start, 13+) | none |
| `RECORD_AUDIO` | voice messages, calls (asked on first use) | none (runtime) |
| `CAMERA` | video in calls (asked when Camera is pressed) | none (runtime) |
| `MODIFY_AUDIO_SETTINGS`, `VIBRATE` | call audio mode and speaker, ringing | none |
| `FOREGROUND_SERVICE` + `_MICROPHONE`, `_CAMERA`, `_MEDIA_PROJECTION` | `CallForegroundService`: a call (and screen share) going on with the app in the background | **Foreground service declaration** |
| `FOREGROUND_SERVICE_REMOTE_MESSAGING` | `StayConnectedService`: "Stay connected" | **Foreground service declaration** (see the risk below) |
| `FOREGROUND_SERVICE_LOCATION` | `LocationShareService`: friend map sharing with the app closed | **Foreground service declaration** |
| `RECEIVE_BOOT_COMPLETED` | Stay connected again after a reboot, if it's on | none |
| `REQUEST_IGNORE_BATTERY_OPTIMIZATIONS` | Doze would cut Stay connected's connection | no form, but policy-limited (below) |
| `USE_FULL_SCREEN_INTENT` | incoming calls ring full screen | **Full-screen intent declaration** |
| `ACCESS_FINE_LOCATION`, `ACCESS_COARSE_LOCATION` | friend map, only once turned on (precise or approximate, the person's choice) | none for foreground use |
| `ACCESS_BACKGROUND_LOCATION` | friend map sharing and On My Way while the app is closed (asked separately, after our disclosure) | **Location permissions declaration**, with video ([Background location](#background-location)) |
| `…DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION` | AndroidX's own, app-private | none |

Not in the play build: `REQUEST_INSTALL_PACKAGES` (direct only). Every
declaration form asks for a short video of the feature in use (an
unlisted YouTube link is the usual way); record them on a test account,
never a real one.

**Text to paste** (adjust to the form's fields):

* *Foreground service, microphone / camera / mediaProjection* (use case:
  calls): "sigcord makes voice and video calls between the user and their
  contacts. While a call is in progress, including when the user leaves
  the app, a foreground service of type microphone keeps the call's audio
  running; camera keeps their video going if they turned it on; and
  mediaProjection keeps screen sharing going if they chose to share their
  screen (Android's own prompt asks each time). The service starts when
  the user starts or answers a call and stops when the call ends; its
  notification shows the call and has a Hang up button. If it were
  deferred or stopped, the call would drop or go silent for the other
  people in it."
* *Foreground service, remoteMessaging*: "sigcord is a linked device of
  the user's own Signal account, so it receives messages over a direct,
  end-to-end encrypted connection to Signal's servers. It can't use
  Firebase Cloud Messaging: Signal's pushes go only to Signal's own app.
  'Stay connected', which the user can turn off in Settings, keeps that
  connection while the app is closed, so the user's messages, and the
  ones they send from their other devices, keep arriving on this device
  and incoming calls ring. The ongoing notification says so. Deferred or
  stopped, messages and calls would wait until the user next opened the
  app."
* *Foreground service, location*: "The friend map, off until the user
  turns it on, shares the user's location with friends they pick, end to
  end encrypted through Signal, for a time they choose (an hour, until
  tomorrow, until stopped). While it shares with the app closed, a
  foreground service of type location shows a notification saying so
  ("Sharing your location"). Deferred or stopped, friends would see a
  stale location."
* *Full-screen intent* (core functionality: calling): "sigcord receives
  voice and video calls from the user's Signal contacts and groups. An
  incoming call rings with a full-screen notification (CallStyle, Answer
  and Decline), as a phone app's would, so a call isn't missed when the
  screen is off."
* *Background location*: its own form, in [Background location](#background-location).

**Risks, most likely first:**

1. **`remoteMessaging` for Stay connected.** Play reads this type as
   handing text messages between a user's devices; Google's line for chat
   apps is "use FCM". The honest case is above (no FCM is possible for a
   third-party Signal client), but a reviewer may refuse it. Fallbacks: the
   `specialUse` type with that explanation (reviewed case by case), or Stay
   connected off in the play build (messages only while the app is open).
2. **`ACCESS_BACKGROUND_LOCATION`.** Kept (decided 2026-12-19); the
   disclosure, declaration and video are in
   [Background location](#background-location). Play approves it only
   for a feature tied to the app's main purpose, and live location
   sharing is a side feature of a messaging app, so a refusal is still
   possible. If it comes: drop the permission from the play flavour
   (`tools:node="remove"` in a `src/play/AndroidManifest.xml`, and have
   `askForLocation` skip the disclosure there). Sharing started while the
   app is open goes on in the background anyway, since the location
   foreground service started from the foreground keeps while-in-use
   access; only a restart from the background (after a reboot, say) would
   wait for the app to open.
3. **`REQUEST_IGNORE_BATTERY_OPTIMIZATIONS`.** Android's list of accepted
   uses has "chat or calling app that can't use FCM because it depends on
   another messaging service": that's us. Keep the reason ready if asked.
4. **`USE_FULL_SCREEN_INTENT`.** Allowed for calling and alarm apps; on
   Android 14+ Play may not grant it if the declaration isn't accepted.
   `Background.kt` already checks `canUseFullScreenIntent()` and offers
   the setting, so calls still ring as a heads-up notification.
5. **User-generated content.** Play's UGC policy (and, for Social apps,
   the Child Safety Standards policy) expects terms users accept, a way to
   report objectionable content and people in the app, blocking, and
   moderation. sigcord has blocking (Signal's), server moderation (roles,
   bans, timeouts, automod) and age-gated channels, but no "report" to
   anyone outside the server, and server discovery makes servers findable.
   List it under Communication (not Social), and consider a Report action
   (Signal's own "Report spam" for message requests, and a report to a
   server's moderators) before production. Expect the Child Safety
   Standards declaration to be asked for: it needs a published page of
   standards against child sexual abuse and exploitation and a contact.

### Background location

Kept in both flavours (decided 2026-12-19). Play wants three things for
it: an in-app disclosure, the Location permissions declaration, and a
short video. The policy is Play's "Location permissions" and User Data
pages (Prominent Disclosure and Consent); the Console's wording wins.

**The disclosure** (`mobile/app/lib/location_disclosure.dart`; why, in
`docs/design/friend-map.md`, Asking for the location). It shows only when
a share or an On My Way trip starts (the map is off until turned on), in
this order:

1. "Your location, while you use the app": a dialog saying what it's for,
   then "Next, your phone will ask". Not now / Continue.
2. Android's while-in-use prompt (precise or approximate).
3. Only if that was allowed: **Location in the background**, a full
   screen of its own with nothing else on it. It opens with Play's
   sentence pattern, word for word (`backgroundLocationSentence`):

   > sigcord collects location data to enable sharing your location with
   > the friends you choose on the friend map, including On My Way
   > arrival notices, even when the app is closed or not in use.

   Then: who gets it (only the friends picked, for as long as chosen, end
   to end encrypted through Signal, which can't read it; sigcord has no
   server); weather and tiles (a spot rounded to about 10 km goes to
   Open-Meteo if weather is on for a friend, also in the background;
   OpenFreeMap sees the area looked at while the map is open); the
   "Sharing your location" notification and how to stop; and what no
   means. The buttons stay in view whatever the screen size: **Continue**
   (the affirmative tap) and **Not now**. Back is a no as well.
4. Only after Continue: Android's background request ("Allow all the
   time": a choice in the dialog on Android 10; on 11 and later Android
   opens the app's location settings, where the person picks it).

Not now keeps sharing working while the app is open. On Android 7 to 9,
one grant covers both, so there the disclosure comes first and step 1 is
skipped. The demo asks exactly the same way (that's how reviewers reach
it) and, once allowed, gives the phone's location to its made-up
friends, on the phone only.

Checked against the policy: in the app, in normal use, not in settings
or the privacy policy; says "location" and "closed or not in use"; names
the feature; says how it's used and shared; immediately before the
request; needs a tap; back or home isn't consent; nothing dismisses
itself; no location is read before it's allowed. Widget tests:
`mobile/app/test/location_disclosure_test.dart` (the order, no at each
step, back, Android 9, the words, On My Way in the demo).

**The declaration** (App content › Sensitive app permissions › Location
permissions). Play wants one feature only, tied to the app's main
purpose. Text to paste, trimmed to the form's limits if need be:

* *Main purpose of the app*: "sigcord is a messaging app: a Discord-style
  client (servers, channels, direct messages, voice and video calls) that
  runs on the user's own Signal account and ordinary Signal groups, end to
  end encrypted. Sharing your live location with the people you choose is
  one of its messaging features."
* *The feature that needs location in the background*: "Live location
  sharing on the friend map. The user picks friends (their Signal
  contacts) to share their location with, each for an hour, until
  tomorrow, or until they stop, and can start an On My Way trip: the
  friends they pick see them on the way and are told when they arrive.
  The location goes only to those friends, end to end encrypted through
  Signal. It's off until the user turns the map on and picks someone, and
  a notification ("Sharing your location") shows the whole time it's used
  with the app closed."
* *Why it needs background access*: "Sharing a live location is for when
  the user isn't looking at the app: someone sharing until tomorrow, or on
  their way to meet a friend, has the phone in their pocket and sigcord
  closed. Friends must keep seeing where they are, and an On My Way
  arrival must be noticed so the friend waiting is told."
* *Why foreground-only access isn't enough*: "With only while-in-use
  access, a share started in the app keeps working only as long as
  Android keeps sigcord running. Once Android stops it in the background
  (low memory, a reboot, an app update), the location can't be read again
  until the user reopens the app: friends are shown a location that has
  quietly gone stale, and an arrival is never noticed. sigcord can't use
  Firebase (it's a linked device of the user's Signal account), so it
  restarts itself in the background to keep receiving messages; with
  background access it resumes the user's share there too, for the rest of
  the time the user chose, and stops when that time is up."
* *Video*: the link to the recording below (an unlisted YouTube video;
  Play also takes a Google Drive MP4 link).

**The video** (aim for 30 seconds; Play wants the disclosure, the
system's prompt, and the feature working with the app closed; it must be
the Android app).

*Setup.* The emulator `sg_pixel` (Pixel 6, Android 14) with a window, so
its Extended controls can play a route and record the screen:
`emulator -avd sg_pixel -gpu host` (with `./dev emu`'s headless ones
stopped), or any Android 11+ test phone that has never had sigcord's
location permission. No Signal account: the demo drives the map with
made-up friends, and never contacts Signal or anything else. Then:

1. `./dev apk release play`, and install `build/out/sigcord-play-release.apk`
   fresh (uninstall first, so no permission is left from before).
2. Open it once and allow notifications (the arrival notice is one), or
   `adb shell pm grant org.signalguilds.signal_guilds android.permission.POST_NOTIFICATIONS`.
3. Put the phone where the demo is: Extended controls › Location, or
   `adb emu geo fix -122.4477 37.80195` (longitude first): the Palace of
   Fine Arts lagoon in San Francisco, the demo's "You". Its map tiles are
   recorded and only cover the Marina and the Presidio, so stay there.
4. Prepare a route for step "0:22" below: from the lagoon to a street
   about half a kilometre north-east, towards the harbour (Extended
   controls › Location › Routes, at a fast playback speed), or the
   commands below.
5. Start recording (Extended controls › Record and playback, or
   `adb shell screenrecord /sdcard/sigcord-location.mp4`, then `adb pull`).

*Script* (times are a guide; the words in quotes are on screen):

| Time | On screen | Do |
|---|---|---|
| 0:00 | First screen | Tap **Just look around, no account needed** |
| 0:03 | The demo server | Open the menu (top left), tap **Friend Map** (the green location pin): Ada, Grace, and your blue dot by the lagoon |
| 0:06 | The map | Long-press a street about half a kilometre up and right of your dot, **On My Way Here**, tick Ada, **Start** |
| 0:09 | "Your location, while you use the app" | **Continue**; Android asks: **While using the app** |
| 0:13 | **Location in the background** (the disclosure) | Hold two seconds on the sentence, then **Continue** |
| 0:17 | Android's location settings for sigcord | **Allow all the time**, then back: the map shows the trip |
| 0:20 | Home | Swipe sigcord away in Recents (closed); pull down the shade, **Clear all** (the demo's chats crowd it; "Sharing your location" stays) |
| 0:22 | Home, sigcord closed | Play the route: the phone moves to the spot |
| 0:27 | Home, sigcord closed | The notice "You've arrived: Your On My Way to a spot on the map has ended" (Ada's map gets told the same) |
| 0:30 | (optional) sigcord | Open it: you're at the spot, and the trip has ended |

Without Extended controls, step 0:22 by hand: a fix every 2 s from the
lagoon to the spot (its coordinates are on the long-press card; these are
the ones the emulator check used, about 550 m away):

```sh
to_lat=37.80413 to_lon=-122.44214
for i in $(seq 0 12); do
  adb emu geo fix "$(awk -v i=$i -v t=$to_lon 'BEGIN{printf "%.6f", -122.4477 + i*(t+122.4477)/12}')" \
                  "$(awk -v i=$i -v t=$to_lat 'BEGIN{printf "%.6f", 37.80195 + i*(t-37.80195)/12}')"
  sleep 2
done
```

The demo also says "You're with Ada" when you're near her; that's the
map's "together", not part of this feature.

**Tested** (2026-12-19, the play release APK, `./dev apk release play`,
on a read-only instance of `sg_pixel`, API 34, freshly installed, the
demo): the first screen showed the demo under linking; Friend
Map › long-press › On My Way Here › Start brings, in order, "Your
location, while you use the app", Android's prompt (While using the app),
the disclosure, Android's location settings (Allow all the time chosen:
`ACCESS_BACKGROUND_LOCATION` granted). The trip started from the
emulator's GPS ("550 m as the crow flies") with `LocationShareService` in
the foreground (type location). With sigcord's task removed, "Sharing your
location" stayed, and walking the GPS to the spot brought "You've
arrived" with no sigcord task open. Then, background revoked: On my way
to Ada went straight to the disclosure (while-in-use already allowed);
Not now started the trip anyway, and with the task removed GPS fixes
still reached the app (the service had started while it was open).
Throughout, the kernel's per-app traffic counters showed no bytes at all
for sigcord's uid, and it had no sockets open. Screenshots in
`build/out/playreview/` of the worktree. Not tried: a real phone,
Android 9 and older (widget-tested only), iOS, a restart in the
background (reboot) with sharing on, and the recording itself.

### App access (review needs a way in)

Reviewers can't link a Signal account, and "we couldn't get past the
login" is a common rejection. So play release builds show **Just look
around, no account needed** on the first screen, under "Start with Signal"
(`guild_core::flavour`). Direct release builds only link; development
builds show both.

The demo is the whole app on the mock network, in the app's process:
made-up people and servers, acted-out calls (no microphone or camera),
recorded map tiles (San Francisco's Marina and Presidio), a canned weather
answer. Its web requests go to the mock, which answers only what it was
given and 404s the rest, so it never contacts Signal, GIPHY, OpenFreeMap,
Open-Meteo or anything else (checked on the emulator: see Tested in
[Background location](#background-location)). Play builds have no
updater, so nothing else runs either.

In App content › App access, choose that some functionality is restricted
(real use needs a Signal account), add one set of instructions with no
username or password, and paste:

> No login is needed to review sigcord. On the first screen, tap "Just look
> around, no account needed" (below "Start with Signal"). The demo is a complete
> made-up server, with channels, members, direct messages, calls, stories
> and the friend map, running on the device with simulated people. It
> never contacts Signal or any other server, and needs no credentials.
>
> Normal use links sigcord, as a linked device, to an existing Signal
> account made in Signal's official app (Signal › Settings › Linked
> devices › scan sigcord's code). We can't provide one: a Signal account
> belongs to a phone number, and linking means scanning a code with that
> phone. Everything a linked account can do is in the demo.
>
> Background location (friend map): in the demo, open the menu (top
> left), then tap "Friend Map" (the green location pin in the left
> column). Tap Ada at the bottom, then "On my way", then "Start". sigcord explains the location request,
> Android asks for location while using the app, then sigcord's
> background location disclosure appears, then Android's "Allow all the
> time". With the app closed, the notification "Sharing your location"
> shows while it shares. (In the demo, the friends are made up and the
> location stays on the phone.)

### Data safety form

Play doesn't count data "sent off the device but unreadable by you or
anyone but the sender and recipient, by end-to-end encryption"; transport
encryption alone doesn't qualify. Everything sigcord sends through Signal
(messages, media, voice, reactions, profiles, the friend map's locations
to friends) is end to end encrypted, and sigcord's developers run no
server, so none of that is declared. What does leave unencrypted end to
end, to someone other than the recipient:

| Question | Answer |
|---|---|
| Does your app collect or share any of the required user data types? | Yes |
| Is all of the user data collected by your app encrypted in transit? | Yes (HTTPS / Signal's TLS) |
| Do you provide a way for users to request that their data is deleted? | Yes: by email (the only data we can hold is a debug log someone chose to send us) |
| Can users create an account / log in? | No account is created in sigcord (it links to an existing Signal account, made in Signal's app) |

| Data type | Collected | Shared | Optional | Purpose | Why |
|---|---|---|---|---|---|
| Location › Approximate location | Yes | No | Yes | App functionality | Friend map weather (opt-in per friend): a point rounded to 0.1° (about 10 km) goes to Open-Meteo, at most every 30 minutes, also with the app closed. The map's tiles come from OpenFreeMap, which sees the area viewed (and the IP address) while the map is open |
| Location › Precise location | No | No | | | Precise and approximate locations go only to the friends the person picks, end to end encrypted through Signal, in the foreground and the background: Play's end-to-end exemption. No one else gets a precise one |
| App activity › In-app search history | Yes | No | Yes | App functionality | GIF search, only with the user's own GIPHY key: the search goes straight to GIPHY |
| App info and performance › Crash logs, Diagnostics | Yes | No | Yes | Analytics (diagnosing bugs) | Debug log › Send to developer, tapped and confirmed each time: a scrubbed log (no names, numbers, message text) to the developer's Signal account |

"Shared: No" leans on Play's exemption for transfers the user starts and
expects (they turned the weather or GIPHY on themselves, or opened the
map), and, for location, on the one for transfers after a prominent
disclosure and consent: the background disclosure names Open-Meteo and
OpenFreeMap. Declaring them shared, with Open-Meteo, OpenFreeMap and
GIPHY, is the cautious alternative and costs nothing but a line on the
listing. For Approximate location: processed ephemerally, **No** (they're
third parties; we can't vouch for their logs); optional, **Yes** (the map
is off until turned on).

The form has no question about the background: that's the Location
permissions declaration ([Background location](#background-location)).
These answers already cover it: what goes where is the same with the app
open or closed (only weather is fetched with it closed; tiles only while
the map is on screen). Play's line between approximate and precise is
3 km². A z14 tile, the map's deepest, is about 6 km² at the equator but
under 3 km² north of about 45°, though the map asks for a screenful at
once and for wherever the person looks, not only where they are. We count
tiles as approximate; if you'd rather not argue that, also tick Precise
location as collected (not shared, optional, app functionality) for
OpenFreeMap.

Not declared: what a friend is shown of our music (title and artist, end to
end encrypted, off until turned on for them), messages, media, contacts,
phone number (never sent: linking uses the device's own credentials),
device IDs (none: no ads, analytics or crash SDK), and link previews
(fetched from the site the user is linking to, like Signal does).
Security practices: no independent review; not for children.

### Content rating (IARC questionnaire)

* Category: **Communication** ("Social Networking, Forums, Blogs, and UGC
  Sharing" is the alternative if Play's wording steers there).
* Violence, sexuality, language, controlled substances, gambling, horror:
  **No** to each: the app itself has none. (What users send each other is
  covered by the interaction questions.)
* Users can interact or exchange content (text, images, audio, video,
  voice): **Yes**.
* Shares the user's current physical location with other users: **Yes**
  (friend map, opt-in).
* Digital purchases: **No**. Unrestricted web access or search engine:
  **No**. Ads: **No**.
* Expect "Everyone" or "12+"-level ratings with the notes "Users
  Interact, Shares Location". Target audience (a separate form): **18 and
  over** keeps it simple (any band under 13 brings in the Families
  policy; Signal itself needs 13+, or more in some countries).

### Account deletion

Play requires in-app and web deletion for apps that let people create an
account. sigcord doesn't: it links to a Signal account made in Signal's
own app, and its developers hold no account data. Say so where the form
asks. The privacy policy explains how to leave: remove sigcord in
Signal's Settings › Linked devices on the phone, then uninstall (which
deletes everything sigcord kept on the device).

### Closed testing before production

A personal developer account made after 13 November 2023 must run a
closed test with at least **12 testers opted in for at least 14 days in a
row** before it can apply for production (it was 20 until December 2024),
then answer questions about the test. Organisation accounts (a D-U-N-S
number) are exempt. Testers join through an email list or a Google Group
and an opt-in link, with the Play Store on their device. Plan for it:
the current Signal testers are fewer than 12.

### AGPL-3.0: the source offer

sigcord is AGPL-3.0-only (and so are libsignal, presage and RingRTC).
Conveying the app through Play is conveying object code (section 6):
offer the Corresponding Source, the exact source of each released build
with its build scripts (`./dev`, `mobile/`, `third_party/ringrtc` with our
patch), free, from a place named next to the download.

* Before the first Play release, publish the repository (it's local only
  today) on a public host (Codeberg, GitHub, sourcehut), and tag each
  release (`android-<versionCode>`), Play and direct alike.
* Put the link in the listing's full description ("Source code: …",
  already in the draft) and in the app's About screen, and in the privacy
  policy.
* No signing keys in it (they're not part of the source); `.dev.local`
  and `update.json`'s real values stay out as now.

## Checklist

1. **Decide** the open questions below (the package id is decided:
   `com.noblejury.sigcord`, permanent once uploaded).
2. **Play Console account** at play.google.com/console: personal or
   organisation (an organisation needs a D-U-N-S number but skips the
   closed-test rule); the one-time fee; the developer name (no "Signal").
3. **Identity verification**: government ID (and, for organisations, the
   D-U-N-S details), a verified contact email and phone. It can take days.
4. **Keys**, on the Mac: `./dev keys new`, back up the two keystores and
   the passwords offline, commit `mobile/app/android/app-signing-cert.sha256`.
5. **Move the testers** to `com.noblejury.sigcord` ([Moving testers](#moving-testers),
   steps 3 to 7). This can run alongside the rest.
6. **targetSdk 36** is done; check it on an Android 15+ phone. Then any
   other decision that changes code (the remoteMessaging fallback; the
   demo for reviewers and the background location disclosure are done).
   Then `./dev test-all`.
7. **Publish the source** and put its URL in the listing and the app.
8. **Privacy policy**: done, at <https://noblejury.com/sigcord/privacy/>.
   `./dev web build` makes the page from `docs/privacy.md`
   (`scripts/privacy_page.py`). When the policy changes, set
   `privacy_effective` in `docs/_config.yml` and upload it again.
9. **Create the app** in Play Console: name "sigcord", app (not game),
   free, the declarations (developer program policies, US export laws).
10. **App signing**: done, Google's quantum-ready key
    ([why](#googles-app-signing-key-quantum-ready-decided-2026-12-27)).
11. **App content**: privacy policy URL, app access (above), ads (no),
    content rating, target audience (18+), data safety (above), the
    foreground service, full-screen intent and location declarations
    (text and videos above; record the background location one from its
    script in [Background location](#background-location)),
    news/health/financial (no), government (no).
12. **Store listing**: title, short and full description, icon, feature
    graphic and phone screenshots with `./dev play listing`, from
    `play-listing/` (`./dev listing` makes the pictures again); by hand,
    category Communication, contact email, website (the source
    repository).
13. **Internal testing** (no review wait, up to 100 people): `./dev aab`,
    upload `build/out/sigcord-play.aab`, release notes from
    `play-listing/release-notes.txt`. First one out 2026-12-27 (versionCode
    612274346). Install it from Play on a phone, link it, and check that a
    second upload updates it.
14. **Closed testing** (personal accounts): a track with a tester list of
    12 or more, the opt-in link sent to them; they must stay opted in for
    14 days in a row. Upload the same or a newer AAB; fix what they find.
15. **Apply for production** (Dashboard), answering the closed-test
    questions; once granted, create the production release (staged
    rollout, say 20%), and send it for review.
16. Each later release: `./dev apk release` + `./dev publish` for the
    update group, `./dev aab` + `./dev play upload` for Play, same build, tag it in
    the public repository.

## Open questions

* Stay connected on Play: `remoteMessaging`, `specialUse`, or off.
* A Report action before production (UGC policy).
* Personal or organisation developer account; who the 12 closed testers
  are; where the privacy policy and the source live.
