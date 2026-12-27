## Sending files (`outbox.rs`, `client/sending.rs`, `Backend::send_tracked`)

A message with a file shows in the chat the moment send is pressed, as in
Discord and Signal: faded, with its progress over the file, a ✕ while it
uploads, and "Couldn't send" with Retry and Delete if it fails. Before,
core uploaded first and recorded the message after, so nothing showed
until the upload was done, a failure left no trace, and on mobile every
later call waited behind the upload on the one FFI worker.

* **The outbox, in core.** `start_attachment`, `start_recorded_voice`,
  `start_view_once`, `start_gif` and `start_found_gif` check what sending
  checks (`may_post`, automod), queue the message and return once it's
  queued; the upload runs on core's runtime. Queued messages live in
  memory beside the store, not in it: `messages()` merges them in by time,
  with a `sending` state on the view (stage, bytes, whether ✕ still
  works, the error). Their files have local ids (`sending:<time>:<n>`)
  that `attachment()` reads from disk, so the apps show the picture before
  it's up. The store keeps a copy of each (below), so a restart doesn't
  lose them.
* **One identity, from the start.** The timestamp is chosen when send is
  pressed (`OutgoingMessage::sent_at`), as Signal's apps do, and the sent
  message keeps it, so the row is the same row before and after (the
  apps key rows by author and time) and the chat doesn't move. A
  timestamp is never reused, even across a burst. The mock and presage
  send under it (presage stamps the data message and its envelope with
  it); signal-cli can't: its `send` takes no timestamp (0.14.2 has no
  such option, and its manager stamps each message as it goes), so there
  the row is replaced, a `Messages` change away, and Retry is a new
  message. `Backend::keeps_sent_at` says which.
* **Progress, as `Change::Upload`.** Stages in order: preparing (the
  files being copied, then read and encrypted: "Preparing…"), uploading
  (bytes, when they can be counted), sending, or failed. Byte steps are
  throttled to one change per 150 ms; stage changes always go. The mock
  counts real bytes (in ten steps over its upload delay); presage can't
  (below), so it says which file of how many is up, and the apps show a
  spinner rather than a made-up figure.
* **Presage counts files, not bytes.** libsignal-service asks for an
  upload form over its crate-private gRPC client and puts the encrypted
  file to the CDN in one buffered request, so there's no hook for bytes
  without changing `~/.cargo`, which we don't. `upload.rs` reports each
  whole file.
* **Cancel until the point of no return.** `SendProgress::commit` is
  called just before the message itself goes; after it ✕ is gone and
  `cancel_send` says it's too late. Before it, a cancel drops the upload
  (presage stops between and inside files; the CDN keeps nothing anyone
  can find without the pointer, which was never sent). signal-cli sends
  in one step and can't be cancelled.
* **Failure keeps the message.** It stays, marked, with the reason as a
  sentence; Retry sends it again under the same timestamp (checking
  slowmode and timeouts again), Delete forgets it and the copies it made.
* **What the apps draw.** The progress sits over the file (a strip at its
  foot), not under it, so the row is the same height before and after. A
  view-once message has nothing to cover and gets a line. A GIF's "GIF"
  badge sits at its top while the strip covers its foot. While sending,
  the message has no actions, reactions or reply. On mobile each step
  redraws its strip alone (`Uploads` in `sending.dart`), not the chat. The
  sent copy's picture loads under its real id; the old bytes stay on
  screen until it has, so it doesn't blink.

### Texts (`start_text`)

A text that failed used to be lost: the composer had cleared it, and all
that was left was a notice. Signal and Discord keep it in the chat,
marked, with Retry and Delete; so does the outbox now.

* **`start_text` for the composers, `send_text` for the rest.** The
  desktop composer and the phones' `store.send` (FFI `start_text`) make
  the same checks `send_text` makes (forum, an app's command, the
  command budget, `may_post`, AutoMod) and refuse at once, the text
  still in hand; past them the text is queued and the call returns.
  Bots, bridges, `guild-admind` and the apps' own command sends keep
  `send_text`, which waits and never leaves a row: nobody would be
  there to retry or delete it. An app's command still goes as before.
