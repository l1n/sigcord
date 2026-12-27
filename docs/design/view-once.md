## View-once media (`engine/view_once.rs`, `client/view_once.rs`, guild-presage `view_once.rs`, `lib/view_once.dart`, `app/view_once.rs`)

A photo or video sent "view once" opens once, as in Signal. Before, the
engine dropped its attachments as it arrived, so no app could ever open one:
the bubble said to open it on the phone.

* **Only the pointer is kept until it's opened.** Someone else's
  view-once photo or video keeps its attachment's pointer (where it is on
  Signal's file servers, and its key) in `StoredMessage.once`, not in
  `attachments`, so nothing that shows, caches, indexes, galleries or
  forwards attachments ever sees it. Nothing is downloaded until it's
  opened. Its caption, quote, sticker, previews and edits are dropped, as
  Signal-Desktop's `isValidTapToView` refuses them. Ours keep nothing: the
  bubble says "Photo" or "Video" and never opens (Signal says "Media";
  we name what it was).
* **Opening is viewing.** `Client::open_view_once` downloads it past the
  attachment cache, then marks it viewed and drops the pointer, and sends
  Signal's `SyncMessage.viewOnceOpen` to our other devices, all at once,
  as Signal's three apps do when the viewer opens (Android's
  `ConversationRepository.getTemporaryViewOnceUri`, Desktop's
  `showLightboxForViewOnceMedia`, iOS's `AttachmentViewOnceManagerImpl`),
  not when it closes. A download that fails leaves it unopened, to try
  again (the files-blocked state says "Can't load it on this network"). A
  second open, or two at once, is refused.
* **Held only while it shows.** A photo goes to the app in memory and is
  shown from there. A video is written for the player to
  `<data folder>/view-once/` (0700, the file 0600), deleted when the view
  closes, and the folder is emptied at every start. Never the system temp
  folder, and nothing about it is logged.
* **Locked viewers.** The image viewer opens it with no Save, Share, Copy,
  Go to message or Open link. Phones: on Android the window is
  `FLAG_SECURE` while it shows (no screenshots, recordings or Recents
  thumbnail); iOS can't stop a screenshot, so the picture is covered while
  the screen is recorded or mirrored (`UIScreen.isCaptured`). Leaving the
  app ends the view. A video plays once in a native player of our own
  (`ViewOnce.kt`, `ViewOnce.swift`) with only ✕. Signal's apps do neither
  of these; we do because a copy is what view-once is meant to prevent.
  The desktop hides its windows from screenshots and screen sharing
  (`NSWindow.sharingType = none`; Windows' `SetWindowDisplayAffinity`) while
  one shows. The setting that hides sigcord uses the same means, and neither
  ends the other's ([App lock](app-lock.md#hiding-sigcord)). It plays a view-once
  video once in its own player (AVFoundation, see DESIGN.md, Videos and
  GIFs) in the locked viewer, from that private file: no controls, no
  Save, Copy or system player, and its end, ✕, Esc or the app going to
  the background ends the view; the file is then deleted and its first
  frame let go.
* **Our other devices.** A `viewOnceOpen` sync names the message by its
  author and sent time; it marks it viewed and drops the pointer. One that
  comes before its message is held (in memory, as Signal's early-message
  cache is) and applied when it comes.
* **30 days unopened.** Unopened media goes 30 days after it arrived
  (Signal-Android's `ViewOnceUtil.MAX_LIFESPAN`, from the date received;
  Desktop's is at least 30 days, iOS's 45). The engine keeps the unopened
  ones' deadlines in its snapshot, so it finds them on disk too.
  Disappearing timers still apply.
* **Elsewhere it's a name.** Notifications say "View-once photo" or
  "View-once video", a quote of it "View-once media", the chat list the
  same, and search never finds it. It can be replied to (as in Signal),
  but not forwarded, copied, edited, saved or threaded.
* **It answers nothing.** Sent while the composer says "Replying to", it
  carries no quote, as from Signal's Android and Desktop apps, and that
  stays for the next message, which the composer says while view-once is on
  (`attach_menu.rs`).
* **Viewed.** Opening it also sends Signal's viewed sync and, with read
  receipts on, a VIEWED receipt to the sender (see DESIGN.md, Viewed
  receipts); ours then say who viewed them.
