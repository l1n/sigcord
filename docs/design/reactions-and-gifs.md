## Reactions (`reactions.rs`)

Per message, two layers are kept:

* the real Signal reaction per person (official clients' view, one each)
* our overlay set per person

A person with overlay events is shown by their overlay. Their Signal reaction
is the fallback of their most recent overlay reaction, and is updated on
every add or remove. A Signal reaction that doesn't match that projection
(they reacted from their phone later) is shown as well. Signal-Android drops
reactions that aren't single real emoji (`DataMessageProcessor.kt`), so the
engine applies the same rule to everything it sends and receives.

## Who reacted (`views/people.rs`, `app/people.rs`, `lib/people_sheet.dart`)

A list of people is a list of people, not of names. The phone's list of who
reacted got display names alone, so it drew each by their name: never a
photo, the wrong colour, two people called Sam as one person twice, and
nothing to tap. The same went for who had played a voice message, and
several lists that did have ids drew an initial of their own instead of
the photo.

* **Core gives each as a `PersonRef`** (`aci`, `name`, "You" for us): on a
  reaction (`people`, `burst_people`), a poll's option and a viewed mark.
  The names stay beside them for tooltips. The apps draw every person with
  the one avatar that knows photos (`PersonAvatar`, `GuildApp::face`).
* **Core makes the lists** (`people_list`): for reactions "All", then each
  emoji in the message's order, super reactions first in each. "All" has
  each person once, with every emoji they gave at the row's end, and its
  number still counts reactions; taking ours back is on the emoji's own
  tab, where it's clear which goes. One emoji has no "All". A poll has a list for each answer (Signal's View Votes),
  a viewed mark one.
* **One view of them.** On phones a hold on a reaction opens the sheet on
  that one, with the emoji along the top to switch; it's as tall as its
  longest list, so switching doesn't move it. On the desktop it's a
  right-click on the reaction, or View Reactions in the message's menu. A
  poll's count and a viewed mark open theirs. A row opens the person's
  card, and ours has Remove. It follows the message while it's open.

## Favourite GIFs (`Client::save_gif`)

Discord's starred GIFs, without a GIF provider: `save_gif` copies a
message's GIF (an `image/gif`, or an MP4 or WebP with Signal's GIF flag) into
`gifs/` in the data folder, named by a hash of its bytes so a GIF saved twice
is kept once, with `gifs/index.json` listing them newest first (up to 500,
25 MB each). `send_gif` sends one with the GIF flag set on the attachment
pointer, in reply if the composer says so ([Stickers](stickers.md));
`/giphy` typed in reply keeps it for the GIF picked. They aren't synced
between devices. Which of a message's files can be saved is core's too
(`media::saveable_gif`, on the view as `actions.save_gifs`): each such
file, on both apps (DESIGN.md, The message view).

GIF search (`gifsearch.rs`) uses GIPHY with the user's own API key, kept in
`gif-search.json` in the data folder; with none set it's off. Core builds
the trending and search URLs (rated PG-13), parses the answers, and fetches
only GIPHY's hosts, through `Backend::http_get`: presage does a plain
`reqwest` GET with no account credentials, following redirects only to GIPHY
over https, with a size cap. The mock serves canned answers (the demo's
owls). Requests go straight to GIPHY, not through Signal's content proxy,
so GIPHY sees the IP address and the search; the apps say so where the key
is entered. Fetched GIFs are kept in the blob cache.
