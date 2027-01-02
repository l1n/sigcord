"""Let a build in when the disk has room for it, and a big one when a build
slot is free (./dev runs this before every build).

Several agents build at once, each in its own worktree, and a build's
caches grow while it runs: three builds let in at 16 GB free once grew
together until 5.6 GB was left. So each build is let in against a budget
(docs/design/build-disk.md, The gate):

1. Budget. A build expects to grow its checkout's caches by E: the most
   this command grew them in this checkout over its last two runs, else in
   any checkout's last five, else a default (EXPECT), plus what it grows outside them
   (Gradle's caches, the emulator). It goes in when free space, less what
   the running builds may still grow (each one's E less what it has grown
   so far, but at least a quarter of E) and less what the builds queued
   before it expect, leaves E plus
   a floor (SG_DISK_FLOOR_GB, 10 GB). Small builds (test, shots, ...)
   too. Else it sweeps the caches (disk.py: superseded copies, dead
   profiles, worktrees idle for SG_IDLE_HOURS) and waits its turn, first
   come first served, saying why. Waiting helps only while a build runs
   or one waits ahead of it: when none does, nothing but this build will
   make room, so it sweeps harder, a step at a time (HARDER), and if
   that's not enough it says what holds the space and gives up at once.
2. The CPU. At most MAX_BUILDS builds of any kind run at once
   (SG_BUILD_MAX), and at most N big ones (--slots N), so a small one gets
   in beside the big. Main's own go first, the releases': while one waits,
   no other checkout's build takes the place or the slot it needs.
3. A holder process outlives this one. It keeps the slot, measures the
   build's growth now and then (its checkout's private bytes, disk.py
   measure), and when the ./dev process (--pid) ends it records that
   growth for next time, sweeps that checkout, and lets the slot go. It
   follows --pid, not this process, so `exec` keeps it and Gradle's or
   Flutter's daemons, which outlive the build, don't. `--done` ends it
   early: ./dev ui and signal go on to run the app in that process, for
   as long as it's open, and an open app isn't a build to wait for.

Records live in <main>/build/gate/ (run/<pid>.json per build, history.json)
and the slots in <main>/build/slots/, which older copies of this file in
older worktrees also take: their builds count with their command's default.

Exits 0 when the build may go ahead, 1 if it waited --wait-min minutes in
vain or even the harder sweep can't make room. SG_NO_GATE=1 in ./dev skips
it. SG_SWEEP_SCOPE=self keeps its sweeps to its own checkout.
"""

import argparse
import contextlib
import fcntl
import glob
import json
import os
import shutil
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
sys.dont_write_bytecode = True  # no __pycache__ in the checkout
import disk  # noqa: E402

GB = 1e9
# Growth of the checkout's caches a command is expected to cause, in GB,
# until it has history (measured: docs/design/build-disk.md, Numbers).
EXPECT = {
    "test-all": 12, "test-changed": 6, "apk": 6, "aab": 6, "listing": 4, "ios-sim": 6, "ios-adhoc": 6, "ios-store": 6, "mac-store": 4,
    "itest": 6, "release": 12, "mobile-run": 4, "signal": 5, "install": 5, "mac-build": 5,
    "fuzz": 2, "load": 2, "test": 3, "quick": 3, "ui": 3, "shot": 3, "shots": 3, "check": 4,
}
# Outside the checkout: Gradle's caches, the emulator's disk, pub's cache.
OUTSIDE = {"apk": 1, "aab": 1, "listing": 1, "itest": 1, "release": 2, "mobile-run": 1}
HISTORY = 5
# One test-all alone loads 8 cores 25 to 45 deep; five builds at once made
# it 186, and every one of them slow (docs/design/build-disk.md, The gate).
MAX_BUILDS = 3
# A `flutter run` session, idle most of the hours it's open.
SESSIONS = {"mobile-run"}
# A build that doesn't fit when nothing else is running or waiting ahead
# of it: nothing but it will make room, so it sweeps harder, a step at a
# time until it fits, cheapest loss first. A number: the caches of
# worktrees idle that many hours (never their sources, never main's, never
# a worktree with a build running or waiting, never a profile a build
# holds locked: disk.sweep_idle). "old": build copies superseded
# HARD_UNIT_HOURS ago and profiles unused for HARD_PROFILE_DAYS (rules 1 to
# 3 everywhere, main's too: nothing is running). Those come before
# worktrees idle only hours, whose agent may be back and building from
# cold: a superseded copy is wanted again only if its old inputs come back.
HARDER = (6, "old", 3, 1)
HARD_UNIT_HOURS = 1
HARD_PROFILE_DAYS = 1


