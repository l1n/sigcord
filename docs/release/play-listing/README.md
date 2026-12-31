# Google Play store listing

The store page: its words and its pictures. `./dev play listing --dry-run`
says what differs from the page on Play and has Play check it; `./dev play
listing` publishes it, sending only what differs. In the Console it's Grow
users › Store presence › Main store listing. How it fits together:
[`../google-play.md`](../google-play.md).

| Field | File | Play's limit |
|---|---|---|
| App name | `title.txt` | 30 characters |
| Short description | `short-description.txt` | 80 |
| Full description | `full-description.txt` | 4000 |
| Release notes (per release) | `release-notes.txt` | 500 per language, in `<en-US>` tags |
| App icon | `icon-512.png` | 512×512 PNG, up to 1 MB |
| Feature graphic | `feature-graphic.png` | 1024×500 JPEG or 24-bit PNG, no alpha |
| Phone screenshots | `screenshots/*.png` | 2 to 8, PNG or JPEG, 9:16 or 16:9, sides 320 to 3840 px |
| Privacy policy | [`docs/privacy.md`](../../privacy.md) | <https://noblejury.com/sigcord/privacy/> |

The policy's contact address and effective date are `contact_email` and
`privacy_effective` in `docs/_config.yml`.
Category: Communication. Tags: messaging, group chat. Contact email:
apps@noblejury.com.

**The name.** "sigcord" alone, never "Signal" in the title, icon,
screenshots' captions or developer name. The descriptions say "works with
Signal groups" and end with the not-affiliated line; keep both. Play reads
a third-party brand in the title, or an implied endorsement, as
impersonation.

**The words** are for somebody who has never heard of sigcord. Play folds
the full description after its first lines, so the first two sentences say
what it is and who it's for. Nothing goes in that the released app doesn't
do, and no "best", "#1", prices or ratings (Play's metadata policy).

**The pictures** are made by `./dev listing`, with no phone or emulator: the
app itself (its Flutter code on core, built for this Mac) draws its screens
at the size they have in the picture (`mobile/app/listing/shots.dart`), and
`scripts/listing/` puts the captions and boards round them. Only the phone's
own top line isn't the app's. The same source makes the App Store's:
`./dev listing iphone`. Run it again after a visible change, and look at the
contact sheet in `build/listing/`; `--redraw` skips the app for a change to a
caption (`scripts/listing/words.py`).

What's in them is made up: a community garden with drawn people, drawn
photos and a drawn wallpaper, in a town that isn't on any map (`people.py`,
`scenes.py` and `town.py` in `scripts/listing/`). It's a world of its own
(`crates/guild-core/src/demo/garden.rs`, a cargo feature no released build
has), so the demo in the app stays as the tests know it. No real person,
place, brand or photo, and no one's data. The captions' typeface is
Bricolage Grotesque, the wordmark's (SIL Open Font License, the Latin
letters only: `assets/listing/`).

The first three carry the page, since most people see no more: a place with
channels, a lively chat, talking with faces.

**The privacy policy** is at <https://noblejury.com/sigcord/privacy/>,
beside the demo (`../google-play.md`, Checklist). Play wants it reachable
without signing in, not a PDF, and naming the app or developer as in the
listing.

Google's Data safety form and the policy must agree: if one changes, change
the other (`../google-play.md`, Data safety form).
