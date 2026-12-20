## Recent emoji and quick reactions (`emoji_use.rs`, `client/emoji_use.rs`, guild-ffi `emoji_use.rs`, `app/emoji_use.rs`, `lib/emoji_use.dart`)

The pickers should open on what you use, and the row of reactions under a
long press (the hover bar on the desktop) should be the one you picked in
Signal. Before, the desktop's "Frequently Used" was a fixed eight, the
phones had no recents at all, and the quick reactions were three different
hard-coded lists (desktop picker, phones' row, calls).

* **What counts.** Each reaction we add to a message and each emoji in a
  text we send, a message's emoji once however many times it holds them
  (Discord counts uses). Signal counts picker picks and reactions too, but
  leaves its six quick reactions out of recents (Signal-Android's
  `ConversationFragment` quick bar, Signal-Desktop's `ReactionPicker`), as
  they're a tap away already, so a reaction that's one of ours doesn't
  count. Taking a reaction back isn't a use. Bots' and bridges' `send_text`
  doesn't count; the composer's `start_text` (threads and notification
  replies too) does.
* **Ranked by frecency**, Discord's (its `FrecencyUserSettings`): each emoji
  keeps its total uses and its last 10, each weighted by age (100 within 3
  days, 70 within 15, 50, 30, 10 within 80, then 1), and scores total ×
  average weight; ties go to the latest. Signal's are plain recency (50 on
  Android, 32 on the desktop, 3 rows on iOS), but our picker says Frequently
  Used, as Discord's: something used daily shouldn't drop off for one odd
  emoji. We keep 100 and show 27 everywhere (`PICKER_RECENT`: three rows of nine).
* **Skin tones.** One entry per emoji whatever its tone, showing the tone
  last used (Signal-Android and iOS remember a tone per emoji). Our pickers
  have no tone chooser yet, so a tone comes from an emoji typed with the
  keyboard's own picker.
* **Server emoji** count with their server and show in Frequently Used only
  there, and only while the server still has them: elsewhere they can't be
  used (Discord's picker drops the ones you can't use).
* **Local, per account.** `emoji.json` beside the data; never sent. Signal
  keeps its recents on each device too. Without a data folder (the demo,
  tests) it's in memory only.
* **Quick reactions** are the account's `AccountRecord.preferredReactionEmoji`
  from Signal's storage service, read with the chat organisation
  (guild-presage `chats.rs`, one reading for both), else Signal's defaults
  ❤️ 👍 👎 😂 😮 😢. All three apps use them: the desktop's hover bar and
  call bar, the phones' long-press row, double tap (the first) and call
  bar. A call's bar leaves out any that's a soundboard sound, which would
  play it for everyone.
* **Customize reactions** (Signal's screen of that name: a slot, then its
  emoji; Reset; Save) keeps six different emoji **on this device only**:
  libsignal-service reads Signal's storage but can't write it, and a botched
  write would damage the account record every device shares, so nothing
  here writes it (DESIGN.md, Signal's chat organisation). Ours stay until
  Signal's own list changes (picked again on the phone), then Signal's wins,
  as its storage sync takes a newer remote value.
* **One API for every picker**: `recent_emoji(limit, in_server)`,
  `quick_reactions()`, `call_reactions()`, and `note_reaction_used(emoji,
  in_server)` for a reaction sent where the core doesn't see it (a story's).
