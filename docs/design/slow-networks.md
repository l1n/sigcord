# Slow networks

An airplane's messaging-only Wi-Fi lets Signal's messages through and blocks
or stalls everything else: Signal's file servers (its CDN), GIPHY, map tiles,
the weather. Phones on such plans saw sigcord freeze. What keeps it usable:

**Lanes for native calls** (guild-ffi `lanes.rs`, `lib/lanes.dart`,
`lib/native.dart`). Every call into the Rust library blocks its isolate, and
all of them ran on one worker, so a picture's download stalled on a blocked
file server held up opening a chat, paging and sending until it timed out.
The library names the calls that wait on the network: `files` (file servers,
GIPHY) and `net` (Signal's messages and services, and a few slow local
calls). Those go to three network workers: downloads to two of them, other
network calls to whichever is least busy, so a send never waits behind
stalled downloads while one worker is free. Every other call stays on the
shared worker, in order. The Rust side takes calls from many threads at once.
A test reads the library's handlers and fails if one that blocks on the
client has no lane, or isn't one of the reviewed local exceptions (queued
sends, local searches).

**Time limits** (guild-presage `cdn.rs`). libsignal-service gives up on a
connection after 10 s but then waits 65 s for each read, however long the
file. Each download and upload now has an overall limit: 15 s, plus its size
at 32 KB/s (30 s when the size isn't known, 30 minutes at most). Past it, it
fails as `BackendError::Unreachable`.

**Pausing downloads** (guild-core `cdn.rs`). After three network failures in
a row, downloads (attachments, stickers, packs, profile photos) fail at once
for 60 s rather than each waiting out a timeout; then the next one tries
again. A reconnect, or tapping a picture's Retry, tries at once. While
paused, a message with files fails at once and stays in the outbox, to retry
(see Sending files). Only network failures count: a file that's gone means
the servers answered. Each failed download logs one INFO line, without ids
or names, so a shared debug log shows them.

**Snapshots and history try again** (`client/fetch_later.rs`). A server's
snapshot or history sent as a file was downloaded once and dropped on
failure, so a server or its history sent during a flight stayed missing.
Now each is tried again, waiting from 10 s doubling to 10 minutes, and at
once on a reconnect or a retry, until it arrives, the file is gone, or (a
snapshot) a newer one has come (`Engine::snapshot_wanted`). The hash checks
are as before. Not kept across a restart.

**The app says so** (`lib/unreachable.dart`). A picture that fails with
"unreachable" shows "Can't load on this network", tap to retry, in its
place, not a spinner. Failed pictures and stickers stay failed until the
connection comes back or Retry is tapped, then load again; a redraw of the
chat doesn't ask again (it did, and flashed the spinner each time). Texts keep going throughout: they don't wait behind
files in the outbox (see Sending texts). The desktop runs every network
call on its tokio runtime, so it never had the single-worker stall; it
forgets failed pictures on a reconnect. It has no Retry, so it asks again
itself while one is on screen, after 10 s doubling to 10 minutes: one that
failed for another reason (a link card's, say) stayed blank until a
reconnect.

**Less to ask for.** Listing installed sticker packs read and parsed every
installed sticker's image (presage keeps them as JSON numbers in the pack's
row): seconds per call, on presage's one thread. The list now comes from the
pack ids, each title read once and kept beside the store
(`sticker-packs.json`, guild-presage `pack_list.rs`), and stickers from an
installed pack come from the store, not the file servers. A profile Signal
says isn't there isn't asked for again for 6 hours (`profile_misses.rs`).
The friend map's weather backs off, doubling to an hour, while it fails.
