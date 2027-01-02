# Encryption at rest (`guild_core::at_rest`, `crates/guild-keystore`)

What sigcord keeps on a device is encrypted there, as Signal's own apps do
it. **It's on** (`at_rest::ENCRYPT_STORES`), the user's decision of 27
December 2026: a new account is encrypted from its first byte, and one from
before is moved over at one of its next starts. Off, no build moves a
store, makes an encrypted one or makes a key; one that is encrypted already
still opens.

What it's for: a copy of the files without the device. A stolen disk with
no FileVault or BitLocker, a backup, a synced or shared home folder, a
repair shop. What it isn't: a program running as you. It can ask the key
store what we ask, or read our memory.

## What's written, and what needs it

| What | Where | Holds | Encrypted |
|---|---|---|---|
| presage's `store.db` (`presage.db` on phones) | beside the rest | our keys and sessions, messages, contacts, groups | SQLCipher |
| `messages.redb` | core's folder | every message; downloaded attachments, stickers, photos; chats' wallpapers; unsent messages; our call links' admin passkeys | under redb, a block at a time |
| `guild-state.json.z`, `friend-map.json.z` | core's folder | servers, groups, settings; friends' places | whole file |
| `stickers`, `emoji`, `picker`, `reports`, `apps`, `gif-search` (`.json`) | core's folder | habits, reports about people, a GIPHY key | whole file |
| `gifs/`, `sticker_drafts/` | core's folder | saved GIFs, drafts | whole files |
| `outbox/`, `outgoing/` | core's folder | files on their way out | whole files |
| `send-log.jsonl` | beside `store.db` | a day of what we sent, whole | a record at a time |
| `spam-tokens.json`, `sticker-packs.json` | beside `store.db` | who wrote to us; packs | whole file |
| `other-account-<time>/` | core's folder | all of the above of an account linked here before (`linking::set_aside`) | as each file is |
| the history transfer's archive | beside `store.db` | the phone's history | already, by Signal's format |
| `history-transfer` | beside `store.db`, for at most an hour or so | that archive's key | whole file; one from before the switch stays plain until its transfer ends |
| `restore-part-<id>/` | core's folder, until a restore is done | what a backup held | as each file is |
| backups (`.sgbackup`) | where the person says | servers and messages | already, by their own key |
| `move-in/` (Android) | our files, until it's restored | what the old app handed over ([updates](updates.md), The move) | already, as a backup; its key is only ever in memory |
| `play/`, `view-once/` | core's folder | a video being played | **no**: players take a file. Emptied at each start; a view-once one as it closes |
| files opened, shared, pasted, recorded or picked | the system's temp or cache folder | what another app or a player needs as a file | **no**, as Signal's aren't once handed over |
| notification pictures (Mac, Windows) | the cache folder | senders' photos, an hour | **no**: the system reads them |
| iOS's share inbox | the app group | what's being shared in, until the app opens | **no**: the extension has no key |
| the friend map's widgets (iOS) | the app group | friends' names, faces, lines and small maps, only while a widget is there | **no**: the extension has no key. Gone when the map goes off or the account closes |
| the friend map's widgets (Android) | `map-widgets`, the app's no-backup folder | the same | whole file, always, by a Keystore key of its own |
| map tiles | the cache folder | maps (their names say where was looked at) | **no** |
| the debug log | the log folder | scrubbed of what was said and who | **no**: made to be shared |
| `device-id`, `updates.json`, `appearance.json`, `zoom.json`, `panes.json`, `shake.json`, `privacy.json` ([App lock](app-lock.md), read before anything opens), Android's preferences, the update cache | | settings; when scheduled messages are due; which account moved | **no** |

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
| macOS, signed by a team | an item in the login keychain; one an ad hoc build left in `keys/` is found there and copied |
| macOS, signed ad hoc (today) | wrapped by the Secure Enclave, into `keys/` |
| iOS | a keychain item, this phone only, after its first unlock |
| Android | wrapped by a key in Android Keystore (`Keys.kt`), into `keys/`. A Keystore key for each of ours, so that making one can't replace the one another needs |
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
  The accounts encrypted before that day have their key in `keys/`, wrapped
  by the Enclave, which asks who runs it nothing: the team's build finds it
  there, copies it into the keychain and leaves it, so the ad hoc build
  could still come back (`guild_keystore::Since`).
  The App Store's build is another app, never given the direct one's files
  ([mac-store](mac-store.md), Moving an existing install), so nothing has to
  open there but what it made itself.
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
| the same, an account in plain files | stays as it is; Privacy & Safety says why | tried again each time it has run a minute |
| the same, gone on without by choice | plain, and Privacy & Safety says so | the same: with a keyring set up later, it's moved over |
| the same, encrypted already | doesn't open, says so | start the keyring, try again |
| a locked keychain or keyring | the system asks; closed, it doesn't open | try again |
| a phone before its first unlock | iOS: waits, and tries again by itself every 5 s. Android starts nothing of ours before then (no `directBootAware`) | unlock it |
| a phone's files on another device | the key isn't there | link again |
| a key deleted, or another in its place | the same | bring it back and try again, or link again |
| a key store that fails now and then (Android's is known for it) | asked again twice, within a second | |
| one that refuses or fails three starts or tries in a row | says so, and offers to link again too | try again, or link again |

Link again (`start_over`) sets the locked files aside in
`locked-<time>/`, with the journal that names their key, so they open if
the key turns up.

### Outside the app

Notifications, their buttons and the home screen's widgets are there while
the account isn't (`lib/shut.dart`, both phones).

* **A button pressed then** waits for the account to open, and the phone
  keeps us running for it (Android two minutes, iOS half of one). If it
  can't open, or hasn't just before that ends (a big account being
  encrypted), a reply isn't dropped unsaid: a notification says it wasn't
  sent and has what was typed, as no chat could keep it. With App lock on
  it says only that. Android shows a reply in its chat's notification at
  once, as if it had gone, and goes on after we've cancelled that one, so
  another first takes its place. A widget's Buzz says so in its line. Mark
  As Read says nothing: the chat is unread still.
* **Nothing comes in** meanwhile, and with Stay connected on Android goes on
  saying "Connected for messages and calls". So a notification says it can't
  open them, unless sigcord is in front and does; once, though every start
  finds it again, until one opens the account.
* **Widgets** have a copy of their own, under a key of its own (Android's
  `MapWidgets.kt`), and go on showing it, with its age.
* **After Link again** nothing may show whom the old account knew: the
  widgets' copy, our notifications, and the chats the launcher and the share
  sheet offer all go. So they do at any start with no account here.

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
  it (`guild-presage/src/at_rest.rs`). An app that ended with it open, as
  the desktop's always does, leaves a `-shm` beside it, and SQLite, alone
  with a database, neither uses that nor deletes it; so we do, once closed.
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

**A move that never finishes** (it fails, or the system ends the app each
time) mustn't keep the account from opening. The journal counts each one
before it begins; after three the account opens as it is, and it's tried
once a day until one finishes. A disk without the room isn't counted: that
is seen before anything is written.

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

## Trying it by hand

guild-presage's `a_made_up_account` (`src/made_up.rs`) makes the folder of a
linked account that never was, in plain files as the apps kept them, of any
size. Its keys are made up, so nothing may open it with a network: they
mustn't be tried on Signal's servers.

- **Android**: `scripts/at_rest_itest.py`, on an emulator with its network
  cut off: an update across the move, kills, a key that's gone, a full
  disk, a start with no window, a restart with a PIN, two gigabytes.
- **The desktop**: `at_rest/by_hand.rs` in `sandbox-exec`: one start as far
  as the account being open, with no window, as often as wanted.

## If it goes wrong for people

The next release can stop it: set `ENCRYPT_STORES` back to false (the commit
that turned it on does nothing else, so `git revert` it). Then

- an account not moved yet stays in plain files, whether or not its key was
  made;
- one that's moved, or was stopped half way, opens as before, goes on being
  written encrypted, and its plain copy goes once it has proved itself;
- a new account is plain, as before the switch.

Turned on once more, the rest are moved at their next starts.
(`switched_off_again_moves_no_one_and_leaves_the_moved`.) What no release can
do is turn an encrypted account back into a plain one, or go back to a build
from before `at_rest`: that one can't read them.

Updates reach a device through its own account ([updates](updates.md)), so
one whose account doesn't open gets no next release by itself: its person
has to install that by hand. That's why no failure of the move keeps an
account shut, and only a key that can't be had does.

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
An account of 3.1 GB (2.1 of them messages.redb) took 19 s on the Mac, the
whole start, and 62 s on an Android emulator. The app can't be used
meanwhile. The move itself holds about 100 MB in memory. (Using that
messages.redb took 1.2 GB on the Mac, plain or encrypted, all of it redb's
own cache: now 32 MB, see [picture-memory](picture-memory.md), Core's own.)
Not measured on a phone.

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

## A full disk

The screen "Storage full" says so at a start, before anything's opened: a
file of 32 KB is tried beside the database first (`moving::room`). SQLite
keeps its locks in a file it makes as it opens, and with no room for that it
says only "disk I/O error" or "unable to open database file", on a Mac's
APFS too, while a store that's open says "database or disk is full". Later
on, whatever the system or SQLite said, `at_rest::is_full` knows it: a send
or a setting that couldn't be kept says the screen's words
(`BackendError::Full`, `words::full`), never the system's.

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
  tables of every type compared both ways, all that a kill leaves beside it
  (log and index), a database open elsewhere, an older build's attempt.
- The desktop's real start over made-up accounts (`by_hand.rs`), its network
  cut off: before, during and after the move; ended in its first minute;
  the next build, signed anew; the key gone, damaged and back; a full disk,
  before it and half way. 3.1 GB, killed at 24 random moments, opened
  whole each time: 18 fell in the copying, one among the renames, five when
  it was over. (Core's tests stop it at every rename.)
- Every suite with all vaults encrypted (`Vault::plain` made to give one
  with a key, on a branch never merged): what failed read files' raw bytes,
  but for one real fault, an upload's size taken from our encrypted copy.
- Key stores: a throwaway keychain and the Enclave on a Mac; a stand-in
  Secret Service on a private D-Bus, and once by hand GNOME Keyring 51 on
  one (`a_real_secret_service`); DPAPI under Wine.
- Android 14's emulator, as `scripts/at_rest_itest.py` goes through it,
  over the APKs of releases 97 and 98: the new build ended in its first
  minute, the old one back, the move, the next update; the key gone, spoilt
  and given up on; started by Android with no window; restarted with a PIN;
  a full disk, before and half way; 3.1 GB, killed at random
  in three moves running, then left plain, and moved a day later.
- The same emulator, by hand, over a made-up account of the demo's servers
  and chats that the app had encrypted itself, no network, sigcord ended
  first: App lock at a start; the widgets; a text and a picture shared to
  it; messages scheduled, Stay connected on and off, and over a restart; a
  notification's Mark As Read and Reply, from the lock screen too; most of
  them with the key gone as well. Backups from 98 into 99 and back, and the
  move to `com.noblejury.sigcord` with either side encrypted and the other
  not. (The demo has no files, so `./dev itest` says nothing of these.)
- iOS 26.3's simulator, by `--dart-define=SG_AT_REST_SELFTEST=true`: a
  made-up account moved with its own keychain. By hand, a build that can
  reach nothing: App lock, a picture shared from Photos, the widgets with
  sigcord ended and with the key gone, Link again.

Untried: a real account; a real phone, with its own idea of how much memory
and time an app may take; an iPhone restarted and still locked (a simulator
has no such state); a real Windows; KWallet and KeePassXC; a restore to
another phone; a build signed by a team.