def say(msg):
    print(f"gate: {msg}", file=sys.stderr, flush=True)


def count(n, unit):
    return f"{n:g} {unit}" + ("" if n == 1 else "s")


def free_bytes(path):
    return shutil.disk_usage(path).free


def alive(pid):
    return disk.alive(pid)


@contextlib.contextmanager
def locked(path):
    fd = os.open(path, os.O_RDWR | os.O_CREAT, 0o644)
    try:
        fcntl.flock(fd, fcntl.LOCK_EX)
        yield
    finally:
        os.close(fd)


class Gate:
    def __init__(self, a):
        self.a = a
        self.dir = os.path.join(a.main, "build", "gate")
        self.run = os.path.join(self.dir, "run")
        os.makedirs(self.run, exist_ok=True)
        os.makedirs(os.path.join(self.dir, "last"), exist_ok=True)
        self.lock = os.path.join(self.dir, "lock")
        self.history = os.path.join(self.dir, "history.json")
        self.floor = float(os.environ.get("SG_DISK_FLOOR_GB", 10)) * GB
        self.max = max(1, int(os.environ.get("SG_BUILD_MAX", MAX_BUILDS)))

    # -- records ----------------------------------------------------------

    def records(self):
        """Live builds' records; a dead one's is removed."""
        out = []
        for f in glob.glob(os.path.join(self.run, "*.json")):
            try:
                with open(f) as fh:
                    r = json.load(fh)
            except (OSError, ValueError):
                continue
            if alive(r.get("pid", 0)):
                out.append(r)
            else:
                with contextlib.suppress(OSError):
                    os.unlink(f)
        return out

    def write(self, r):
        path = os.path.join(self.run, f"{r['pid']}.json")
        tmp = path + ".tmp"
        with open(tmp, "w") as f:
            json.dump(r, f)
        os.replace(tmp, path)

    def remove(self, pid):
        for path in (os.path.join(self.run, f"{pid}.json"), self.done_path(pid)):
            with contextlib.suppress(OSError):
                os.unlink(path)

    def done_path(self, pid):
        return os.path.join(self.run, f"{pid}.done")

    def finish(self, pid):
        """--done: the build is over, though the process goes on (as the app)."""
        if os.path.exists(os.path.join(self.run, f"{pid}.json")):
            with open(self.done_path(pid), "a"):
                pass

    def building(self, pid):
        """Whether the ./dev process `pid` is still building: alive, and it
        hasn't said it's done."""
        return alive(pid) and not os.path.exists(self.done_path(pid))

    def touch_last(self, checkout):
        p = os.path.join(self.dir, "last", disk.record_name(checkout))
        with open(p, "a"):
            os.utime(p)

    def load_history(self):
        try:
            with open(self.history) as f:
                return json.load(f)
        except (OSError, ValueError):
            return {}

    def expected(self, what, checkout):
        """E in bytes: the most this command grew this checkout in its last
        two runs (a cold first build shouldn't hold back warm ones for
        long), else in any checkout's last five, else the default; plus what
        grows outside."""
        h = self.load_history().get(what, {})
        mine = h.get(disk.record_name(checkout))
        anyone = h.get("*")
        if mine:
            e = max(mine[-2:])
        elif anyone:
            e = max(anyone)
        else:
            e = EXPECT.get(what, 4) * GB
        return max(e, 0.5 * GB) + OUTSIDE.get(what, 0) * GB

    def record_growth(self, what, checkout, grown):
        with locked(self.lock):
            h = self.load_history()
            per = h.setdefault(what, {})
            for key in (disk.record_name(checkout), "*"):
                per[key] = (per.get(key, []) + [grown])[-HISTORY:]
            tmp = self.history + ".tmp"
            with open(tmp, "w") as f:
                json.dump(h, f)
            os.replace(tmp, self.history)

    # -- slots --------------------------------------------------------------

    def slot_holders(self):
        """(pid, what, checkout) of each taken slot, from the slot files."""
        out = []
        for path in glob.glob(os.path.join(self.a.main, "build", "slots", "*")):
            try:
                with open(path) as f:
                    pid, what, checkout = f.read().strip().split(" ", 2)
                pid = int(pid)
            except (OSError, ValueError):
                continue
            fd = os.open(path, os.O_RDWR)
            try:
                fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
                held = False
            except OSError:
                held = True
            finally:
                os.close(fd)
            if held and alive(pid):
                out.append((pid, what, checkout))
        return out

    def take_slot(self):
        """A locked fd on a free slot file, or None if all are taken."""
        slots = os.path.join(self.a.main, "build", "slots")
        os.makedirs(slots, exist_ok=True)
        for i in range(1, self.a.slots + 1):
            path = os.path.join(slots, str(i))
            fd = os.open(path, os.O_RDWR | os.O_CREAT, 0o644)
            try:
                fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except OSError:
                os.close(fd)
                continue
            os.ftruncate(fd, 0)
            os.write(fd, f"{self.a.pid} {self.a.what} {self.a.checkout}\n".encode())
            return fd
        return None

    # -- the budget ---------------------------------------------------------

    def promised(self, recs, me):
        """What running builds may still grow: per checkout, the sum of
        their E less the most any of them has seen it grow (builds in one
        checkout all see its whole growth). Builds of older gates, known
        only by their slot, count with their command's default."""
        by_checkout = {}
        for r in recs:
            if r["state"] == "running" and r["pid"] != me["pid"]:
                by_checkout.setdefault(r["checkout"], []).append(r)
        # One that has outgrown its expectation may not be done: it keeps
        # a quarter of it.
        total = 0.0
        for rs in by_checkout.values():
            expect = sum(r["expect"] for r in rs)
            total += max(expect - max(r.get("grown", 0) for r in rs), expect / 4)
        known = {r["pid"] for r in recs}
        for pid, what, _checkout in self.slot_holders():
            if pid not in known:
                total += EXPECT.get(what, 4) * GB
        return total

    def verdict(self, recs, me):
        """(room after this build, what the others hold) for the decision."""
        free = free_bytes(self.a.main)
        promised = self.promised(recs, me)
        queued = sum(r["expect"] for r in self.ahead(recs, me))
        return free - promised - queued - self.floor - me["expect"], free, promised, queued

    def ahead(self, recs, me):
        """Builds waiting before this one: main's, then first come, first
        served. Main's only if its gate says so ("first"): an older one goes
        by the tickets alone, and each would wait for the other."""
        def turn(r):
            return not r.get("first"), r["ticket"]
        return [r for r in recs if r["state"] == "waiting" and r["pid"] != me["pid"] and turn(r) < turn(me)]

    def crowded(self, recs, me):
        """What to wait for, for the CPU's sake, or None (slots aside)."""
        running = {r["pid"]: r["what"] for r in recs if r["state"] == "running" and r["pid"] != me["pid"]}
        for pid, what, _checkout in self.slot_holders():
            running.setdefault(pid, what)
        n = sum(what not in SESSIONS for what in running.values())
        if n >= self.max:
            return f"one of {n} running builds to end (at most {self.max} at once)"
        first = [r for r in self.ahead(recs, me) if r.get("first") and not me.get("first")]
        if first and (n + 1 >= self.max or self.a.slots > 0):
            return f"main's {first[0]['what']}, which goes first"
        return None

    def alone(self, recs, me):
        """Whether nothing but this build will make room: no build running
        (an older gate's known by its slot alone), and none waiting ahead
        that sweeps harder itself. An older gate's waiter only waits."""
        if any(r["state"] == "running" and r["pid"] != me["pid"] for r in recs):
            return False
        known = {r["pid"] for r in recs}
        if any(pid not in known for pid, _what, _checkout in self.slot_holders()):
            return False
        return not any(r.get("harder") for r in self.ahead(recs, me))

    def scope(self):
        """The one checkout its sweeps keep to (SG_SWEEP_SCOPE=self), or None."""
        return self.a.checkout if os.environ.get("SG_SWEEP_SCOPE") == "self" else None

    def harder_steps(self):
        """[(what it deletes, how)], cheapest loss first (HARDER)."""
        main, scope = self.a.main, self.scope()
        steps = []
        for h in HARDER:
            if h == "old":
                steps.append((f"build copies superseded {count(HARD_UNIT_HOURS, 'hour')} ago or more and"
                              f" profiles unused for {count(HARD_PROFILE_DAYS, 'day')}"
                              + (" in this checkout" if scope else ""),
                              lambda: disk.sweep(main, only=scope, quiet=True,
                                                 unit_hours=HARD_UNIT_HOURS, profile_days=HARD_PROFILE_DAYS)))
            elif scope is None and h < disk.IDLE_HOURS:
                steps.append((f"the caches of worktrees idle {count(h, 'hour')} or more",
                              lambda h=h: disk.sweep_idle_all(main, h)))
        return steps

    def give_up(self, me, free, room):
        """Alone, and the hardest sweep didn't make room: say so now, with
        what holds the space, rather than wait hours for nothing."""
        swept = ("old build copies and idle worktrees' caches" if self.scope() is None
                 else "this checkout's old build copies")
        say(f"not building: this {self.a.what} needs {(free - room) / GB:.1f} GB free"
            f" ({me['expect'] / GB:.1f} GB it may grow, {self.floor / GB:.0f} GB kept free),"
            f" and after deleting {swept} {free / GB:.1f} GB is free: {-room / GB:.1f} GB short."
            " Nothing else is running or waiting to free any, so waiting won't help."
            " What holds the space (./dev disk):")
        with contextlib.redirect_stdout(sys.stderr):
            disk.report(self.a.main)

    def room_for(self, whats):
        """Whether all these commands fit, one after another, as a release
        asks before it starts: the last one refused, after an hour of the
        others, is late to hear of it. Sweeps for it as the first of them
        would, but doesn't wait, and holds nothing for them: each still
        asks for itself."""
        a = self.a
        me = {"pid": a.pid, "what": "+".join(whats), "checkout": a.checkout, "ticket": time.time(),
              "expect": sum(self.expected(w, a.checkout) for w in whats), "first": a.checkout == a.main}
        steps = [lambda: disk.sweep(a.main, only=self.scope(), idle_hours=disk.IDLE_HOURS, quiet=True)]
        harder = [run for _what, run in self.harder_steps()]
        while True:
            with locked(self.lock):
                recs = self.records()
            room, free, promised, queued = self.verdict(recs, me)
            numbers = (f"{free / GB:.1f} GB free; all of it may grow {me['expect'] / GB:.1f} GB,"
                       f" other builds {(promised + queued) / GB:.1f} GB, and {self.floor / GB:.0f} GB stays free")
            if room >= 0:
                say(f"room for the whole run: {numbers}")
                return True
            if not steps and harder and self.alone(recs, me):
                steps, harder = harder, []
            if not steps:
                say(f"no room for the whole run, {-room / GB:.1f} GB short after sweeping: {numbers}."
                    " ./dev disk shows what holds the space")
                return False
            steps.pop(0)()

    def status(self, recs, me, free, promised, queued):
        running = [r for r in recs if r["state"] == "running"]
        names = ", ".join(f"{r['what']} in {disk.name_of(r['checkout'], self.a.main)}" for r in running) or "none"
        return (f"{free / GB:.0f} GB free; running builds ({names}) may grow {promised / GB:.0f} GB more,"
                f" builds queued before this one {queued / GB:.0f} GB; this {self.a.what} needs"
                f" {me['expect'] / GB:.0f} GB and {self.floor / GB:.0f} GB stays free")

    # -- the wait -----------------------------------------------------------

    def admit(self):
        a = self.a
        deadline = time.time() + a.wait_min * 60
        # "harder": this gate sweeps harder when alone (older ones don't).
        me = {"pid": a.pid, "what": a.what, "checkout": a.checkout, "state": "waiting",
              "ticket": time.time(), "since": time.time(), "grown": 0,
              "expect": self.expected(a.what, a.checkout), "harder": True, "first": a.checkout == a.main}
        told = swept = 0.0
        harder = 0  # steps of the harder sweep taken since the last ordinary one
        waited_space = False
        while True:
            slot = None
            with locked(self.lock):
                recs = self.records()
                room, free, promised, queued = self.verdict(recs, me)
                crowded = self.crowded(recs, me)
                if room >= 0 and not crowded and a.slots > 0:
                    slot = self.take_slot()
                if room >= 0 and not crowded and (a.slots == 0 or slot is not None):
                    me["state"] = "running"
                    me["since"] = time.time()
                    self.write(me)
                    # One left by an earlier process with this pid.
                    with contextlib.suppress(OSError):
                        os.unlink(self.done_path(a.pid))
                    self.touch_last(a.checkout)
                    if waited_space or told:
                        say("going ahead")
                    return me, slot
                self.write(me)
            now = time.time()
            # First, so that no `continue` below can skip it.
            if now > deadline:
                self.remove(a.pid)
                say(f"waited {a.wait_min:.0f} min in vain: not building. "
                    + self.status(recs, me, free, promised, queued)
                    + ". ./dev disk shows what holds the space")
                return None, None
            if room < 0:
                waited_space = True
                # Nothing else will free space or make room: waiting is in
                # vain. Sweep harder, a step at a time, then give up.
                alone, steps = self.alone(recs, me), self.harder_steps()
                if alone and harder >= len(steps) and not self.ahead(recs, me):
                    self.remove(a.pid)
                    self.give_up(me, free, room)
                    return None, None
                if now - swept > 600:
                    say(f"{free / GB:.0f} GB free isn't enough yet: sweeping old build caches")
                    disk.sweep(a.main, only=self.scope(), idle_hours=disk.IDLE_HOURS, quiet=True)
                    swept = time.time()
                    # Done in vain with an older gate's build waiting ahead:
                    # again later. Never midway, or slow steps would loop.
                    if harder >= len(steps):
                        harder = 0
                    continue
                if alone and harder < len(steps):
                    what, run = steps[harder]
                    harder += 1
                    say(f"{free / GB:.1f} GB free, {-room / GB:.1f} GB short, and nothing else is"
                        f" running or waiting: deleting {what}")
                    run()
                    continue
            if now - told > 300:
                if room < 0:
                    say("waiting for space: " + self.status(recs, me, free, promised, queued))
                elif crowded:
                    say(f"waiting for {crowded}")
                else:
                    holders = ", ".join(f"{w} in {os.path.basename(c)}" for _p, w, c in self.slot_holders())
                    say(f"waiting for one of {a.slots} build slots ({holders})")
                told = now
            time.sleep(10)


