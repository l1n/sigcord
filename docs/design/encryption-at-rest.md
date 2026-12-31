# Encryption at rest (`guild_core::at_rest`, `crates/guild-keystore`)

What sigcord keeps on a device is encrypted there, as Signal's own apps do
it. **It's built and switched off** (`at_rest::ENCRYPT_STORES`): turning it
on moves people's real messages under a key, and that's the user's to
decide. Off, no build moves a store, makes an encrypted one or makes a key;
one that is encrypted already still opens.

What it's for: a copy of the files without the device. A stolen disk with
no FileVault or BitLocker, a backup, a synced or shared home folder, a
repair shop. What it isn't: a program running as you. It can ask the key
store what we ask, or read our memory.

## What's written, and what needs it

| What | Where | Holds | Encrypted |
|---|---|---|---|
| presage's `store.db` (`presage.db` on phones) | beside the rest | our keys and sessions, messages, contacts, groups | SQLCipher |
| `messages.redb` | core's folder | every message; downloaded attachments, stickers, photos; unsent messages; our call links' admin passkeys | under redb, a block at a time |
| `guild-state.json.z`, `friend-map.json.z` | core's folder | servers, groups, settings; friends' places | whole file |
| `stickers`, `emoji`, `reports`, `apps`, `gif-search` (`.json`) | core's folder | habits, reports about people, a GIPHY key | whole file |
| `gifs/`, `sticker_drafts/` | core's folder | saved GIFs, drafts | whole files |
| `outbox/`, `outgoing/` | core's folder | files on their way out | whole files |
| `send-log.jsonl` | beside `store.db` | a day of what we sent, whole | a record at a time |
| `spam-tokens.json`, `sticker-packs.json` | beside `store.db` | who wrote to us; packs | whole file |
| the history transfer's archive | beside `store.db` | the phone's history | already, by Signal's format |
| `history-transfer` | beside `store.db`, for at most an hour or so | that archive's key | whole file; one from before the switch stays plain until its transfer ends |
| backups (`.sgbackup`) | where the person says | servers and messages | already, by their own key |
| `play/`, `view-once/` | core's folder | a video being played | **no**: players take a file. Emptied at each start; a view-once one as it closes |
| files opened, shared, pasted, recorded or picked | the system's temp or cache folder | what another app or a player needs as a file | **no**, as Signal's aren't once handed over |
| notification pictures (Mac, Windows) | the cache folder | senders' photos, an hour | **no**: the system reads them |
| iOS's share inbox | the app group | what's being shared in, until the app opens | **no**: the extension has no key |
| the friend map's widgets (iOS) | the app group | friends' names, faces, lines and small maps, only while a widget is there | **no**: the extension has no key. Gone when the map goes off or the account closes |
| the friend map's widgets (Android) | `map-widgets`, the app's no-backup folder | the same | whole file, always, by a Keystore key of its own |
| map tiles | the cache folder | maps (their names say where was looked at) | **no** |
| the debug log | the log folder | scrubbed of what was said and who | **no**: made to be shared |
| `device-id`, `updates.json`, `appearance.json`, `shake.json`, `privacy.json` ([App lock](app-lock.md), read before anything opens), Android's preferences, the update cache | | settings; when scheduled messages are due | **no** |

Android's widgets draw in our own process, so their copy can be encrypted
(`MapWidgets.kt`). Android hands files to other apps through
`AttachmentProvider` (`cacheDir/shared`, the "opened, shared" row).
guild-admind's stores on the server are plain and untouched: it passes no
vault.

## What Signal does

Read December 2026: Desktop `2ad75a9`, Android `c05596c`, iOS `8bbac78`.

