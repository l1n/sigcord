## Taking the location out of what we send (`clean_media/`, `client/clean_files.rs`, guild-presage `upload.rs`)

A phone writes where a photo was taken into the file, with the time, the
phone and sometimes its serial number. sigcord sent files as they were, so
everyone in a chat got all that, until this took it out. Signal's apps and
Discord do the same, and like theirs it has no setting.

* **What's needed stays; everything else goes.** Each format has a list of
  what draws or plays it, and the rest is left out, whether we know what it
  is or not. A list of what to remove would miss the next phone's idea.
  Nothing is encoded again, so a picture's own data goes bit for bit.
* **By the bytes, not the name.** An app may hand over a HEIC called
  `.jpg`. Files that aren't pictures, video or sound go as they are: a PDF,
  a zip or a document can hold a name, or a photo with its place, and we
  say nothing about it.
* **JPEG**: the picture, its colour profile and Adobe's marker stay, and
  how it's turned, in a block of our own. All that follows the picture
  goes: motion photos keep a video there with a location of its own. An HDR
  gain map goes with it, so such a photo shows as an ordinary one on an HDR
  screen.
* **PNG, GIF, WebP**: the chunks that draw and animate stay. A WebP's or a
  PNG's turn is kept as a JPEG's is.
* **HEIC, AVIF**: the notes' bytes are blanked where they are, so nothing
  moves. The turn is part of the picture there.
* **MP4, MOV, M4A, 3GP**: notes become empty space, dates zero, and tracks
  that log positions go with their samples; subtitles that are a drone's
  GPS log too. Turns, edit lists and sound stay. Of the file's data, only
  what the remaining tracks point at is kept: dash cameras put GPS blocks
  between the frames, and Apple's writer can leave an early copy of the
  index there, with the place in it. Some tracks have data that isn't in
  the index we read (`saio`); then only what we know to be positions goes.
* **What can't be followed isn't sent**, with a sentence that says so, and
  only Delete. Sending it with its location, or encoding it again without a
  word, would both be worse. A maker's raw photo (CR3) isn't either: it
  can't be developed without the notes that hold the serial number.

### Where

* **In core, in the attempt to send** (`outbox`): the picked file is the
  person's own and isn't changed; our copy in the outbox is, on a blocking
  thread, off the engine's lock. So a Retry, and a message queued by an
  older version, are cleaned too. Other ways out (a forward, a story, a
  followed post, stickers, emoji) go through `Client::ready_files` or
  `clean`.
* **A big video isn't read whole.** Its index is; its copy is changed in
  place. The data is blanked and on the disk before the index is touched:
  the index says where positions are, and an app killed in between must
  find them again. Where something goes for what it says (the drone's log),
  half of it blanked would no longer be known for one, so that file is
  written anew and renamed.
* **And looked at again on the way out**: guild-presage's `upload::put`,
  the only place that uploads for a message (a test says so), guild-signalcli
  before it hands signal-cli a path, and the mock network, which refuses a
  file that isn't clean, so a new way to send that forgets shows up in tests.

### A photo's own name

A phone names a photo by when it was taken, to the second
(`PXL_20261226_151208.jpg`), a computer's screenshot likewise. Photos and
videos go without a name (`file_types::sent_name`), as Signal's Android and
desktop apps send them; documents and sound keep theirs. Here, one without
is "photo.jpg" or "video.mp4" (`plain_name`), for Save and for a screen
reader, and the bridge gives Discord that too, which goes by the ending.
Where the type we send doesn't say it's a picture, it goes by that plain
name, or nobody could open it.
