"""Build caches and the disk: what they really take, and keeping them small.

./dev disk (the report), ./dev prune (the sweep) and scripts/gate.py
(measuring builds, sweeping before it makes one wait) use this. Why it
works this way: docs/design/build-disk.md.

The space goes to cargo's and Flutter's caches (CACHES) in main and in each
worktree. A worktree's are APFS clones of main's: they share blocks until
one side rewrites a file, so `du` counts each shared block once per copy
and overstates them several times over. This measures with APFS's own
figures instead: a file's private bytes (blocks no clone shares) and its
clone id.

The sweep deletes build outputs only, never sources:
1. Superseded units. Cargo keeps every build of a crate it ever made,
   one folder each (<target>/<profile>/build/<crate>/<hash>/), and never
   deletes one. A unit is superseded when a newer one exists for the same
   crate, version, kind, profile and features (a dependency, the toolchain
   or the checkout's path changed since); it goes once it was built more
   than UNIT_HOURS ago, unless a unit that stays was built from it (two
   commands' builds of one crate can differ only in that: needed()). In
   target-signal, which builds only the Mac app, also what its newest
   builds weren't built from (left_behind()). Also cargo's old layout
   (deps/, .fingerprint/, build/<crate>-<hash>/), which cargo 1.100 no
   longer reads. And in the units that stay, the objects of earlier builds
   that what's there wasn't linked from, whatever their age
   (old_objects()).
2. Whole profiles (target/debug, target-ffi/<triple>/debug, ...) where
   nothing was built for PROFILE_DAYS, except LIVE ones, which ./dev keeps
   current and which are slow to rebuild.
3. Incremental caches and Flutter's per-configuration caches
   (.dart_tool/flutter_build/<hash>: one per build number) not written for
   UNIT_HOURS, past the newest few.
4. With --idle-hours, the caches of worktrees where nothing has been
   built for that long (never main's). target-signal and target-ffi are
   never deleted whole, anywhere: they get only 1 to 3. The same for a
   finished worktree, all of whose commits are in main, after half an
   hour.
5. All checkouts' caches together past CACHES_GB, a block that clones
   share counted once, or past what leaves ROOM_GB free: 1 to 3 again with
   an hour's margin, then the caches of whichever worktree has been idle
   longest (an hour at least), until they're under (hold_to()). Only
   with --whole-disk, and only main's copy of this script does it.
Whatever the rule, nothing goes but what's in a cache folder of a checkout
of ours, nothing of NEVER (may_go()), and only after a line in the log of
sweeps has said so (note()). gate.py passes shorter ages and idle hours when a build can't fit and
nothing else will make room (docs/design/build-disk.md, The gate).

Ages are build times (mtime), or a later first read: this volume sets a
file's access time only on the first read after a write, so there's no
cheap record of last use. Deleting something still wanted costs only a
rebuild, hence the margins. It takes cargo's locks on a profile before
touching it and skips one that's building, so it never deletes from
under a build.

Usage:
  disk.py report [--main MAIN]          who uses what (./dev disk)
  disk.py sweep [--main MAIN] [--only CHECKOUT] [--idle-hours H] [--dry-run] [--quiet]
  disk.py sweep --whole-disk [--if-due] [--dry-run] [--quiet]   all five rules, over everything (whole_disk())
  disk.py sweep-target DIR --cap-gb N   one cargo target folder, kept under N GB
                                        (the build server's: desktop-port.sh)
  disk.py after-build CHECKOUT [--main MAIN]   what ./dev does after a build (after_build())
  disk.py measure CHECKOUT              private bytes of a checkout's caches
  disk.py clone SRC DST                 clone a cache folder, leaving out dead profiles
  disk.py source REL ROOT               the checkout to clone cache folder REL from
  disk.py mtimes DST SRC...             give DST's unchanged files their build-time mtimes
"""

import argparse
import contextlib
import ctypes
import ctypes.util
import fcntl
import filecmp
import glob
import json
import os
import re
import shutil
import stat
import struct
import subprocess
import sys
import time

# Cargo target folders, relative to a checkout.
CARGO = [
    "target",
    "apps/desktop/target",
    "apps/desktop/target-signal",
    "mobile/rust/target",
    "mobile/rust/target-ffi",
    "mobile/rust/target-presage",
    "fuzz/target",
]
# Flutter's, Gradle's and SwiftPM's.
FLUTTER = [
    "mobile/app/build",
    "mobile/app/.dart_tool",
    "mobile/app/android/.gradle",
    "mobile/app/ios/ScreenShare/.build",
]
# ./dev's own outputs (APKs, logs, records): measured, never swept.
OUTPUTS = ["build"]
CACHES = CARGO + FLUTTER + OUTPUTS

# Never deleted whole, in main or any worktree: the presage desktop build
# (./dev install) and the mobile Rust libraries (./dev apk, release).
KEEP = {"apps/desktop/target-signal", "mobile/rust/target-ffi"}
# Profiles ./dev keeps building, kept however long they sit unused.
LIVE = {
    "apps/desktop/target-signal/debug",
    "mobile/rust/target-ffi/release",
    "mobile/rust/target-ffi/aarch64-linux-android/release",
    "mobile/rust/target-ffi/aarch64-apple-ios/release",
    "mobile/rust/target-ffi/aarch64-apple-ios-sim/release",
}
# Nothing in these is ever deleted here, by any rule: what a release made
# (the APKs, the Mac app and its zips), and ./dev's records.
NEVER = ("build", "apps/desktop/target-signal/update")
# Profiles where only the Mac app and what goes with it is built.
ONE_APP = {"apps/desktop/target-signal/debug"}
UNIT_HOURS = 48
PROFILE_DAYS = 4
FLUTTER_KEEP = 3
LOG_BYTES = 300_000
IDLE_HOURS = float(os.environ.get("SG_IDLE_HOURS", 24))
FINISHED_HOURS = 0.5
# What all the checkouts' caches may take. A clone costs nothing at first,
# and 10 to 40 GB once its worktree has built for a day.
CACHES_GB = float(os.environ.get("SG_CACHES_GB", 150))
HOLD_HOURS = 1
# And less than that when so much isn't free: a few agents' builds can take
# 15 GB in a quarter of an hour.
ROOM_GB = float(os.environ.get("SG_ROOM_GB", 40))
LOCKS = (".cargo-lock", ".cargo-build-lock", ".cargo-artifact-lock")

# --- APFS sizes -------------------------------------------------------------

_libc = ctypes.CDLL(ctypes.util.find_library("c"), use_errno=True)


class _AttrList(ctypes.Structure):
    _fields_ = [("bitmapcount", ctypes.c_ushort), ("reserved", ctypes.c_uint16),
                ("commonattr", ctypes.c_uint32), ("volattr", ctypes.c_uint32),
                ("dirattr", ctypes.c_uint32), ("fileattr", ctypes.c_uint32),
                ("forkattr", ctypes.c_uint32)]


# getattrlist(2): ATTR_CMNEXT_PRIVATESIZE (off_t) and ATTR_CMNEXT_CLONEID
# (u_int64_t), asked for with FSOPT_ATTR_CMN_EXTENDED | FSOPT_NOFOLLOW.
_ATTRS = _AttrList(5, 0, 0, 0, 0, 0, 0x8 | 0x100)
_BUF = ctypes.create_string_buffer(64)


