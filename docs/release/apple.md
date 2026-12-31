# Apple: TestFlight and the App Store

The iPhone and the Mac app through Apple. Nothing has been uploaded,
registered or signed for this; everything that needs no Apple account is
done. What only you can do is [below](#what-only-you-can-do-in-order), in
order. Testers' own builds ([Ad Hoc](ios-ad-hoc.md), and the Mac app from
the update group) go on as they are.

## What there is

| | iPhone | Mac |
|---|---|---|
| Build | `./dev ios-store` → `build/out/sigcord-app-store.ipa` | `./dev mac-store` → `build/out/sigcord-mac-store.pkg` |
| Without a team | `./dev ios-store unsigned`: the archive | `./dev mac-store unsigned`: the app; `try`: a copy on the demo, with its own bundle id and files |
| Bundle id | `app.sigcord` (and `.Share`, `.ScreenShare`, `.MapWidget`) | `app.sigcord` ([one app or two](#one-app-at-apple-or-two)) |
| Settings | the Ad Hoc ones in `.dev.local` ([Settings](ios-ad-hoc.md#2-settings)) | the same |

Neither uploads anything: that's you, with Transporter (free, on the Mac
App Store).

A store's build is the same app as testers have, but for
(`guild_core::flavour`, for Google Play's too):

* **No updater and no update group.** Apple allows only its own updates
  (guideline 2.4.5(vii) for the Mac), and anyone can unpack a build and
  read a group's invite link in it. On the Mac the updater isn't compiled
  in; on the iPhone, where it only ever gave notice, it's off and the
  group's link is blanked as the app is built.
* **Just look around, no account needed** on the first screen, under
  Start with Signal: the demo, as reviewers have no Signal account to link.
* **The Mac's is in Apple's sandbox** ([The Mac's sandbox](../design/mac-store.md#the-macs-sandbox)).
* **iPhone only, no iPad.** Apple lets an app add iPads later but never
  drop them, and nobody has tried sigcord on one.

`scripts/store_check.py` looks through each finished build and fails it
for an invite link, the update group's publishers, or the updater; and on
the iPhone for a system function Apple wants a reason for that the privacy
manifest (`PrivacyInfo.xcprivacy`, one for the app and each extension)
doesn't give.

## Before you spend time on it

What could stop it, worst first. None is something code can fix.

1. **Signal's say.** Guideline 5.2.2: an app that uses a third party's
   service must be "specifically permitted to do so under the service's
   terms of use", and "authorization must be provided upon request". We
   have none, and Signal has objected before to other apps on its servers
   (LibreSignal, 2016). A reviewer may ask; the draft notes say so
   openly. Being clear that sigcord isn't Signal's answers 4.1 (copycats)
   and 5.2.1 (trademarks), not this. The one thing that would is Signal
   saying yes: asking is yours to decide.
2. **The licence.** sigcord is AGPL-3.0 and contains others' AGPL code
   (libsignal and RingRTC are Signal's, presage is Whisperfish's). The App
   Store adds terms of its own to what people get, and the FSF holds that
   the GPL doesn't allow that; VLC left the store over it in 2011. Signal
   can put its own app there because it owns it. A complaint by any of the
   authors could take sigcord down.
3. **The demo instead of an account.** Guideline 2.1(a) takes a demo mode
   for a login "with prior approval by Apple". Ask first (App Store
   Connect › Contact Us › App Review), or expect one round of it.
4. **Private API on the Mac.** GPUI, the toolkit the desktop app is drawn
   with, uses five names Apple doesn't document
   ([list](../design/mac-store.md#gpuis-private-api)). Guideline 2.5.1
   forbids that, and the upload is scanned for some. Taking them out means
   our own copy of GPUI's Mac part: decide when a reviewer minds, or before.
5. **No notifications on an iPhone that isn't showing sigcord.** Signal
   pushes only to its own app. The listing says so. A reviewer may find
   that too little (4.2), and people will ask.

TestFlight's outside testers need a review too, a lighter one, so 1 to 4
can come up there first. Its internal testers (up to 100 people on your
App Store Connect team) need none: a build is theirs once it's processed,
for 90 days.

## What only you can do, in order

1. **Decide the bundle id's part** ([One app at Apple, or two](#one-app-at-apple-or-two)).
   It's the first thing that can't be undone.
2. **Agreements.** App Store Connect › Business: accept what's waiting. A
   free app needs no bank or tax forms.
3. **Trader status** (EU's Digital Services Act; the same place, or asked
   at the first submission). A trader's address, phone number and email are
   shown on the app's page in the EU. Apple's own example of somebody who
   may not be one is a hobbyist with no intention of making money from the
   app. It's your statement about yourself: if you aren't sure, ask a
   lawyer. Not needed for TestFlight alone.
4. **Identifiers.** From the Ad Hoc builds, `app.sigcord`,
   `app.sigcord.Share`, `app.sigcord.ScreenShare` and the group
   `group.app.sigcord` are there. For the friend map's widget, add
   `app.sigcord.MapWidget` with that group, or leave it out with
   `SG_IOS_WIDGET=0`. The Mac's uses `app.sigcord` and no extension.
5. **The app record.** Apps › + › New App: platforms iOS and macOS, name
   sigcord, English (U.S.), bundle id `app.sigcord`, a SKU (any text;
   permanent, seen by nobody). *Permanent from the first upload on: the
   bundle id. Names are unique in the whole store, so this is also when we
   learn whether "sigcord" is free.*
6. **Certificates.** Nothing to make by hand if `SG_IOS_ASC_KEY` is an
   Admin key: the export asks Apple for them (Apple Distribution; the
   Mac's package also needs Mac Installer Distribution). This is the first
   step nobody has run.
7. **Build and upload.** `./dev ios-store`, `./dev mac-store`, then both
   files into Transporter. Apple mails within the hour what it dislikes
   (a missing privacy reason, private API).
8. **Encryption**, asked at each build: [draft answers](#encryption).
9. **TestFlight, internal**: yourself first. Link it, on a phone and a
   Mac without our other build (a Mac may have both, but each is a linked
   device of its own).
10. **TestFlight, outside testers**: a group, a public link, the beta's
    description and review notes (`app-store-listing/review-notes.txt`).
11. **App Privacy**: [draft answers](#app-privacy).
12. **Age rating**: the questionnaire. Yes to messaging and to
    user-generated content; servers can mark channels 18+, and server
    discovery exists. Answer as it is, not lower.
13. **App information**: `app-store-listing/`; category Social Networking;
    content rights: it shows other people's content (messages, GIPHY's
    GIFs by the person's own key). The iPhone's pictures are there; the
    Mac's are still to be made.
14. **Price and availability**: free. France: see Encryption. Turn off
    "Make this app available" for iPhone apps on Macs with Apple silicon
    (there's a Mac app) and on Apple Vision Pro (nobody has tried it).
15. **Submit**, release by hand rather than by itself.
16. Each later release: `./dev ios-store` and `./dev mac-store` from the
    commit the other builds are made from.

### One app at Apple, or two

`app.sigcord` for both makes one app at Apple with one page, "universal
purchase". Two records can't be merged later, and once both platforms are
approved under one, neither can be taken out of it. The Mac app we hand
out keeps `org.signalguilds.desktop`; under that id a store build would
open the same settings and, to macOS, be the same app. We build for one
record; `SG_MAC_STORE_ID` takes another id.

What's permanent: the bundle ids and the SKU. What isn't: the name (while
it's free), the listing, prices, countries, and leaving the store.

## Encryption

The facts, for App Store Connect's questions. The answers are yours, and
Apple holds you to them.

* *Does it use encryption?* Yes, and not only Apple's: Signal's protocol
  (libsignal: X25519, Ed25519, ML-KEM, AES, HMAC-SHA-256, HKDF), TLS and
  calls (BoringSSL, SRTP), the files on the device (SQLCipher's AES-256,
  and ChaCha20-Poly1305 for backups).
* *Which kind?* "Standard encryption algorithms instead of, or in addition
  to, using or accessing the encryption within Apple's operating system."
  None is secret or unpublished.
* *Available in France?* For Yes, Apple wants a French encryption
  declaration uploaded, which you'd get from ANSSI first. For No, nothing:
  so leave France out at first, or apply early.

Apple's key to stop it asking each time, `ITSAppUsesNonExemptEncryption`,
may be NO for encryption that needs no documents from you. As we read it
that's so with France left out, but we haven't set it: it's a statement on
export rules in your name. On the US ones: encryption source code that's
public "is not subject to the EAR" (15 CFR 742.15(b)); whether the built
app, from that same source, also needs the yearly self-classification
report (due 1 February) is a question for somebody who knows them.

## App Privacy

Apple's "collect" means sent off the device and kept longer than the
request needs. End-to-end encrypted messages, media and locations reach
nobody who can read them but the people they're for. So, matching
`PrivacyInfo.xcprivacy`, [the policy](../privacy.md) and Play's
[Data safety form](google-play.md#data-safety-form):

| Data type | Linked to the person | Tracking | Purpose | Why |
|---|---|---|---|---|
| Coarse Location | No | No | App Functionality | The friend map's weather, turned on per friend: a point rounded to about 10 km, to Open-Meteo. The map's tiles, from OpenFreeMap, for the area looked at |
| Search History | Yes | No | App Functionality | GIF search, with the person's own GIPHY key, which GIPHY knows them by |
| Other Diagnostic Data | Yes | No | App Functionality | A debug log somebody sends us, from their own Signal account, confirmed each time |

Everything else: not collected. No tracking, so no tracking prompt.

## App Review notes

`app-store-listing/review-notes.txt`, for TestFlight's review and the
App Store's. They say what a reviewer would find out anyway: that it's
unofficial, without Signal's agreement, and how to use it without an
account.

Guideline 1.2 wants, for what other people post: a filter, a way to
report, blocking, and a contact. There's AutoMod, reports to a server's
moderators and to Signal, blocking, and the address in the listing.
Nobody but a server's own people can act on a report of a server: say so
if asked.

## Not tried

* Anything that needs the team: the certificates, the export, the upload,
  TestFlight, the Mac's sandbox under Apple's own signature. For the Mac,
  `mac-store.sh` puts the archive together itself, with an Info.plist that
  isn't Xcode's: if Apple's checks miss a key, add it there.
* A real account in either build. With encryption at rest switched on, a
  Mac app signed by a team keeps the account's key in the login keychain
  rather than wrapped by the Secure Enclave
  (docs/design/encryption-at-rest.md, The Mac and its signature).
