## Image viewer (`lib/image_viewer.dart`, `lib/emoji_info.dart`, `apps/desktop/src/app/viewer.rs`)

A tap on a picture opens it full screen, as in Discord and Signal: fitted,
zoomable, with the chat's other pictures a swipe or an arrow key away. Each
app has one viewer, used everywhere, and the two behave alike. Before, the
desktop sent a picture to Preview and phones had a bare zoom page.

* **What opens it.** Message pictures and GIF images (one or a grid),
  thread roots, link-preview images (with Open link), and profile photos:
  the profile card's, the member sheet's, and a bridged or webhook author's
  card (as Signal shows a photo full size). Custom emoji open a small card
  instead, as Discord's do: the bigger picture, its name, and its server.
  Stickers open their pack (DESIGN.md, Stickers, The pack view). Some surfaces don't open it. A forum tile opens its
  post, as in Discord. Pins, search and inbox rows have no thumbnails and
  jump to the message. Server icons are emoji, and map pins are avatars on
  a map.
* **The gallery is the chat.** It holds the chat's pictures, oldest first,
  starting at the one tapped, with view-once and deleted ones left out
  (a view-once photo opens alone, locked: see DESIGN.md, View-once media).
  It's built from what's already loaded, so there's nothing to fetch. A
  message that isn't in the loaded chat (a thread, a preview) gets just its
  own pictures, without Go to message.
* **Our own gestures on phones.** An InteractiveViewer in a PageView fights
  it over a one-finger drag, so one GestureDetector does everything. Two
  fingers zoom about their midpoint. One finger pans when zoomed. At fit,
  it pages sideways, or closes on a swipe down (a short swipe springs
  back). A double tap toggles between fit and 2× at the tapped point, and a
  single tap hides the bars. The zoom maths (`zoomAbout`/`clampPan`, and
  `zoom_about`/`clamp_pan` in Rust) is the same in both apps and tested in
  both.
* **The desktop's controls.**
  * Zoom: the wheel zooms about the pointer, a trackpad pinch or ⌘-scroll
    also zooms, and ⌘+, ⌘− and ⌘0 work too. A double click toggles fit.
  * Moving and closing: trackpad scroll and drag both pan, and the arrow
    keys page. Esc or a click off the picture closes it.
  * Actions: ⌘C copies the picture and ⌘S saves it.
  * The viewer takes every key while it's open (`keys.rs`), so the chat's
    shortcuts don't fire underneath.
  * Pictures shrink to fit but aren't enlarged: a 128 px avatar shows at
    128 px rather than blurred to the window size. Phones fill the screen
    width, as their apps do. Zoom enlarges on both.
* **Full size, with the thumbnail first.** On both platforms the
  attachment's bytes are the whole file. The chat decodes it small
  (`cacheWidth`); the viewer decodes it at full size and shows the chat's
  copy until that's ready, so it opens at once. If loading fails, the
  viewer says so and offers Retry, and keeps the thumbnail if there is
  one.
* **Moving pictures.** GIF, animated WebP and APNG play. With reduced
  motion turned on they show their first frame; on phones there's a Play
  button, and on the desktop GPUI's `img()` handles it. Opening and
  closing fade, and happen instantly under reduced motion.
* **Save.**
  * On Android 10 and later it goes to MediaStore (`Pictures/sigcord`),
    which needs no permission.
  * On iOS it goes to Photos with add-only access, asked for once.
  * Where neither works (older Android, or Photos access refused), the
    share sheet opens instead.
  * The result shows over the picture, because the chat's notices would
    land underneath it.
  * The desktop asks where to save, as a file download does. It can also
    copy the picture or open it in the system's viewer.
* **Videos.** There's no player of our own: a video file opens in the
  system's player (phones already did this; the desktop does now). The
  extension comes from its content type (mp4, mov, m4v, webm), never from
  the file name the sender chose. Videos aren't part of the gallery.