def _private_and_clone(path):
    # The build server's Linux has no clones: every block is the file's own.
    if not hasattr(_libc, "getattrlist"):
        return None
    if _libc.getattrlist(path.encode(), ctypes.byref(_ATTRS), _BUF, 64, 0x20 | 0x1) != 0:
        return None
    return struct.unpack_from("<qQ", _BUF.raw, 4)


def sizes(top, families=None):
    """(private, allocated) bytes of the files under top. A file's private
    bytes are those no clone shares; with `families`, a dict, the shared
    part of each clone family is noted there (clone id -> bytes) so that
    several trees can be totalled without counting a block twice."""
    priv = alloc = 0
    one = [(os.path.dirname(top), [], [os.path.basename(top)])] if os.path.isfile(top) else None
    for d, _dirs, files in one or os.walk(top):
        for f in files:
            p = os.path.join(d, f)
            try:
                st = os.lstat(p)
            except OSError:
                continue
            if (st.st_mode & 0o170000) != 0o100000:
                continue
            a = st.st_blocks * 512
            alloc += a
            r = _private_and_clone(p)
            if r is None:
                priv += a
                continue
            priv += r[0]
            if families is not None and a > r[0]:
                families[r[1]] = max(families.get(r[1], 0), a - r[0])
    return priv, alloc


def measure(checkout):
    """Private bytes of a checkout's caches: what deleting them would free,
    and what a build there has added since it started."""
    return sum(sizes(os.path.join(checkout, c))[0] for c in CACHES if os.path.isdir(os.path.join(checkout, c)))


def gb(n):
    return f"{n / 1e9:.1f} GB"


# --- checkouts --------------------------------------------------------------

def git(path, *args):
    return subprocess.run(["/usr/bin/git", "-C", path, *args], capture_output=True, text=True, check=True,
                          env={k: v for k, v in os.environ.items() if k not in ("DEVELOPER_DIR", "SDKROOT")}).stdout.strip()


def git_common_main(path):
    """The main checkout of the repository `path` is in."""
    try:
        return os.path.dirname(git(path, "rev-parse", "--path-format=absolute", "--git-common-dir"))
    except (OSError, subprocess.CalledProcessError):
        return path


def worktrees(main):
    base = os.environ.get("SG_WORKTREES") or os.path.join(os.path.dirname(main), "sg-wt")
    return sorted(p for p in glob.glob(os.path.join(base, "*")) if os.path.isfile(os.path.join(p, ".git")))


def checkouts(main):
    return [main] + worktrees(main)


def name_of(checkout, main):
    return "main" if os.path.realpath(checkout) == os.path.realpath(main) else os.path.basename(checkout)


# --- cargo's layout ---------------------------------------------------------

def profile_dirs(target):
    """<target>/<profile> and <target>/<triple>/<profile> folders: those with
    a build/ folder (cargo's build-dir layout of 1.91 on)."""
    found = []
    try:
        entries = sorted(os.listdir(target))
    except OSError:
        return found
    for a in entries:
        p = os.path.join(target, a)
        if not os.path.isdir(p) or os.path.islink(p):
            continue
        if os.path.isdir(os.path.join(p, "build")):
            found.append(p)
            continue
        try:
            sub = sorted(os.listdir(p))
        except OSError:
            continue
        for b in sub:
            q = os.path.join(p, b)
            if os.path.isdir(os.path.join(q, "build")) and not os.path.islink(q):
                found.append(q)
    return found


def lock(profile):
    """Cargo's locks on this profile folder, or None if a build holds one."""
    held = []
    for name in LOCKS:
        path = os.path.join(profile, name)
        if not os.path.exists(path):
            continue
        try:
            fd = os.open(path, os.O_RDWR)
        except OSError:
            continue
        try:
            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except OSError:
            os.close(fd)
            for h in held:
                os.close(h)
            return None
        held.append(fd)
    return held


def unlock(held):
    for fd in held:
        os.close(fd)


def last_used(path, depth=1):
    """When anything last read or wrote the files in path (and, with depth
    2, in its folders). Files only: a clone's folders are new (cp makes
    them) while its files keep the times of the ones they were cloned from."""
    newest = 0.0
    try:
        entries = os.listdir(path)
    except OSError:
        return newest
    for f in entries:
        p = os.path.join(path, f)
        try:
            st = os.lstat(p)
        except OSError:
            continue
        if (st.st_mode & 0o170000) == 0o100000:
            newest = max(newest, st.st_atime, st.st_mtime)
        elif depth > 1 and (st.st_mode & 0o170000) == 0o040000:
            newest = max(newest, last_used(p, depth - 1))
    return newest


def unit_key(crate, unit):
    """What makes two units of a crate interchangeable but for their age:
    the fingerprint's kind, the crate's version (registry crates), profile,
    features and target, leaving out the rustc, path and dependency hashes
    that a newer build of the same thing changes. None if unreadable."""
    fp = os.path.join(unit, "fingerprint")
    try:
        names = [f for f in os.listdir(fp) if f.endswith(".json")]
    except OSError:
        return None
    if len(names) != 1:
        return None
    path = os.path.join(fp, names[0])
    try:
        st = os.lstat(path)
        with open(path) as f:
            d = json.load(f)
        # Reading it may have set its access time (first read after a
        # write): put it back, so looking doesn't count as use.
        if os.lstat(path).st_atime_ns != st.st_atime_ns:
            os.utime(path, ns=(st.st_atime_ns, st.st_mtime_ns), follow_symlinks=False)
    except (OSError, ValueError):
        return None
    version = ""
    local = d.get("local") or []
    if local and isinstance(local[0], dict) and "Precalculated" in local[0]:
        version = str(local[0]["Precalculated"])
    return (crate, names[0], version, d.get("profile"), str(d.get("features")),
            str(d.get("compile_kind")), d.get("target"))


OLD_LAYOUT = re.compile(r"^.+-[0-9a-f]{16}$")


def units(profile):
    """[(last used, key, path)] for each unit in a profile folder."""
    out = []
    build = os.path.join(profile, "build")
    try:
        crates = os.listdir(build)
    except OSError:
        return out
    for crate in crates:
        cd = os.path.join(build, crate)
        if not os.path.isdir(cd) or OLD_LAYOUT.match(crate):
            continue
        for h in os.listdir(cd):
            u = os.path.join(cd, h)
            if os.path.isdir(u):
                # A folder with no files in it at all counts as old.
                t = last_used(os.path.join(u, "fingerprint")) or last_used(u, 3)
                out.append((t, unit_key(crate, u), u))
    return out


def read_quietly(path, mode="r"):
    """A file's text. Reading may set its access time (the first read after
    a write): put it back, so looking doesn't count as use."""
    st = os.lstat(path)
    with open(path, mode) as f:
        text = f.read()
    if os.lstat(path).st_atime_ns != st.st_atime_ns:
        os.utime(path, ns=(st.st_atime_ns, st.st_mtime_ns), follow_symlinks=False)
    return text