| | Encrypts | The key | Where |
|---|---|---|---|
| Desktop | SQLCipher (`ts/sql/Server.node.ts`, `keyDatabase`); each attachment under its own key, kept in the database (`ts/AttachmentCrypto.node.ts`, `encryptAttachmentV2ToDisk`; played through `attachment://`, `app/attachment_channel.main.ts`, `handleAttachmentRequest`) | 32 random bytes, `generateSQLKey` | Electron's `safeStorage` wraps it into `config.json` (`app/main.main.ts`, `getSQLKey`): Keychain, DPAPI, the Secret Service or KWallet. With none it keeps the key **in plain** in the same file |
| Android | SQLCipher (`lib/storage/…/SqlCipherDatabaseHook.kt`), its logs too (`LogDatabase.kt`); attachments AES-CTR (`ModernEncryptingPartOutputStream.java`, `createFor`), drafts and shares too (`BlobProvider.java`) | 32 random bytes, `DatabaseSecretProvider.kt`, `createAndStoreDatabaseSecret` | wrapped by an Android Keystore key into its preferences (`KeyStoreHelper.java`, `seal`) |
| iOS | SQLCipher (`GRDBDatabaseStorageAdapter.swift`, `prepareDatabase`); attachments each under their own key | 48 random bytes, `GRDBKeyFetcher.generateAndStore` | the keychain, `AfterFirstUnlockThisDeviceOnly` (`SSKKeychainStorage.swift`, `setDataValue`) |

We differ in one thing on purpose: with no keyring on Linux, Signal Desktop
writes the key beside the database. We ask instead.

## Where the key is

One random 256-bit key per account's folder. HKDF makes a key of its own
from it for each file. SQLCipher gets a raw key, so it doesn't stretch it
as it would a password.

`KeyStore` stores and returns bytes or says why it can't; that's all a
platform does.

| | How |
|---|---|
| macOS, signed by a team | an item in the login keychain |
| macOS, signed ad hoc (today) | wrapped by the Secure Enclave, into `keys/` |
| iOS | a keychain item, this phone only, after its first unlock |
| Android | wrapped by a key in Android Keystore (`Keys.kt`), into `keys/` |
| Windows | wrapped by DPAPI, into `keys/` |
| Linux | the Secret Service's default keyring; in a sandbox, the portal's |

`at-rest.json` beside `store.db` names the key and has a check value, which
tells a wrong key from damage. Each file's header names the key too, should
the journal be lost.

## The Mac and its signature

An item in the login keychain belongs to the code that made it. Tried on
macOS 26.7 with two ad-hoc builds of a small program, one byte apart, and a
throwaway keychain:

| | The next build |
|---|---|
| an ordinary item | refused (−25293; with a screen, macOS asks for the login password) |
| an item open to any app | refused as well |
| an item naming both builds | refused as well |
| wrapped by the Secure Enclave, no keychain | reads it, no question |
| an item made and read by Apple's `/usr/bin/security` | reads it, no question |

The second and third fail because macOS adds a rule of its own to items in
`~/Library/Keychains`: the maker's *partition*, which for ad-hoc code is
`cdhash:` and its exact bytes. (In a keychain anywhere else that rule isn't
there and both work, so testing it there misleads.) For code signed by a
team the partition is `teamid:`, the same in every build. That is from
Apple's published securityd source; it couldn't be tried here without a
certificate.

So an ad-hoc build uses the Enclave, and one signed by a team the keychain
(`signed_by_a_team`). What each way asks for:

- **The Secure Enclave** (built): nothing. Any program of yours on this Mac
  could use the wrapped key, but an ad-hoc app without the hardened runtime
  can't keep other programs out of itself either. It needs a Mac with an
  Enclave (Apple silicon, or a T2). The files are no use on another Mac,
  nor probably after this one is erased: link again and restore a backup.
  The handle's attribute (`toid`) isn't in Apple's public headers.
- **A Developer ID signature** (chosen by itself once builds have one): a
  "Developer ID Application" certificate, which only the team's Account
  Holder can make, on the Mac that builds; and `bundle.sh` signing with it.
  Only our app reads the key without a question, and it moves with
  Migration Assistant.
- **A keychain access group** (the data protection keychain): the same
  certificate, and a provisioning profile in the app. Nothing over the last.
- **A helper that never changes**: no certificate, but it gives the key to
  whoever runs it, so it's the Enclave's protection without the hardware.
  Apple's `security` tool would do as one.

## When the key can't be had

Never plain by itself, and nothing is deleted. The words are core's
(`words.rs`).

