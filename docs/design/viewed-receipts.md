## Viewed receipts (`engine/viewed.rs`, `client/viewed.rs`, guild-presage `viewed.rs`, guild-ffi `viewed.rs`, `lib/viewed.dart`, `app/viewed.rs`)

Signal's apps tell a sender when their view-once media is opened or their
voice message played (`ReceiptMessage.Type.VIEWED`), and tell their own
other devices (`SyncMessage.viewed`). We do the same, read from
Signal-Android, Signal-Desktop and Signal-iOS.

* **What views.** Opening view-once media (`Client::open_view_once`, as
  Android's `ViewOnceMessageRepository` and iOS's `ViewOnceMessages` do),
  and starting to play a voice message or other audio (the apps call
  `Client::viewed` as playback starts, as Android's
  `VoiceNotePlaybackService`, Desktop's `VoiceNotesPlaybackProvider` and
  iOS's `CVAudioPlayback` do). Nothing else: none of Signal's apps sends one
  for a video, a GIF or a photo, so the core ignores those, and texts, and
  ours. Stories send them too, under their own setting (see DESIGN.md,
  Stories).
* **Once.** Someone else's message keeps `viewed_by` = us once viewed, here
  or on another of our devices, so a second play tells no one (Android
  filters on its `viewed` column, iOS on `wasViewed`).
* **Who hears.** Our other devices always (the sync isn't gated by any
  setting). The author only if the account sends read receipts (the
  phone's setting, as linked; presage's `Settings::read_receipts`), and
  never in a message request: dropped, as our read receipts are and as
  Desktop drops them (Android and iOS send them on accepting). The receipt
  goes to the author alone, 1:1, never to the group. One receipt per author
  per call, at most 500 times in one (Android's chunk); the apps play one
  message at a time, as Android and Desktop send one job per play.
* **Theirs, viewed elsewhere.** A viewed sync from our phone marks it
  viewed here and sends nothing (Android's `handleSynchronizeViewedMessage`,
  iOS's `.onLinkedDevice`). One that comes before its message is held in
  memory and applied when it comes.
* **Ours, viewed.** A VIEWED receipt names our messages by time alone; it
  counts only from someone in that chat (the 1:1 peer, or a member of the
  group, as Android insists), only on view-once media and audio, and only
  goes up. With our read receipts off, the backend drops receipts, as all
  three apps ignore them then. Early ones wait like early syncs.
* **How it shows.** Signal draws viewed like read in the bubble's ticks
  (which we don't have), a played dot on voice messages, "Viewed" on our
  view-once media (Android), and a "Viewed by" list in message details. We
  have no ticks or details screen, so ours get a small line under them:
  "Viewed" or "Played" in a 1:1 chat; "Played by Ada", "Viewed by Ada and
  Bo", "Viewed by Ada and 3 others" in a group, with everyone in the
  desktop's tooltip or the phones' sheet on a tap.
* **Not done.** Read and delivery receipts still aren't shown, and an
  unplayed dot on others' voice messages isn't drawn.