def built_from(target):
    """A function: the units in this target folder that some units were
    built from, straight or through others, and those units themselves.
    Cargo's fingerprints say it: each names its dependencies' by hash. A
    build script run again changes its hash and not its dependents', so for
    a hash nothing has, every unit of that crate counts."""
    by_hash, by_crate, deps = {}, {}, {}
    for profile in profile_dirs(target):
        for fp in glob.glob(os.path.join(glob.escape(profile), "build", "*", "*", "fingerprint", "*.json")):
            unit = os.path.dirname(os.path.dirname(fp))
            by_crate.setdefault(os.path.basename(os.path.dirname(unit)).replace("-", "_"), []).append(unit)
            try:
                by_hash[int.from_bytes(bytes.fromhex(read_quietly(fp[:-len(".json")]).strip()), "little")] = unit
                deps.setdefault(unit, []).extend((d[1], d[-1]) for d in json.loads(read_quietly(fp)).get("deps") or [])
            except (OSError, ValueError, TypeError, IndexError):
                continue

    def reach(units):
        seen, todo = set(), list(units)
        while todo:
            unit = todo.pop()
            if unit in seen:
                continue
            seen.add(unit)
            for name, h in deps.get(unit, ()):
                if h in by_hash:
                    todo.append(by_hash[h])
                else:
                    own = os.path.basename(os.path.dirname(unit)).replace("-", "_")
                    todo += by_crate.get(own if name.startswith("build_script") else name, ())
        return seen

    return reach


def needed(target, doomed):
    """Of `doomed` units, those that units staying in this target folder
    were built from. One crate can have two builds in use that unit_key
    can't tell apart: under two toolchains (a check from the repo's root,
    say, beside apps/desktop's own builds), or with its own dependencies'
    features differing by command. The newer then isn't what the older's
    dependents want, and deleting the older rebuilds them all: every
    dependency of the desktop, 36 CPU minutes."""
    going = set(doomed)
    staying = [u for profile in profile_dirs(target) for _t, _k, u in units(profile) if u not in going]
    return built_from(target)(staying) & going


def left_behind(target, us, cutoff):
    """In a folder that builds one thing, the Mac app (ONE_APP): the units
    built before cutoff that the newest build of each of our crates and
    programs wasn't built from. Rule 1 misses them when the app's features
    change: a dependency's old and new builds then differ by more than age."""
    newest, recent = {}, []
    for t, key, unit in us:
        if t >= cutoff or key is None:
            recent.append(unit)
        elif not key[0].startswith("guild-"):
            continue
        if key is not None and key[0].startswith("guild-"):
            newest[key[:2]] = max(newest.get(key[:2], (0, "")), (t, unit))
    if not newest:
        return []
    stay = built_from(target)([u for _t, u in newest.values()] + recent)
    return [u for _t, _k, u in us if u not in stay]


def old_layout(profile):
    """[(last used, path)]: what cargo's layout before 1.91 left, which
    cargo no longer reads (deps/, .fingerprint/, build/<crate>-<hash>/)."""
    out = [(last_used(os.path.join(profile, d), 2), os.path.join(profile, d))
           for d in ("deps", ".fingerprint") if os.path.isdir(os.path.join(profile, d))]
    build = os.path.join(profile, "build")
    try:
        for e in os.listdir(build):
            p = os.path.join(build, e)
            if OLD_LAYOUT.match(e) and os.path.isdir(p):
                out.append((last_used(p, 3), p))
    except OSError:
        pass
    return out


# An object file of one build: <crate>.<its part>.<the build>.rcgu.o.
OBJECT = re.compile(r".+\.[0-9a-z]+\.([0-9a-z]{7})\.rcgu\.o")


def builds_named(path):
    """Whose objects a Mac program or library names: {build}, or None if
    it's no such file. Its debug info stays in the objects it was linked
    from, and its table of names says where those are."""
    try:
        with open(path, "rb") as f:
            magic, _cpu, _sub, _type, count, _size, _flags, _ = struct.unpack("<8I", f.read(32))
            if magic != 0xFEEDFACF:
                return None
            for _ in range(count):
                cmd, size = struct.unpack("<2I", f.read(8))
                body = f.read(size - 8)
                if cmd == 2:  # LC_SYMTAB: the names' place and size come last
                    at, length = struct.unpack("<4I", body[:16])[2:]
                    f.seek(at)
                    return {b.decode() for b in re.findall(rb"\.([0-9a-z]{7})\.rcgu\.o\0", f.read(length))}
    except (OSError, struct.error):
        return None
    return set()


def old_objects(unit):
    """Object files in a unit that nothing there was linked from. Cargo
    builds an edited crate into the same unit again, over what has the same
    name; but rustc names a build's objects after that build, and nothing
    deletes the last one's: 256 files for every edit of the desktop app. Only
    with a Mac program that names the ones it needs, and never the newest
    build's, which one that was stopped before the link left."""
    builds, programs = {}, []
    try:
        with os.scandir(os.path.join(unit, "out")) as files:
            for f in files:
                if m := OBJECT.fullmatch(f.name):
                    builds.setdefault(m[1], []).append((f.stat(follow_symlinks=False).st_mtime, f.path))
                elif not f.name.endswith((".o", ".d", ".rmeta")):
                    programs.append(f.path)
    except OSError:
        return []
    if len(builds) < 2:
        return []
    named = [n for n in map(builds_named, programs) if n is not None]
    if not named:
        return []
    keep = set().union({max(builds, key=lambda b: max(builds[b]))}, *named)
    return [p for b, files in builds.items() if b not in keep for _t, p in files]


def superseded(entries, cutoff, keep=1):
    """Of [(last used, key, path)], the paths past the newest `keep` of each
    key and unused since cutoff. Entries without a key are left alone."""
    groups = {}
    for t, k, p in entries:
        if k is not None:
            groups.setdefault(k, []).append((t, p))
    doomed = []
    for g in groups.values():
        g.sort(reverse=True)
        doomed += [p for i, (t, p) in enumerate(g) if i >= keep and t < cutoff]
    return doomed


def incremental(profile, cutoff):
    """Incremental caches past the newest for each crate name, unused since cutoff."""
    inc = os.path.join(profile, "incremental")
    try:
        names = os.listdir(inc)
    except OSError:
        return []
    by_crate = {}
    for e in names:
        p = os.path.join(inc, e)
        if os.path.isdir(p):
            by_crate.setdefault(e.rsplit("-", 1)[0], []).append((last_used(p, 2), None, p))
    doomed = []
    for crate, entries in by_crate.items():
        doomed += superseded([(t, crate, p) for t, _k, p in entries], cutoff)
    return doomed


def flutter_builds(checkout, cutoff):
    """Flutter's per-configuration caches past the newest few, unused since cutoff."""
    fb = os.path.join(checkout, "mobile/app/.dart_tool/flutter_build")
    try:
        entries = [(last_used(os.path.join(fb, e), 2), "fb", os.path.join(fb, e)) for e in os.listdir(fb)]
    except OSError:
        return []
    return superseded([e for e in entries if os.path.isdir(e[2])], cutoff, keep=FLUTTER_KEEP)


# --- the sweep --------------------------------------------------------------