| | What happens | The way on |
|---|---|---|
| Linux, no Secret Service, new account | asks before anything is kept | set one up and try again, or go on without encryption, by choice |
| the same, an account in plain files | stays as it is; Privacy & Safety says why | tried at each start |
| the same, encrypted already | doesn't open, says so | start the keyring, try again |
| a locked keychain or keyring | the system asks; closed, it doesn't open | try again |
| a phone before its first unlock | iOS: waits, and tries again by itself every 5 s. Android starts nothing of ours before then (no `directBootAware`) | unlock it |
| a phone's files on another device | the key isn't there | link again |
| a key deleted, or another in its place | the same | bring it back and try again, or link again |

Link again (`start_over`) sets the locked files aside in
`locked-<time>/`, with the journal that names their key, so they open if
the key turns up.

## Moving a store over

Every file says by its first bytes what it is, so none has to move with
another, and whatever a kill leaves, each is whole and the next start opens
what's there. `X.sigcord-sealing` is written, synced, reopened and compared
with `X`, for every file, before any goes further: a full disk changes
nothing. Then it's renamed `X.sigcord-checked`, `X` goes to
`before-encryption/`, and the new one takes its name. Only that name says a
file checked out (a copy in `before-encryption/` may be from an earlier
move); one still `-sealing` is only ever deleted. One start at a time, of
any process, by a lock file; SQLite's exclusive lock and redb's own make
sure nothing else has them open.

- **`store.db`**: SQLCipher's own `sqlcipher_export`, then every table's
  rows compared by a hash, `integrity_check`, and an open as the app opens
  it (`guild-presage/src/at_rest.rs`).
- **`messages.redb`**: its bytes, block by block, compared after. `pages.rs`
  says how a block torn by a power cut can't lose the store.

**When.** An update that fails its first minute puts the old build back,
which couldn't open encrypted files. So:

1. a build that can encrypt runs a minute: it notes itself, and makes the
   key;
2. a later start, another process, reads the key back. A key store that
   forgets is found out here, with nothing depending on it. In an update's
   first minute it also has to know that the build it would go back to can
   open them. Then it moves the files, before the account opens;
3. the plain copies go once two starts have each run a minute on the
   encrypted files, or one has run a day, and the key was read again.
   Anything moved later starts that count over.

A new account is encrypted from the first byte, with no steps.

**An older build by hand** after that finds `store.db` "not a database",
says so (on a Mac only in the terminal: it quits), and changes nothing.
Installing the newer one again carries on.

**The plain copy isn't a way back** for `store.db`. Signal's sessions move
on with each message, and one sent with an old session can be dropped by
the other side without a word. So `start_over` brings core's files back
from it and never presage's.

**Deleting it doesn't scrub it.** An SSD keeps the old blocks until it
reuses them, and nothing we write can reach them. File-system snapshots
(APFS, Btrfs) and backups (Time Machine) keep the plain files for as long
as they keep anything. Only the disk's own encryption (FileVault,
BitLocker, LUKS; phones have it) covers what was plain before.

## What it costs

Made-up stores, December 2026, an M3 with other builds running (load
150), so read them as "about". `cargo run --release -p guild-core --example
at_rest`, and `-p guild-presage`'s.

| messages.redb: 400,000 messages, 200 MB of pictures, 1.1 GB | plain | encrypted |
|---|---|---|
| open | 8–24 ms | 13–27 ms |
| a chat's newest 300 | 0.3 ms | 0.3–0.8 ms |
| a page back (50) | 0.04 ms | 0.05–0.13 ms |
| search every message | 240–270 ms | 330–350 ms |
| keep a sent message (waits for the disk) | 5–14 ms | 5–16 ms |
| a 1 MB picture | 0.4–0.8 ms | 1.3–1.8 ms |

| store.db: a million rows, 1.0 GB | plain | encrypted |
|---|---|---|
| open | 1–2 ms | 1–2 ms |
| a commit | 0.2–0.5 ms | 0.1–0.3 ms |
| a row read | 0.02–0.11 ms | 0.04 ms |

Moving them: 4 s for 1.1 GB of messages.redb (12 s for 2.3 GB), 23 s for 1
GB of store.db (8 to encrypt, 15 to compare). It needs as much free room
again, and 200 MB. The start waits for it, off the UI thread: anything over
half a second shows a window (on phones, the start screen) with how far it
is. Signal's servers hold what comes meanwhile. Files grow by under 1%.
Not measured on a phone's storage at this size.

