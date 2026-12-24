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

## Favourite GIFs (`Client::save_gif`)

Discord's starred GIFs, without a GIF provider: `save_gif` copies a
message's GIF (an `image/gif`, or an MP4 or WebP with Signal's GIF flag) into
`gifs/` in the data folder, named by a hash of its bytes so a GIF saved twice
is kept once, with `gifs/index.json` listing them newest first (up to 500,
25 MB each). `send_gif` sends one with the GIF flag set on the attachment
pointer. They aren't synced between devices. Which of a message's files
can be saved is core's too (`media::saveable_gif`, on the view as
`actions.save_gifs`): each such file, on both apps (DESIGN.md, The
message view).

GIF search (`gifsearch.rs`) uses GIPHY with the user's own API key, kept in
`gif-search.json` in the data folder; with none set it's off. Core builds
the trending and search URLs (rated PG-13), parses the answers, and fetches
only GIPHY's hosts, through `Backend::http_get`: presage does a plain
`reqwest` GET with no account credentials, following redirects only to GIPHY
over https, with a size cap. The mock serves canned answers (the demo's
owls). Requests go straight to GIPHY, not through Signal's content proxy,
so GIPHY sees the IP address and the search; the apps say so where the key
is entered. Fetched GIFs are kept in the blob cache.
