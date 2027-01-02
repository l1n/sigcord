## Build caches and the disk (`scripts/disk.py`, `scripts/gate.py`, `scripts/worktree.sh`)

Several agents build at once, each in a worktree, and the disk filled four
times in a week. `./dev disk` shows where the space is; builds keep it in
budget by themselves.

### What the space is

* **`du` overstates worktrees several times over.** A worktree's caches are
  APFS clones of main's (`cp -c`): they share blocks until one side
  rewrites a file, and `du` counts each shared block once per copy. On
  2026-12-20 `du` said 249 GB for main and three worktrees; on disk they
  were 119 GB, and each worktree held 6 to 13 GB of its own. A worktree
  `du` put at 116 GB held 10. `./dev disk` measures with APFS's own
  figures, a file's private bytes (blocks no clone shares) and its clone
  id, so a shared block counts once.
* **Deleting main's copy frees nothing while a clone lives.** The blocks
  stay until the last clone goes. So what main stops using must go from
  the worktrees too, or every clone keeps it alive.
* **Most of it was dead.** `target-presage` (11 GB, built by nothing but a
  manual script) and `target-ffi`'s debug profiles (17 GB; `./dev apk`
  builds release only) hadn't been built in for six days, and every
  `mobile` or `all` worktree had cloned them. Cargo never deletes a build:
  each change of dependencies, features, toolchain or checkout path leaves
  another copy of the crate (`<profile>/build/<crate>/<hash>/`), and
  Flutter adds a configuration folder (about 50 MB) for every build
  number.
* **Space is used while building, not at the start.** The old gate looked
  at free space once, when a build began. Three builds let in at 16 GB
  then grew together until 5.6 GB was left.

### The sweep (`./dev prune`, `disk.py sweep`)

Deletes build outputs only, never sources, under cargo's locks (a profile
that's building is skipped):

1. **Superseded units.** A unit goes when a newer one exists for the same
   crate, version, kind, profile and features, and it was built more than
   two days ago, unless a unit that stays was built from it: two builds
   both in use can look the same by those (The edit loop). Dependencies
   too, not just our crates. Also what cargo's old layout left (`deps/`, `.fingerprint/`), which cargo 1.100 never
   reads. In main's `target-signal`, which builds only the Mac app, also
   what its newest builds weren't built from: a change of the app's
   features leaves every dependency behind with no newer copy to match (on
   2026-12-24, 6.5 of its 12 GB; 2.4 of them past two days).
   And in the units that stay, **the objects of earlier builds**. An edited
   crate is built into the same unit again, but rustc names a build's
   object files after that build, so each edit of the desktop app left
   another 256 that nothing ever deleted: 148,915 files in all checkouts
   on 2027-01-01. On a Mac a program's debug info stays in the objects it
   was linked from, and it names them: those stay, as do the newest
   build's, and a backtrace still says file and line.
2. **Dead profiles**: nothing built in them for four days. Not the live
   ones, `target-signal/debug` and `target-ffi`'s release profiles, which
   `./dev install` and `./dev apk` keep current and which are slow to
   rebuild; `target-signal` and `target-ffi` are never deleted whole.
3. **Old incremental caches and Flutter configurations**, past the newest.
4. **Idle worktrees**: where nothing was built or committed for
   `SG_IDLE_HOURS` (24), their caches go, but for `target-signal` and
   `target-ffi`, which get only 1 to 3. A finished one's go after half an
   hour: it has commits, main has them all, and nothing in it is
   uncommitted. Never main's. A worktree with a
   build running or waiting, or a process working in it, isn't idle.
5. **All of it together** stays under `SG_CACHES_GB` (150), a block that
   clones share counted once. Not a number of worktrees: a clone costs
   nothing until its worktree builds, and then 10 to 40 GB in a day, so
   six worktrees can be 20 GB or 200. Past the limit, superseded copies go
   after an hour instead of two days, those of the checkout that holds
   most first; then the caches of the worktree idle longest, an hour at
   least, and so on until it fits. What's in use stays, so the limit can
   be passed while many work at once; the gate's floor still holds then.
   With less than `SG_ROOM_GB` (40) free on the disk, whoever took it, the
   limit is lower by what's missing.