class Sweep:
    """Deletes (or, dry, only counts) and keeps a line per thing deleted.
    Counts private bytes, freed for certain, and allocated ones, freed
    where no other checkout still holds a clone (main's and a worktree's
    copies of a dead profile go in the same sweep, so mostly they are)."""

    def __init__(self, dry_run=False, quiet=False, unit_hours=UNIT_HOURS, profile_days=PROFILE_DAYS, main=None, only_in=None, why=""):
        self.dry_run = dry_run
        self.quiet = quiet
        self.unit_hours = unit_hours
        self.profile_days = profile_days
        self.freed = 0
        self.families = {}
        self.lines = []
        # Whose build/gate it may write to, and the checkout it's at:
        # nothing outside that one's `only_in` goes.
        self.main = main
        self.only_in = only_in or CARGO + FLUTTER
        self.at = None
        # Why, when it's for somebody else's sake: for the log, and for the
        # next build in a checkout that lost something (lost()).
        self.why = why

    def delete(self, paths, what):
        """These, if they're a cache of the checkout it's at; written down
        first, and if that can't be, nothing goes."""
        ours = [p for p in paths if self.at and may_go(p, self.at, self.only_in)]
        if len(ours) < len(paths):
            self.say(f"  left alone, not in a cache folder: {', '.join(p for p in paths if p not in ours)}")
        if not ours:
            return
        priv = alloc = 0
        for path in ours:
            p, a = sizes(path, self.families)
            priv += p
            alloc += a
        size = f"{gb(priv)} own, {gb(alloc)} with shared"
        if not self.dry_run:
            if self.main and not note(self.main, f"{name_of(self.at, self.main)}: {what}: {size}" + (f" ({self.why})" if self.why else "")):
                return
            if self.main and self.why:
                with contextlib.suppress(OSError):
                    os.makedirs(os.path.dirname(lost_path(self.at, self.main)), exist_ok=True)
                    with open(lost_path(self.at, self.main), "a") as f:
                        f.write(f"{priv}\t{time.strftime('%H:%M')}\t{self.why}\n")
            for path in ours:
                if os.path.isfile(path):
                    with contextlib.suppress(OSError):
                        os.unlink(path)
                else:
                    shutil.rmtree(path, ignore_errors=True)
        self.freed += priv
        self.lines.append(f"{what}: {size}")

    def say(self, msg):
        if not self.quiet:
            print(msg, flush=True)

    def tell(self, name):
        """What was deleted since the last time, by name."""
        if self.lines:
            self.say(f"{name}:")
        for line in self.lines:
            self.say(f"  {line}")
        self.lines = []


def may_go(path, checkout, only_in):
    """Whether the sweep may delete this: it's in one of those folders of
    the checkout (or is one), not by a link that leads elsewhere, and is
    none of NEVER nor holds one."""
    top = os.path.realpath(checkout)
    real = os.path.join(os.path.realpath(os.path.dirname(os.path.abspath(path))), os.path.basename(path))
    within = lambda p, d: p == d or p.startswith(d + "/")
    if any(within(real, os.path.join(top, n)) or within(os.path.join(top, n), real) for n in NEVER):
        return False
    return any(within(real, os.path.join(top, d)) for d in only_in)


