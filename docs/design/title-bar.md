## The desktop's title bar (`app/title_bar.rs`)

The system's title bar said "sigcord" over a rail whose first button was
sigcord's own. The main window draws the bar itself now, and Home (Signal's
own chats) is in it, where the word was: right of the traffic lights on a
Mac, at the left end on Windows and Linux, with
[the faces of who's waiting](app-badge.md) and how many messages. The rail
begins with the servers.

* **The component library's `TitleBar`** does what the system's did: it moves
  the window, a double click does what System Settings says, and on Windows
  and Linux it has the window's buttons. A Linux desktop that won't leave the
  bar to us puts its own over ours, and ours then has no buttons. In a
  browser it's a strip with Home in it.
* **Home takes its own presses** (`occlude`), so a click that slips a little
  opens Home and doesn't move the window. A double click's second press is
  Home's too, though Home is narrower once it's open and the pointer may be on
  the bar by then: it made the window bigger. The rest of the bar is for
  moving it, so little else belongs there.
* **36 points high**, the faces 24. The traffic lights are the system's:
  14 points and 23 apart on macOS 26, set in the bar's middle, and as wide as
  the rail with their margin, so Home starts where the channels do. In full
  screen they're gone, and Home is at the left edge.
* **On a Mac it doesn't zoom** with the app ([zoom.md](zoom.md)), as the
  traffic lights don't (`still`). Elsewhere the window's buttons are ours to
  draw and zoom with everything, and so does the bar around them.
* **The window keeps its name** for the Window menu, Mission Control and
  screen readers.
* **What covers the app** (a picture, stories, the sticker maker, a link code
  from the phone) starts under the bar (`room`), as it did under the
  system's: the window can always be moved and closed. Home can be pressed
  then too, and puts it away, or it would open out of sight. Dialogs dim the
  bar, and moving the window by it still works.
* **Locked, it's empty** (`bare`): no faces, no count, no Home.
* **For the keyboard it's the rail's top**: F6 to the servers lands on Home,
  and ↓ goes on to the first server.

The small windows before it (opening, linking) keep the system's bar.
