## From an edit to a picture (`./dev shot`, `apps/desktop/src/shots/parts.rs`)

Most changes are looked at many times before they're right, so what
counts is the wait between an edit and seeing it. What tests cost is in
build-disk.md, The edit loop.

Measured 2027-01-01, load 13 to 18 (others' builds): a line changed in
`threads.rs` to its picture took 19, 22 and 16 s, 5 of them the picture;
the rest is building. Before, a late picture came 13 to 16 minutes after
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
