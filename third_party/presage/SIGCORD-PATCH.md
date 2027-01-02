# presage, vendored and patched for sigcord

This is whisperfish's presage at commit
`9702e805fd5ffb75d054dd9e5d3da5103f4e1d88` (the rev `guild-presage` names),
from https://github.com/whisperfish/presage, AGPL-3.0-only (see
`LICENSE.md`), with one small patch so a stored group keeps Signal's
**announcement-only** flag ("only admins can send messages").
`sigcord.patch` is the whole diff against the upstream files.

`mobile/rust/Cargo.toml` and `apps/desktop/Cargo.toml` (the two workspaces
that build `guild-presage`) swap it in for the git dependency:

```toml
[patch."https://github.com/whisperfish/presage"]
presage = { path = "../../third_party/presage/presage" }
presage-store-sqlite = { path = "../../third_party/presage/presage-store-sqlite" }
```

## What's here

`libsignal-service/` is another project's, with its own
`SIGCORD-PATCH.md` and patch. The rest is only the two crates
guild-presage uses, in upstream's layout: `presage/`
and `presage-store-sqlite/` (with its `migrations/` and sqlx's offline
query data in `.sqlx/`), and upstream's `LICENSE.md`. Left out:
`presage-cli`, upstream's workspace `Cargo.toml` and `Cargo.lock` (ours pin
the dependencies), CI and docs. The repo's root `Cargo.toml` excludes
`third_party`, so Cargo doesn't take the root workspace for theirs.

## The patch

Every change is marked `sigcord:`.

**Why.** libsignal-service hands out the whole group, `announcements_only`
included, whenever presage fetches it (on every message that names a newer
revision, before the app sees the message). presage's own `Group` dropped
the flag in `From<libsignal_service::groups_v2::Group>`, and its store had
nowhere to keep it. So a sigcord on presage never knew a group was
announcement-only from what presage stored: it fetched the group a second
time in the background after each change and on every start, and until
that answer came (or if it failed), core took the group as open. Signal's
servers can't refuse a non-admin's message there (it's sealed sender; the
apps check), so it went out where official Signal would have stopped it.
See DESIGN.md, Announcement-only groups.

**What.**

- `presage/src/model/groups.rs`: `Group` gains
  `announcements_only: Option<bool>`, kept from the fetched group. `None`
  means the group was stored before this patch; guild-presage
  (`stored_group.rs`) fetches such a group once and saves it.
- `presage-store-sqlite/src/data.rs`: the flag is kept in the
  `access_control` column's JSON (`SqlAccessControl`, the access control
  flattened plus the flag), not in a new column. No migration, on purpose:
  sqlx refuses to open a database that has a migration it doesn't know, so
  a new column would lock out any build without this patch (an older app
  restored from its backup, or a presage update that dropped the patch).
  Without the patch, `AccessControl` ignores the extra field. A group with
  no access control (Signal's groups always have one) reads the flag back
  as unknown.
- Both files the same way for `terminated`: an admin ended the group
  (docs/design/ended-groups.md). libsignal-service reads it since the
  January 2027 update, and presage's `Group` drops it too.
- `presage-store-sqlite/Cargo.toml`: `serde` with `derive`, for that
  struct. `src/content.rs`: upstream's own test builds a `Group`, so it
  names the new fields.

**Linking, why.** Linking read the account's whole Storage Service before
it returned: 84 seconds on a tester's phone, with the link code still
showing, so they went back and linked again, and lost the message history
their phone was sending. guild-presage reads the Storage Service itself
once linked (`restore.rs`, which already did it a second time). And the
history's key comes with the registration and is kept nowhere (the field is
`#[serde(skip)]`, rightly), so guild-presage must see it before anything
that can be cut short.

