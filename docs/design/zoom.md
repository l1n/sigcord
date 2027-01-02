## Zoom on a computer (`guild_core::zoom`, `apps/desktop/src/zoom.rs`, `app/narrow.rs`, `third_party/gpui-pre`)

⌘+ and ⌘− (Ctrl elsewhere) draw everything in the app's windows bigger or
smaller, and ⌘0 at its actual size again. The View menu has the same three
on a Mac, and Settings → Appearance the steps to pick from.

* **Core has the steps and the words**, Discord's: 50, 67, 75, 80, 90, 100,
  110, 125, 150, 175 and 200%. The app applies them.
* **Kept on this computer** (`zoom.json`), not synced: it's about this
  screen and how far it is from you. It's read before the first window
  opens, so nothing is drawn at 100% first.
* **The keys are bindings of the app's**, not the shortcut list's
  interceptor, which steps aside for dialogs and menus: these work whatever
  has the focus. Only an open picture keeps them, for itself. Each is bound
  with and without Shift, as layouts differ in where + and − are, and for
  the number pad.
* **A note says "125%"** for a moment, to screen readers too, also at the
  last step, where the key did nothing else.
* **The phones have none**: they follow the system's text size, which is
  where people set it there. **In a browser** the keys stay the browser's,
  which zooms its own page; the row in Settings works.

### How it's drawn

GPUI has no zoom, only a text size, and most of our sizes are in pixels. So
our copy of it (`third_party/gpui-pre`) multiplies the window's scale factor
by the zoom and divides the window's size by it. GPUI already draws for any
scale factor: text is shaped and rasterised at the display's own pixels, so
it's sharp at every step, pictures are asked for at the size they're shown,
and what it cached for another scale is dropped. What's left is to turn
places and lengths where they cross to and from the system, which counts in
points: clicks, wheels and drops on their way in, the text cursor's place
for an input method and the traffic lights on their way out. The patch's own
notes list them.

The main window's title bar is ours, around a Mac's traffic lights, which
the system draws at one size: there the bar, and Home in it, keep theirs at
any zoom. On Windows and Linux the window's buttons are drawn in the bar too,
so all of it zooms ([title-bar.md](title-bar.md)).

A new place where our code hands the system a length has to be turned too
(`Window::window_zoom`): a window's own frame for a restart is one
(`window_bounds_on_screen`), a wallpaper's size for the display another.

### A narrow window

At 200% a window has half its width to lay out in: the usual one of 1320 by
840 points is 660 by 420 there, and the rail, the channels and the member
list left the chat 108. So parts give way (`app/narrow.rs`), by the width in
the window's own pixels, zoomed or just small. A chat keeps 440. What's
beside it gets narrower first, down to the least it can be made by hand
([navigation.md](navigation.md), The sidebar's width), and then:

* a thread takes the chat's place instead of standing beside it, and what a
  search found goes over it (both under 1072);
* the member list is put away (under 912), and its button or ⌘U brings it
  over the chat;
* the channels take turns with the chat, as on a phone (under 712): the
  arrow in the chat's header or a server in the rail brings them, and
  picking a chat goes to it.

A chat's header under 640 drops the topic, and under 560 has the search box
as a button till it's used, when it takes the name's room; a name that's too
long is cut at any width, and the open search box takes what the rest leaves
of 260. The usual window, 1320, keeps 568 with a thread open, so at 100% it's
as it was. What was open or hidden comes back as it was once there's room. A
chat behind its thread or the channels isn't read: what comes meanwhile waits
for it to be seen (navigation.md, When a chat is read).

A chat's wallpaper is behind all of its pane, however small that is, and a
photo in it covers the pane rather than being scaled by the zoom; message
cards and their corners are zoomed with the messages (chat-colours.md). The
preview on the page where it's chosen keeps a message and the composer in view
in a low window, and leaves out its header.

What has a width of its own in a message (a picture, a video, a GIF with its
star, a voice message, a link's card, a contact) is no wider than the chat or
the thread leaves it (`in_message` in `app/narrow.rs`): 360 of a chat's 440,
279 of a thread's 360, and 24 less on a card. A picture gets smaller, it isn't
cut, and the box that holds its place while it comes is worked out the same
way, so the chat doesn't jump. A GIF starts again at its new size when a
pane's edge is let go, not at each step of the drag.

A word or a link longer than its row breaks at the row's edge, wherever a
message's words are shown (rich.rs), and doesn't run out of a chat or a card.

Zoomed in a window is low too: under 800, menus, cards and dialogs are as
tall as it and scroll, and the lists in them are shorter. A dialog doesn't
bounce at its end there, or the lists in it would never scroll (our
gpui-component's patch).

A window is at least 500 by 400 points, which is what all of this and the
dialogs need. One too small for that at the zoom chosen is drawn as big as
it fits, never under its actual size; made bigger, it follows.