A worktree that's kept for later is left alone by all of these: `git
worktree lock --reason paused ../sg-wt/NAME`, and `unlock` to go on with it.
So is any with a build or a shell in it, or a program of its own running.

Whatever a rule says, `Sweep.delete` only takes what's in a cache folder of
one of our checkouts, by its real path, so not through a link that leads
elsewhere. Nothing in `build/` (the APKs) or `target-signal/update/` (the
Mac app and its zips) ever goes, nor a folder that holds them. The zips,
86 MB each, have a rule where they're made: once `./dev publish` has posted
one, `publish-update.sh --published` deletes all but the newest three.

Ages come from build times. This volume sets a file's access time only on
the first read after a write, so there's no cheap record of last use;
deleting something still wanted costs a rebuild, hence the margins.

**A build only ever sweeps its own checkout** (`disk.py after-build`): the
last build's objects at once, since looking for them takes a second and
they're what an edit loop leaves most of, and rules 1 to 3 at most every
ten minutes. Rules 4 and 5 over everything are `./dev prune --whole-disk`,
which is asked for in one place, by what queues the agents' builds, with
`--if-due`: hourly, or every ten minutes while the disk is short. On
2027-01-01 five agents' builds took 15 GB in a quarter of an hour. Only
main's copy of the script does it for real. The first draft ran after any
build in any worktree, and so an uncommitted one, in one worktree, swept
everybody's.

When a build can't fit, the gate sweeps everything by rules 1 to 4, and
harder when nothing else will make room (The gate). `./dev prune` and
`./dev worktree rm` sweep by 1 to 4 too. With `--dry-run` it says what would
go from each checkout, and with `--whole-disk` also why the others stay.

What goes is written down before it's deleted, with the time, the command
that asked, the folder and how much: `~/.config/sigcord/notes/sweeps.log`
(or `SG_SWEEP_LOG`), or main's `build/gate/sweeps.log` without that folder.
If it can't be written, nothing goes. The newest 300 KB are kept. What
went for others' sake, because a build didn't fit or all caches together
were too many, has that reason in its line, and the next build in the
checkout that lost it prints it once: otherwise nobody there would know why
it compiles everything again.

### The gate (`scripts/gate.py`)

Every build, small ones too, is let in against a budget:

    free − (what running builds may still grow) − (what builds queued
    before it expect) − floor  ≥  what this build expects to grow

A build expects to grow its checkout's caches by the most that command
grew them in this checkout over its last two runs (one cold first build
shouldn't hold back the warm ones after it), else in any checkout's last
five, else a default; plus a little outside (Gradle, the emulator). What a
running build may still grow is its expectation less what it has grown so
far, but at least a quarter of it: a holder process measures that now and then (the checkout's private
bytes: about 10 s for an `all` worktree, so seldom), and when the build
ends records it for next time. The floor is 10 GB (`SG_DISK_FLOOR_GB`).

A build that doesn't fit sweeps, then waits its turn, first come first
served, saying what it waits for; it gives up after `SG_GATE_WAIT_MIN`
(240). For the CPU, at most three builds of any kind run at once
(`SG_BUILD_MAX`), and at most two big ones (`SG_BUILD_SLOTS`). Small ones
went in uncounted before: on 2026-12-24 five ran, load 186, a release's
among them, and core compiled in 245 s that takes about 60 s at load 25. Main's own builds, the releases', go before other checkouts'
however late they come. Older copies of the gate, in worktrees
made before it, take the same slots; their builds count with their
command's default.

Waiting helps only while something else can make room: a running build
ends and gives back what it might still have grown, or one ahead goes in
or gives up. On 2026-12-21 a `test-all` waited the full 240 minutes at
12 GB free with nothing running (it needed 8.7 GB and the floor), while
a worktree idle five hours held 13.6 GB: the gate's sweeps took only
worktrees idle a day, and nothing else was going to change. So when no
build runs and none waits ahead, the build sweeps harder, a step at a
time until it fits, cheapest loss first: the caches of worktrees idle 6
hours; build copies superseded an hour ago and profiles unused for a
day, main's too (a superseded copy is wanted again only if its old
inputs come back; that day this step would have freed 18.8 GB, most of
it in main's `target-signal`); then worktrees idle 3, then 1 hour, whose
agents may be back and build from cold. Never sources, never a worktree
with a build running or waiting, never a profile a build holds locked,
and main's caches only with nothing running. If it still doesn't fit, it
says what it needs, what it found and what holds the space (`./dev
disk`), and gives up at once. A waiter of an older gate doesn't sweep
harder, so a build behind one does it for both, but doesn't give up
while it's ahead.

`./dev ui` and `./dev signal` run the app they built in the same
process, so the gate followed it as a build for as long as the app was
open: a slot (`signal`) and a share of the budget, and nothing alone
while it ran. They now tell the gate the build is over (`gate.py
--done`) before they start the app. `./dev mobile-run` still holds both
for its whole `flutter run` session: the build and the session are one
process.

### Worktrees (`./dev worktree`)

* `add` clones only the sets named, and of a cargo folder only its live
  profiles, so a new worktree doesn't keep dead ones alive. A cache main
  lacks comes from the worktree that built it last, so when main's is
  gone the second worktree starts warm from the first instead of
  compiling every dependency again. Cloning holds cargo's lock on each
  profile, so a half-built unit isn't copied.
* **Unchanged files keep their build times.** git writes every file of a
  new worktree with the current time, and cargo rebuilds a crate whose
  sources are newer than its last build, so the first build in a worktree
  used to compile all of our own crates and test binaries again, and store
  them again: 5 to 8 GB and most of the time of a first `test-all`. Now a
  file that's the same as in the checkouts its caches came from gets their
  time; one that differs keeps the new one, and what uses it rebuilds. A
  folder with the same names in it gets its time too: `guild-core-base`'s
  build script watches `words/`, and everything stands on that crate.
* **A cloned build goes by its own worktree's files.** Cargo notes the files
  a crate was built from, and those outside the crate's folder (`#[path =
  "../…"]`, an asset in `include_bytes!`) with their whole path: the other
  checkout's. An edit to this one's went unseen. They're rewritten to this
  worktree's, and a crate with the other's path compiled into it
  (`env!("CARGO_MANIFEST_DIR")`, in tests that read their own sources) is
  built again.
* **main builds after a merge** (`./dev warm`). A clone is as good as what
  it's cloned from. Since GitHub runs the tests, nothing built in main any
  more, so each new worktree began with everything merged since main's last
  build, 12 minutes of it. `warm` builds what `test-all` and `./dev shot`
  run and runs none of it, one group after the other and not on battery.
  Nobody waits for it, so it goes last (`gate.py --last`): behind every
  build that waits, whenever that one came, and it asks again for each step
  (core, the desktop's tests, the app, mobile). It held a place for 23
  minutes on 2027-01-02 while four builds waited.
* **Cargo's ids are the same in every worktree.** That wasn't enough by
  itself: on 2027-01-01 `warm core desktop` as a new worktree's first build
  compiled 42 crates in 20.8 min, cloned from a warm checkout (load 122
  falling to 25), and 94 in 20.6 from main as it was (load 50 falling to 7).
  What takes the time is GPUI and our own crates, and both built those:
  cargo's id of a crate has its path in it, from the workspace's folder if
  it's inside that, else from the root of the disk, and to the desktop's
  workspace they're all outside. So `apps/desktop` has links in it
  (`repo/crates`, `repo/third_party`, …), and its manifest names our crates
  through those: a clone finds every one. The next day, the same from a warm
  checkout: 3 crates in 129 s (load 23 falling to 10), 27 s to make the
  worktree before that and 5 s for a picture after.
  `mobile/rust` has such a link for `third_party` alone (not timed):
  `guild-presage` is built in both workspaces, and its `../../../crates` is
  inside the desktop's links but outside the phones' folder.

  When the links are wrong, cargo builds nothing and says so:
  * `failed to read …/repo/crates/…/Cargo.toml`, with `No such file` or `Not a
    directory`: the links are gone, or came as plain files (an archive, a git
    without them). `git checkout -- apps/desktop/repo mobile/rust/repo`.
  * `package collision in the lockfile`, or `different source paths depending
    on the build target`: a manifest names one of our crates by `../../`. To
    cargo that's another crate. Name it by `repo/…`; `test_gate.py` says
    which, also where nothing collides and it would only be slow.

  An edit here shows here and nowhere else (`test_gate.py`, with cargo
  itself). If one doesn't, or something never written here does, the clone is
  at fault: `rm -rf apps/desktop/target` in that worktree, and its next build
  starts from nothing (20 minutes). Then tell whoever looks after the scripts.
* `rm` frees everything the worktree held alone, then sweeps.

### The edit loop

What an edit costs, and what was done about it (2026-12-24).

* **`./dev test-changed`** runs only the tests this branch's changes can
  reach. `scripts/changed.py` works it out from the sources at each run:
  crates by their path dependencies, files read across crates (vectors,
  Dart sources, assets) by the `../` paths in the code, a crate's own
  `tests/NAME.rs` as just that binary. It says why for each file. What it
  doesn't know, and whatever builds the tests, runs everything. It builds
  exactly as `test-all` does, with the same crates and features named, and
  filters what runs: naming fewer crates would resolve features
  differently and build a second copy. It isn't the suite: `test-all` runs
  before a merge.
* **`test-all` builds incrementally**, like every other command (it turned
  that off to save disk).
* **The desktop's tests and demo take `apps/desktop/dev-loop.toml`**, which
  leaves `guild-core` unoptimised. It isn't a member of that workspace, so
  the setting for dependencies, `opt-level = 2`, reached it, and each edit
  in core cost about 230 CPU seconds there. The desktop's tests take about
  17 CPU seconds more for it. The app people get is built from Cargo.toml
  alone, as before.
* **One copy of what two commands both want.** The Flutter tests load the
  `libguild_ffi` that the mobile group's `props` test builds, instead of a
  build of their own without presage. And `guild-ffi` no longer lists
  `staticlib`: only iOS links one, and asks for it by name, while every
  test build wrote 600 MB of it.
* **`at_rest`'s own unit tests don't flush** (`at_rest/unflushed.rs`). On a
  Mac every flush waits for the whole drive, one at a time for the whole
  machine; those tests took nine tenths of their time doing it. The power
  cut tests use a made-up disk that knows what was flushed, and the tests
  in `tests/` flush for real.
* **The sweep deleted builds in use.** Rule 1 went by crate, version and
  features. A `cargo check` of the desktop from the repo's root uses the
  root's toolchain, and those newer units made the desktop's own, built by
  its pinned one, look superseded: two days later all of its dependencies
  went, and 2,180 CPU seconds of building came back. Two commands' feature
  sets do the same, and a few units are enough: what was built from a
  deleted one is rebuilt too (14 build scripts' outputs and some 70
  libraries gone had mobile compile 208 crates in release 76). Now what a unit
  that stays was built from stays too (`disk.needed`, from cargo's
  fingerprints). `./dev release-all` builds the desktop with its own
  toolchain.
* **Core's tests are two programs, not sixty** (`tests/it`,
  core-crates.md): after an edit in core they build in 7 CPU seconds for 85.

* **`./dev release-all`** (`scripts/release.py`) is a release of main in
  one command: the tests, then side by side the Mac app, the emulator's
  tests and APK, and the bot's tests, and last, with `--yes`, the
  publishing, so nothing is out before everything has passed. The Mac
  build and the bot's tests no longer add their three minutes to the
  emulator's ten. It starts only if there's room for every build still to
  come: release 76's last test was refused for 1.4 GB, with the Mac app
  already out. Run again on the same commit, it goes on from the step that
  failed, one the gate refused too.

Not done:

* **Several Dart test files in one run.** `flutter test` compiles its 94
  files one after another. Four bundles took half the CPU (147 s for 302),
  but a file's statics leak into the next: six tests failed on a cached
  folder.
* **A lower optimisation level for the desktop's click sweeps.** 94% of
  their time is GPUI drawing, already optimised.

### What we didn't do, and why

* **One shared build folder per workspace** (`build.build-dir`, stable
  since cargo 1.91). Cargo names a crate inside the workspace by its path
  relative to the workspace root, so `guild-core` in two worktrees gets the
  same unit: they rebuild over each other, and one can link or run the
  other's code (see Numbers). Cargo also locks the whole build folder
  for a build (finer locking is unstable), so builds in different
  worktrees would take turns. And dependencies are shared already: the
  clones share their blocks.
* **sccache.** Saves compile time, not disk: every worktree still gets its
  own copy of each output, plus the cache. And only where nothing is
  built yet: a new worktree's clone already has every dependency compiled,
  for no disk (a clone shares its blocks). What rebuilt them were the
  sweeps (The edit loop). It can't cache incremental builds, so our own
  crates gain nothing, and the two toolchains share no entry.
* **One feature set for every command** (`resolver.feature-unification =
  "workspace"`), so `./dev test` and `./dev test-all` share their units:
  unstable on 1.100.
* **Gradle's build cache.** Each project still gets its own outputs.
* **Smaller artifacts.** Already done before this: our crates build with
  `debug = "line-tables-only"`, dependencies with `debug = false`. What a
  test run adds now is mostly test binaries (in the root workspace 64 of
  them, 1.0 of 1.5 GB), one per test file, each linking all of
  `guild-core`.
* **Merging those test binaries into one per crate.** See The edit loop.

### Numbers

Measured on 2026-12-20, cargo 1.100.1, with three to five other agents
building (load average 100 to 190), so times are noisy.

* Footprint of main and its worktrees: `du` 260 GB, on disk 98 GB
  (21 own, 77 shared). A dry-run sweep: 0.7 GB freed for certain, up to
  31 GB once no clone holds them (dead `target-presage` and `target-ffi`
  debug profiles, 36 old Flutter configurations per checkout).
* A fresh `all` worktree's first `test-all`, before (old `worktree add`):
  * main's desktop cache half rebuilt when cloned: own bytes +7.8 GB,
    `test-all` 1671 s (desktop compiled 397 crates).
  * main's caches complete: +4.8 GB (root 1.7, desktop 0.5, mobile 2.4,
    Flutter 0.1), `test-all` 298 s after 611 s waiting for a build slot;
    it compiled all of our own crates again (5, 6 and 6 per workspace).
    A second worktree is the same again: each clones main.
* After (keeping build times), checked with a rustc wrapper that compiles
  nothing and lists what cargo asks for: the root workspace's `test-all`
  build wants nothing (was 5 crates); desktop and mobile want `guild-core`
  and what depends on it, because main's caches held `guild-core` only as
  built for other commands, not `test-all`'s variant. Once main has run
  `test-all` on its head, a new worktree's run should compile nothing
  (not yet measured).
* One shared `build-dir` for two copies of a workspace: a member crate
  got the same unit in both, and the second copy ran the first one's test
  binary, with the first one's code, without rebuilding.

### The build server

`./dev linux` and `./dev windows` build on a Linux server that has other
work, in one target folder for every worktree. Nothing swept it: on
2026-12-22, after a day of four agents' builds, it held 53 GB of a disk
that was 96% full. So each run now ends with the Mac's own sweep over it
(`disk.py sweep-target`, sent over ssh, `tidy` in `desktop-port.sh`),
still under the server's lock, with a cap (`SG_BUILD_CAP_GB`, 12): what's
superseded for a day or unused for two goes as on the Mac; over the cap,
everything superseded, then the profiles longest unused. No incremental
caches there (14 GB of the 53, and each run is another tree). A passed
end-to-end update test deletes its packages, and `package` its copy once
fetched. A sweep that can't be done says so and fails nothing.
