# Importing Signal's own backup

A history transfer happens once, when linking, and can fail or be skipped;
the only remedy was to link again. Signal's apps can also save a backup to a
folder (Android from 8.5.0, iPhone from 8.30, Desktop), and that holds the
same archive a transfer sends. So it's read by the transfer's code
(transfer.rs) and added by the transfer's rules (engine/late_history.rs);
what's new is finding it, its key, and its files.

Checked against Signal's source (December 2026) and backups made by our own
tests, not yet a real one.

## The folder

```
SignalBackups/
  signal-backup-2026-12-24-23-59-58/   one snapshot; Signal keeps two
    metadata    a version, and the backup id, encrypted
    main        the messages: as a transfer's archive
    files       the names of its attachments (we don't need it)
  files/ab/ab…  attachments, shared by the snapshots
```

- The person may choose SignalBackups, also renamed, or the folder it's in.
- We take the newest snapshot that's whole and that the key fits. Unfinished
  ones differ by app: Android writes in a folder ending `-tmp`; Desktop
  and iPhone use the final name and write `metadata` after `main`. iPhone
  and Desktop copy attachments after that, so some may be missing: they're
  counted, not an error. Importing again later adds them.
- It comes from outside: names are checked before they're used, links aren't
  followed, sizes are bounded, and nothing in it is written.

## The key

The backup key is made from the account's entropy pool, which the phone
usually sent when linking, so mostly nothing is asked. It doesn't fit if the
person has made a new recovery key since: then we ask for the 64 characters
Signal shows (capitals, with `#` for the letter O and `=` for zero). A typed
key is used once and not kept.

The id in `metadata` is made from the pool and the account id. If it
decrypts to ours, the key fits. If a typed key gives another id and that id
opens `main`, the key is right and the backup is another account's.

An older snapshot isn't taken quietly when the stored key fits only that
one: it would leave out everything since the key changed.

## Undoing nothing

A backup may be imported months after linking, so what a transfer needed for
minutes is now kept for good: deletes, edits and unpins of messages we don't
have (at most 10,000 deletes, and 2,000 of the others). An edit in a chat
whose messages disappear is the exception, as nothing would erase its text.
And a 1:1 timer from a history or backup no longer brings back a chat that
was deleted here.

## Files

Messages first, then files, newest first. A file's name is
SHA-256(plaintext hash ‖ local key), and it's encrypted like an attachment
on Signal's servers; we check it's the one its message names.

They're kept in our own store, but not in the download cache: that forgets
what's least used, and nobody else has these. One goes with the last message
that has it. The person's own encrypted backups include them.

A transfer leaves `transfer-gone:` ids where the phone didn't send a file,
and two of those can be the same, so such an attachment takes the backup's id
for it.

500 MB stay free on the disk; short of that, the import stops and says so.

## Stopping

Stop, or closing the app, leaves what was added. There's no place to go on
from: importing again skips all that's here already, and after a restart the
card says it was cut short. The transfer's card shows it all, and offers a
backup when a transfer fails.

Android gives a folder as a document tree, not a path, so BackupFolder.kt
lists it and opens its files, with a grant to that folder alone, let go of at
the next start. iPhones read it in place.

Not read: Android's older single `.backup` file, Signal's cloud backups,
Desktop's database, and its plain-text export.
