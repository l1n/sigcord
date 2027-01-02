# libsignal-service, vendored and patched for sigcord

This is whisperfish's libsignal-service-rs at commit
`e4b545d588102fb21782c88cfef8e2e9f29d45d4` (the rev our presage names),
from https://github.com/whisperfish/libsignal-service-rs, AGPL-3.0-only
(see `LICENSE.md`), with a small patch so no message is lost to a session
set aside. `sigcord.patch` is the whole diff against the upstream files but
for one new file it leaves out, the certificate below.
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
- `src/configuration.rs` and `certs/signal-root-ca-2026-12-04.pem`: Signal's
  ML-DSA-87 root, from libsignal (`rust/net/res/signal-mldsa-87.cer`, the
  same at v0.109.2 and v0.110.0). We offer ML-DSA, so Signal may answer with
  a chain from it (docs/design/calls.md, Signal's roots). Upstream hasn't it
  at e9c7fdb6; drop ours once it does, whatever it calls the file. The
  certificate isn't in `sigcord.patch`: `./dev ci push` takes its base64 for
  a secret, and it's allowed by the file's own hash. Copy it over as it is;
  its SHA-256 is in `crates/guild-calls/certs/README.md`.
- `src/websocket/account.rs` and `src/account_manager.rs`:
  `set_account_attributes` is gone. Its request sets the registration lock,
  who finds the person by number and the access key of the whole account, and
  the server takes them from a linked device too
  (docs/design/account-settings.md). Keep it out when updating.
- `src/push_service/mod.rs`: `new`'s HTTP client is made in `http_client`,
  public, for a test to have it trust a root of its own.
- `protobuf/SignalService.proto`: a shared contact's `aciBinary`, which
  Signal's own file has had since 2026 (docs/design/contact-cards.md). Drop
  it once upstream's has it.
- `protobuf/SignalService.proto`: a block list's new fields, `blockedE164s`,
  `blockedAcis` and `blockedGroups`, as in Signal's own file. Upstream has
  them from e9c7fdb6: drop ours then.
- `src/block_list.rs` (ours), called in `src/cipher.rs` and named in
  `src/lib.rs`: a block list that names nobody and has something in it we
  don't know is left out, as it isn't an empty one
  (docs/design/block-lists.md). Upstream's new fields don't replace this.

- `src/provisioning/mod.rs`: `link_device`'s first half, a code and the wait
  for the phone, is `wait_for_scan`, so several codes can wait at once;
  `link_device` takes what it gives (`Scanned`) and returns the registration
  rather than sending both down a channel. See ../SIGCORD-PATCH.md, Linking.

- `src/sender.rs`: `upload_attachment`'s second half, the upload of what's
  encrypted, is `upload_encrypted`, and `src/push_service/cdn.rs`:
  `get_attachment_start` asks for a file's first bytes alone. Both for files
  Signal has deleted (docs/design/files-again.md).

The tests are guild-presage's (`sessions_tests.rs`, `contacts.rs`,
`tests/signal_roots.rs`, and `retry.rs`'s), as
this crate isn't a member of our workspaces.

## Updating

1. Let Cargo check the new rev out under
   `~/.cargo/git/checkouts/libsignal-service-rs-*/<rev>`, and copy its files
   (less those left out) with `git archive`. Don't edit that checkout.
2. `patch -p1 < sigcord.patch` in the new copy, and our certificate beside
   the others in `certs/`. Redo rejected hunks by hand, keeping the
   `sigcord:` markers.
3. Regenerate `sigcord.patch` against the pristine copy, leaving out this
   file, the patch and the certificate, without timestamps:

   ```
   # a = pristine upstream, b = a copy of this directory
   LC_ALL=C diff -ruN -x SIGCORD-PATCH.md -x sigcord.patch -x signal-root-ca-2026-12-04.pem a b |
     sed -E -e '/^diff /s/ -x [^ ]+//g' -e $'s/^(---|\\+\\+\\+) ([^\\t]*)\\t.*/\\1 \\2/' > sigcord.patch
   ```

4. Update the commit at the top of this file, then `./dev test-all`.
