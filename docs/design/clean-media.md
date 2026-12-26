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
* **TIFF, DNG**: directories lose the entries that aren't on the list, and
  every byte nothing kept points at is blanked, so a note goes whether we
  found it or not. A picture that says it's longer than it can be doesn't
  keep what follows it; a packed one, where only unpacking would tell,
  isn't sent if a note is said to be in it. A DNG must name a camera, and
  says "Digital Negative", as Adobe's own reader calls one that doesn't.
  The small JPEGs in one have their own notes, blanked where they are. An
  iPhone's ProRAW keeps its maker's note, emptied: Apple's reader develops
  it darker or lighter by whether there is one. That reader also has
  settings of its own for some cameras by name, so a raw photo from
  another app on an iPhone can look slightly different there than it did
  with the name in it.
* **Matroska and WebM, AVI, WAV, FLAC, Ogg**: what isn't on the list
  becomes the format's own kind of padding, so nothing moves. Nothing in
  AIFF and Apple's CAF says where the rest is, so there it's left out.
* **MP3 and AAC**: their frames stay, each found by the length the one
  before it says, and nothing else does. Notes have no other end to go by
  in a file that was cut off, or made of two, and writers get their length
  wrong. So a file that starts with ID3 is sound, whatever else it says:
  what isn't a frame goes, and one with no frames (four in a row, as any
  two may only look like it) isn't sent.
* **Ogg**: a stream that lists the others goes. A file with a stream of a
  kind we don't know (subtitles, older sound and video) isn't sent: each
  has its notes in a place of its own.
* **Songs** keep their title, artist, album, number, genre and cover, in
  every format but Matroska. People send music for what it is, and
  Signal's apps leave sound files alone. But a recording's title can be
  the place: phones name them by the street. So these stay only if there's
  an artist or an album, and nothing says a recorder made it (Voice Memos'
  own album, "recorder" or "recording" in a name, a studio's `bext`) or
  where. A band called Recorder loses its names, which costs less than a
  street. They're written anew, those and nothing else: a shop's note of
  who bought it, the day, the program and comments are in the same lists.
  The cover is cleaned as any picture is. Someone's own song, with their
  name as the artist, says so.
* **A display's colour profile**: a Mac puts the one of the display it was
  taken on into every screenshot, with the display's name, and its serial
  number in Apple's own kind and in one made by measuring the display
  (DisplayCAL). A camera's or a scanner's says which one. So a profile's
  words and dates stay only if it's called what one everybody has is (sRGB,
  Display P3, Adobe RGB) and has nothing more in it than those do. The
  colours stay in all of them. Printers' keep their names: people who print
  go by them.
* **What can't be followed isn't sent**, with a sentence that says so, and
  only Delete. Sending it with its location, or encoding it again without a
  word, would both be worse. A camera maker's raw photo (CR3, NEF, ARW and
  the rest) isn't either: it can't be developed without the maker's notes,
  and the serial number is among them.
* **What's left**: what's in the picture, sound or video data itself. A few
  dash cameras and camcorders (AVCHD's .MTS) write positions into the video
  stream, and nothing here reads that far. Where a file says its sound or
  picture goes on over the notes after it, and nothing else tells (a WAV, a
  packed TIFF), they go with it. Kinds that phones don't make go as they
  are: Windows Media, MPEG streams, Photoshop's, BMP, Monkey's Audio and
  Musepack. So does an MP3 that starts in the middle of a frame, unless it
  has old notes at its end to know it by.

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
