# Google Play store listing (drafts)

What to paste into Play Console › Grow users › Store presence › Main store
listing, and the pictures to upload. Nothing here is published anywhere.
How it fits together: [`../google-play.md`](../google-play.md).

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

**The pictures** are made, not drawn: `./dev listing graphics` (the icon
from `assets/brand/sigcord-icon.svg`, the feature graphic from
`sigcord-logo.svg` on the brand coral) and `./dev listing screenshots`
(Google Play's build on the demo, emulator 1, 1080×1920, a clean status
bar). The demo's people and servers are made up, so the screenshots show
no one's data. Run them again after a visible change.

**The privacy policy** is at <https://noblejury.com/sigcord/privacy/>,
beside the demo (`../google-play.md`, Checklist). Play wants it reachable
without signing in, not a PDF, and naming the app or developer as in the
listing.

Google's Data safety form and the policy must agree: if one changes, change
the other (`../google-play.md`, Data safety form).