- `presage/src/manager/linking.rs`: `link_secondary_device` takes
  `on_registered`, called with the registration data once Signal has the
  device and before anything is saved, and no longer reads the Storage
  Service. What it does from there is a function of its own,
  `finish_linking`, for tests to start from with a made-up registration
  (guild-presage's `offline.rs`).
- The same file, `wait_for_scan`: getting a code and waiting for the phone
  was the first half of `link_secondary_device`, and is a call of its own.
  Signal keeps a code for 90 seconds and an account's codes don't exclude
  each other, so guild-presage waits on several at once (docs/design/linking.md,
  A code lives 90 seconds). `link_secondary_device` then takes what the
  phone sent, and empties the store only at that point: before, each new
  code emptied it, scanned or not.

The tests are guild-presage's (`transfer/resume_tests.rs`, `stored_group.rs`, and
`announcement_only_reaches_the_client_through_presages_store` in
`admin.rs`), as these crates aren't members of our workspaces.

### Contacts saved in the background

**Why.** A message from someone new brings their profile key. presage
fetches their profile with it in the background and saves them as a
contact, but told nobody, so the app showed "User ab12cd" until something
else made it read the contacts again. A known contact's new profile key
replaced the whole contact, their phone number and our name for them
included, and a group message's disappearing timer became the 1:1 chat's.
See docs/design/names.md.

- `presage/src/manager/contact_seen.rs`: a file of ours, with upstream's
  `upsert_contact_from_profile` as `contact_seen`. It keeps what the
  contact had, keeps the fetched profile (`save_profile`), and tells
  `ContactSaved`. The fetch is passed in, so it's tested without Signal.
- `presage/src/manager/registered.rs`: `Registered` holds the
  `ContactSaved` (`Manager::contact_saved` gives it), `save_message` takes
  it, and calls `contact_seen` where it called upstream's function.
- `presage/src/manager/mod.rs`: the module.
- `presage/src/store/mod.rs`: `profile` and `save_profile` promise `Send`,
  as `save_contact` does, to be used from the spawned task.

A `Manager` loaded again has a new `ContactSaved`, so guild-presage says
whom to tell before each `receive_messages`. The tests are guild-presage's
(`names/tests.rs`).

### Link previews

**Why.** A link's card was all or nothing, and often nothing: see
docs/design/link-cards.md.