* **Faded, with no strip.** A strip under every message as it goes would
  flash on each one; Discord greys the text until it's sent, and so do
  we. Only a failure adds the line ("⚠ Couldn't send", the reason in its
  tooltip, Retry, Delete). Retry keeps the timestamp, so anyone who got
  it the first time doesn't get it twice. Until it's sent there's
  nothing to edit, react to or reply to (core refuses those too).
* **One after another, per chat.** Each attempt runs in its own task, so
  two quick texts could pass each other on the wire. A text takes a
  place in its chat's line when it's queued (`outbox::Turn`) and goes
  once the one before it is sent or has failed; a failure doesn't hold
  up the rest. Files aren't in the line, as in Signal's apps, whose
  media has a queue of its own: a text doesn't wait behind an upload.
* **Slowmode counts what's on its way.** Slowmode reads our last
  recorded post, which a queued text isn't yet; so a second text inside
  the wait is refused at once rather than slipping in behind the first.
  The channel list's `slowmode_wait` counts it the same way, so the
  composer's countdown starts when send is pressed. A failed one doesn't
  count: nothing was posted.

### Kept across restarts (`outbox::Saved`, `Store::put_send`)

A message still going, or failed, used to be lost when the app quit. Signal
keeps unsent messages and shows them failed after a restart; so do we.

* **In the store.** Each queued message is written to the message store's
  `outbox` table at once (and again when it fails, is retried, or goes):
  its text, quote, mentions and formatting, timer and flags, timestamp,
  chat, files, and why it failed. Durably, as a send is the user's own and
  must outlive a crash right after it. Sent, cancelled or deleted, the row
  goes. Not in backups: the files are this device's, and a restored backup
  mustn't offer to send old messages again.
* **Our own copy of the files.** A picked file's path is often a temporary
  one that won't outlive the app, so each file is copied into the data
  folder's `outbox/<time>-<n>/` under its own name (which is what
  recipients see, but for photos and videos, which go without:
  clean-media.md); files made for the message (a fetched GIF, the debug
  log) are moved there instead. The copy is what's uploaded, and it goes
  once the message is sent or deleted. Without a data folder (bots, tests)
  nothing is kept or copied. The location and camera details are taken
  out of the copy, never out of the picked file.
* **The app's copy of what was picked** (`client/picked.rs`). The phones
  first copy what's picked, shared or recorded into their cache
  (`outgoing/<uuid>/`), and both apps save a pasted picture there (the
  computer in its temp folder), as it may wait above the composer longer
  than the picker keeps it. These stayed after sending, a photo's with
  where it was taken. Now the app tells core of that folder at the start
  (`Client::picked_in`), and a file in it is the message's once it's
  queued, as a fetched GIF is: moved into the outbox, or removed once an
  encrypted copy is there. A refusal queues nothing, so it's left to wait
  again; a story's goes once the story is up everywhere it was to go. A
  file anywhere else is the person's own and never touched. Whatever went
  with no message (taken off the composer, a profile's photo, what earlier
  versions left) is cleared at the next start, on a thread of its own,
  but for what a kept message still sends from there and what's under an
  hour old: a share may be coming in as the app opens. Nothing is cleared
  if the folder itself is a link: on Linux the temp folder is everyone's,
  and a link put there may lead anywhere. Nor is a picture pasted into
  one, and the folder is open to this account alone.
* **The iPhone picker's own copy** (`PickerCopies.swift`). What's chosen in
  Files, iOS first copies into `tmp/<bundle id>-Inbox/` for us, and it
  stayed there, whole, a photo's with where it was taken. Now it's moved on
  from there into `outgoing/`, and one we refuse is removed; only a file
  right in that folder, as any other is the person's own. The next start
  clears what earlier versions left there, by when the last one came: the
  copies keep their files' own dates. Photos' picker and Android's leave
  none.
