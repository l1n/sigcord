## The expression panel (`picker.rs`, `client/picker.rs`, guild-ffi `picker.rs`, `lib/expressions.dart`, `lib/section_scroll.dart`, `lib/panel_dock.dart`, `lib/sticker_suggest.dart`)

Emoji, GIFs and stickers on the phone are one panel behind one button. They
were a sheet over the chat, where stickers were a tab squeezed among the
emoji categories with a second strip of packs under it, each pack a page of
its own that left most of the sheet empty, the search box changed its
meaning by tab, and GIFs were behind another button.

* **In the keyboard's place.** The panel sits under the message box at the
  keyboard's height, so the chat and the draft stay in view. What's under
  the box is always the panel's height less what the keyboard covers of it,
  so between the two the box doesn't move (`panel_dock.dart`). The height
  is remembered for each way up (`picker.json`, on this device), since the
  system says it only while the keyboard shows. The grip drags it nearly
  full, or away; the button is the keyboard's while it's open; back closes
  it. Android's back closes the keyboard by itself, so the panel hooks the
  chat's own back (`PanelDock.back`) and not a PopScope of its own, which
  the chat's would act beside.
* **Three labelled choices**, each with its own search and hint, each left
  where it was this run. It opens on the one last used. The button is
  always the same smiley, whatever that was. A search takes the keyboard, so the panel grows to keep results in
  view. A reaction, a badge, an app's emoji: Emoji alone, in a sheet.
* **One scroll** (`section_scroll.dart`), stickers and emoji the same:
  titled sections, and a strip that follows and jumps. Every row's height
  is known before anything loads, so a section's place is worked out, not
  measured. A pack whose list arrives late above what's on screen moves
  nothing, and only the rows on screen are built.
* **Never a gap** (`panel_image.dart`): a picture not drawn yet is a faint
  round shape. They load a few at a time in the order on screen, and one
  scrolled past before its turn isn't loaded, so a jump doesn't wait for
  what it jumped over. The engine decodes moving pictures one frame at a
  time, all of them in one line (about 60 a second on a Mac, where 24
  stickers want 240), and a new picture waits in it: so the strip's covers
  are still, and only one row beyond the screen is made. Once loaded, a picture is there in the first frame
  when the panel opens again.
* **What's in it is core's** (`sticker_sections`): recents, the server's
  packs, ours, and last the server's emoji. It never asks the network: a
  pack not read on this device comes without its list, and the phone asks
  for it by itself, in its own place.
* **The server's emoji as stickers** were sent by a long press on an emoji,
  which nothing said. That's gone, and they're one section, named "<server>
  emoji, sent big". They stay because a sticker is the only way people on
  Signal's own app see one, and come last because they're small pictures
  with a place of their own under Emoji.
* **The chat's stickers hold still** while its panel shows stickers, on the
  desktop too: what moves is what's being picked from, and no more than one
  screenful is decoded.
* **A tap sends at once** and the panel stays for the next. Recents move
  when it next opens, not under the finger.
* **Typing offers stickers** in a row above the box, as Signal does, when
  the box holds one emoji or `:word` and nothing else (`suggest_query`),
  from packs already read.
* **Choose one, tell me which**: `pickExpression(context, store, choices:
  …)` is the same panel as a sheet; it sends nothing and gives back the
  sticker or the emoji, or null.

* **A thread's box has the same panel** (`lib/composer_panel.dart` is both
  boxes'; the computer's three buttons, `app/composer_tools.rs`, too). What's
  picked goes in the thread as its other messages do: a reply to its first
  message, or to the one being replied to there. Signal's apps send a
  sticker or a GIF with a quote, so nothing's missing from it.
* **What may be picked now is core's** (`picker::choices`): while slowmode
  counts down only the emoji, which go in the words, and not what a tap
  sends at once; an edit takes only emoji too. Files waiting above the box
  don't hide the GIFs (the phone's did): one goes by itself, as a sticker
  does.

The computer keeps three buttons and three popovers, one each for emoji,
GIFs and stickers. Its stickers are the same one scroll of core's sections
(`stickers/scroll.rs`): each pack was a page of its own there, behind its
tab. The strip follows the wheel and jumps, and scrolls sideways when there
are more packs than fit. Pointing at a sticker shows it big underneath, where
the phone has a hold, and Manage opens in the scroll's place.
