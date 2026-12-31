# App Store listing (drafts)

What to paste into App Store Connect, for the iPhone and the Mac app
alike. Nothing here is published anywhere. How it fits together, and what
to do first: [`../apple.md`](../apple.md).

| Field | File | Apple's limit |
|---|---|---|
| Name | `name.txt` | 30 characters |
| Subtitle | `subtitle.txt` | 30 characters |
| Promotional text | `promotional-text.txt` | 170 characters |
| Description | `description.txt` | 4000 characters, plain text |
| Keywords | `keywords.txt` | 100 bytes |
| What's New | `whats-new.txt` | 4000 characters |
| App Review › Notes | `review-notes.txt` | 4000 bytes |

`scripts/test_store_check.py` (`./dev test-all core`) checks the lengths, that the
name, subtitle and keywords don't say Signal (Apple allows no other app's
name in the keywords), and that the description ends as Play's does.

The rest: category Social Networking. Privacy policy
<https://noblejury.com/sigcord/privacy/>. Support URL
<https://github.com/l1n/sigcord/issues>. Copyright: yours to word.

It's Play's text (`../play-listing/`) but for "Before you start", which
says what an iPhone can't do, and what nobody on an App Store page needs:
other stores and systems aren't named (guideline 2.3.10).

**Screenshots are still to be made**, on the demo. Apple wants 1 to 10 for
each: iPhone at 1320 × 2868 (the 6.9-inch simulator; Apple scales it for
the smaller ones) and Mac at 2880 × 1800 (or 2560 × 1600, 1440 × 900,
1280 × 800).
