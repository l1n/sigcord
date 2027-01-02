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

**Which pictures changed** (`scripts/shots_against.py`). Nobody looks at
365 pictures before a release, so a card hung half out of the window for six
days in two of them. `./dev shots --against DIR` draws the set, compares it
with the one in DIR (the last release's, say) and lists those that differ,
the biggest difference first; a page has each as it was, as it is, and what
differs. `./dev ci shots BRANCH '*' --against DIR` does the same with a
runner's pictures.

* **No difference** is up to 40 pixels, or a colour off by 16 of 255. What
  differs by itself (above) is at the list's end.
* **Like with like.** A Mac's and Linux's pictures have other letters, and it
  refuses two sizes. A state drawn alone has less in its demo than in a whole
  run (`--only`), so the other set is to be drawn the same way.
* **Fast**, since most files are the same to the byte: only the others are
  read, by macOS (`sips`), on all processors.

| the whole set, 607 pictures | |
|---|---|
| before, others building (load 40 to 60) | 31 min |
| before, load about 20 | 21 min |
| now, load 10 to 18 | 110 and 115 s |
| now, load 40 | 219 s |

Linux and Windows still wait for real.

**What's cut off** (`apps/desktop/src/cut_off.rs`). A control that can't be
got at is a fault in any state: outside the window, or cut off by the box
it's in, where nothing scrolls it back. The demo looks for them itself as it
takes each picture, in the tree that a screen reader gets, and the run ends
with each (`SGCUT`, the state, the control, how far past which side and the
line that makes it) and fails. Words that are cut short aren't found by it,
only what's to be pressed, typed in or pulled.

### One phone picture (`./dev shot --phone`, `mobile/app/shots/`)

The phone's screens used to need an APK (12 minutes: Rust as a release,
with presage) and an emulator, of which there are two for everybody. Most
looks at a screen need neither. `./dev shot --phone NAME` runs the app
itself as Flutter's tests run, on core's library built for this Mac, and
draws what it shows straight to a file.

* **It's the real app and the real core.** The demo's own people and
  messages, through the same calls an Android phone makes, with a phone's
  fonts, emoji and map. Nothing is made up for the picture.
* **Walked as a person would.** `shots/states.txt` has a few steps for each
  state: `tap Members`, `tap Ada`. The words are those a screen reader
  says, in English whatever the language is, so a state also shows that
  its way there works and has labels. `--steps 'tap Members; tap Ada'`
  draws a screen that isn't in the file; a `dump` step says what there is
  to tap.
* **Each state has a demo of its own**, so any can be drawn alone and in
  any order. That takes 300 ms.
* **No waiting.** The app's clock is the test's, so animations and waits
  are over at once. A picture is taken when core has answered every call,
  no picture is being read and no frame is due. After 20 s it gives up and
  names the calls that are out.
* **In another language, text size, screen, theme or system** with
  `--lang en-XA`, `--text 2`, `--size small`, `--theme light`, `--ios`:
  the quickest look at whether longer words fit.
* **Core is built without presage**, unoptimised and incrementally: the demo
  needs no more.

What it can't show: what Android or iOS draw themselves (the status bar,
the keyboard, pickers, permission questions, notifications, widgets), the
camera and video, and how fast or smooth anything is. `--ios` is how
Flutter draws on an iPhone, no more. The emulator stays for those, and for
a last look before a release.

On 2027-01-01 (load 6 to 9, three edits each, from the edit to the picture):
6.5 to 7.4 s after one in Dart, 18 to 21 s after one in core, of which 12 to
14 s build it. Each further state takes 2 to 2.5 s, all 26 a good minute.

