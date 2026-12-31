# iOS Ad Hoc builds

sigcord's iPhone builds go out **Ad Hoc**: signed by your paid Apple
Developer team for a list of registered devices (up to 100 iPhones a
membership year), installed from a web page or a Mac, with no App Store or
TestFlight review. `./dev ios-adhoc` does the build; this page is
everything around it, in order. What needs your Apple account is yours to
do; nothing in the repo signs in to Apple or calls it, except xcodebuild
itself when it signs automatically.

## What you'll have at Apple

| Target | What it is | Bundle id | Capabilities (on a device) |
|---|---|---|---|
| Runner | the app | `app.sigcord` | App Groups, Communication Notifications |
| Share | share extension (sigcord in the share sheet) | `app.sigcord.Share` | App Groups |
| ScreenShare | broadcast upload extension (screen share in calls) | `app.sigcord.ScreenShare` | App Groups |

* One **app group**, `group.app.sigcord`, on all three:
  the share inbox and the screen share's socket live in its container.
* **Communication Notifications**
  (`com.apple.developer.usernotifications.communication`) on the app only:
  the sender's photo on a message notification (`Notify.swift`). The app
  already declares `INSendMessageIntent` in `NSUserActivityTypes`, which
  iOS requires with it.
* Not used: push notifications (Signal's servers push only to Signal's own
  app), keychain sharing, iCloud, associated domains. Background audio is
  an Info.plist mode, not a portal capability. `RunnerTests` and
  `NotifyUITests` run on the simulator only and are never signed for a
  device.
* An **Apple Distribution** certificate, and an **Ad Hoc profile** per
  bundle id (three) listing the certificate and the devices.