* **Copied after the row shows.** Android's file system can't clone a
  file, so copying a large video took seconds, and Send (and every FFI
  call behind it) waited before anything showed. Now the message is
  queued with the picked paths, shows at once as preparing, and its
  attempt makes the copy on a blocking thread before the upload: in 1 MB
  steps, so ✕ stops it between two (the row goes at once; the copy then
  removes its half). On Apple's systems a regular file is copied in one
  go, as `fs::copy` clones it on APFS.
* **A crash mid-copy.** A copy is written as `.<name>.part` and renamed
  once whole, so after a restart (`outbox::settle`) a file under its own
  name is a finished copy, taken as is, and a `.part` is dropped. The
  message comes back failed as usual, and Retry copies what wasn't done.
  If the picked file is gone by then, there's nothing to send: it says
  "The file is no longer available" and offers Delete only (`file_gone`),
  rather than a Retry that could only fail again.
* **When the data folder moves.** An iPhone may give the app's data a new
  path when the app is updated, and a kept message names its files by whole
  paths: they came back "no longer available", though still in the outbox,
  and Delete left them there. At start (`outbox::follow_the_folder`) one
  that was in our outbox, for this message and under this name, is looked
  for in the folder the app has now.
* **Back as failed, never sent by itself.** At start, what was still going
  comes back failed, "Not sent before the app closed"; what had failed
  keeps its reason. Each waits for Retry or Delete. Sending it again by
  itself could send it twice: it may have gone just before the app
  closed. Retry uses the same timestamp, so a copy that did go is the same
  message to everyone who has it. No new message reuses a kept timestamp.
* **The demo** is made anew at each start, under new ids, so its last
  world's unsent messages are carried into the new one by chat name
  (`demo::carry_sends`), at the end of that chat.

### Several files at once (`staging.rs`, `client/staging.rs`, `lib/staging.dart`)

The computer staged several files above its composers and sent them in a
loop of its own; the phone took one, and a second replaced it (a share
from another app staged its first and queued the rest, one after each
send). Each app also had its own size check and words. Core decides now,
for both:

* **What may wait** (`staging::stage`): not a file already waiting (by
  path, said nothing of), none over Signal's 100 MB for a file, and ten
  in all, as a share from another app brings (docs/design/scale-and-storage.md,
  Sharing in). Its words say which were left out and why, and `room`
  says how many more may wait, which the phone's photo pickers take as
  their limit. Whether files may wait there at all is still
  `upload_refusal`'s; into an edit, `edit_paste`'s.
* **How they go** (`Client::start_attachments`,
  `start_attachments_in_thread`): as Signal's apps send several, a message
  each, in the order they wait, the text as the first one's caption and
  the reply on that one; in a thread, every one in it. Every file is
  checked before any is queued, so a refusal (a timeout, AutoMod on the
  caption) queues none and they all wait again, with the text. The
  computer's loop had queued the first before the second was refused, and
  put them all back.
* **View-once** (`staging::view_once_ok`) is one photo or video alone,
  above a chat's composer: with several waiting the switch goes, and
  adding a second turns it off.
* **On the phone** the + picks several (Android's photo picker up to
  `room`, its documents picker and iOS's pickers too), Paste image and a
  keyboard's picture add to what waits, and a share's files all wait at
  once. One file shows as it did, with its view-once switch; several in a
  row of their own, each with its ✕ (`WaitingFiles`). Files a pick or a
  share couldn't read are counted in core's words (`staging::unread_notice`).

### Notification replies and threads

A reply typed in a notification, or in a thread's (or forum post's)
composer, went with `send_text`, so a failure there was lost. Both go
through the outbox now (`start_text`, `start_in_thread`).

* **Notification replies** queue, then wait for the end (`send_outcome`;
  the phones call it apart from the other FFI calls, as it holds its
  thread, and iOS keeps the app up until the answer). One that fails stays
  in its chat as a failed row with Retry, and a notification, "Couldn't
  send your reply", says why and opens the chat. One refused outright
  (slowmode, a timeout) queues nothing, and the notification says why.
