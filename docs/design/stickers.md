## Stickers (`client/stickers.rs`, `sticker_art.rs`, `views/sticker_pack.rs`, `app/stickers.rs`, `lib/sticker_panel.dart`, `lib/sticker_pack.dart`, `lib/sticker_hold.dart`)

Stickers should feel like Signal's and Discord's: the picker opens at once
on what you send most, one tap sends, and a chat full of them scrolls
smoothly. Before, the picker fetched every sticker of every pack before
showing anything, pictures were decoded at Signal's 512 px on the UI
thread, and an animated sticker made the desktop redraw the whole window
every display frame, even scrolled away.

* **The shelf comes from the core.** `sticker_shelf` lists the picker's
  packs in one call: in a server its own (the pack holding its emoji
  first, then those its admins added), then the packs installed in our
  Signal, which every chat has (1:1 chats too), in our order. Covers and
  titles come from pack lists already read (`p:` blobs), never the network,
  so the shelf is quick on any network. A pack's stickers are asked for
  only when its tab shows, and only the cells on screen fetch pictures.
  Server packs and ours stay apart: a line between them, and Manage lists
  them under their own headings.
* **Recents and order are ours, on this device.** `stickers.json` beside
  the data keeps the last 20 sent (newest first, the picker's first tab) and
  the order we gave our packs. Signal's own order isn't synced to linked
  devices, so this is local; packs installed since we last arranged them go
  first.
* **One tap sends, through the outbox.** `start_sticker` queues it like a
  text (DESIGN.md, Sending): it's in the chat at once, faded, and a failure
  stays to retry. Sending also puts it first in Recents.
* **In reply** it carries the quote (`start_sticker_reply`), and "Replying
  to" closes once core has it; refused, it stays. GIFs do the same. Neither
  did, on either app: Signal's own turned it on in October 2026 (Desktop
  has it behind a remote flag). Their apps have shown a sticker with its
  quote since summer 2026; before that iOS showed the sticker alone, and
  none dropped it.
* **Search** matches a sticker's emoji (skin tones folded), its emoji's
  name or shortcodes ("heart", "owl"), or the pack's title. It reads pack
  lists, never pictures.
* **Decoded at the size drawn, off the UI thread.** `sticker_art::decode`
  reads PNG, APNG and WebP (still or animated) and scales every frame to
  the size asked: 128 px for the picker, 320 for the chat, preview and pack
  view (2× the 64 and 160 they're drawn at). A 512 px frame is 1 MB; at 128 it's
  64 KB. It lives in guild-core so the desktop gets it optimised even in a
  debug build. Phones hand the bytes to Flutter's codec with a target size
  (`ResizeImage`, fitted, never stretched) and get them through the network
  lanes' workers, base64 decoded there (`Guild.bytes`), so the UI isolate
  does nothing per sticker. Flutter decodes a still at that size but an
  animated one at full size, a frame at a time (its codec ignores the
  target for them); scaling those in Rust first would be the next step.
* **Bounded caches.** The core keeps 24 MB of sticker bytes in memory
  (least recently used), all of them on disk (`s:` blobs, so stickers show
  offline). The desktop keeps 96 MB of decoded frames, phones 240 byte
  buffers (16 MB at most) plus Flutter's image cache; all but what's shown
  goes when memory is short (docs/design/picture-memory.md).
* **Animation only where it's seen.** GPUI's `img` asks for a new frame
  every display refresh for as long as an animated image is laid out,
  which redraws the whole app. Ours draws a decoded frame as a still and
  wakes once, when the next frame is due, and only if the sticker was
  painted inside the window this frame; off screen, behind the picker or in
  a window in the back, it sleeps. Reduce Motion shows the first frame. On
  phones the list builds only what's on screen, so a sticker scrolled away
  stops.
* **The picker.** On phones, one scroll of every pack (DESIGN.md, The
  expression panel). On the computer, pack tabs with covers (Recents
  first), a page per pack, search, and Manage at the end of the tab row. Desktop shows the sticker
  under the pointer big, Discord's hover preview; phones show it big while
  held, as Signal does: press and hold, slide to see others, let go and
  nothing is sent. A quick drag still scrolls, since the hold is only
  claimed after the long-press delay; after it, a drag previews. The empty
  state says where packs come from and how to add one.
* **In the chat** a sticker is 160 px, no bubble, playing. A tap (a click
  on desktop) opens its pack. On phones a long press on it stays the
  message's menu (reply, react, delete), as for any message: a preview
  there would take the menu away, and the pack view shows it big anyway.
* **The pack view.** Signal's pack preview: the pack's title and author,
  every sticker with the one tapped marked and scrolled to, and its
  buttons: Add to my stickers or Remove from my stickers and, for those who
  manage emoji in a server that hasn't it, Add to <server>, under the
  pack's own title. A pack link opens it too, from Manage, so a pack is
  seen before it's added. Core decides all of it (`views/sticker_pack.rs`:
  title, summary, which buttons, their words, and what to say when the
  pack can't be read), so the apps only draw it; a button closes the view
  and shows core's words for what was done. Pointing at a sticker
  (desktop) or holding one (phones) shows it big with its emoji, as in the
  picker. Before, a sticker opened a small card with those buttons but
  none of its pack, and each app told the story its own way.
* **Managing packs.** Ours move up and down and come out (as Signal's
  remove, on all our devices); a server's added packs move and come out for
  those who manage emoji; the pack holding the server's emoji stays first.
  A pack link (signal.art/addstickers) opens the pack view, where Add
  puts it in our Signal.