## Backups, and Android's move

A backup holds redb's plain bytes under its own recovery key, whichever way
the store is kept, so old and new builds restore each other's. The copy
made on the way is encrypted like the store. Android's two packages have a
key each (Keystore keys are an app's own), and the move goes through a
backup.

The phones copy a picked backup in before it's restored. It may be any size:
the 100 MB limit is Signal's, for what's sent. The restore screen removes the
copy as it closes, restored or not, and when another is picked. One left by
an app that was ended goes at a later start (`client/picked.rs`). Android's
waits in `noBackupFilesDir`, not in the cache: a phone short of space empties
that, and the copy went seconds after it was picked. Copying and restoring go
in pieces, and with too little space each says so (a stopped restore in one
sentence of core's, `backup::not_restored`, on every app) and leaves nothing
half-made.

## The phones' own backups

On whether or not the stores are encrypted. Nothing of ours goes into
Google's or Apple's backups, nor to a new phone with Android's copy. Until
the stores are encrypted that copy is plain, and always it would be a
second copy of one linked device: both move the same Signal sessions on,
and messages stop opening. A new phone links again and restores a sigcord
backup.

- **Android** (`AndroidManifest.xml`): `allowBackup="false"`, and
  `res/xml/data_extraction_rules.xml` (12 and later) and
  `full_backup_content.xml` (before) leaving out every domain by name. The
  copy to a new phone doesn't ask `allowBackup`, so the rules are what stop
  it.
- **iOS** (`AppDelegate.swift`, `keepOutOfBackups`): our data folder and
  the app group's share inbox are marked `isExcludedFromBackup` at every
  start, before Dart, and the inbox by the extension too, which can run
  first. `Library/Preferences` can't be left out: it holds two settings (what
  the friend map wants of the location, and the itests' quiet), and until
  December 2026 the admin passkeys of call links we made, which move to
  core at the next start (docs/design/calls.md, Call links). A phone backup
  made before that still has them.

Tried in December 2026 with made-up files in each folder. Android 14's
emulator, `bmgr backupnow` with the local transport, as a cloud backup and
as a copy to a new phone: a build from before stored them all, databases
included; this one nothing, nor did one with `allowBackup` put back, so
the rules do it alone. iOS 26.3's simulator: both folders marked at the
first start, and again after they were deleted and remade.

A backup someone made with sigcord and only left in its folder stays off
those too: share it somewhere.

Signal does the same. Android (`c05596c`): its manifest names an agent of
its own with `fullBackupOnly="false"`, so no files go, only the tokens in
`SvrAuthTokens` (`absbackup/SignalBackupAgent.kt`, `performBackup`). iOS
(`8bbac78`): `OWSFileSystem.protectFileOrFolder` marks what it makes, the
database and its folder among them (`GRDBDatabaseStorageAdapter.swift`,
`databaseFileUrl`).

## Tested

- Core (`at_rest/tests.rs`, `tests/it/at_rest.rs`): a kill at each step, and
  each step failing, with and without hard links (Android refuses them),
  and with an earlier move's plain copies still there; a full disk; two starts at
  once; every kind of missing, wrong or refused key; a store's rows after
  the move, whatever was done to it before; power cuts that keep any of the
  sectors written since the last sync, at every write of a commit; a whole
  client whose words are searched for in the bytes of every file; backups
  plain to encrypted, to another key, and back.
- The real SQLCipher (`guild-presage/tests/encrypted_store.rs`): made-up
  tables of every type compared both ways, a write-ahead log left by a
  kill, a database open elsewhere, an older build's attempt.
- Key stores: a throwaway keychain and the Enclave on a Mac; a stand-in
  Secret Service on a private D-Bus, and once by hand GNOME Keyring 51 on
  one (`a_real_secret_service`); DPAPI under Wine.
- On devices, `--dart-define=SG_AT_REST_SELFTEST=true` moves a made-up
  account with the phone's own key store and says PASS: Android 14's
  emulator and iOS 26.3's simulator.

Untried: a real account; a real Windows; KWallet and KeePassXC; a phone
restarted and still locked; a restore to another phone; a build signed by a
team; a self-update across the move.
