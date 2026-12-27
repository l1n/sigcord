## Signal's chat organisation (`chats.rs`, `Backend::chat_organisation`)

Plain Signal chats (1:1 chats and groups outside servers) are listed under
Home as the phone organises them in Signal: chat folders, pinned chats,
archived chats, mutes and "mark as unread".

* **Read only.** presage (`guild-presage/src/chats.rs`) reads Signal's
  storage service: the manifest, then the account, contact, group, chat
  folder and [notification profile](notification-profiles.md) records,
  decrypted with the storage key from the master key. It never writes a
  record. Presage's own storage sync keeps only contacts,
  groups and settings, so this is a second read. Whatever can't be mapped to
  a chat here (legacy groups, contacts without an ACI) is skipped.
  The mock serves what a test sets; signal-cli returns nothing.
* **When.** After linking; when the phone says storage changed (a sync
  message, FetchLatest StorageManifest); at start; and otherwise every 30
  minutes (`ClientOptions::chats_every`). The phone sends that sync message
  to linked devices whenever it writes storage, so polling only catches a
  missed one: 30 minutes keeps a missed change from lasting long while
  costing two small requests (an auth token and a conditional manifest read,
  which is a 204 when nothing changed). Changes are read at most once per 5 s.
  A failed read is tried again after a minute, doubling up to 30.
* **Whole re-reads.** A new manifest version re-reads every wanted record,
  as presage does, since `read_items` doesn't say which key each record came
  from. An unchanged version reuses the last result.
* **Folders are a pure function** (`chats::in_folder`): included (chosen, or
  all 1:1 chats, or all groups), not left out, unread if unread-only, and
  unmuted unless muted are shown. Signal's ALL folder holds everything. Tabs
  keep Signal's positions; a folder deleted on the phone falls back to All.
  Archived chats are listed apart from every folder.
* **Signal's mutes apply to plain chats only.** Server channels keep our
  own notification settings. As in Signal, mentions get through a mute
  unless the chat's "notify for mentions" is off.
* **Pinned and accepted 1:1 chats** (`engine/linked.rs`). A pinned 1:1
  chat is listed even with no messages (a newly linked device has none), and
  a contact record with profile sharing on and not blocked marks that person
  accepted, so their chat is never a message request here (see DESIGN.md,
  What a linked device restores).
* **Marked unread.** We can't clear the mark in Signal, so reading the chat
  here hides it locally (`ChatsState::unmarked`) until Signal drops it.
* **Hide and mute plain Signal chats.** A local setting, saved with the
  engine and never synced. It reuses `is_muted`: hidden chats count towards
  no unread badge (so Home's count, and the Dock's, leave them out) and never
  notify, mentions included. `channels(HOME)` still lists them for lookups;
  `home()` leaves them out unless revealed, which is UI state only, and they
  stay muted while revealed. Calls aren't affected.
