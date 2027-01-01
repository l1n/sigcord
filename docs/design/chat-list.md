## Long chats on the desktop (`app/rows.rs`, `app/place.rs`)

A frame of the chat made every message it held, up to 600, and a thread all
it has. Each key typed, each step of the wheel and each frame of anything
that moved took as long as that: 54 ms with 400 messages, 112 in a thread of
890. Now it makes the rows in view, a screenful either way, and the few that
something out of sight needs. How many are held no longer matters.

* **An empty box stands for the rest.** Rows next to each other that aren't
  made are one box, as high as they were when they last were; never made, as
  high as rows here are on average. So the list is about as long as it will
  be, and its end, its top and "a page up" are where they were.
* **`Scroll` is the list's handle now**, with GPUI's own methods. Its rows
  are all there are, made or not, so a jump, a page key, a remembered place
  and `is_at_bottom` ask what they asked before. It turns a row into what
  GPUI has for it as the list is drawn.
* **A wrong guess moves nothing in view.** The rows are measured between
  the list's layout and its drawing, and the list is moved by what those
  above turned out to be (`place.rs`, docs/design/navigation.md, Keeping
  your place). It's the same rule as for a picture that grows. A row that
  changed since it was made is a guess as well.
  At the newest that's what stays, also when every row changes at once: a
  narrower window, another zoom, cards. The chat used to end up some way
  above it then.
* **Never an empty view.** A row never made counts for no more than one line
  towards filling the view, so more than enough are made after a jump. Should
  a box still show, the next frame fills it. The tests say none has.

### What's made though it's out of sight

The message with the keyboard on it, or that a menu or a question it opened
gives the keyboard back to, and the next either way; the one being edited;
the one whose emoji picker is open; the first and the newest, where Tab and
F6 come in; and the lines between messages. On a wallpaper with cards, the
rest of a run on the same card, up to 40.

A voice message or a video that plays, and every menu but the picker, are the
app's and not their row's: they go on without it. Words in messages can't be
selected on the desktop, so no selection can be cut short.

Drawing a message did two more things, which are now done for all that are
held once each time they change (`see_held`): asking for its files, which
Signal's servers keep for some 45 days, and noting its super reactions, or an
old one would burst as it's scrolled to.

### Screen readers

While one is on, each message out of sight has a box of its own with its
place in Tab's order and core's words: a reader goes through all that's held,
as it did. One gone to is made and brought into sight.

600 of them take 1 to 2 ms a frame, so all have one. A thread of
thousands would take longer with a reader on, by some 3 µs a message.

### Why not GPUI's `list`

It makes only what's in view, and measures as it goes. But it makes rows
while the list is laid out, after `GuildApp` has drawn: the chat's colours,
the card a row shares with the next, and what a row says to a screen reader
are all known only during that. It takes rows it hasn't measured for nothing,
so whether we're at the newest, how far up we are and where a page ends would
be wrong until all had been. Out of sight it keeps only a row that has the
keyboard. And its place is a row and an offset, where everything here (a jump
held, the place kept, places remembered) counts in pixels.

### Measuring it

`SIGNAL_GUILDS_CHAT_LOAD=400 ./dev shots` says 400 lines in the demo's
#memes and times the chat's frames; `400,thread` in a thread, `400,reader`
with what a screen reader reads kept. `clicks_ui_tests/rows.rs` has a bound
on the rows a frame makes, and what must not change.

On an M3 Mac with people's build settings, old and new in turn, two runs
each, 2026-12-31; before is main at edf6389d. A chat holds 400 of its 890, a
thread all. Milliseconds: the middle one, and the 95th of 100:

| | 50 | 400 | 890 | thread, 50 | thread, 400 | thread, 890 |
|---|---|---|---|---|---|---|
| a step of the wheel, before | 7.3, 9.4 | 53, 59 | 76, 81 | 8.4, 9.8 | 51, 55 | 113, 117 |
| after | 5.2, 7.8 | 8.0, 10.2 | 7.8, 9.9 | 5.3, 7.7 | 8.1, 9.4 | 8.1, 9.2 |
| a frame of something moving, before | 7.7, 10.0 | 53, 57 | 69, 75 | 7.8, 9.4 | 50, 55 | 114, 119 |
| after | 5.2, 7.7 | 5.8, 6.8 | 7.5, 10.8 | 7.0, 9.0 | 8.1, 9.7 | 7.0, 7.9 |
| a key typed, before | 7.7, 10.6 | 54, 58 | 71, 79 | 13, 16 | 99, 104 | 231, 238 |
| after | 6.3, 7.1 | 6.0, 8.1 | 7.8, 9.8 | 8.9, 13.2 | 10.1, 12.1 | 8.6, 12.2 |
| a message came, before | 9.7, 11.5 | 57, 88 | 74, 83 | 11, 13 | 52, 56 | 118, 125 |
| after | 5.8, 6.8 | 7.2, 9.4 | 8.7, 9.6 | 6.2, 7.1 | 5.5, 6.6 | 6.8, 7.7 |
| opened: its first frame, before | 27 | 99 | 58 | 34 | 117 | 209 |
| after | 21 | 17 | 24 | 24 | 33 | 22 |

What's left that grows is core reading every message held again when one
comes: 2.5 ms for 400, 7.5 for a thread of 890, once and not each frame.

### The other lists

Pins and a forum's posts can be hundreds too, and are made the same way
(`app/long.rs`, on the same `Scroll` and `Place`). They're read from the
top, where new ones come in: there nothing is held in place, further down
what's read stays. The row with the keyboard in it and the next either way
are made for Tab, and for a screen reader all are: these rows have buttons in
them, which a stand-in hasn't. A media channel's row is as many tiles as fit
beside each other; covers out of sight are fetched as a chat's files are.
Search shows 50 results at most and the inbox 100, and those are all made.

`SIGNAL_GUILDS_LIST_LOAD=300 ./dev shots` times each of them open, with 300
pins and 300 posts. The same Mac, two runs each in turn, 2026-12-31, before
at f9c94724; the middle one in milliseconds, and the 95th of 100:

| | drawn again, before | after | a step of the wheel, before | after |
|---|---|---|---|---|
| 300 pins | 23, 25 | 8.4, 9.7 | 24, 26 | 8.5, 9.4 |
| a forum of 300 posts | 27, 29 | 7.5, 8.6 | 27, 29 | 8.2, 9.4 |
| the inbox, 100 | 9.2, 11 | the same | 9.2, 10 | the same |
| 50 search results | 7.7, 9.7 | the same | 8.1, 9.0 | the same |
| the window with none of them | 7.4, 9.5 | the same | 8.3, 9.8 | the same |

More than half of the forum's was core, asked for the posts at every frame:
it went through the channel's messages again for each post (15.5 ms, now
0.5). It also had posts of the same millisecond in any order, another at each
frame. The phone's lists were made as they came in sight already, but for a
media channel's tiles, a grid inside a list: that made them all.