- `presage/src/model/previews.rs`: `fetch_page` gets the preview without its
  picture, whose address it leaves in `PreviewContent::image_url`, and makes
  do with the start of a page that's too big or too slow. `preview_from_html`
  (upstream's `fetch_preview_from_html`, now fetching nothing) also takes
  tags named by `name`, and Twitter's. A picture's type goes by its bytes.
  Upstream's tests there follow; ours don't run them, so guild-presage's
  `link_cards/tests.rs` covers the same ground.
- `presage/src/manager/registered.rs`: `send_message` and
  `send_message_to_group` no longer make a preview themselves
  (`fetch_link_previews` is gone): guild-presage's `link_cards.rs` does.

**An unreadable session.** `presage-store-sqlite/src/protocol.rs`:
`load_session` takes a record libsignal can't read for no session, with a
warning, as Signal's apps do. See docs/design/broken-sessions.md, "Sessions
set aside"; the test is guild-presage's (`sessions_tests.rs`).

**Writes that can be seen.** `presage-store-sqlite/src/lib.rs`: each
transaction that writes comes with a `write_transaction` span, open from
before it's asked for until it's over. presage writes inside its receive
stream; guild-presage must not leave that stream unpolled in the middle of
one, or whoever writes next waits for it until SQLite gives up
(`session_lock.rs`).

**The account's settings are the phone's.** `presage/src/manager/registered.rs`:
on each connection `receive_messages` sends what this device can do
(`declare_capabilities`, private replies among it), and no longer the
account's attributes, which switched off the person's registration lock. Keep that out when updating:
docs/design/account-settings.md; the test is guild-presage's
(`connect_tests.rs`). In the same file, what another of our devices asks for
(contacts, keys) is answered only by the primary device, as Signal's apps do.

**Our profile key follows the phone's.** `presage/src/manager/our_key.rs`, a
file of ours: the key in `RegistrationData` is shared by all clones of a
manager, and `Manager::follow_profile_key` saves a new one and goes over to
it. It's stored as before. guild-presage's `own_key.rs` calls it, and has the
tests. See docs/design/own-profile.md, Our profile key.

**Seeing that it opens.** `presage-store-sqlite/src/lib.rs`: `try_open`
opens a database as the app will and closes it, by one connection. The
pool's several, all coming back as it closes, could close at once and leave
SQLite's log beside the file, and an account's encrypted copy was then taken
to be still open. The test is guild-presage's (`at_rest.rs`).

**Holding messages back.** `presage/src/manager/registered.rs`: while
`Manager::hold_messages` is set, the receive stream goes on with its own
work and takes in no envelope. presage tells Signal it has a message before
it hands it on, so one taken in while the caller is busy could be lost.

**What the app hasn't saved yet.** presage saved a message's session, told
Signal we have it and handed it on, so an app that ended before it had saved
the message lost it. See docs/design/broken-sessions.md, "Until core has
saved it"; the tests are guild-presage's (`unsaved_tests.rs`).

- `presage/src/store/journal.rs`: the `Journal` trait, which `Store` now asks
  for, and `Journaled`, which `Received::Content` carries.
- `presage/src/manager/again.rs`: what's handed on again at the start.
- `presage/src/manager/registered.rs`: `receive_messages` opens each envelope
  in one transaction with its journal row, and gives what's left in the
  journal first. `use_websockets` lets a test name connections of its own.
- `presage-store-sqlite/src/journal.rs`: the table and that transaction. The
  protocol stores libsignal uses to decrypt (`src/protocol.rs`) go by
  `connection` and `begin_connection`, which are the envelope's while there
  is one. `src/content.rs`: `delete_message` also works within a
  transaction.

### A file that's encrypted already

- `presage/src/manager/registered.rs`: `upload_encrypted` hands it to
  libsignal-service's (its own SIGCORD-PATCH.md), for a file that Signal has
  deleted and must be the same again. Why: docs/design/files-again.md.

### Who answers with the block list

**Why.** Another device of the account can ask for the block list, and takes
what it gets for the whole of it. presage answered from any device, in the
fields Signal is about to drop, and with an empty list if it couldn't read
its own: see docs/design/block-lists.md.

- `presage/src/manager/block_list.rs`: a file of ours, with upstream's
  `blocked_sync_message`, which writes the new fields too. Its
  `block_list_answer` gives a list only from the primary device, and none
  that couldn't be read.
- `presage/src/manager/registered.rs` asks it; `presage/src/manager/mod.rs`:
  the module.

The tests are guild-presage's (`block_list/tests.rs`).

## Updating presage

1. Check whether upstream now keeps `announcements_only` itself. If it
   does (likely as a new column), use it and drop this patch; mind that
   groups stored by this patch then read as upstream's default until
   fetched again.
2. Bump the rev in `mobile/rust/guild-presage/Cargo.toml`, let Cargo
   check it out under `~/.cargo/git/checkouts/presage-*/<rev>`, and copy
   `presage/`, `presage-store-sqlite/` (with `.sqlx/`) and `LICENSE.md`
   from there with `git archive`. Don't edit that checkout.
3. Apply the patch: `patch -p1 < sigcord.patch` in the new copy. Redo any
   rejected hunks by hand, keeping the `sigcord:` markers.
4. Regenerate `sigcord.patch` against the pristine copy, leaving out this
   file, the patch itself and `libsignal-service/`, and strip the
   timestamps:

   ```
   diff -ruN a b > sigcord.patch    # a = pristine upstream, b = this directory
   ```

5. If the new presage names another libsignal-service rev, vendor that one
   too (`libsignal-service/SIGCORD-PATCH.md`): the `[patch]` keeps ours in
   use whatever rev presage asks for.
6. Update the commit at the top of this file, run `cargo update -p presage
   -p presage-store-sqlite` in `mobile/rust` and `apps/desktop`, then
   `./dev test-all`.