**Approval.** Ad Hoc builds aren't reviewed. App Groups is a standard
capability. Communication Notifications is, as far as we know, too: it's
switched on like any other, not requested. That hasn't been checked
against a real account. If the portal doesn't offer it, set
`SG_IOS_COMM_NOTIFICATIONS=0` and build without it (notifications lose
only the sender's photo). Gated entitlements we don't use: notification
filtering, Critical Alerts, CarPlay.

**Trade-offs**

* *Ad Hoc or TestFlight.* TestFlight takes 10,000 testers with no UDIDs,
  but needs App Store Connect, a beta review for outside testers, and
  builds that expire after 90 days. Ad Hoc needs no review, but each
  tester's UDID, a rebuild whenever devices are added, and 100 devices a
  year. What's ready for TestFlight: [apple.md](apple.md).
* *The bundle id* is `app.sigcord` (Android's package has another name:
  docs/release/google-play.md, The name, and "signal" in the package id):
  no Signal in a permanent id. It was `org.signalguilds.signalGuilds`. To
  iOS a build under the old id is another app with its own data: on a
  phone that has one, make a backup there (Settings, Create backup, Share
  backup), delete it, install, link and restore. Bundle ids are unique
  across all of Apple, so if the portal says it isn't available, pick your
  own with `SG_IOS_BUNDLE_ID` (the extensions and the app group follow
  it).
* *Replacing a build from another team* (a free personal team's, say):
  it can't be updated in place. Delete it from the iPhone first, which
  deletes its data.
* *The update group.* Ad Hoc builds join it to hear of newer builds, as
  Android does, so it shows in the testers' Signal apps (step 8).

## Checklist

### 1. Enroll

Enroll in the Apple Developer Program (developer.apple.com/programs) as an
individual or an organisation. Note your **team ID** (Account >
Membership details) and the **membership date**: the 100-device count
resets only then.

### 2. Settings

In `.dev.local` (git-ignored; never in the repo), from the `SG_IOS_*` part
of `.dev.local.example`:

```sh
SG_IOS_TEAM=<team ID>
SG_IOS_SIGNING=automatic           # or manual (below)
SG_IOS_DEVICES=~/.config/sigcord/ios-devices.txt
SG_IOS_OTA_URL='https://<host>/<long random path>'   # for the install page
```

`./dev ios-adhoc check` shows what's set, what's missing, and each
target's bundle id, entitlements and profile as the archive will use them.

**Automatic signing** (the default, and the easy one): sign in to Xcode
with your Apple ID (Xcode > Settings > Accounts), or make an App Store
Connect API key with the Admin role (App Store Connect > Users and Access
> Integrations > Team Keys: a team key, since individual keys can't
register devices) and set `SG_IOS_ASC_KEY` (the .p8, outside the repo),
`SG_IOS_ASC_KEY_ID` and `SG_IOS_ASC_ISSUER`. iPhone sign-ups
(docs/release/ios-signup.md) need the key. The first build then
registers the three bundle ids and the capabilities, makes the
certificates, and makes the Ad Hoc profile from every device registered.

With the key, the app group is still yours to make, once: the build turns
App Groups on for the three ids but leaves the group's list empty, and the
archive fails with "Provisioning profile … doesn't match the entitlements
file's value for the com.apple.security.application-groups entitlement"
(seen 2026-12-22). In Certificates, Identifiers & Profiles, as the
account holder or an admin:

1. Identifiers > + > App Groups: `group.app.sigcord`.
2. Identifiers, then each of `app.sigcord`, `app.sigcord.Share` and
   `app.sigcord.ScreenShare`: App Groups > Configure (or Edit), tick
   `group.app.sigcord`, Continue, Save.

Then build again (`./dev ios-adhoc sync --force` for a waiting sign-up):
Xcode makes the profiles anew. The rest of step 3 can be skipped.

**Manual signing**: you make everything in step 3 and 5 yourself and set
`SG_IOS_PROFILE_APP`, `SG_IOS_PROFILE_SHARE`, `SG_IOS_PROFILE_SCREENSHARE`
to the three profiles' names.

### 3. Identifiers (manual signing only)

In Certificates, Identifiers & Profiles:

1. Identifiers > + > App Groups: `group.app.sigcord`.
2. Identifiers > + > App IDs > App, explicit:
   * `app.sigcord`: App Groups (that group),
     Communication Notifications;
   * `app.sigcord.Share`: App Groups (that group);
   * `app.sigcord.ScreenShare`: App Groups (that group).
3. Certificates > + > Apple Distribution (from a request made in Keychain
   Access), installed in this Mac's login keychain.

### 4. Devices

**Collect each tester's UDID.** It's a permanent hardware id, so ask only
for that, keep the list outside the repo (`SG_IOS_DEVICES`, a line each:
the UDID, a tab, a name), and never post UDIDs in a group, the update
group included. Every Ad Hoc profile lists all the UDIDs it covers, and
it's inside every IPA, so testers can see each other's UDIDs (not names).
Name devices neutrally (initials and model): everyone on your team sees
the names.

Ways for a tester to find it, best first:

* **Finder** (Mac): connect the iPhone by cable, trust the Mac, click the
  iPhone in Finder's sidebar, then click the grey line under its name
  (model, storage, serial number) until it shows the UDID, and copy it.
  Nothing leaves their Mac but what they send you.
* **iTunes** (Windows): the same, clicking the serial number on the
  iPhone's Summary. **Apple Configurator** or **Xcode** (Window > Devices
  and Simulators, "Identifier") on a Mac also show it. On Linux,
  libimobiledevice's `idevice_id -l`.
* **A "find my UDID" website** works from the iPhone alone: it installs a
  profile that sends the site the UDID with the serial number, IMEI and
  model. That hands a stranger permanent hardware ids, so we don't
  suggest it.
* **Our own sign-ups** do the same from the iPhone alone, asking only
  for the UDID and model: the tester opens our one sign-up link in
  Safari (members of the update group can ask the bot "iphone" for it).
  The Mac then registers the iPhone and builds, and the tester's sign-up
  page offers the install link (docs/release/ios-signup.md).
* **Firebase App Distribution** collects UDIDs and hands out builds for
  you, at the cost of a Google account for each tester and Google seeing
  both.

A UDID is `00008xxx-xxxxxxxxxxxxxxxx` (25 characters) on an iPhone XS or
later, 40 hex digits before that.

**Register them.** `./dev ios-adhoc devices` checks the list (format,
repeats, over 100) and writes `build/ios-adhoc/devices-portal.txt`, the
tab-separated file the portal takes under Devices > + > Register Multiple
Devices (Account Holder or Admin). Or add them one at a time there. A
device connected to this Mac is also registered by Xcode's automatic
signing when you run on it. The App Store Connect API can do it too
(`POST /v1/devices` with `{"data": {"type": "devices", "attributes":
{"name": …, "platform": "IOS", "udid": …}}}` and the API key's token);
`./dev ios-adhoc sync` does that for sign-ups only, within their caps. A device counts toward the 100
from the moment it's registered, even if you disable or delete it.

### 5. Profiles (manual signing only)

Profiles > + > Ad Hoc, once per App ID (three): the Apple Distribution
certificate, all devices. Download each and double-click it to install.
Their names go in the three `SG_IOS_PROFILE_*`. Automatic signing makes
and refreshes these itself.

### 6. Build

```sh
./dev ios-adhoc check     # nothing missing?
./dev ios-adhoc
```

It builds the device's Rust library if needed, takes the next build number
(shared with the APKs, never lower), archives a release build signed by
your team with the app group and communication notifications on, and
exports the Ad Hoc IPA:

* `build/out/sigcord-<version>-<build>.ipa`;
* a summary: each part's profile, device count and expiry, the
  entitlements signed in, and any device in `SG_IOS_DEVICES` that the
  profile leaves out (it won't install there);
* with `SG_IOS_OTA_URL`, `build/out/ios-ota/` (next step).

Before a build goes out, `./dev itest ios start`: both of the first
screen's buttons, on a simulator, in an app linked as a release is. Builds
before 612310045 never got past that screen, because the release's link had
dropped a function only Dart looks up, and only an iPhone would have told.
(The build now also refuses a library that lacks one.)

Register at least one device before the first build: automatic signing
archives with a development profile, and Apple makes none for a team with
no devices.

Logs are in `build/logs/ios-adhoc-*.log`. Without a team it stops before
building and lists what's missing. `./dev ios-adhoc unsigned` archives the
same build with no team or account (signed locally, so it installs
nowhere) and shows the entitlements a team's build would carry.

### 7. Hand it out

**Over the air** (testers need only Safari). Set `SG_IOS_OTA_URL` to where
the files will be, then build (or `./dev ios-adhoc ota` for the last IPA).
Upload everything in `build/out/ios-ota/` there: `index.html` (the page to
send testers), `manifest.plist` (what iOS reads), the IPA and two icons.
The page's Install is an `itms-services://?action=download-manifest&url=…`
link. iOS needs:

* https with a certificate it trusts (Let's Encrypt is fine; a
  self-signed one isn't);
* no login in front: iOS fetches the manifest and the IPA itself, without
  the browser's cookies;
* `.plist` served as `application/xml` or `text/xml` and `.ipa` as
  `application/octet-stream` (most static hosts already do).

Where to host, roughly from most to least private:

* a static https site you run (any web server): you see and control the
  logs; use a long random path, and the page asks search engines to stay
  away;
* object storage with public files under a random prefix (S3, R2, B2).
  Don't use expiring signed links: the manifest's IPA link would expire;
* Netlify or Cloudflare Pages, deployed privately;
* GitHub Pages only from a private repo on a paid plan: a public one
  publishes the app, the testers' UDIDs in its profile, and the update
  group's invite link baked into it;
* third-party Ad Hoc hosts (Diawi, InstallOnAir): the least work, and they
  keep the build and see who installs it.

Anyone with the link can download the IPA, but it installs only on the
devices in its profile. It does carry `assets/update.json` (the update
group's link), as every build does.

**From a Mac**: send the `.ipa`; the tester connects the iPhone, opens it
in Finder and drags the IPA onto its window, or adds it in Apple
Configurator (Add > Apps). Installing over an earlier Ad Hoc build keeps
the app's data.

### 8. Tell installed builds

iOS can't install from inside an app, so sigcord only notices: an Ad Hoc
build joins the update group (as Android does, with `update.json` filled
in) and looks for a publisher's post

```
sigcord update ios 1.0.0 (612201030)
https://<host>/<path>/index.html
```

and then shows "sigcord 1.0.0 is available: install it from <host>",
whose Install opens that page in Safari. `./dev ios-adhoc` prints the
`./dev bot announce` line that posts it as the bot, a publisher (it sends
nothing without `--yes`; announce lets through this one kind of update
line). Post it after uploading. Only builds `./dev ios-adhoc` made know
their own number, so simulator and Xcode builds never join or look.

### 9. Adding devices later

A build installs only on the devices in its profile, and the profile is
fixed when it's built. Sign-ups do all of this by themselves
(docs/release/ios-signup.md). By hand: register the new devices (step 4), then
`./dev ios-adhoc` again; with manual signing, edit each of the three
profiles to add them first (Profiles > Edit > select all > Save, then
download). Upload and post as before. Testers already in needn't
reinstall; the new build is simply the next update.

### 10. Every year

* **100 devices** per product family (iPhone, iPad, …) per membership
  year. Disabling or deleting a device doesn't free its place. When a
  new membership year starts, the Account Holder or an Admin can remove
  devices and bring the count back to 100; removed devices can be added
  again.
* **Expiry.** An Ad Hoc profile lasts at most a year and never past its
  certificate (Apple Distribution certificates last a year). After the
  profile in a build expires, that build won't open. `./dev ios-adhoc`
  prints the expiry and warns inside 30 days (`./dev ios-adhoc inspect
  [IPA]` shows it for any build). Rebuild with a fresh profile before
  then and have testers install it over the old one (data kept). Automatic signing renews the certificate and profiles itself.
  Never revoke a distribution certificate unless it leaked: builds signed
  with it stop opening.
* **Renew the membership.** Without it you can't sign new builds, and
  Apple may then revoke the certificates, which also stops installed
  builds from opening. Apple removes all devices 180 days after a
  membership lapses.

## What it unblocks

These iOS rows of `docs/feature-matrix.md` say "untested on a device" only
because they need a team. With an Ad Hoc build on a real iPhone:

* **Share to the app from other apps**: share a photo, a link and three
  files from Photos and Files into sigcord, with sigcord running and
  closed; the share waits when no account is open.
* **Screen share**: in a call, Share Screen, pick sigcord in iOS's
  broadcast sheet, and check the other side sees the screen (a real call,
  so a second account: see `docs/call-test-checklist.md`).
* **Notification photos**: with the app in the background, a message
  from someone with a profile photo shows the photo with sigcord's icon
  as a badge (a communication notification). Mark read and Reply too.

Plus everything else iOS has only run on the simulator: calls, the
camera and microphone, background audio, the friend map's location.

## How the signing works

`project.pbxproj` names no team (the repository is public: the team is
yours, in `.dev.local`, or picked in Xcode's Signing & Capabilities for a
`flutter run` on your own phone) and, for device builds,
**no entitlements**: no app group and no communication notifications,
which a free personal team can't sign, so such a team or `flutter run` on
a phone still signs, and the share extension and screen share say they
can't work there. The simulator keeps the app group
(Xcode signs simulator builds locally, without a team).
`./dev ios-adhoc` writes `build/ios-adhoc/signing.xcconfig` from
`.dev.local` and passes it with `-xcconfig`, which overrides the project
for every target: the team, the signing style, each target's entitlements
(`$(SG_ENTITLEMENTS_$(TARGET_NAME))`, so the Swift packages get none), the
bundle ids and, signing manually, the profiles. `ExportOptions.plist`
(method `release-testing`, Xcode 15.3's name for `ad-hoc`) goes next to
it. To debug on your own iPhone with the team's entitlements, point
`XCODE_XCCONFIG_FILE` at that file when running `flutter run` or
`xcodebuild`.