def hold(gate, me, slot):
    """Keep the slot and measure the build in a detached child until the
    ./dev process ends; then record its growth, sweep its checkout and let
    the slot go."""
    if os.fork() > 0:
        if slot is not None:
            os.close(slot)
        return
    os.setsid()
    null = os.open(os.devnull, os.O_RDWR)
    for std in (0, 1, 2):
        os.dup2(null, std)
    # Nothing else of the caller's (a pipe a reader waits to see closed).
    if slot is None:
        os.closerange(3, 4096)
    else:
        os.closerange(3, slot)
        os.closerange(slot + 1, 4096)
    with contextlib.suppress(OSError):
        os.nice(10)
    pid, checkout = me["pid"], me["checkout"]
    try:
        base = disk.measure(checkout)
        peak = 0
        wait = 30.0
        while gate.building(pid):
            t0 = time.time()
            peak = max(peak, disk.measure(checkout) - base)
            me["grown"] = peak
            if gate.building(pid):
                gate.write(me)
            # Measuring an "all" worktree takes ~10 s: keep it to a small
            # share of the time, and rarer as the build goes on.
            wait = min(300.0, max(wait * 1.5, 10 * (time.time() - t0)))
            end = time.time() + wait
            while time.time() < end and gate.building(pid):
                time.sleep(2)
        peak = max(peak, disk.measure(checkout) - base)
        gate.remove(pid)
        if slot is not None:
            os.close(slot)
        gate.record_growth(me["what"], checkout, max(0.0, peak))
        gate.touch_last(checkout)
        # Its own checkout, at most every ten minutes (the edit loop builds
        # often, and an "all" worktree takes seconds to go through).
        swept = os.path.join(gate.dir, "swept", disk.record_name(checkout))
        os.makedirs(os.path.dirname(swept), exist_ok=True)
        try:
            recent = time.time() - os.lstat(swept).st_mtime < 600
        except OSError:
            recent = False
        if not recent:
            with open(swept, "a"):
                os.utime(swept)
            disk.sweep(gate.a.main, only=checkout, quiet=True)
        # Worktrees nobody has built in for SG_IDLE_HOURS: at most hourly.
        stamp = os.path.join(gate.dir, "idle-swept")
        if os.environ.get("SG_SWEEP_SCOPE") != "self":
            try:
                last = os.lstat(stamp).st_mtime
            except OSError:
                last = 0
            if time.time() - last > 3600:
                with open(stamp, "a"):
                    os.utime(stamp)
                disk.sweep_idle_all(gate.a.main, disk.IDLE_HOURS)
    finally:
        os._exit(0)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--main", required=True)
    ap.add_argument("--checkout", required=True)
    ap.add_argument("--pid", type=int, required=True)
    ap.add_argument("--what", default="build")
    ap.add_argument("--slots", type=int, default=0)
    ap.add_argument("--wait-min", type=float, default=float(os.environ.get("SG_GATE_WAIT_MIN", 240)))
    # Older ./dev scripts pass it; the floor and the budget replace it.
    ap.add_argument("--min-gb", type=float, default=None, help=argparse.SUPPRESS)
    ap.add_argument("--done", action="store_true", help="--pid's build is over, though it goes on running")
    ap.add_argument("--room", nargs="+", metavar="WHAT", help="only say whether these commands all fit, one after another")
    a = ap.parse_args()
    gate = Gate(a)
    if a.room:
        return 0 if gate.room_for(a.room) else 1
    if a.done:
        gate.finish(a.pid)
        return 0
    me, slot = gate.admit()
    if me is None:
        return 1
    hold(gate, me, slot)
    return 0


if __name__ == "__main__":
    sys.exit(main())
