## Mapping

| Discord | Signal |
|---|---|
| Channel | One Signal group. Title `🦉 Server · #channel`, description carries the topic. |
| Server | A set of channel groups plus a hidden **control group** and a **manifest**. |
| Category, channel order, topic | In the manifest. |
| Role-gated channel | A group that only holds members with the role. Signal's group system enforces it cryptographically. |
| Announcement channel | Signal "only admins can send". |
| Roles, permissions, colours | In the manifest. Members with management permissions are made Signal admins of the groups they're in, so their clients can carry out changes. |
| Kick / ban | Removed from the manifest; reconciliation removes them from every group. |
| Custom emoji | A Signal sticker pack (immutable, encrypted on Signal's CDN, ≤200 stickers, ≤300 KB each). The manifest maps `:name:` → (pack, sticker id, fallback emoji). |
| Custom / multiple reactions | An overlay in the control group, plus one real Signal reaction (the fallback of your latest) for official clients. |
| Role tag on official clients | Signal member labels (emoji + ≤24 chars), set by each member's own client to their top role. |

## Backends (`backend.rs`)

* **presage** (`mobile/rust/guild-presage`): linked in-process, used on
  every platform. It's built on libsignal-service-rs, which has group create
  and modify (`groups_v2::manager`), so the backend can hold admin powers too.
* **signal-cli** (`crates/guild-signalcli`): a JSON-RPC child process.
  Mature group and sticker code; it's the fallback and what `guild-admind`
  uses. Tested against a protocol-compatible fake, and against real
  signal-cli 0.14.2 for `listAccounts` and `startLink`. Our own ACI comes
  from `listContacts` on our own number, which reads signal-cli's store.
  Not `getUserStatus`: that asks contact discovery, which names a number's
  ACI only to someone holding its access key, so for our own number it
  answers our PNI, and with that we found ourselves in no group.
* **mock** (`guild-core/src/mock.rs`): an in-memory Signal network. It models
  group admin rules, announcement groups, per-device delivery (including your
  own other devices), immutable sticker packs and invalid-reaction dropping.
  Tests and demo mode run on it.

## Limits

* A new linked device has no message history (Signal's rule); it gets the
  manifest through `sync_request`. Its own account's other devices answer
  too, so a new device of a server's only admin isn't left without one.
* Signal groups hold up to 1000 members, and each group change is one server
  call, so very large servers take a while to reconcile.
* Every Signal message is decrypted on its own. Measured with libsignal
  v0.108.2 (the version presage uses) on an Apple M3, in thread CPU time
  on a heavily loaded machine: 320–350 µs per 1 KB group message, about
  3,000 messages/s per core. That breaks down as 40% opening sealed sender
  (2 X25519), 37% checking the sender certificate (2 signatures) and 21%
  the sender-key decrypt (AES-CBC plus a signature). An idle performance
  core should do 2–3× better, and presage handles messages one at a time.
  So one device takes thousands of messages per second, not a million. Following every channel of a 100k-channel server
  at 10 messages/s each isn't possible on any device; following the
  channels you read is.
* Group membership (`GroupInfo`) is still held per group. A device in 100k
  groups of 1000 members (an admin daemon for a server that size) needs
  member sets shared between groups; that isn't done yet.
* Calls are shown but not placed or taken: that needs RingRTC (WebRTC),
  as do voice channels, screen share and call links.
* Unofficial clients have to keep up with Signal server changes: keep presage
  and signal-cli current.
