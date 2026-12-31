## Core is eight crates (`crates/guild-core*`)

guild-core had grown to 120,000 lines in one crate, the unit Rust compiles
at a time: a line changed in the friend map had the calls, the store and
every test built again, by one process of 2.8 GB. It's now eight, each
built on those above it in this list:

| Crate | What's in it | Built on |
|---|---|---|
| `guild-core-base` | What needs no Signal and no files: ids, the server document and its rules, words | |
| `guild-core-files` | What we keep on disk and play: encryption at rest, media without its metadata, voice and video | base |
| `guild-core-signal` | What a Signal connection needs: the `Backend` trait, what it sends and gets, the outbox | files |
| `guild-core-screens` | What the apps draw: views, menus, pages, drafts | signal |
| `guild-core-friends` | The friend map | signal |
| `guild-core-calls` | Calls: links, the stage, what each side shows | screens |
| `guild-core-engine` | The state machine, the store and search | calls |
| `guild-core` | `Client`, the mock network and the demo | engine, friends |

* **Apps still use `guild_core` alone.** Each crate gives everything below
  it (`pub use guild_core_signal::*` in its lib.rs), so `crate::ids::Aci`
  is the same in every one of them, and `guild_core::ids::Aci` in the apps.
  Where a module sits can change without its users changing.
* **What needs less takes less.** guild-keystore is built on files, and
  guild-presage and guild-signalcli on signal, so an edit in the engine or
  a screen doesn't build them again. guild-presage and guild-keystore have
  that crate under the name `guild-core` (`package =` in their Cargo.toml).
  Presage's tests take `Client` and the store from `guild_core_all`.
* **Log filters are as before**: they go by how a name begins, so
  `guild_core=debug` is all eight.

### Where a new module goes

In the lowest crate that has what it uses, by the table: a new menu's words
are base's, a menu that reads `views` is screens'. Two more things decide:

* **It uses one thing from higher up.** Move that thing down if it's small
  (a constant, a plain type, a function on plain types). Otherwise split
  the module: its types stay low, and the part that needs more is under a
  module of the same name in the higher crate, which gives the rest too
  (engine's `switcher.rs` is screens' `switcher` and its own `items`).
  Users see one module.
* **It'll be edited every day and only one crate uses it.** Then beside its
  user: an edit in base builds all eight.

An `impl` has to sit with its type or its trait. `pub(crate)` is now one of
these crates, so what another uses is `pub`; that doesn't make it something
for the apps. A feature an app turns on (`video`, `cutout`) is guild-core's,
which passes it on to the crate that has it.

### Tests

Unit tests sit in the file they test, in its crate; one that needs a higher
crate goes there, as an `at_rest` test with a real store is in core's
`tests/`. Tests on the mock network are `crates/guild-core/tests/it/NAME.rs`
with its `mod NAME;` in `tests/it/main.rs`, all one program: each of the 60
files used to be one, and linked all of core. `stages.rs`, a third of them
all, is still its own. What they share is `tests/support`, and proptest's
seeds are in `tests/proptest-regressions`.

`./dev test --test NAME [FILTER]` runs one file's, `./dev test` all eight
crates', and `./dev test-changed` what a change reaches.

### What it gained

On an M-series Mac with nothing else building, after one line changed: until that crate's own unit tests have run, the desktop's debug
build is linked, or all of core's tests are built. Seconds, and CPU seconds
in brackets:

| One line changed in | Its unit tests, before | now | The desktop, before | now |
|---|---|---|---|---|
| `store` (engine) | 6.0 (7.5) | 1.9 (3.0) | 13.3 (13) | 8.2 (9.5) |
| `engine` (engine) | 5.6 (6.4) | 1.3 (1.9) | 13.3 (13) | 9.2 (10) |
| `client` (core) | 6.1 (6.7) | 1.8 (2.1) | 12.9 (13) | 7.5 (8.9) |
| `friend_map` (friends) | 9.0 (11) | 2.8 (6.1) | 13.9 (13) | 8.4 (9.4) |
| `clean_media` (files) | 16.2 (15) | 11.5 (10) | 15.1 (13) | 12.3 (14) |
| `fmt` (base) | not measured | 1.0 (1.3) | not measured | 13.2 (15) |

All of core's tests built after an edit in `client`: 20 s (84) before, and
3.7 s (7) now, most of it from there being two test programs; after one in
base, 10 s (23).

So a quiet Mac was already quick, 6 to 9 s after most edits, and there are
only seconds to win on one: `clean_media`'s own tests take 10 s to run, and
an edit low down costs the desktop what it always did. The gain is in work
and memory, which is what counts when several checkouts build at once.

Core and its tests compiled from nothing take 363 CPU seconds for 457, and
the biggest compiler 1.2 GB for 2.6 (core's test program; the crates
themselves are 0.3 to 1.0 GB each).

The Mac app as people get it is 2.6% bigger (165 MB for 161, stripped):
each crate makes its own copy of the generic code it uses.

The desktop is the next one: a single crate of 104,000 lines, so any edit
in core or in it costs its 9 CPU seconds and a process of 1.6 GB.

### Carrying a branch over

`scripts/split-core.py` made the move, and nothing else is in that commit,
so it can do the same to a branch from before:
`scripts/split-core.py carry wt/NAME` leaves the branch as it is and makes
`split/NAME`. Its own help says what to do when it names clashes. Delete
the program, and this section, when no such branch is left.
