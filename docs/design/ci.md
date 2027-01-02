## The tests on GitHub (`scripts/ci.py`, `scripts/public.py`, `.github/workflows/tests.yml`)

One Mac ran every branch's `./dev test-all`, one at a time, and branches
waited for each other. GitHub lends a public repository twenty runners for
nothing. `./dev ci push` sends a branch's last commit there, `./dev ci wait`
prints what test-all would have.

The price is that the branch is public while it runs, unfinished as it is.
The owner is fine with that as long as no key and nobody's personal data goes
with it. So the check is the point of this, and the runs are what it allows.

### The check (`scripts/public.py`)

Reads every file of the exact tree that's pushed, in the same process that
pushes it, and refuses on anything it finds. There's no flag to skip it.

* **What it looks for**: private keys in any form (PEM, DER, raw key files,
  an app's stores), tokens and passwords, e-mail addresses, phone numbers,
  exact places, home folders, serial numbers and random ids, Signal links,
  and long random strings nobody has explained. Also inside base64, hex, byte
  arrays and gzip, and in what pictures and videos carry with them (EXIF, text
  chunks), and in names of files.
* **The private list** (`~/.config/sigcord/public-check.txt`, never in git)
  holds what no pattern can know: names, places, groups. A finding is told as
  "a value from the private list, line 4", never by the value: what's
  printed ends up in logs. A list that's missing, readable by others, or
  written so that a line can't match is a refusal.
* **What's allowed** (`scripts/public-allow.toml`) says so per file and value,
  with a reason. A made-up phone number in one test isn't allowed in another
  file, and a key or an archive is allowed by its hash alone. It's read from
  main, never from the branch: a branch can't excuse itself. For the same
  reason `ci push` wants this checkout's check and the branch's `.github` to be
  main's.
* **It can't know everything.** A stranger's name in a comment, or a secret in
  words, passes. The list is where to add what it should have known.

`./dev ci history` looks for the private list in everything GitHub shows: old
commits, pull requests, tags, their messages and file names. Before a release,
and after a line is added.

### What's pushed

One commit: the branch's tree on top of GitHub's main, by `l1n` with GitHub's
no-reply address, "Tests: wt/thing", UTC. Our own history, messages, times and
the Mac's git identity stay here. It goes to `ci/thing`, in place of the last
one, and `wait` takes it off when the run is over.

**Taking it off isn't taking it back.** GitHub keeps a commit no branch has for
a while, maybe for good, and anyone with its id can read it; the run's page
shows the id. What went out once is out, which is why the check comes before
and nothing after it counts as a repair. A key that got through is replaced,
not deleted.

### The runs

* **A run can only read the code.** `permissions: contents: read`, no secrets,
  the checkout keeps no token. Actions are GitHub's own, pinned by commit, and
  every tool is fetched by its checksum (`scripts/ci-setup.sh`), at the
  flake's versions.
* **Only `ci/*` and by hand.** Never for a pull request: those are strangers'
  code, and the caches are ours. No runner of our own either, for the same
  reason.
* **Logs are public.** Nothing prints the environment; the paths are the
  runner's.
* **The same script, the same rule**: `scripts/test-all.sh`, a group per
  runner, with `.config/nextest.toml`, so a flaky test fails its group here
  too. The desktop's is built once and run in three parts from nextest's
  archive. Flutter's runs in two, a test process per core: a file is in one
  of them by how long it takes (`scripts/flutter_parts.py`), and each builds
  guild-ffi for itself, which takes less than handing it over.
* **Only what a change can reach.** `ci push` asks `scripts/changed.py`, as
  `./dev test-changed` does, and writes the groups into the commit's message
  (`only: [core] [flutter]`), which is all a run has from here to go by; the
  workflow only compares it. All of them when in doubt. It's for the edits
  on the way: a test can depend on what no source names, so a branch's last
  push before its report is the whole suite, `ci push --all`, and a merge goes
  by that. **GitHub's own "success" says nothing about it**: a run of one
  group gets the same green mark. `./dev ci status` and `wait` say what was
  left out, and the run's page lists those jobs as skipped.
* **All on Linux.** Its runners are bigger than the Macs (4 CPUs to 3, 16 GB to
  7) and four times as many. What only a Mac can test stays with `./dev
  test-all` before a release: 19 tests of the Mac's updater, and those of
  code only the Mac's app has (its screen picker, `afinfo`, `plutil`).
  There the clock is UTC, the shortcut key is Ctrl and every test is a process
  of its own beside others on one X server. A test that passes only on a Mac
  in California is mended, not left out.
* **Caches** hold what we depend on, compiled, never our own crates, by the
  lockfile's sources, the toolchain and the build settings. GitHub lets a
  branch read its own caches and main's, no other's, so a run by hand on main
  fills them for all. A `ci/*` run saves only when main has none for its
  dependencies, and builds from nothing that once: a cache carried on from
  other versions would only grow. 10 GB in all; GitHub drops the longest
  unread.
* **It takes** 9 minutes with the caches and about 20 without. Flutter's group
  is the longest.
* **What failed is all in what `wait` prints.** The full logs in `build/logs`
  go with the runner, so test-all's own summary has to say why: what a Flutter
  test threw, a build that never got to its tests, a script's test by name.

### What's left for a Mac

`wait` keeps the id of each tree the whole suite passed for, and `./dev ci
passed` says whether this commit's is one of them: the tree, so a merge that
changes nothing counts, and one line more doesn't. Of a tree nobody waited for
it asks GitHub, which keeps each run's: 102's tests took the long way because
its run had been watched with `gh`. Only a run with every job of the suite
passed counts there too. `./dev release-all` asks, says loudly why when the
answer is no, and when it's yes runs `./dev test-all --mac` in place of all of it: the desktop
app's tests, since the Mac's app is another one than Linux's, and of core and
guild-ffi those beside code for Apple's systems (`afinfo` on our voice files,
the Keychain, the Mac's own version). `scripts/changed.py --mac` finds them
in the sources, so a new one is in by itself.

### Pictures (`./dev ci shots`, `scripts/ci_shots.py`)

`./dev ci shots wt/thing '83*,05-*' --lang en-XA` has a runner draw those
states of `./dev shots` and brings them to `build/ci/thing/shots`, while this
Mac does something else. It's for many at once, as all of them in the made-up
language; one picture is here in seconds (`./dev shot`).

* **Pushed like the tests**, through the same check, to `ci-shots/thing`. What
  to draw is in the commit's message, where the runner reads it, and only as a
  list of states and a language's code.
* **The same program**, built with the tests' features from the tests' cache,
  on Xvfb with the processor drawing for the GPU (lavapipe). The parts
  `shots.rs` keeps apart each get a display, a home and a session bus of
  their own, three at once, and the two that play sound a sound server
  (`sound-sink.sh`), since a video keeps time by its sound.
* **What's wrong is said**, as `./dev shots` does: a state that wasn't drawn, a
  wait that gave up, a key that did nothing.
* **The phone app's too**: `./dev ci shots --phone wt/thing 'members,call'`
  draws what `./dev shot --phone` does (edit-loop.md, One phone picture), or
  `all`, and brings it to `build/ci/thing/phone`. It's a job of its own beside
  the desktop's in `shots.yml`, and a push runs one of the two. An app on
  Android itself would take a runner RingRTC from source, core for Android,
  Gradle and an emulator, each time from nothing; system dialogs,
  notifications and the real keyboard stay with the emulator here.
* **The pictures are public** for the day GitHub keeps them, so it's the demo
  and nothing else. What comes back is taken only if it's a PNG with a plain
  name.
* **It isn't the Mac's look.** Linux's window buttons, fonts and Ctrl, one
  pixel to a point, the clock in UTC, and waits that take their time. Good for
  what's on a screen and whether words fit; before a release the Mac's own
  are looked at here (`./dev shots`).
* **It takes** 4 minutes to build and 4 s a state, three parts at once.
