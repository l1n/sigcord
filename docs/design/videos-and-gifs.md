## Videos and GIFs (`crates/guild-core-signal/src/media.rs`, `client/play.rs`, `apps/desktop/src/player.rs`, `app/playback.rs`, `lib/player.dart`, `Player.kt`, `Player.swift`)

Videos and GIFs play inside the app, as in Signal, instead of being handed
to the system's player. The Mac and the phones use their system's own
decoder. Linux and Windows have none we can count on, so there the desktop
decodes itself, in Rust (see DESIGN.md, Videos on Linux and Windows).

* **What plays.** A video whose type a player opens (`media::player_ext`:
  MP4, QuickTime, M4V, 3GP, WebM) plays. A video flagged as a GIF (Signal's
  `AttachmentPointer` GIF flag; Signal sends GIFs as silent MP4s) loops,
  muted. A GIF file sent as a picture loops the same way. Anything else
  shows as a file. Signal's pointer carries no length and no first frame,
  so each app reads both from the file, off the UI thread.
* **One copy, ours.** Players read files, not bytes. `Client::play_file`
  writes the attachment to `<data folder>/play/` (the folder 0700, the file
  0600). It's named by a hash of the attachment's id, and its extension
  comes from its type, so a sender's `x.mp4.command` never picks what
  opens it. Copies are reused for the session, the oldest go past 256 MB,
  and the folder is emptied at every start. It's never the system temp
  folder.
* **Nothing leaves unless asked.** The desktop's viewer has "Open in your
  video player" for an ordinary video, from that copy; GIFs and view-once
  videos don't. The phones' viewer has Share (the share sheet). Signal sends
  no viewed receipt for videos or GIFs, so neither do we.
* **GIFs in the chat.** They play while on screen and stop once scrolled
  away, covered (the viewer, another screen) or the app's in the
  background. At most a few play at once (desktop 4, phones 3), the ones
  already playing first; the rest hold their first frame. With Reduce
  Motion (macOS's setting, or the phone's "remove animations") each holds
  its first frame with ▶ until tapped, as the desktop's stickers and the
  phones' image viewer already do. A tap on a playing GIF opens the viewer.
* **Videos in the chat.** A video shows its first frame, its length and ▶.
  One over 25 MB isn't fetched until tapped, as Signal's auto-download
  holds back big media. A tap opens the viewer, among the chat's pictures:
  on the desktop it plays there, as in Signal Desktop's lightbox, and the
  phones open it full screen, as Signal's do. It plays with sound through
  the normal output, with play/pause, a seek bar, the time and mute (Space
  and M on the desktop). Leaving the item, closing the viewer or the app
  going to the background stops the sound.
* **The Mac (`player.rs`).** AVFoundation's `AVPlayer` decodes. An
  `AVPlayerItemVideoOutput` hands back NV12 frames in IOSurfaces, scaled to
  the size drawn, and GPUI's `surface()` draws them on the GPU as they are.
  A video stored sideways is turned upright first. First frames, sizes and
  lengths come from `AVAssetImageGenerator` on a background thread. There's
  one player per video shown, made on the main thread as AVPlayer requires.
  A 30 Hz tick pulls frames while something plays and stops when nothing
  does. A GIF file's frames are decoded once at the size drawn (as
  stickers' are), within a 64 MB budget. `surface()` can't round its
  corners, so a playing GIF is square-cornered. Drawn bigger than its
  frames are made (a window made bigger, the app zoomed in), one is opened
  again at the new size: a GIF at once, the viewer's video once the size
  has kept still for a quarter of a second, from where it was, with its
  last frame up till then.
* **Phones (`player.dart`).** It's the platform's player behind a Flutter
  texture, on the `signal_guilds/player` channel: `MediaPlayer` into a
  `SurfaceTexture` on Android, and `AVPlayer` with a BGRA
  `AVPlayerItemVideoOutput` on iOS. The native side opens only files in
  the app's own storage. GIF files are Flutter's own animated images,
  paused with `TickerMode` when they mustn't move. A view-once video still
  plays in its own locked native player (see DESIGN.md, View-once media).
* **The demo.** Two silent clips made with AVFoundation
  (`assets/demo/make-clips.swift`, about 90 KB together) are posted in
  #general by the live demo: a 4 s video and a 2 s GIF. They have no sound,
  so no test or screenshot reaches a speaker.
