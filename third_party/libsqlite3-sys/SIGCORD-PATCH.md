# libsqlite3-sys (SQLCipher), vendored and patched for sigcord

This is `libsqlite3-sys/` of whisperfish's rusqlite at commit
`2a42b3354c9194700d08aa070f70a131a470e7dc`, from
https://github.com/whisperfish/rusqlite, MIT (see `LICENSE`), the one
presage's store needs. SQLCipher itself is Zetetic's, under the licence in
`sqlcipher/LICENSE`. `sigcord.patch` is the whole diff against the upstream
files.

`mobile/rust/Cargo.toml` and `apps/desktop/Cargo.toml` (the two workspaces
that build `guild-presage`) swap it in:

```toml
[patch.crates-io]
libsqlite3-sys = { path = "../../third_party/libsqlite3-sys" }
```

## The patch

**Nothing is cleaned up when the process ends.** Marked `sigcord:`, in
`sqlcipher/sqlite3.c`.

SQLCipher frees its private heap at exit (`atexit`, and a destructor of the
library's; `DllMain` in a Windows DLL). Every open encrypted database keeps
its keys there. sqlx closes a dropped connection on a thread of its own, so
quitting while one closed read freed memory: a crash in
`sqlite3FreeCodecArg`, while the main thread was in `exit`. Closing the pool
first isn't enough: a connection can be dropped anywhere, and `exit` can
come at any time. The system takes the memory back anyway, so the handlers
are gone. A database's own keys are still wiped when it's closed.

Where SQLCipher uses OpenSSL (Linux, Android, Windows; Apple's builds use
CommonCrypto), OpenSSL's cleanup at exit has the same trouble, so SQLCipher
starts it with `OPENSSL_INIT_NO_ATEXIT`.

A plain database has no keys on that heap, so it never crashed this way.

The test is `exiting_with_the_store_open_is_safe` in
`mobile/rust/guild-presage/tests/encrypted_store.rs`.

**Two of SQLite's own fixes**, in the same file and marked the same way.
SQLCipher 4.10.0 is built on SQLite 3.50.4; both are copied unchanged from
SQLite's `src/wal.c`, and nothing else is newer than 3.50.4.

- *The WAL-reset bug* (`walCheckpoint`; from the 3.50 branch, commit
  `e7987a7a2c42`, released in 3.50.7 and 3.51.3). Two connections that
  checkpoint and write at the same instant could leave part of a
  transaction out of the database for good. presage's store has three
  connections in WAL mode, so it was possible here, encrypted or not. It's
  rare enough that SQLite's authors needed special code to see it
  (https://sqlite.org/wal.html#walresetbug), so there's no test here.
- *CVE-2026-119375, RUSTSEC-2026-0459 and -0502* (`sqlite3WalReadFrame`;
  commit `e5bf119821f2`, released in 3.54.0). A database opened beside a
  `-wal` with another page size gave back stale memory as if it were rows.
  It takes someone who can write to the app's own folder, and sigcord opens
  no SQLite file but its own `store.db`: backups, Signal's too, hold none.
  An encrypted page read so fails its check before anyone sees it. So it
  couldn't be reached; it's five lines, and a scanner that goes by the
  version (3.50.4) will still name it.

Neither is in the plain `sqlite3/` copy, which no app contains.

## Left out

Only the upgrade scripts and the README (a link to rusqlite's). Plain
SQLite (`sqlite3/`) stays: sqlx's macros build it for the computer that
compiles.

## Updating

From SQLCipher 4.20.0 (SQLite 3.54.1) the two fixes above are in
upstream: drop them.

Copy the new commit's `libsqlite3-sys/` here (not from an edited
`~/.cargo` checkout), apply `patch -p2 < sigcord.patch` in this directory,
redo rejected hunks by hand, make the patch again with `diff -u`, change
the commit above, then `./dev test-all`.
