"""Delete build copies cargo no longer uses (./dev prune).

Cargo never deletes a build: each change of features, flags, dependencies or
toolchain leaves another full copy of our crates under
<target>/<profile>/build/<crate>/<hash>/, mostly macOS debug-info object
files (about 4 GB per copy of guild-desktop). Old ones are never used again,
so they pile up until the disk is full.

For our own crates (guild-*, sigcord-*), this keeps each crate's newest
copies and any built within --hours, and deletes the rest, with each crate's
incremental caches likewise. Dependencies are left alone: they rarely change
and are slow to rebuild. A deleted copy that was still wanted is simply
rebuilt.

It takes cargo's own locks on each profile folder first, so it never
deletes from under a running build: a folder that is building is skipped.

Worktrees' build folders are clones of main's, so main's dead copies live
on in them, sharing the blocks: with --main, the copies main has pruned
are deleted from each worktree too, unless the worktree rebuilt them.

Usage: prune.py [--dry-run] [--quiet] [--hours H] [--keep N] [--main MAIN] CHECKOUT...
"""

import argparse
import fcntl
import os
import shutil
import sys
import time

TARGETS = [
    "target",
    "apps/desktop/target",
    "apps/desktop/target-signal",
    "mobile/rust/target",
    "mobile/rust/target-ffi",
    "mobile/rust/target-presage",
    "fuzz/target",
]
LOCKS = (".cargo-lock", ".cargo-build-lock", ".cargo-artifact-lock")


def ours(name):
    return name.startswith(("guild-", "guild_", "sigcord"))


def size(path):
    """Bytes in a folder; a clone's shared blocks count here too."""
    total = 0
    for top, _dirs, files in os.walk(path):
        for f in files:
            try:
                total += os.lstat(os.path.join(top, f)).st_blocks * 512
            except OSError:
                pass
    return total


def last_built(path):
    """When cargo last wrote this copy: its fingerprint, else the folder."""
    newest = os.lstat(path).st_mtime
    fp = os.path.join(path, "fingerprint")
    try:
        for f in os.listdir(fp):
            newest = max(newest, os.lstat(os.path.join(fp, f)).st_mtime)
    except OSError:
        pass
    return newest


def profile_dirs(target):
    """<target>/<profile> and <target>/<triple>/<profile> folders cargo built."""
    found = []
    for a in sorted(os.listdir(target)):
        p = os.path.join(target, a)
        if not os.path.isdir(p) or os.path.islink(p):
            continue
        if os.path.isdir(os.path.join(p, "build")):
            found.append(p)
            continue
        for b in sorted(os.listdir(p)):
            q = os.path.join(p, b)
            if os.path.isdir(os.path.join(q, "build")) and not os.path.islink(q):
                found.append(q)
    return found


def lock(profile):
    """Cargo's locks on this folder, or None if a build holds one."""
    held = []
    for name in LOCKS:
        path = os.path.join(profile, name)
        if not os.path.exists(path):
            continue
        fd = os.open(path, os.O_RDWR)
        try:
            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except OSError:
            os.close(fd)
            for h in held:
                os.close(h)
            return None
        held.append(fd)
    return held


def stale(entries, cutoff, keep):
    """Of (built, path) copies, those older than cutoff beyond the newest `keep`."""
    entries.sort(reverse=True)
    return [p for i, (t, p) in enumerate(entries) if i >= keep and t < cutoff]


def prune_profile(profile, cutoff, keep, dry, gone=None):
    """Delete stale copies. With gone(path, built), a worktree: delete
    instead the copies main has already pruned that weren't rebuilt here
    (cloned copies all carry the clone's time, so their age says nothing)."""
    doomed = []

    def pick(copies):
        if gone is None:
            return stale(copies, cutoff, keep)
        return [p for t, p in copies if gone(p, t)]

    build = os.path.join(profile, "build")
    for crate in sorted(os.listdir(build)):
        d = os.path.join(build, crate)
        if not ours(crate) or not os.path.isdir(d):
            continue
        copies = [(last_built(os.path.join(d, h)), os.path.join(d, h)) for h in os.listdir(d)]
        doomed += pick([c for c in copies if os.path.isdir(c[1])])
    inc = os.path.join(profile, "incremental")
    if os.path.isdir(inc):
        by_crate = {}
        for e in os.listdir(inc):
            path = os.path.join(inc, e)
            name = e.rsplit("-", 1)[0]
            if os.path.isdir(path) and ours(name.replace("_", "-")):
                by_crate.setdefault(name, []).append((os.lstat(path).st_mtime, path))
        for copies in by_crate.values():
            doomed += pick(copies)
    freed = 0
    for path in doomed:
        freed += size(path)
        if not dry:
            shutil.rmtree(path, ignore_errors=True)
    return len(doomed), freed


def gb(n):
    return f"{n / 1e9:.1f} GB"


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--dry-run", action="store_true")
    ap.add_argument("--quiet", action="store_true")
    ap.add_argument("--hours", type=float, default=12)
    ap.add_argument("--keep", type=int, default=2)
    ap.add_argument("--main", help="the main checkout: the others are its worktrees")
    ap.add_argument("checkouts", nargs="+")
    a = ap.parse_args()
    cutoff = time.time() - a.hours * 3600
    total = 0
    for checkout in a.checkouts:
        gone = None
        if a.main and os.path.realpath(checkout) != os.path.realpath(a.main):
            # Cloned just after `git worktree add` wrote .git; ten minutes'
            # grace for the clone itself.
            cloned = os.lstat(os.path.join(checkout, ".git")).st_mtime + 600

            def gone(path, built, checkout=checkout, cloned=cloned):
                twin = os.path.join(a.main, os.path.relpath(path, checkout))
                return built <= cloned and not os.path.exists(twin)

        for rel in TARGETS:
            target = os.path.join(checkout, rel)
            if not os.path.isdir(target):
                continue
            for profile in profile_dirs(target):
                held = lock(profile)
                if held is None:
                    if not a.quiet:
                        print(f"  skipped {os.path.relpath(profile, checkout)}: building now")
                    continue
                try:
                    n, freed = prune_profile(profile, cutoff, a.keep, a.dry_run, gone)
                finally:
                    for fd in held:
                        os.close(fd)
                total += freed
                if n and not a.quiet:
                    print(f"  {os.path.relpath(profile, checkout)}: {n} old copies, {gb(freed)}")
    if not a.quiet or total:
        verb = "would free" if a.dry_run else "freed"
        print(f"prune: {verb} up to {gb(total)} (less where worktrees still share the blocks)")


if __name__ == "__main__":
    sys.exit(main())
