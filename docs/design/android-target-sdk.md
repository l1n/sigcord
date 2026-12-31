## Targeting Android 16, API 36 (`app/build.gradle`, `lib/system_bars.dart`)

- Google Play has wanted API 36 for new apps and updates since 31 August
  2026, so `targetSdk` is 36 (it was 34). compileSdk was 36 already, and
  AGP 9.3.1, Kotlin 2.4.20 and Flutter 3.50.3 needed no change. Targeting
  35 and 36 changes how Android treats the app; below, each change and
  what it meant for us.

### Edge to edge

- Android 15 lays an app targeting 35+ out under the status bar, the
  navigation bar and the camera cutout; 36 takes away the opt-out.
  Flutter apps always drew under the status bar (app bars pad for it), so
  what's new is the navigation bar at the bottom (or the side, in
  landscape) and the cutout.
- Android 10 to 14 are edge to edge too (`edgeToEdge()` in `main()`):
  one layout on every phone, and the emulator's (API 34) shows what an
  Android 15+ phone does. It's the window's, so each new one is asked for it
  again (`_Windows`): one opened after a swipe, staying connected, had a
  white strip under the app.
- `SystemBars` puts the whole app in a `SafeArea` for the bottom and
  sides, over the theme's background: every screen, sheet and dialog ends
  above the navigation bar and beside the cutout, as at 34, where the bar
  was an opaque black band and now shows the theme behind it. One wrapper
  rather than each screen's own padding, because many screens pad their
  lists themselves (which turns off the list's own safe padding) and
  their last row would sit under the bar. With the keyboard up the
  wrapper adds nothing (the keyboard covers the bar), so the composer
  still sits right on the keyboard. The status bar takes no room of its
  own: app bars and the viewers already pad for it.
- The bar's buttons get the theme's contrast (light on a dark theme), and
  no scrim, since our own background is behind them. So does the clock, on
  iPhones too, where there's no app bar to say it: the open channel list,
  a story, a call, a picture. Said nowhere, it stayed as the last screen
  had it, dark on black, or white on white once a light theme came on.
- A screen of one colour to its edges whatever the theme (the image viewer,
  stories, a photo's crop, a call) wraps itself in `BehindBars`: the bar is
  on that colour while it's the screen showing. It was on a grey strip of
  the theme's, under a picture on black. The trays (`trays.dart`) are of
  several colours: they give it what's at their foot, which goes on behind
  the bar and slides with them, as on an iPhone, whose bar has nothing
  behind it but the app.
- A chat with a wallpaper goes on under the bar (`under`) and keeps clear
  of it by itself, trays and all: a photo has no one colour for a strip.
- Native windows pad themselves: the view-once video's ✕ by the bars and
  cutout (`ViewOnceActivity`); the captcha page was already
  `fitsSystemWindows`.

### Back

- Predictive back: targeting 36, Android stops calling `onBackPressed`
  and sending the back key, and plays its back animations. Flutter's
  activity takes back through `OnBackInvokedCallback`, which `PopScope`
  works with: Home's (back opens the channels, or returns to where a jump
  came from), the onboarding editor's "Discard changes?" and the restore
  screen's (no back). No Kotlin overrides `onBackPressed`, and no Dart
  listens for the back key itself; the viewers and the story viewer are
  routes, which back pops. `enableOnBackInvokedCallback` is on in the
  manifest, so Android 13 to 15 take back the same way.

### Background work

- Android 15 doesn't let a `BOOT_COMPLETED` receiver start a dataSync,
  camera, mediaPlayback, phoneCall, mediaProjection or microphone
  foreground service. `BootReceiver` starts only Stay connected's, which
  is remoteMessaging. The call's service (microphone, camera,
  mediaProjection) starts with a call placed or answered in the app.
- No dataSync or mediaProcessing service, so 15's six-hour limit on them
  doesn't reach us. `UpdateReceiver` starts nothing.
- Every `startForegroundService` has to reach `startForeground`, or
  Android ends the app, and `stopService` cuts short a start still on its
  way. So the call's service, Stay connected's and location sharing's never
  use it: `HeldService.kt` lets a start that was called off come up, as a
  shortService holding nothing (no microphone for a call that's over), and
  go at once. A press on a notification (`PressHold.kt`) does the same.
- Audio focus (35) goes only to the app in front or one with a
  foreground service. Calls ask for it as the call starts, from the app.

### Intents and launches

- Safer intents: 15 only adds a StrictMode check, and 16's strict
  matching is opt-in (`intentMatchingFlags`); we don't opt in. Every
  `PendingIntent` names its component and is immutable unless Android has
  to fill it in (Reply's text, the installer's status), as 14 already
  required.
- Background activity launches (35): a `PendingIntent`'s creator no
  longer lends its right to start activities. Ours are sent by Android
  itself on a person's tap (notifications, their buttons, the full-screen
  ring), which needs none, and we send none ourselves. The updater shows
  Android's install question only while we're in front
  (`Updater.confirm`), and `ShareActivity` hands a share to the app while
  it's on screen.
- The full-screen ring: Android 14's rule (Play grants it to calling and
  alarm apps; `Background.kt` checks and offers the setting) applied at 34
  already.

### Media and screens

- Photos and files come through the system's pickers, with no
  `READ_MEDIA_*` permission, so partial access
  (`READ_MEDIA_VISUAL_USER_SELECTED`) and 16's preselected own photos
  don't apply.
- On large screens (36) Android ignores orientation and resizability
  limits; we set none.

### 16 KB pages

- Play refuses apps targeting 35+ whose native libraries can't load on a
  phone with 16 KB memory pages (since November 2025).
  `libguild_ffi.so` was linked for 4 KB pages (NDK 27's default);
  `mobile/build.sh` now passes `-z max-page-size=16384` to its link only,
  as RingRTC's own build does. Flutter's engine and app libraries are
  aligned to 64 KB. `./dev apk` and `./dev aab` check every library in what
  they build (`check_pages` in `scripts/mobile.sh`). The libraries are
  packed compressed, so the zip's alignment doesn't matter.

### Not tried

- An Android 15+ phone or emulator: the emulators are API 34 images, which
  don't enforce edge to edge (we turn it on ourselves), run back through
  the same callback but without 16's animations, don't apply 15's boot and
  launch rules, and use 4 KB pages.
