"""Wait for disk space and a build slot before a build (./dev runs this).

Several agents build at once, each in its own worktree. Without a gate they
filled the disk and each stopped to ask; now a build waits its turn here:

1. Space: below --min-gb free, it first deletes old build copies (prune.py,
   main and every worktree), then waits for space to come back.
2. Slot (--slots N): at most N big builds run at once on this machine. The
   slot is held by a small process that lets go when the ./dev process
   (--pid) ends, so `exec` and child processes keep it, and Gradle's or
   Flutter's daemons, which outlive the build, don't.

Exits 0 when the build may go ahead, 1 if it waited --wait-min minutes in
vain. SG_NO_GATE=1 in ./dev skips it.
"""

import argparse
import fcntl
import glob
import os
import shutil
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))


def free_gb(path):
    return shutil.disk_usage(path).free / 2**30


def say(msg):
    print(f"gate: {msg}", file=sys.stderr, flush=True)


def worktrees(main):
    base = os.environ.get("SG_WORKTREES") or os.path.join(os.path.dirname(main), "sg-wt")
    return sorted(p for p in glob.glob(os.path.join(base, "*")) if os.path.isfile(os.path.join(p, ".git")))


def prune(main):
    subprocess.run([sys.executable, "-I", os.path.join(HERE, "prune.py"), "--quiet", "--main", main, main, *worktrees(main)], check=False)


def alive(pid):
    try:
        os.kill(pid, 0)
        return True
    except ProcessLookupError:
        return False
    except PermissionError:
        return True


def wait_for_space(a, deadline):
    if free_gb(a.main) >= a.min_gb:
        return True
    say(f"{free_gb(a.main):.0f} GB free, under {a.min_gb} GB: deleting old build copies")
    prune(a.main)
    told = 0.0
    while free_gb(a.main) < a.min_gb:
        if time.time() > deadline:
            say(f"still only {free_gb(a.main):.0f} GB free after {a.wait_min} min: not building")
            return False
        if time.time() - told > 300:
            say(f"{free_gb(a.main):.0f} GB free: waiting for {a.min_gb} GB (other builds, or ./dev worktree rm of a merged one)")
            told = time.time()
        time.sleep(20)
    return True


def take_slot(a, deadline):
    """A locked fd on a free slot file, waiting for one if all are taken."""
    slots = os.path.join(a.main, "build", "slots")
    os.makedirs(slots, exist_ok=True)
    told = False
    while True:
        for i in range(1, a.slots + 1):
            path = os.path.join(slots, str(i))
            fd = os.open(path, os.O_RDWR | os.O_CREAT, 0o644)
            try:
                fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except OSError:
                os.close(fd)
                continue
            os.ftruncate(fd, 0)
            os.write(fd, f"{a.pid} {a.what} {a.checkout}\n".encode())
            return fd
        if time.time() > deadline:
            say(f"no build slot came free in {a.wait_min} min: not building")
            return None
        if not told:
            busy = []
            for i in range(1, a.slots + 1):
                try:
                    with open(os.path.join(slots, str(i))) as f:
                        busy.append(f.read().strip().split(" ", 2)[1:])
                except OSError:
                    pass
            names = ", ".join(f"{w[0]} in {os.path.basename(w[1])}" for w in busy if len(w) == 2)
            say(f"waiting for one of {a.slots} build slots ({names})")
            told = True
        time.sleep(5)


def hold(fd, pid):
    """Keep the slot's lock in a detached child until `pid` ends."""
    if os.fork() > 0:
        os.close(fd)
        return
    os.setsid()
    null = os.open(os.devnull, os.O_RDWR)
    for std in (0, 1, 2):
        os.dup2(null, std)
    # Nothing else of the caller's (a pipe a reader waits to see closed).
    os.closerange(3, fd)
    os.closerange(fd + 1, 4096)
    while alive(pid):
        time.sleep(2)
    os._exit(0)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--main", required=True)
    ap.add_argument("--checkout", required=True)
    ap.add_argument("--pid", type=int, required=True)
    ap.add_argument("--what", default="build")
    ap.add_argument("--min-gb", type=float, default=15)
    ap.add_argument("--slots", type=int, default=0)
    ap.add_argument("--wait-min", type=float, default=60)
    a = ap.parse_args()
    deadline = time.time() + a.wait_min * 60
    if not wait_for_space(a, deadline):
        return 1
    if a.slots > 0:
        fd = take_slot(a, deadline)
        if fd is None:
            return 1
        hold(fd, a.pid)
    return 0


if __name__ == "__main__":
    sys.exit(main())
