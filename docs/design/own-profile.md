## Our own profile (`my_profile.rs`, `Backend::set_profile`)

"My Profile" edits our Signal profile: first and last name, About and its
emoji, and the photo.

* **Signal's rules, in core** (`guild_core::my_profile::check`). A first
  name is required. Each name part is at most 26 characters (graphemes, as
  Signal's apps count them) and 128 bytes; About is at most 140 and 512; the
  emoji is one emoji of at most 32 bytes. No control characters: the name's
  parts are joined by a NUL on the wire. Backends check again
  (`check_update`), so a photo that didn't come from `prepare_photo` is
  refused.
* **The photo.** JPEG, PNG, WebP or GIF (first frame), at most 40 MB, decoded
  with size and memory limits. The EXIF rotation is applied, then the chosen
  square is cut out, scaled down (never up) to at most 640 px, put on white
  where it was transparent, and encoded again as JPEG. Only pixels are
  written, so EXIF (GPS, camera, dates), XMP, IPTC, ICC and comments are all
  gone; `jpeg_info` checks there's no APPn block but JFIF's and no comment.
  The apps choose the square on a preview (`open_photo`) and send its
  shares, which core clamps.
* **Writing it (presage, `guild-presage/src/profile.rs`).** `PUT /v1/profile`
  over identified HTTPS, each field encrypted with our profile key
  (`ProfileCipher`, Signal's padding). libsignal-service-rs's own writer
  isn't used: it panics on a new photo, needs an identified websocket (a
  second one would push out presage's receiving connection) and leaves out
  the payment address and phone-number sharing, which the server would then
  clear. So we read the profile first (`GET /v1/profile/{aci}/{version}`):
  a failed read writes nothing. The payment address and phone-number
  sharing go back as they were (still ciphertext under the same key), and
  no badge list is sent, so the server keeps ours. The key, and so the
  version and commitment, don't change. A new photo goes to the S3 form the
  PUT answers with, encrypted with the profile key (nonce, AES-256-GCM, no
  padding), and its `key` is the profile's new avatar path. presage's store
  gets the new profile and photo at once. If the PUT went through but the
  photo upload failed, the rest is saved: we say so, read the profile back
  and still tell our other devices.
* **Profiles v2.** libsignal 0.108 has a newer profile API, where a v1 write
  "will clear out the v2 profile" (`rust/net/chat/src/grpc/profiles.rs`,
  `set_profile`'s doc). v2 holds the same fields, so ours replaces it with
  the same kind of data. If the phone already writes v2 profiles, the v1
  read may not show its current photo or phone-number sharing. Untested.
* **Other devices.** After the write we send our own devices Signal's sync
  `FetchLatest { LOCAL_PROFILE }`, as Signal's apps do after a profile
  change, and they fetch the profile again. On the way in, presage acts
  only on `STORAGE_MANIFEST`; we catch `LOCAL_PROFILE` from our own account,
  mark presage's copy of our profile as fetched long ago (it's otherwise
  kept for a day) and emit `BackendEvent::ProfileChanged`. The client then
  fetches it, sets our name (`Engine::my_name`, saved, which beats the
  phone's contact card for us), and emits `Change::Profile` so the apps drop
  our photo. Others see a new profile as they always do; the mock tells them
  with a `Contact` event, which also drops the client's cached profile.
* **The storage service isn't written.** The phone's AccountRecord also
  holds our name and avatar path (`StorageService.proto`: `givenName`,
  `familyName`, `avatarUrlPath`). But libsignal-service-rs only reads storage,
  presage only reads it (and takes only settings from the AccountRecord),
  and prost drops fields it doesn't know, so a read-modify-write could erase
  newer AccountRecord fields. Storage needs no write to keep our change:
  the phone takes a remote AccountRecord only when another device changed
  it, and nothing does. What's left to chance: the phone picking up the new
  name from the FetchLatest (Signal Android refreshes its own profile on it,
  and then writes the AccountRecord itself), rather than uploading its old
  one first. That's from Signal's apps as we know them, not tested here.

### Our profile key (`guild-presage/src/own_key.rs`)

Everything in the profile is encrypted with one key, and the server keeps
what was written under each key, for whoever asks with it. So when the
person blocks somebody who has the key, the phone makes a new one, writes the
profile again under that, and names it in the account's record in Signal's
storage (`AccountRecord.profileKey`; Signal-Android's `RotateProfileKeyJob`).

Until 103 sigcord used the key it was given at linking for good. Every
message from it then told friends the old key again, and a name, About or
photo saved in it was written under the old key, where the blocked person's
app could still read it.

Now each reading of the storage takes the key from that record: at the first
connection after a start, so an account linked long ago needs no new change,
and whenever the phone says it changed something (`chats.rs`). It's saved
first and then used at once by every clone of the manager (presage's
`our_key.rs`): messages, stories, making and joining groups, our own profile.
A record with no key, or one that isn't 32 bytes, changes nothing. Before a
profile is written the storage is asked once more, and if it can't be read
nothing is written. Nothing else holds the key: not core, not the friend map,
not a backup.

- **Groups.** Our own entry in a group carries the key too. The phone changes
  it in each group; we never do, so we can't put the old one back. Only
  making a group, joining one by link and asking to join write our entry, each
  with the key of that moment.
- **What was written under the old key stays there.** The server has no way
  to take it back. And it isn't under the new key, so somebody who changed
  their name in sigcord after blocking finds the phone's older one again, and
  has to change it once more.

### Our username (`own_username.rs`)

sigcord could look other people up by username but never said what ours is.
My Profile now shows it, with its link and the QR code Signal's phones scan,
and the status menu copies it in one tap.

* **Where it comes from.** The account record on Signal's storage service
  (`AccountRecord.username` 33, `usernameLink` 35: 32 bytes of entropy and
  the server's 16-byte id for it). guild-presage's `chats.rs` reads that
  record already, so the username rides on `ChatOrganisation` and is saved
  with it. The link is `https://signal.me/#eu/` and the entropy then the id
  as base64url, what `username_link` takes back. presage's own `Settings`
  isn't the place: presage logs it whole when it applies the record.
* **When.** As the rest of it (see DESIGN.md, Signal's chat organisation):
  at each start, when the phone says storage changed, and half-hourly. The
  last reading's manifest version is only in memory, so the first read after
  an update takes every record: an account linked before this gets its
  username then, without linking again. Until it has, My Profile says "Not
  read from Signal yet", not that there's none.
* **Never in a log.** Whoever has the link can find us, so `OwnUsername` and
  its view say only whether there is one in their `Debug`. A copy goes
  plainly, not as a secret: it's made to be passed on.
* **Read only.** Making, changing or removing a username, or resetting the
  link, changes the real account, and the new one has to be written to the
  account record or the phone won't know it. That's Signal's app's to do.
