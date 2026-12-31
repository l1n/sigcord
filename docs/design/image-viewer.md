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
* **Or a chat's own list** (docs/design/chat-media.md): all its photos and
  videos, newest first, read on near the end. One deleted meanwhile goes
  from it, and the next shows in its place.
* **Forward**, where the message may be forwarded (docs/design/
  forwarding.md), as Save and Share are.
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
* **Before it's sent** (`lib/waiting_view.dart`, `apps/desktop/src/app/viewer/waiting.rs`).
  A photo or video waiting above a composer opens too, from its thumbnail:
  in a chat, a thread or post, New Post, and on the phone in the list a
  share asks where to go. Before, a tap did nothing, and the only look at
  what was about to go out was 56 pixels wide.
  * The gallery is what waits, from the one tapped. A file the viewer can't
    show isn't in it, and isn't tappable.
  * Its one action is Remove, which takes the one shown out of the message
    and moves on to the next; with none left the viewer closes. There's
    nothing to copy, save, share or go to: it's the person's own file and
    nobody has it yet. The share's list has no Remove, as nothing waits in a
    message there yet.
  * Closing leaves the chat as it was. The computer gives the keyboard back
    to what had it (the box, or the thumbnail opened with Enter or Space).
    A phone's box takes the focus back by itself, and the on-screen
    keyboard with it, so one that had been put away is put away again.
  * A camera's own photo can have many times the pixels of one sent through
    Signal, so the phone decodes at most 4096 each way of one waiting: all
    of a 12-megapixel photo, and a 200-megapixel one without its 800 MB. The
    computer decodes as much as it draws, up to all of it as it's zoomed
    into (docs/design/picture-memory.md).
  * A phone's portrait photo is stored on its side, with EXIF to turn it.
    Both apps drew it turned, but the computer read its size as stored, so
    it fitted it, sent or not, into a box of the wrong shape and gave its
    width and height swapped (`media::image_dims`).
* **Videos.** There's no player of our own: a video file opens in the
  system's player (phones already did this; the desktop does now). The
  extension comes from its content type (mp4, mov, m4v, webm), never from
  the file name the sender chose. Videos aren't part of the gallery.
