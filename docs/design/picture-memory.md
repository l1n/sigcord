## Memory for pictures (`guild_core::pictures`, `apps/desktop/src/pictures.rs`, `memory.rs`, `lib/pictures.dart`)

A computer left open for twelve hours held 2.3 GB, and most of it was
photos long scrolled past. Now a picture is decoded at the size it's drawn,
what isn't on the screen keeps to a budget, and the system can have the
rest back when it runs short.

* **What held it.** GPUI's `img` decodes a picture whole (48 MB for a
  12-megapixel photo) into its asset cache, which keeps everything until
  the app quits. The chat list drew every message it held, 600 at
  most (docs/design/chat-list.md), and GPUI sends each picture painted to
  the graphics card, on the screen or not: the same megabytes again. Beside them were the files as
  they came, custom emoji's every frame, and videos' first frames.
* **One place draws pictures.** `crate::pictures::img` takes the place of
  GPUI's, and a test says no other is used. It's given a `Held`: a name,
  and where to read the file from whenever it's decoded, so the bytes
  aren't kept. A photo is decoded on a background thread, two at a time (each
  holds its whole self for a moment; 12 megapixels take 0.16 s), at its
  box's size times the window's scale. Zoomed into, the viewer's grows by
  steps to all its pixels.
* **On the screen, soon, or not.** Only what's inside the window's clip is
  painted, and a photo leaves the graphics card with the screenful around
  it: that much, above and below, is decoded ahead. The rest stays while
  there's room, once, in our own memory. The window's scale has the zoom in
  it, so at 200% a photo is decoded again at four times the pixels.
* **No flash.** A copy 32 pixels long stands in for one that went, until
  it's decoded again. A box keeps its size either way.
* **Pictures that move.** GPUI held every frame, and played none of them.
  Up to 4 MB of frames (an emoji, a small GIF) are kept, and play together
  from one clock; a longer or bigger one is decoded as it plays, on a
  thread that waits a frame ahead and ends when it's scrolled away. Reduce
  Motion shows the first frame. Stickers' and GIF files' own players
  (DESIGN.md, Stickers; Videos and GIFs) are as they were.

### The budget

`KEPT`, 64 MB of decoded pictures off the screen; a phone's `KEPT_ON_A_PHONE`,
48 MB with what's on it. A photo in a chat takes 2 MB at 100% on a sharp
screen and 7.7 at 200%. Measured with 60 photos, a second look at ones eight
screens back (64 MB eight times, the others once):

| kept | sharp after | memory at rest |
|---|---|---|
| 16 MB | 0.36 s | 210 MB |
| 32 MB | at once | 227 MB |
| 64 MB | at once twice, 0.2 s six times | 246 MB |
| 128 MB | at once | 310 MB |

Each MB kept is a MB held, and the frame times don't tell the sizes apart.
16 looked too few, and more than 32 showed no gain at 100%. 64 is for a chat
zoomed in, by arithmetic and not by a run: at 32 MB a photo at 200% is over
the eighth below and would never be kept.

What was shown longest ago goes first. One that takes an eighth of the
budget by itself, a photo opened whole in the viewer, goes as soon as it's
closed. Core has the numbers, the sizes and the order (`Shelf`); each app
draws, and decodes its own way.

### When the system runs short

Everything that can be made again and isn't on the screen goes: pictures,
sticker and GIF frames, wallpapers but the one shown, core's sticker bytes
and old profile photos. macOS says so through a dispatch
source, Windows through `CreateMemoryResourceNotification`, and Linux
through `/proc/pressure/memory`, where the kernel has it. A browser says
nothing. Purgeable memory isn't used: GPUI owns the pixels it draws.

What's let go has to leave the process too. macOS's allocator keeps freed
blocks, big ones as well: with 116 MB of pictures dropped, `footprint` said
what it had said before, and `malloc_zone_pressure_relief` gave nothing back.
So on a Mac the app's blocks of 256 KB and up are mapped and unmapped
(core's `big_blocks.rs`, there because people's build optimises core and not
the app). That alone took 386 MB to 260. On Linux `malloc_trim` does it.

### On the phones

Flutter's image cache is the budget's shelf, 48 MB instead of its 100, and
every picture is given the size it's shown at (`filling` for a face,
`within` for a story). `Kept` holds files as they came, by bytes: 24 MB of
attachments, 16 of stickers and emoji, 16 of GIF previews, 8 of faces. One
let go is still found while a widget has it, so nothing on the screen is
loaded twice. All of it goes on Android's `onTrimMemory`, on iOS's memory
warning (Flutter passes both on), and when the app leaves the screen:
Android keeps the process for messages, without the pictures.

### Core's own

redb keeps up to 1 GB of its file's pages in memory unless told otherwise,
and an attachment is pages too, so each one read stayed. The message store
has 32 MB (`at_rest`'s `IN_MEMORY`). On a made-up store of 2.3 GB, 400,000
messages and 700 MB of pictures, in memory after all of it was read:

| redb's cache | after a search of every message | and every picture |
|---|---|---|
| its own choice | 340 MB | 1261 MB |
| 128 MB | 172 MB | 179 MB |
| 32 MB | 45 MB | 78 MB |
| 8 MB | 12 MB | 21 MB |

Opening a chat, scrolling back and sending take as long at every size, and
so does the first search (320 ms, encrypted). The same search again takes
310 ms, not 165, and a 1 MB picture read again 1.4 ms, not 0.9 (`cargo run
--release -p guild-core --example at_rest -- 400000 700`, on an M3).

Profile photos over 8 MB go once they're due to be asked for again.

### Measuring it

`SIGNAL_GUILDS_PICTURE_LOAD=300,2500,60 ./dev shots` posts 300 made-up
12-megapixel photos in the demo's #memes, scrolls through them, then leaves
the app open for an hour of posts, saying what `footprint` says and how
long frames took; it stops the app over 2500 MB. The store is an encrypted
one, as people have. `clicks_ui_tests/
picture_memory.rs` is the same scroll as a test, and
`integration_test/picture_memory_test.dart` a phone's.

On an M3 Mac at 2x with people's build settings, one run each, 2026-12-31;
before is main at 8b61d617:

| | before | after |
|---|---|---|
| 12 photos, most while scrolling | 1788 MB | 242 MB |
| 12 photos, 3 s in another channel | 1171 MB | 140 MB |
| 300 photos | stopped over 2500 MB as the chat opened | 475 MB while scrolling, 511 at most |
| left open | stopped over 2500 MB after 32 minutes | 642 MB after an hour, 674 at most |
| a chat opened, all sharp | 0.27 s | 0.30 s |
| jumping to photos not seen yet | at once | 0.35 s |
| a frame, 12 photos, the worst | 10.7 ms | 10.6 ms |

224 of the hour's 642 MB are the files posted, which the demo's pretend
network keeps. A photo not seen yet is the price: before, opening the chat
decoded them all.

A frame's time grew with the messages in the chat and not with pictures: 25
ms after 400 posts, before and after alike, and 53 after 890. That's since
gone (docs/design/chat-list.md).

An Android emulator, 300 photos scrolled to the first and back:

| | before (4 runs) | after (5 runs) |
|---|---|---|
| decoded, at the end | 98 MB | 46 MB |
| our own pages, over none shown, at the end | 146 to 177 MB | -12 to 109 MB |
| and once memory is short | 131 to 165 MB | -34 to 73 MB |

Dart frees what's let go when it gets to it, hence the spread. A frame takes
5 ms either way. The emulator doesn't say what its graphics hold.
