## From an edit to a picture (`./dev shot`, `apps/desktop/src/shots/parts.rs`)

Most changes are looked at many times before they're right, so what
counts is the wait between an edit and seeing it. What tests cost is in
build-disk.md, The edit loop.

Measured 2027-01-01, load 24 to 29 (others' builds): a line changed in
`threads.rs` to its picture took 15, 16 and 19 s, 2 to 3 of them the
picture; the rest is building. Before, a late picture came 13 to 16 minutes after
the build.

### One desktop picture

`./dev shot NAME` builds the desktop app and draws the states that NAME
gives: a whole name (`29-polls`), its number (`29`), a word in it
(`polls`), or several with commas. The demo opens and the first picture is
there about three seconds later.

* **The flow is in parts.** `shots.rs` plays one long session, each state
  where the last left off. So a late state waited for the three hundred
  before it, a quarter of an hour on a busy computer. Now each stretch of
  it is a part, `if at("polls", "memes", …)`. A run of a few states plays
  only the parts those are in, each from its own channel with nothing open
  over it.
* **A part says what it can't do without** (`NEEDS` in `parts.rs`): the
  audit log needs the bans that two parts before it make. Everything a
  state shows must come from its own part or one named there. To see that
  it does, draw it alone.
* **The full run is as it was:** `at` answers yes and does nothing.
* A step that opens a chat that isn't there says so in
  `apps/desktop/shots.log`: a part that needs another shows up that way.
* **Alone, there's less behind it.** The chat under a dialog has fewer
  messages, and channels that other parts make aren't there.
  `./dev shots --only NAME --walk` plays everything before it, as the full
  run does.
* **A new state** goes in the part it belongs to, or in a new one. A test
  fails if a state is in no part or a part needs one that plays later.
  What's in a part isn't indented, so putting one round some states
  doesn't clash with everyone else's changes to them.

### No waiting in the pictures (`shots/clock.rs`, on a Mac)

The shots wait as a person would: "600 ms, then look". There are some 700
such waits, and a toast, an upload or a search really does need its moment
to pass. Taken by the computer's clock they were a third of a run on an
idle computer, and on a busy one still too short now and then: a picture of
"Loading…" in place of the video.

So a run keeps a clock of its own. It stands still while anything of the
program computes, and when nothing does it goes straight to whatever is due
next. Every wait then ends with its work done, however slow the computer,
and costs nothing more.

* **Nothing in the app knows.** `Instant`, `SystemTime`, GPUI's timers and
  tokio's all ask the system by a few C functions; a build with the
  `screenshot` feature has its own of those, which pass everything on
  unless it's a shots run. The app people get is built without.
* **What counts as work:** a thread that runs, a job on one of the system's
  queues (the graphics card and the font server answer inside one), and a
  program we started. A wait for anything else, a server say, isn't seen;
  the demo has none.
* **A limit, not a longer wait.** After 30 s of work in one moment the run
  goes on, and the log says what was still at it: `the shots' clock stood
  for 30 s and goes on without …`. Over a second is logged too, to find
  what's slow.
* **What the clock can't see**, such as the system's video decoder, a
  program of its own: `until_there` draws in real time until the thing is
  there, and after 30 s names what never came. A video doesn't stand still
  with the clock, so one that ends the view at its end is held for its
  picture. `./dev shots` ends with all
  such lines, with what wasn't drawn and the keys (91 and up) that did
  nothing, and fails.
* **Real time where it's needed**, `let _real = clock::real();`: the system
  plays the videos and sounds of 94, 96 and 97, which doesn't wait for us.
* **Measuring** needs real time as well, so the SGPERF lines only come with
  `SIGNAL_GUILDS_SHOTS_CLOCK=real`.

**The same twice.** The demo of a shots run is the same each time
(`demo::same_each_run`): its people's and groups' ids come from their names,
since colours and orders go by them, and every label says 2:05 PM. Each part
starts on a round 20 s with the last one's toasts gone, so what moves is as
far along. The person's mouse isn't seen, and temporary files are in a
folder of the run's own, as two runs with the same ids would take each
other's. So two runs can be compared by pixel. Of three runs of one build,
each two had 464 to 524 of the 607 pictures the same to the pixel. The
others differ by themselves, mostly in a word or an icon:

* names with the time in them (a pasted picture, the debug log), and random
  codes (an invite, a webhook's address, a recovery key);
* video, and a map caught while it zooms or turns;
* what happened in the same moment, in the order it came: two reactions, two
  reports, two people called Theo. One such, a channel with something unread
  in it or not, is in the corner of 45 pictures.

The parts kept apart run four at once on a Mac.

| the whole set, 607 pictures | |
|---|---|
| before, others building (load 40 to 60) | 31 min |
| before, load about 20 | 21 min |
| now, load 10 to 18 | 110 and 115 s |
| now, load 40 | 219 s |

Linux and Windows still wait for real.
