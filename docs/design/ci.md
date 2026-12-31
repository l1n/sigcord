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
  archive.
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
