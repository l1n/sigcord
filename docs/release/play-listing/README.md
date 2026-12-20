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
| Privacy policy | [`docs/privacy.md`](../../privacy.md) | a public URL (below) |

Before pasting: replace `SOURCE_URL` and `PRIVACY_POLICY_URL` in the full
description. The policy fills in its source link itself; its contact
address and effective date are `contact_email` and `privacy_effective` in
`docs/_config.yml`.
Category: Communication. Tags: messaging, group chat. Contact email: a
dedicated address, not a personal one.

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

**The privacy policy needs a public URL**, reachable without signing in,
not a PDF, and it has to name the app or developer as in the listing.
Chosen: the GitHub Pages site in `docs/` (`docs/_config.yml`; the policy
at `<pages url>/privacy/`), ready but not turned on until the repository
is public. The other options were:

* The source repository's host, once it's public: the Markdown file viewed
  there (e.g. Codeberg or GitHub), or its Pages site
  (`<user>.codeberg.page/sigcord/privacy`, `<user>.github.io/...`).
  Simplest, and it versions the policy with the code.
* A page on a domain of the project's own, if it gets one (also the
  natural home for the Child Safety Standards page Play may ask for).
* A Google Sites page or a public Google Doc: quick, but outside the repo.

Google's Data safety form and the policy must agree: if one changes, change
the other (`../google-play.md`, Data safety form).
