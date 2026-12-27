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
* **Auto** is the wallpaper's own colour, and the theme's where there's no
  wallpaper or it's a photo. Nobody who chooses nothing sees anything
  change.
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

### Readable on anything

The words lie on the wallpaper itself, so core decides what's between
(`chat_style::ink::look`), for the theme that's on:

* **The scrim**: black in a dark theme, white in a light one, just as much
  as a message's own text needs for 7:1 at the wallpaper's worst spot (WCAG
  AAA). The worst spot of a photo is the brightest (or darkest) red, green
  and blue anywhere in it, found when it's made: a little more careful than
  any one pixel of it. "Dark mode dims wallpaper" is under that, so turned
  off it changes a wallpaper that was dark already and never what can be
  read.
* **The inks**: names, times, links, a system line, the day's and NEW's
  lines and role colours keep their hue and move towards white or black
  until they have 4.5:1 there (3:1 for a line).
* `ink_tests.rs` tries every preset and hard photos (white, black, noise and
  others), dimmed or not, in all six themes, with the system's higher
  contrast on and off; without the scrim, or with the theme's plain inks, it
  fails.

#### Washes

What's behind some words only (a message under the pointer, one that
mentions you, one jumped to, a mention's or a role's pill) is see-through on
a theme's own pane. On a wallpaper it's opaque, over the theme's own chat
colour: exactly what it looks like without one, and tested there already.
Cards, reactions, code and the composer always were. Nothing that's words is
faded on a wallpaper: imported history isn't paler, and an unsent message is
in the quiet ink.

* On the desktop `t::on_paper(&look)` holds while the message list is built,
  and the theme's own functions (`t::muted()`, `t::role_color()`) answer for
  the wallpaper. So a new kind of row is right without knowing.
* On the phone `Palette.current` is that for as long as the chat is open:
  its lists are built lazily, when no such guard would hold. The quiet
  text of the bars around the chat is a shade stronger meanwhile, too. Its
  green and yellow stay as they are: here they're under white words more
  than they're words.

### How it's drawn

* Behind the message list only, as high as the window and clipped, so it
  doesn't move or rescale as the keyboard, a reply bar or a panel comes. A
  thread's pane and a forum's list have none; the colour is in both.
* One picture, decoded once at the size it's kept in and drawn under the
  list, which scrolls over it; nothing about it is worked out per frame.
* No motion of its own, so reduced motion changes nothing. With the system's
  higher contrast on, everything above goes up a step (10:1, 7:1 and 4.5:1):
  told by iOS and Android 14, and read from macOS, GNOME and Windows as the
  app starts.
* The presets go straight from one colour to the other. Signal's have the
  same two and ease between them in 16 steps.
* **Scrolling** stays smooth: on the emulator (Pixel, 60 Hz, a profile
  build, eight flings over 150 messages, `wallpaper-perf`), a frame's median
  build is 0.5 to 0.8 ms with or without, and its raster 1.1 ms with no
  wallpaper and 1.6 to 1.7 ms on a photo; none took 16 ms. (On a busy Mac the
  emulator's raster waits for the screen, 16 ms at the median, wallpaper or
  not.)
