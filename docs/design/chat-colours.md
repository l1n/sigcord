## Chat colours and wallpapers (`chat_style/`, `engine/chat_style.rs`, `client/chat_style.rs`, guild-presage `transfer/style.rs`, guild-ffi `chat_style.rs`, `app/chat_style.rs`, `lib/chat_style.dart`)

A chat can have a colour and a wallpaper, as in Signal: for all chats, for
one server, or for one chat or channel. They're chosen on "Chat color &
wallpaper" (Signal's words and spelling), and only the person who chose
them sees them, on that device. Core has the presets, the rules, the words
and every colour that comes out; the desktop and the phones draw them.

### What Signal does

Read from its source on 18 December 2026.

* **Android and iOS** have 22 chat colours (13 plain, 9 gradients), custom
  ones made with a hue and a saturation (one colour, or two and a
  direction), and "Auto", the colour that goes with the wallpaper: each of
  the 21 preset wallpapers (12 plain, 9 gradients) names one of the 22. A
  photo can be a wallpaper, and be blurred. "Dark mode dims wallpaper" is on
  unless it's turned off: 20% black. All of it is for all chats or one chat,
  each with its reset.
* **Signal Desktop** has the colours only; its wallpapers were taken out.
* A chat colour there is the bubble of what you send.

### What Signal tells us

None of it is in Signal's storage service, so a phone's later changes never
reach a linked device, Signal's own included. The archive is the one place
that has them: what the phone gives when a device is linked with its
history, and Signal's on-device backup. There we read them (`ChatStyle`,
`defaultChatStyle`, `customChatColors`; the photo is an attachment in it),
and they apply only where nothing has been chosen here. We never write
either. Since Signal doesn't sync them, ours don't go to our own other
devices either: a picture that suits a phone needn't suit a desktop.

### What a chat colour is here

Messages here are drawn as Discord's are, without bubbles, so there's no
bubble to colour, and drawing some would be another app. The smallest
honest thing: the colour is on **what's yours in that chat**, your name over
your messages and the Send button (and the tick that saves an edit), in its
threads too. In Signal it's also what tells yours from theirs.

* A role's colour wins over it: that one says something to everybody.
* A gradient fills the button; the name is in its second colour, moved
  towards white or black until it can be read.
* **Auto** is the wallpaper's own colour (a photo's is the one there's most
  of in it), and the theme's where there's no wallpaper. Nobody who chooses
  nothing sees anything change.
* It doesn't colour links, mentions, buttons or the unread marks. Those are
  the theme's, and mean the same in every chat. **Themes stay where they
  are**, under Appearance, for the whole app; this page has nothing that
  Appearance has, and sits beside it.

### Whose choice counts

`Styles`: a chat's own, else its server's, else the one for all chats, the
colour and the wallpaper each for itself. Where something further out has a
wallpaper, a chat can say None. Dimming and blur go with the choice they
were made for. The server's own is ours, since Signal has no servers. A
photo goes when no place uses it: when it's changed or reset, on Delete
Chat, when we leave a group, and when a channel or a server is deleted or
left.

### A photo

Never sent to anyone, and nothing in it but its pixels (`chat_style/
photo.rs`):

* It's decoded with the limits a profile photo has (nothing over 40 MB is
  read), turned upright, brought to sRGB (a Display P3 photo from an iPhone
  would otherwise come out dull) and written anew as a JPEG, so no place,
  time or camera is left.