* **Thread replies** show at once in the thread, faded, and fail there:
  core puts a reply on its way where its quote puts it (the thread it
  answers into), never in the channel.

### New forum posts (`start_post`)

New Post waited for the post's message to go and then made its thread,
so one that failed was lost, title, tags and all. It goes through the
outbox now, with its thread to come (`outbox::NewPost`).

* **The thread comes after the message.** A thread names its root by
  author and timestamp, and once in the manifest everyone sees it: made
  first, a failed post would leave others a thread with nothing in it.
  So the thread's id is chosen when Post is pressed and kept with the
  queued message; until it's sent the post is ours alone, shown in
  `threads()` (with `sending`) and opened by that id in
  `thread_messages()`, and the thread is made once the message has gone,
  under the same id, so the app's open thread just carries on.
* **Failed, it stays.** In the post list and in its open thread, marked,
  with Retry (the same timestamp) and Delete, which takes the thread with
  it, since only we ever had it. Replies wait until it's sent (core says
  so). What making the thread would refuse (a tag the forum hasn't) is
  refused at Post, before anything is queued; a tag taken off the forum
  meanwhile is left off.
* **Media posts too (`start_media_post`).** A picture or video post
  waited for its upload, and one that failed left a row nobody could see
  (a media channel shows its posts, not its messages). It goes the same
  way now: its tile shows at once, the cover read from our copy, with the
  strip a file gets (Preparing…, its upload, ✕) over the cover's foot,
  and the same on its file in the open thread. Failed, it has Couldn't
  send with Retry and Delete there, across a restart too.
* **Posted, but no thread.** The message can go and making its thread
  then fail (a permission lost meanwhile). It used to stay a plain
  message, the post gone from the outbox with only a warning logged. Now
  it's marked posted (`NewPost::posted`, kept in the store) the moment the
  message goes, and stays as failed: "Posted, but the thread couldn't be
  made: …", "Couldn't make the thread" on its line. Retry makes the thread
  alone, never sending the message again (slowmode would count the post
  itself, so it isn't asked). Delete deletes the message for everyone; the
  row goes at once, but the store keeps it until the delete has gone, so
  a restart or a failed delete brings it back to delete again.
* **signal-cli waits, as before.** Retry there would be a second message
  under a new timestamp, a duplicate post for anyone who got the first, so
  `start_post` and `start_media_post` send and wait as `create_post` and
  `create_media_post` do.

### Pasting pictures (`app/paste.rs`, `lib/paste.dart`, `ClipboardPictures.kt`)

A pasted picture or copied file waits above the composer like a picked
one and goes the same way. Pictures are saved as `pasted-<time>.<ext>` in
their own type (PNG, JPEG, GIF, WebP); TIFF (as macOS copies many
pictures), BMP and HEIC become PNG.

* **Desktop.** The composer's input took only the clipboard's text, so a
  picture pasted nothing. Its paste hook now takes copied files (Finder's
  Copy) and pictures first; text still pastes as text. The channel's
  composer and a thread's (or forum post's) both take them.
  - **Copied files win**: Finder's Copy also brings their names as text
    and an icon as a picture, which aren't sent.
  - **A picture with text** is the picture only when the text just stands
    for it: its address (a browser's Copy Image), its file's name, or
    nothing. Real text wins: cells from a spreadsheet also bring a picture
    of themselves.
  - **Copy Image on a Mac.** Safari and Firefox put the picture and its
    address as text, and GPUI's macOS reader returns the text alone
    whenever there is any, so it pasted the address. When the text could
    stand for a picture, we read the picture beside it from the pasteboard
    ourselves (`paste/mac.rs`), on the person's ⌘V only, read-only.
  - **Where files can't go** (no permission, a forum's own composer, an
    archived thread) a pasted picture says why, as Discord does, rather
    than pasting nothing.
  - **Nothing focused** (the window just opened, a thread closed): ⌘V
    pastes into the channel's composer, as typing already went there.
  - **With a reply**, the first file carries it (and the text as its
    caption), as a picture sent in reply from Signal's apps does; a reply
    with only a picture used to lose the reply.
* **Android and iOS.** Flutter's text field knows only text. A keyboard's
  picture (Gboard's clipboard, stickers, GIFs) comes as inserted content;
  a picture copied in another app is read from the platform's clipboard
  over the files channel and offered as Paste image in the field's menu,
  and taken by a hardware keyboard's paste when there's no text. Asking
  whether there's a picture doesn't read it, so Android shows its
  "pasted" notice and iOS its paste prompt only when Paste image is
  chosen.
* **Refused before it's read** (`paste::refusal`). Whether a paste may
  wait, and the words when it can't, never depend on the picture, so both
  apps ask core first. A paste core was going to refuse (into an edit in
  an archived thread, say) read the clipboard all the same, and Android
  said "sigcord pasted from your clipboard" for nothing. Now the phone's
  Paste image, a hardware keyboard's paste and a keyboard's picture say
  why without reading or saving it; the desktop, whose ⌘V GPUI has
  already read, asks the Mac's pasteboard only whether a picture is
  hidden behind the text (its types), not for the picture.
* **Into an edit** (`guild_core::paste`). An edit carries text only
  (docs/design/message-view.md, Edit: our own text only), so a picture
  pasted into one did nothing, and said nothing: the phone hid Paste image
  while editing, and the desktop's edit box ignored ⌘V. Now it waits in
  that chat's composer (a thread's, in its panel) to go as a new message,
  as a paste there does; the edit stays open, its text as it was; and
  core's notice says why, the same on both apps: "Edits can only change
  text. The picture is waiting below to send as a new message." Where
  that composer can't take files, nothing waits and the notice gives the
  reason in a paste's own words (`upload_refusal`, core's now too, which
  were the desktop's). The phone shows what waits above the edit, without
  the view-once switch (it would clear the edit's text) or the caption
  hint.
* **The phone's thread composer** took no files at all, editing or not,
  while the desktop's took pasted ones. It has the channel's pieces now:
  the + (Photo, File; a poll goes in a channel), Paste image, a hardware
  keyboard's paste and a keyboard's picture, and a paste into an edit
  there. What's staged goes in the thread with the text as its caption,
  and the reply, as in the channel (FFI `start_attachment_in_thread`).
  Whether a file may wait is asked of core for both composers in one
  place (`takeFiles` in `lib/paste.dart`: `upload_refusal`, `edit_paste`,
  given the thread view for a thread's), so an archived thread, or a
  post not sent yet, says why in the desktop's words.
* **Slowmode holds the send, not the files** (`upload_refusal` has no
  slowmode reason, on purpose). The phone shut its box for the whole
  wait, so nothing could be typed, pasted or attached; the desktop let
  files wait. Now the phone's box stays open during the wait, the + and
  pastes stage as core allows, and Send (the keyboard's send key too)
  waits for the countdown, as Discord's does. The + offers no poll then:
  a poll goes at once, so slowmode would refuse it after it was written.
  The desktop's Enter took the channel's staged files before it asked
  about slowmode, so a send held by it kept the text and lost the files;
  its thread composer cleared both before core refused. Both composers
  now ask first (`slowmode_holds`) and keep both. The phone's thread
  composer did the same. Its Send now waits out the channel's countdown,
  as the channel's composer's does, and it clears the box only once core
  has taken the send. So a refusal the phone didn't see coming (a wait
  it hadn't counted) keeps the text, the file and the reply, and core's
  words go on the composer's line.
* **Where the notice shows.** The phone showed these notices as
  SnackBars, which sit at the foot of the screen: with the keyboard up,
  over the box, so "Edits can only change text..." hid the edit being
  typed for 4 s. A composer's own notices (a paste's, a picked file's)
  are a line at the top of that composer now (`lib/composer_notice.dart`),
  among its other lines (what waits, the edit, the reply), for 7 s or
  until ✕, as the desktop shows its notices just above its composer.
