# libsignal-service, vendored and patched for sigcord

This is whisperfish's libsignal-service-rs at commit
`e4b545d588102fb21782c88cfef8e2e9f29d45d4` (the rev our presage names),
from https://github.com/whisperfish/libsignal-service-rs, AGPL-3.0-only
(see `LICENSE.md`), with a small patch so no message is lost to a session
set aside. `sigcord.patch` is the whole diff against the upstream files.
Left out: `examples/`, CI, `AGENTS.md`, `.gitignore`, `rust-toolchain` and
`rustfmt.toml`.

`mobile/rust/Cargo.toml` and `apps/desktop/Cargo.toml` (the two workspaces
that build `guild-presage`) swap it in:

```toml
[patch."https://github.com/whisperfish/libsignal-service-rs"]
libsignal-service = { path = "../../third_party/presage/libsignal-service" }
```

## The patch

Every change is marked `sigcord:`. Why, and what Signal's own apps do:
docs/design/broken-sessions.md, "Sessions set aside".

- `src/cipher.rs`: the padding of an unsealed message is stripped without
  asking the active session's version. libsignal opens only messages of
  versions that have padding, so nothing else changes.
- `src/session_store.rs`: `has_usable_session`, `get_usable_sub_devices` and
  `archive_session`, for the sender and for guild-presage.
- `src/sender.rs`: a new session goes into the record beside the archived
  ones, only devices with an active session are written to until the server
  names others, and the sessions of devices it calls stale or gone are
  archived, not deleted.
- `src/messagepipe.rs`: `AckHandle::none`, for what presage hands on again from
  its journal.
- `src/configuration.rs`: `grpc_url` is public, for a test to name a server
  of its own.
- `protobuf/SignalService.proto`: a shared contact's `aciBinary`, which
  Signal's own file has had since 2026 (docs/design/contact-cards.md). Drop
  it once upstream's has it.

- `src/provisioning/mod.rs`: `link_device`'s first half, a code and the wait
  for the phone, is `wait_for_scan`, so several codes can wait at once;
  `link_device` takes what it gives (`Scanned`) and returns the registration
  rather than sending both down a channel. See ../SIGCORD-PATCH.md, Linking.

- `src/sender.rs`: `upload_attachment`'s second half, the upload of what's
  encrypted, is `upload_encrypted`, and `src/push_service/cdn.rs`:
  `get_attachment_start` asks for a file's first bytes alone. Both for files
  Signal has deleted (docs/design/files-again.md).

The tests are guild-presage's (`sessions_tests.rs`, `contacts.rs`, and
`retry.rs`'s), as
this crate isn't a member of our workspaces.

## Updating

1. Let Cargo check the new rev out under
   `~/.cargo/git/checkouts/libsignal-service-rs-*/<rev>`, and copy its files
   (less those left out) with `git archive`. Don't edit that checkout.
2. `patch -p1 < sigcord.patch` in the new copy. Redo rejected hunks by hand,
   keeping the `sigcord:` markers.
3. Regenerate `sigcord.patch` against the pristine copy, leaving out this
   file and the patch, and strip the timestamps:

   ```
   diff -ruN a b > sigcord.patch    # a = pristine upstream, b = this directory
   ```

4. Update the commit at the top of this file, then `./dev test-all`.