def note(main, text):
    """One line in the log of sweeps, which run by themselves after anyone's
    build: when, what started it, what went. False if it can't be written."""
    path = os.environ.get("SG_SWEEP_LOG") or os.path.expanduser("~/.config/sigcord/notes/sweeps.log")
    if not os.path.isdir(os.path.dirname(path)):
        path = os.path.join(main, "build", "gate", "sweeps.log")
    a = sys.argv
    said = f"./dev {a[a.index('--what') + 1]}" if "--what" in a[:-1] else " ".join([os.path.basename(a[0]), *a[1:3]])
    here = os.path.basename(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
    try:
        os.makedirs(os.path.dirname(path), exist_ok=True)
        if os.path.exists(path) and os.path.getsize(path) > LOG_BYTES:
            with open(path, errors="replace") as f:
                newest = f.read()[-LOG_BYTES // 2:]
            with open(path + ".new", "w") as f:
                f.write(newest.partition("\n")[2])
            os.replace(path + ".new", path)
        with open(path, "a") as f:
            f.write(f"{time.strftime('%Y-%m-%d %H:%M:%S')}  {said} in {here} ({os.getpid()})  {text}\n")
        return True
    except OSError:
        return False


def lost_path(checkout, main):
    return os.path.join(main, "build", "gate", "lost", record_name(checkout))


def lost(checkout, main):
    """Once, what this checkout's caches lost to others' sake since its last
    build, in a line for whoever builds there now: or they'd wonder why
    something builds again. None if nothing."""
    try:
        with open(lost_path(checkout, main)) as f:
            rows = [line.rstrip("\n").split("\t", 2) for line in f]
        os.unlink(lost_path(checkout, main))
        whys = list(dict.fromkeys(f"at {at}, {why}" for _n, at, why in rows))
        return f"{gb(sum(int(n) for n, _at, _why in rows))} of this checkout's old build caches went {'; '.join(whys)}. What they held builds again"
    except (OSError, ValueError):
        return None


def sweep_target(sw, checkout, rel, now):
    """Rules 1 to 3 on one cargo target folder."""
    target = os.path.join(checkout, rel)
    for profile in profile_dirs(target):
        prel = os.path.relpath(profile, checkout)
        held = lock(profile)
        if held and sw.dry_run:
            # It only reads, so it doesn't hold up builds for its counting.
            unlock(held)
            held = []
        if held is None:
            sw.say(f"  {os.path.basename(checkout)}: skipped {prel}, building now")
            continue
        try:
            us = units(profile)
            # Nothing built in it yet: as old as the folder.
            newest = max([t for t, _k, _p in us] + [last_used(profile)]) if us else os.lstat(profile).st_mtime
            if prel not in LIVE and newest < now - sw.profile_days * 86400:
                sw.delete([profile], f"{prel} (unused for {(now - newest) / 86400:.0f} days)")
                continue
            cutoff = now - sw.unit_hours * 3600
            doomed = superseded(us, cutoff)
            if doomed:
                keep = needed(target, doomed)
                doomed = [u for u in doomed if u not in keep]
            if prel in ONE_APP:
                gone = set(doomed)
                doomed += left_behind(target, [u for u in us if u[2] not in gone], cutoff)
            stale_inc = incremental(profile, cutoff)
            old = [p for t, p in old_layout(profile) if t < cutoff]
            gone = set(doomed)
            objects = [p for _t, _k, u in us if u not in gone for p in old_objects(u)]
            if doomed or stale_inc or old or objects:
                sw.delete(doomed + stale_inc + old + objects, f"{prel}: {len(doomed)} superseded units,"
                          f" {len(stale_inc)} incremental caches, {len(old)} old-layout folders, {len(objects)} objects of earlier builds")
        except FileNotFoundError:
            # Going while we look (another agent's `./dev worktree rm`, a
            # cargo clean): nothing of it to sweep.
            continue
        finally:
            unlock(held)
    # A triple folder with no profiles left.
    for triple in glob.glob(os.path.join(target, "*-*-*")):
        if os.path.isdir(triple) and not profile_dirs(triple) and not sw.dry_run:
            if set(os.listdir(triple)) <= {"CACHEDIR.TAG", ".DS_Store"} and may_go(triple, checkout, sw.only_in):
                shutil.rmtree(triple, ignore_errors=True)


def sweep_to_cap(target, cap, hours=24, days=2, quiet=False):
    """One target folder on its own, kept under `cap` bytes: the build
    server's (desktop-port.sh), where every agent's Linux and Windows builds
    share one and nothing else sweeps. Rules 1 to 3 first; over the cap
    still, every superseded unit whatever its age, then whole profiles, the
    longest unused first. Returns the bytes it takes after."""
    checkout, rel = os.path.split(os.path.abspath(target))
    before = size = sizes(target)[1]
    for h, d in ((hours, days), (0, days)):
        sw = Sweep(quiet=True, unit_hours=h, profile_days=d, only_in=[rel])
        sw.at = checkout
        sweep_target(sw, checkout, rel, time.time())
        size = sizes(target)[1]
        if size <= cap:
            break
    if size > cap:
        used = lambda p: max([t for t, _k, _p in units(p)] + [last_used(p)])
        for profile in sorted(profile_dirs(target), key=used):
            held = lock(profile)
            if held is None:
                continue
            try:
                shutil.rmtree(profile, ignore_errors=True)
            finally:
                unlock(held)
            size = sizes(target)[1]
            if size <= cap:
                break
    if not quiet:
        print(f"  build files: {gb(before)}" + (f", {gb(size)} after the sweep" if size < before else ""), flush=True)
    return size


def sweep_checkout(sw, checkout, now):
    sw.at = checkout
    for rel in CARGO:
        if os.path.isdir(os.path.join(checkout, rel)):
            sweep_target(sw, checkout, rel, now)
    fb = flutter_builds(checkout, now - sw.unit_hours * 3600)
    if fb:
        sw.delete(fb, f"mobile/app/.dart_tool/flutter_build: {len(fb)} old configurations")


def git_dir(checkout):
    try:
        with open(os.path.join(checkout, ".git")) as f:
            line = f.read().strip()
        return line[len("gitdir: "):] if line.startswith("gitdir: ") else None
    except OSError:
        return None


def last_activity(checkout, main):
    """When a build or a commit last happened in this worktree, as far as
    can be seen cheaply: the gate's record, ./dev's logs, the newest
    output cargo linked, and git's index and HEAD log."""
    times = [os.lstat(os.path.join(checkout, ".git")).st_mtime]
    rec = os.path.join(main, "build", "gate", "last", record_name(checkout))
    candidates = [rec, os.path.join(checkout, "build", "logs")]
    gd = git_dir(checkout)
    if gd:
        candidates += [os.path.join(gd, "index"), os.path.join(gd, "logs", "HEAD"), os.path.join(gd, "HEAD")]
    for c in candidates:
        try:
            times.append(os.lstat(c).st_mtime)
        except OSError:
            pass
    logs = os.path.join(checkout, "build", "logs")
    try:
        for f in os.listdir(logs):
            times.append(os.lstat(os.path.join(logs, f)).st_mtime)
    except OSError:
        pass
    for rel in CARGO:
        for profile in profile_dirs(os.path.join(checkout, rel)):
            try:
                for f in os.listdir(profile):
                    p = os.path.join(profile, f)
                    if f not in LOCKS and os.path.isfile(p):
                        times.append(os.lstat(p).st_mtime)
            except OSError:
                pass
    return max(times)


def record_name(checkout):
    return os.path.realpath(checkout).strip("/").replace("/", "%")


def busy(checkout, main):
    """Whether a build runs or waits in this checkout (the gate's records
    and slots), or any process has its working folder inside it or is one
    of its programs (a test, the app)."""
    real = os.path.realpath(checkout)
    gate = os.path.join(main, "build", "gate", "run")
    for f in glob.glob(os.path.join(gate, "*.json")) + glob.glob(os.path.join(main, "build", "slots", "*")):
        try:
            with open(f) as fh:
                text = fh.read()
            if f.endswith(".json"):
                r = json.loads(text)
                pid, where = int(r["pid"]), r["checkout"]
            else:
                pid, _what, where = text.strip().split(" ", 2)
                pid = int(pid)
        except (OSError, ValueError, KeyError, TypeError):
            continue
        if os.path.realpath(where) == real and alive(pid):
            return True
    try:
        places = programs()
    except (OSError, subprocess.TimeoutExpired):
        return True
    return any(p == real or p.startswith(real + "/") for p in places)


def programs():
    """The working folder and the file of every program that runs."""
    if os.path.isdir("/proc/self"):  # Linux: this file's tests on GitHub
        found = []
        for pid in filter(str.isdigit, os.listdir("/proc")):
            for link in ("cwd", "exe"):
                with contextlib.suppress(OSError):  # gone, or another user's
                    found.append(os.readlink(f"/proc/{pid}/{link}"))
        return found
    folders = subprocess.run(["/usr/sbin/lsof", "-w", "-a", "-d", "cwd", "-Fn"], capture_output=True, text=True, timeout=30).stdout
    files = subprocess.run(["/bin/ps", "-axo", "comm="], capture_output=True, text=True, timeout=30).stdout
    return [line[1:] for line in folders.splitlines() if line.startswith("n")] + [os.path.realpath(c) for c in files.splitlines() if c.startswith("/")]


def alive(pid):
    try:
        os.kill(pid, 0)
        return True
    except ProcessLookupError:
        return False
    except PermissionError:
        return True


def finished(checkout, main):
    """Whether this worktree's work is done: it has made commits, main has
    them all, and nothing in it is uncommitted."""
    try:
        with open(os.path.join(git_dir(checkout) or "", "logs", "HEAD")) as f:
            made = any("\tcommit" in line for line in f)
        return (made and git(main, "rev-list", "-1", git(checkout, "rev-parse", "HEAD"), "^HEAD") == ""
                # Without writing the index: that would count as activity.
                and git(checkout, "--no-optional-locks", "status", "--porcelain") == "")
    except (OSError, subprocess.CalledProcessError):
        return False


def kept(checkout):
    """Whether someone keeps this worktree for later (`git worktree lock`):
    then nothing of it goes, however long it's idle."""
    return os.path.exists(os.path.join(git_dir(checkout) or "", "locked"))


def sweep_idle(sw, main, checkout, now, idle_hours):
    """Rule 4: an idle worktree's caches, and a finished one's."""
    if os.path.realpath(checkout) == os.path.realpath(main) or kept(checkout):
        return
    idle = now - last_activity(checkout, main)
    if idle >= idle_hours * 3600:
        take_caches(sw, main, checkout, f"idle for {idle / 3600:.0f} hours")
    elif idle >= FINISHED_HOURS * 3600 and warm(checkout) and finished(checkout, main):
        take_caches(sw, main, checkout, "all of it is in main")


def warm(checkout):
    """Whether it holds caches that rule 4 would take."""
    return any(os.path.isdir(os.path.join(checkout, rel)) for rel in CARGO if rel not in KEEP)


def held_by(checkout):
    """(own bytes, {clone family: bytes}) of a checkout's caches."""
    families = {}
    return sum(sizes(os.path.join(checkout, c), families)[0] for c in CACHES if os.path.isdir(os.path.join(checkout, c))), families


def together(parts):
    """What several checkouts' caches (held_by) take on the disk: a block
    they share is there once, and isn't freed until the last lets go."""
    shared = {}
    for _own, families in parts:
        for f, n in families.items():
            shared[f] = max(shared.get(f, 0), n)
    return sum(own for own, _f in parts) + sum(shared.values())


def whole_disk_on(main):
    """Whether this copy of the script may sweep by rule 5 for real: main's
    own, not one still being worked on in a worktree (or with
    SG_WHOLE_DISK=1)."""
    here = os.path.dirname(os.path.dirname(os.path.realpath(__file__)))
    return here == os.path.realpath(main) or os.environ.get("SG_WHOLE_DISK") == "1"


def whole_disk(main, dry_run=False, quiet=False, if_due=False):
    """All rules, over all checkouts. turn.py asks for it after each build;
    `if_due`: hourly, and every ten minutes while less than ROOM_GB is free.
    No build in a worktree does this, only ever its own."""
    if not dry_run and not whole_disk_on(main):
        print("the whole disk is swept by main's disk.py only (--dry-run works here; SG_WHOLE_DISK=1 does it all the same)")
        return
    short = shutil.disk_usage(main).free < ROOM_GB * 1e9
    if if_due and not once_in(600 if short else 3600, main, "whole-disk"):
        return
    sweep(main, None, IDLE_HOURS, dry_run, quiet, why="the sweep of the whole disk")
    hold_to(main, CACHES_GB * 1e9, ROOM_GB * 1e9, dry_run, quiet)


def hold_to(main, limit, room=0, dry_run=False, quiet=True):
    """Rule 5: all checkouts' caches within `limit` bytes, and within what
    leaves `room` free. Returns what they take then."""
    dry_run = dry_run or not whole_disk_on(main)
    now = time.time()
    parts = {c: held_by(c) for c in checkouts(main)}
    take = together(parts.values())
    short = room - shutil.disk_usage(main).free
    limit = min(limit, take - short) if short > 0 else limit
    sw = Sweep(dry_run, quiet, unit_hours=HOLD_HOURS, main=main, why=f"all caches together were over {gb(max(limit, 0))}")
    sw.say(f"all caches together: {gb(take)}, of {gb(max(limit, 0))} they may take"
           + (f" (so that {gb(room)} are free)" if short > 0 else ""))
    idle = {c: now - last_activity(c, main) for c in worktrees(main) if os.path.isdir(c)}
    less = lambda c: sweep_checkout(sw, c, now)
    steps = [(c, less) for c in sorted(parts, key=lambda c: -parts[c][0]) if not kept(c)]
    steps += [(c, lambda c: take_caches(sw, main, c, f"idle longest, for {idle[c] / 3600:.0f} hours"))
              for c in sorted(idle, key=lambda c: -idle[c]) if idle[c] >= HOLD_HOURS * 3600 and warm(c) and not kept(c)]
    before = take
    if take > limit and not dry_run and not note(main, f"whole disk: all caches together {gb(take)}, {gb(limit)} allowed"):
        return take
    for c, step in steps:
        if take <= limit:
            break
        with contextlib.suppress(FileNotFoundError):  # removed while we looked
            step(c)
        sw.tell(name_of(c, main))
        # (Of a dry run only what goes whole can be told.)
        parts[c] = held_by(c) if not dry_run else parts[c] if step is less else (0, {})
        take = together(parts.values())
    if before > limit and not dry_run:
        note(main, f"whole disk: {gb(take)} now")
    if take > limit:
        sw.say(f"  still {gb(take)}: the rest is in use, main's, or kept")
    for c in sorted(idle):
        if parts[c] != (0, {}) and not sw.quiet:
            why = ("kept (git worktree lock)" if kept(c) else f"built in {max(0, idle[c]) / 60:.0f} minutes ago" if idle[c] < HOLD_HOURS * 3600
                   else "something runs in it" if busy(c, main) else "its turn didn't come" if warm(c) else "nothing in it to take")
            sw.say(f"  {name_of(c, main)} stays, {gb(parts[c][0])} of its own: {why}")
    return take


def once_in(seconds, main, *name):
    """Whether this wasn't done in that time; then it counts as done now."""
    stamp = os.path.join(main, "build", "gate", *name)
    os.makedirs(os.path.dirname(stamp), exist_ok=True)
    with contextlib.suppress(OSError):
        if time.time() - os.lstat(stamp).st_mtime < seconds:
            return False
    with open(stamp, "a"):
        os.utime(stamp)
    return True


def after_build(main, checkout):
    """What ./dev does once a build in `checkout` is over, and turn.py for
    the ones it runs without ./dev, on that checkout alone: the objects of
    the build before, at once (a second's work), and all of rules 1 to 3 at
    most every ten minutes, as the edit loop builds often."""
    if os.path.realpath(checkout) not in map(os.path.realpath, checkouts(main)):
        return
    # (Not idle: turn.py's builds leave no other record.)
    once_in(0, main, "last", record_name(checkout))
    sw = Sweep(quiet=True, main=main)
    sw.at = checkout
    for rel in CARGO:
        for profile in profile_dirs(os.path.join(checkout, rel)):
            held = lock(profile)
            if held is None:
                continue
            try:
                old = [p for _t, _k, u in units(profile) for p in old_objects(u)]
                sw.delete(old, f"{os.path.relpath(profile, checkout)}: {len(old)} objects of earlier builds")
            except FileNotFoundError:
                pass
            finally:
                unlock(held)
    if once_in(600, main, "swept", record_name(checkout)):
        sweep(main, only=checkout, quiet=True)


def take_caches(sw, main, checkout, why):
    """A worktree's caches, but for target-signal and target-ffi (rules 1 to
    3 only) and Flutter's package list. Not while something runs in it."""
    if busy(checkout, main):
        return
    sw.at = checkout
    sw.say(f"  {name_of(checkout, main)}: {why}, so its caches go")
    for rel in CARGO + FLUTTER:
        path = os.path.join(checkout, rel)
        if rel in KEEP or not os.path.isdir(path):
            continue
        if rel == "mobile/app/.dart_tool":
            # The package list (package_config.json) stays: flutter
            # analyze wants it, and it's tiny.
            path = os.path.join(path, "flutter_build")
            if not os.path.isdir(path):
                continue
        locks = [] if sw.dry_run else [lock(p) for p in profile_dirs(path)]
        if None in locks:
            for h in locks:
                if h is not None:
                    unlock(h)
            sw.say(f"  skipped {rel}: building now")
            continue
        sw.delete([path], f"{rel} ({why})")
        for h in locks:
            unlock(h)


def sweep_idle_all(main, idle_hours, dry_run=False, quiet=True, why=""):
    """Rule 4 alone, on every worktree (the gate's, when a build can't fit)."""
    sw = Sweep(dry_run, quiet, main=main, why=why)
    now = time.time()
    for checkout in worktrees(main):
        try:
            sweep_idle(sw, main, checkout, now, idle_hours)
        except FileNotFoundError:
            pass  # removed while we looked: nothing left to sweep
    return sw.freed


def sweep(main, only=None, idle_hours=None, dry_run=False, quiet=False,
          unit_hours=UNIT_HOURS, profile_days=PROFILE_DAYS, why=""):
    """Sweep main and every worktree (or just `only`); returns bytes freed."""
    sw = Sweep(dry_run, quiet, unit_hours, profile_days, main, why=why)
    now = time.time()
    for checkout in ([only] if only else [c for c in checkouts(main) if not kept(c)]):
        # Another agent's `./dev worktree rm` can take files away while we
        # look; whatever went is nothing to sweep, and never a reason to
        # stop a build at its gate.
        try:
            sweep_checkout(sw, checkout, now)
            if idle_hours is not None:
                sweep_idle(sw, main, checkout, now, idle_hours)
        except FileNotFoundError:
            pass
        sw.tell(name_of(checkout, main))
    if not quiet:
        verb = "would free" if dry_run else "freed"
        shared = sum(sw.families.values())
        print(f"prune: {verb} {gb(sw.freed)} for certain, up to {gb(sw.freed + shared)} where nothing"
              " else holds a clone of it", flush=True)
    return sw.freed


# --- cloning ----------------------------------------------------------------

# APFS clones, which keep each file's time; elsewhere (this file's tests on
# GitHub's Linux) what its file system can share, with the times.
COPY = ["/bin/cp", "-c", "-R"] if sys.platform == "darwin" else ["/bin/cp", "--reflink=auto", "-Rp"]


def clone(src, dst):
    """Clone a cache folder for a new worktree (APFS clones: no space until
    a side rewrites a file). A cargo target folder comes without its dead
    profiles (rule 2), which the clone would otherwise keep alive."""
    if os.path.exists(dst) or not os.path.exists(src):
        return
    os.makedirs(os.path.dirname(dst), exist_ok=True)
    rel = None
    for r in CARGO:
        if src.rstrip("/").endswith("/" + r):
            rel = r
    if rel is None:
        subprocess.run([*COPY, src, dst], check=True)
        return
    now = time.time()

    def dead(profile):
        prel = os.path.join(rel, os.path.relpath(profile, src))
        if prel in LIVE:
            return False
        return max([t for t, _k, _p in units(profile)] + [last_used(profile)]) < now - PROFILE_DAYS * 86400

    def copy_profile(sp, dp):
        # Under cargo's locks, so a half-built unit isn't copied: a build
        # there gets two minutes to finish, else this profile stays behind.
        for _ in range(60):
            held = lock(sp)
            if held is not None:
                try:
                    subprocess.run([*COPY, sp, dp], check=True)
                finally:
                    unlock(held)
                return
            time.sleep(2)
        print(f"  left out {os.path.join(rel, os.path.relpath(sp, src))}: building there", file=sys.stderr)

    def copy_tree(s, d, depth):
        os.makedirs(d, exist_ok=True)
        for e in sorted(os.listdir(s)):
            sp, dp = os.path.join(s, e), os.path.join(d, e)
            if os.path.isdir(sp) and not os.path.islink(sp):
                if os.path.isdir(os.path.join(sp, "build")):
                    if not dead(sp):
                        copy_profile(sp, dp)
                    continue
                if depth == 0 and any(os.path.isdir(os.path.join(sp, x, "build")) for x in os.listdir(sp)):
                    copy_tree(sp, dp, 1)
                    continue
            subprocess.run([*COPY, sp, dp], check=True)

    copy_tree(src, dst, 0)


def built_at(path):
    """When a build last wrote this cache folder: the newest of its
    profiles' top-level files (what cargo links) and their build/ folders,
    or for other caches the newest entry in it."""
    profiles = profile_dirs(path)
    if not profiles:
        try:
            return max((os.lstat(os.path.join(path, e)).st_mtime for e in os.listdir(path)), default=0)
        except OSError:
            return 0
    t = 0
    for p in profiles:
        t = max(t, last_used(p), os.lstat(os.path.join(p, "build")).st_mtime)
    return t


def usable(path, rel):
    """Whether a cache folder holds a build: a cargo profile, or any file."""
    if not os.path.isdir(path):
        return False
    if rel in CARGO:
        return bool(profile_dirs(path))
    for _d, _dirs, files in os.walk(path):
        if files:
            return True
    return False


def source(rel, root, main):
    """Which checkout a new worktree clones `rel` from: `root` (where
    `./dev worktree add` runs, normally main) if it has one, else the
    checkout that built it last, so a second worktree starts warm from the
    first when main's copy is gone. Empty if none has it. SG_CLONE_FROM
    names a checkout to take it from instead, when it has one."""
    forced = os.environ.get("SG_CLONE_FROM")
    if forced and usable(os.path.join(forced, rel), rel):
        return forced
    if usable(os.path.join(root, rel), rel):
        return root
    best, when = "", 0
    for c in checkouts(main):
        p = os.path.join(c, rel)
        if os.path.realpath(c) != os.path.realpath(root) and usable(p, rel):
            t = built_at(p)
            if t > when:
                best, when = c, t
    return best


def adopt_mtimes(dst, sources):
    """Give each file a new worktree checked out the time it has in the
    checkouts its cargo caches came from, where its content is the same in
    all of them (the newest of their times). git writes every file now, and
    cargo rebuilds a crate whose sources are newer than its last build, so
    without this a new worktree's first build compiles, and stores again,
    every one of our own crates and test binaries. A file that differs in
    any of them keeps its new time, and what uses it rebuilds. A folder gets
    its time too, when the same names are in it: a build script that watches
    one (guild-core-base's words/) goes by that."""
    env = {k: v for k, v in os.environ.items() if k not in ("DEVELOPER_DIR", "SDKROOT")}
    listed = subprocess.run(["/usr/bin/git", "-C", dst, "ls-files", "-z"], env=env,
                            capture_output=True, check=True).stdout
    n, folders = 0, set()
    for rel in listed.split(b"\0"):
        if not rel:
            continue
        rel = os.fsdecode(rel)
        folders.add(os.path.dirname(rel))
        p = os.path.join(dst, rel)
        try:
            st = os.lstat(p)
        except OSError:
            continue
        if not stat.S_ISREG(st.st_mode):
            continue
        t = 0
        for s in sources:
            q = os.path.join(s, rel)
            try:
                sq = os.lstat(q)
            except OSError:
                t = None
                break
            if not stat.S_ISREG(sq.st_mode) or sq.st_size != st.st_size or not filecmp.cmp(p, q, shallow=False):
                t = None
                break
            t = max(t, sq.st_mtime_ns)
        if t and t < st.st_mtime_ns:
            os.utime(p, ns=(st.st_atime_ns, t), follow_symlinks=False)
            n += 1
    for rel in folders - {""}:
        p = os.path.join(dst, rel)
        try:
            if all(sorted(os.listdir(os.path.join(s, rel))) == sorted(os.listdir(p)) for s in sources):
                t = max(os.stat(os.path.join(s, rel)).st_mtime_ns for s in sources)
                st = os.stat(p)
                if t < st.st_mtime_ns:
                    os.utime(p, ns=(st.st_atime_ns, t))
        except OSError:
            continue
    return n


def readdress(data, elsewhere, here):
    """Cargo's record of the files a unit was built from (fingerprint/dep-*),
    with those in another checkout (`elsewhere`, a pattern) as this one's.
    A path stands there after its length, in four bytes. None if one doesn't,
    so that this isn't the record we know."""
    out, at = [], 0
    for m in elsewhere.finditer(data):
        if m.start() < at:
            return None
        size = int.from_bytes(data[max(0, m.start() - 4):m.start()], "little")
        path = data[m.start():m.start() + size]
        if m.start() < 4 or not len(m[0]) <= size == len(path) or re.search(rb"[\0-\x1f]", path):
            return None
        if m[0] == here:
            continue
        new = here + path[len(m[0]):]
        out += [data[at:m.start() - 4], len(new).to_bytes(4, "little"), new]
        at = m.start() + size
    return b"".join([*out, data[at:]])


def adopt_units(main, dst):
    """Make a new worktree's cloned cargo units its own. Cargo writes down
    the files it read outside a crate's own folder (`#[path = "../…"]`,
    include_bytes! of an asset) with the whole path, so a cloned unit went by
    the other checkout's file: an edit to this one's went unseen. They get
    this checkout's path, and what has the other's compiled into it
    (env!("CARGO_MANIFEST_DIR"): a test that reads its sources) is forgotten,
    to be built again. Returns how many of each."""
    dst = os.path.realpath(dst)
    here = os.fsencode(dst) + b"/"
    roots = rb"(?:%s|%s/[^/\0-\x1f]+)/" % (re.escape(os.fsencode(os.path.realpath(main))), re.escape(os.fsencode(os.path.dirname(dst))))
    elsewhere = re.compile(roots)
    compiled_in = re.compile(rb"^# env-dep:(?!OUT_DIR=)[^=\n]+=(%s)(?!(?:[^/\n]+/)*target[^/\n]*/)" % roots, re.M)
    moved = forgotten = 0
    for rel in CARGO:
        for profile in profile_dirs(os.path.join(dst, rel)):
            for _, _, unit in units(profile):
                fingerprint, out = os.path.join(unit, "fingerprint"), os.path.join(unit, "out")
                deps = [read_quietly(os.path.join(out, f), "rb") for f in names(out) if f.endswith(".d")]
                forget = any(m[1] != here for d in deps for m in compiled_in.finditer(d))
                for f in names(fingerprint):
                    p = os.path.join(fingerprint, f)
                    if forget or not f.startswith("dep-"):
                        continue
                    data = read_quietly(p, "rb")
                    new = readdress(data, elsewhere, here)
                    if new is None:
                        forget = True
                    elif new != data:
                        # Its time is when the unit was built, which cargo
                        # holds the files' against.
                        st = os.stat(p)
                        with open(p, "wb") as out_file:
                            out_file.write(new)
                        os.utime(p, ns=(st.st_atime_ns, st.st_mtime_ns))
                        moved += 1
                if forget and os.path.isdir(fingerprint):
                    shutil.rmtree(fingerprint)
                    forgotten += 1
    return moved, forgotten


def names(folder):
    try:
        return os.listdir(folder)
    except OSError:
        return []


# --- the report -------------------------------------------------------------

def report(main):
    st = shutil.disk_usage(main)
    print(f"free: {gb(st.free)} of {gb(st.total)}")
    print("sigcord's caches (own: what only this checkout holds, so removing it frees that;"
          " with shared: what `du` sees)")
    families = {}
    total_priv = total_alloc = 0
    for checkout in checkouts(main):
        rows = []
        for rel in CACHES:
            path = os.path.join(checkout, rel)
            if os.path.isdir(path):
                p, a = sizes(path, families)
                rows.append((rel, p, a))
        cp = sum(r[1] for r in rows)
        ca = sum(r[2] for r in rows)
        total_priv += cp
        total_alloc += ca
        idle = (time.time() - last_activity(checkout, main)) / 3600 if checkout != main else 0
        extra = f", last build {idle:.0f} h ago" if checkout != main else ""
        print(f"  {name_of(checkout, main):<16} own {gb(cp):>8}   with shared {gb(ca):>8}{extra}")
        for rel, p, a in rows:
            if a >= 0.05e9:
                print(f"      {rel:<34} {gb(p):>8} {gb(a):>9}")
    shared = sum(families.values())
    print(f"  in all: {gb(total_priv + shared)} on disk ({gb(total_priv)} own + {gb(shared)} shared);"
          f" du would say {gb(total_alloc)}")
    gate = os.path.join(main, "build", "gate", "run")
    recs = []
    for f in sorted(glob.glob(os.path.join(gate, "*.json"))):
        try:
            with open(f) as fh:
                r = json.load(fh)
        except (OSError, ValueError):
            continue
        if alive(r.get("pid", 0)):
            recs.append(r)
    if recs:
        print("builds:")
        for r in recs:
            mins = (time.time() - r.get("since", time.time())) / 60
            print(f"  {r['state']:<8} {r['what']:<9} in {name_of(r['checkout'], main):<14} {mins:4.0f} min,"
                  f" expects {gb(r['expect'])}, grown {gb(r.get('grown', 0))}")
    print("./dev prune --dry-run: what a sweep would delete now")


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    r = sub.add_parser("report")
    r.add_argument("--main")
    s = sub.add_parser("sweep")
    s.add_argument("--main")
    s.add_argument("--only")
    s.add_argument("--idle-hours", type=float, default=IDLE_HOURS)
    s.add_argument("--dry-run", action="store_true")
    s.add_argument("--quiet", action="store_true")
    s.add_argument("--whole-disk", action="store_true")
    s.add_argument("--if-due", action="store_true")
    st = sub.add_parser("sweep-target")
    st.add_argument("target")
    st.add_argument("--cap-gb", type=float, required=True)
    ab = sub.add_parser("after-build")
    ab.add_argument("checkout")
    ab.add_argument("--main")
    m = sub.add_parser("measure")
    m.add_argument("checkout")
    c = sub.add_parser("clone")
    c.add_argument("src")
    c.add_argument("dst")
    so = sub.add_parser("source")
    so.add_argument("rel")
    so.add_argument("root")
    so.add_argument("--main")
    mt = sub.add_parser("mtimes")
    mt.add_argument("dst")
    mt.add_argument("sources", nargs="+")
    a = ap.parse_args()
    if a.cmd == "measure":
        print(measure(a.checkout))
    elif a.cmd == "sweep-target":
        sweep_to_cap(a.target, a.cap_gb * 1e9)
    elif a.cmd == "clone":
        clone(a.src, a.dst)
    elif a.cmd == "mtimes":
        n = adopt_mtimes(a.dst, a.sources)
        adopt_units(git_common_main(a.dst), a.dst)
        print(f"  {n} unchanged files keep their build times, so cargo reuses what was built from them")
    elif a.cmd == "source":
        print(source(a.rel, a.root, a.main or git_common_main(a.root)))
    else:
        root = a.main or git_common_main(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
        if a.cmd == "report":
            report(root)
        elif a.cmd == "after-build":
            after_build(root, os.path.realpath(a.checkout))
        elif a.whole_disk:
            whole_disk(root, a.dry_run, a.quiet, a.if_due)
        else:
            sweep(root, a.only, a.idle_hours, a.dry_run, a.quiet)
    return 0


if __name__ == "__main__":
    sys.exit(main())