* No bigger than the screen it was chosen on, 2560 px at most, and a small
  blurred copy beside it (a blur as it's drawn would cost every frame). Both
  together are at most 1 MB.
* Kept in the store, so encrypted as the rest is, and counted under Other in
  Manage storage. A backup carries the choices, and photos up to 16 MB in
  all: sixteen of the biggest there can be.
* Copies in deep colour (below) are made from it when they're first shown,
  and kept in the store too. They aren't in backups or that 1 MB: they can
  be made again, and go when it goes.

### Deep colour

One black veil over a whole wallpaper made its colours mud and a photo
nearly black. So each colour is made darker (lighter, in a light theme)
**on its own** (`chat_style/deep.rs`), in OKLCH: its hue stays, it's as
colourful as the screen can be that deep, and it goes just as far as a
message's own text needs for 7:1 (WCAG AAA). Dark yellow is an olive
nobody chose, so it leans to amber. Words lie right on it.

* A gradient is checked all along, not only at its ends.
* A photo in a dark theme goes towards one dark blue instead, about two
  thirds of the way: pink skies made dark on their own were rust, and under
  the veil they're mauve. What's still too bright gets more of it, just
  enough, so a cloud keeps its shape and snow its blue. Nothing comes out brighter than
  white does, and white comes out at the limit: that's the proof for any
  photo. What's round it is a tint of what it looks like then.
* In a light theme a photo keeps its hues, its dark parts pressed together
  over the limit. Where a choice was between more colour and a sky or a face
  that looks odd, it's less colour.
* Either is done once, pixel by pixel. JPEG and blending move a colour a
  little, so the copy is read back and made again, a touch deeper, until no
  pixel is over.
* The inks (names, times, links, a system line, NEW, role colours) keep
  their hue and get lighter or darker until they have 4.5:1 (3:1 for a line)
  on every ground they can lie on. `ink_tests.rs` tries every preset and
  hard photos, deep and on cards, in every theme, with higher contrast on
  and off.

### The whole screen

It fills the chat's own screen, behind its header, messages and composer
and, on a phone, the system's bars. What's beside it (the lists of channels
and members, a thread, a forum's posts, an age gate) has no wallpaper but
is a tint of its hue. `chat_style/skin.rs` gives a surface for each of the
theme's greys by the theme's own name for it, `over` the wallpaper or
`beside` it: a reaction, a card, code and the composer's box are wells in
its colour. A row that mentions you or is hovered is a wash over it.
On a photo a well could be as light as what's under it, so the composer's
box and a bar's buttons are a step past all that shows through the bar, or in
a light theme white, unless the photo is.

* **Not tinted**: menus, dialogs, sheets, the server rail and settings.
  They're the app's, not the chat's.
* On the desktop `t::on_paper(&look)` and `t::beside_paper(&look)` hold while
  that part is built, and the theme's own functions (`t::muted()`,
  `t::chip()`) answer for it; `t::off_paper()` is for a menu built there. So
  a new kind of row is right without knowing.
* On the phone `Palette.on(context)` has the surfaces of where a widget is
  (`skin.dart`), and the inks are `Palette.current`'s for as long as the chat
  is open: its lists are built lazily, when no guard would hold. The bars
  and buttons of a sheet over it are a shade stronger meanwhile, too.
* Changing chats doesn't flash: a look comes with the chat, and the last
  three photos stay decoded. A photo that isn't waits up to 250 ms on a
  phone, and else comes in over its plain colour.
* Without a wallpaper it's all as it was: core's looks are held to a file
  of what they were (`plain_looks.txt`), and the apps have the theme's own
  colours then, not equal ones.

### Cards

With "Match wallpaper to theme" off the wallpaper is as it is (12% black in
a dark theme: white sand at night is a lamp), in light themes too. Then
words need something under them: a see-through card behind each run of
messages by one person, as wide as its widest, and the header and composer
are bars of the same. It's as see-through as text can have it over the
wallpaper's worst spot, at the least 82% there, which is solid enough to
need no blur.

* The switch is Signal's "Dark mode dims wallpaper", which said neither
  what off looks like here nor that it does anything by day. It maps to it.
* The day's line, NEW, a join and a call have small cards of
  their own. A row that mentions you, is hovered, held or jumped to is
  washed inside its card.
* The card is painted by the messages, each its part of it: they stay the
  list's own children, so a jump finds them.

### How it's drawn

* Behind the chat's whole screen, as high as the window and clipped, so it
  doesn't move or rescale as the keyboard, a reply bar or a panel comes.
* One picture, decoded once at the size it's kept in and drawn under the
  list, which scrolls over it; nothing about it is worked out per frame.
* A swatch is a small chat as it'll look, with the switch as it is and in
  this theme, and the preview stays in view over the choices. Both are
  core's `page`.
* No motion of its own, so reduced motion changes nothing. With the system's
  higher contrast on, everything above goes up a step (10:1, 7:1 and 4.5:1):
  told by iOS and Android 14, and read from macOS, GNOME and Windows as the
  app starts.
* The presets go straight from one colour to the other. Signal's have the
  same two and ease between them in 16 steps.
* **Scrolling**: on the emulator (Pixel, 60 Hz, a profile build, eight
  flings over 150 messages, `wallpaper-perf`, 30 December 2026) a frame's
  median build is 1 to 2 ms with or without a wallpaper. Its median raster is
  3 ms with none, 2.5 to 4.2 ms on a gradient or a photo and 3.6 to 4.3 ms
  with cards. That's from the 16 of 59 rounds with a median under 5 ms: in
  the others the busy Mac had the raster wait for the screen, up to 16 ms at
  the median, wallpaper or not. In the two calmest rounds of each, 3 of 1010
  frames took over 16 ms with none, and 6 of 987 with cards.
