"""Tests for the build gate (gate.py) and the sweep's ages (disk.py), on fake
disk numbers, build records and a fake clock: nothing is built, no space is
used, and nothing outside a temporary folder is touched.

    python3 -I scripts/test_gate.py
"""

import argparse
import atexit
import contextlib
import fcntl
import io
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import time
import unittest
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
sys.dont_write_bytecode = True
import disk  # noqa: E402
import gate  # noqa: E402

GB = 1e9
ME = 1001
# What the sweeps here write down isn't for the real log.
LOGS = tempfile.mkdtemp(prefix="sweeps-")
atexit.register(shutil.rmtree, LOGS, ignore_errors=True)
LOG = os.environ["SG_SWEEP_LOG"] = os.path.join(LOGS, "sweeps.log")


class Clock:
    """gate.py's `time`: sleeping only moves the clock on."""

    def __init__(self):
        self.now = 1_800_000_000.0
        self.slept = 0.0

    def time(self):
        return self.now

    def sleep(self, s):
        self.now += s
        self.slept += s


class FakeDisk:
    """Free space, and what each sweep would free: worktrees idle so many
    hours holding so many bytes of caches, and old build copies that only
    a sweep with shorter ages takes."""

    def __init__(self, clock, free, idle=(), old_copies=0, cost=0):
        self.clock = clock
        self.cost = cost  # seconds each sweep takes
        self.free = free
        self.idle = list(idle)  # [(hours idle, bytes)]
        self.old_copies = old_copies
        self.calls = []  # (kind, hours, only, when)
        self.whys = set()

    def _idle(self, hours):
        for w in list(self.idle):
            if w[0] >= hours:
                self.free += w[1]
                self.idle.remove(w)

    def sweep(self, main, only=None, idle_hours=None, dry_run=False, quiet=False,
              unit_hours=disk.UNIT_HOURS, profile_days=disk.PROFILE_DAYS, why=""):
        self.whys.add(why)
        hard = unit_hours < disk.UNIT_HOURS or profile_days < disk.PROFILE_DAYS
        self.calls.append(("hard" if hard else "sweep", idle_hours, only, self.clock.now))
        self.clock.now += self.cost
        if idle_hours is not None and only is None:
            self._idle(idle_hours)
        if hard:
            self.free += self.old_copies
            self.old_copies = 0
        return 0

    def sweep_idle_all(self, main, idle_hours, dry_run=False, quiet=True, why=""):
        self.whys.add(why)
        self.calls.append(("idle", idle_hours, None, self.clock.now))
        self.clock.now += self.cost
        self._idle(idle_hours)
        return 0

    def kinds(self):
        return [(k, h) for k, h, _o, _t in self.calls]


class Rig(unittest.TestCase):
    """One waiting test-all (pid ME) in worktree `wt`, expecting 8.7 GB
    (the most any checkout's test-all grew), with 10 GB kept free."""

    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="gate-test-")
        self.addCleanup(shutil.rmtree, self.tmp, ignore_errors=True)
        self.main = os.path.join(self.tmp, "main")
        self.wt = os.path.join(self.tmp, "sg-wt", "wt")
        os.makedirs(os.path.join(self.main, "build", "gate"))
        os.makedirs(self.wt)
        with open(os.path.join(self.main, "build", "gate", "history.json"), "w") as f:
            json.dump({"test-all": {"*": [0.5 * GB, 8.7 * GB, 0.0]}}, f)
        self.clock = Clock()
        self.until = {ME: float("inf")}  # pid -> when it ends
        env = {k: v for k, v in os.environ.items()
               if k not in ("SG_DISK_FLOOR_GB", "SG_BUILD_MAX", "SG_SWEEP_SCOPE", "SG_IDLE_HOURS")}
        for p in (mock.patch.dict(os.environ, env, clear=True),
                  mock.patch.object(gate, "time", self.clock),
                  mock.patch.object(gate, "alive", lambda pid: self.clock.now < self.until.get(pid, 0)),
                  mock.patch.object(disk, "report", lambda main: print("REPORT of " + main)),
                  mock.patch.object(disk, "IDLE_HOURS", 24.0)):
            p.start()
            self.addCleanup(p.stop)

    def fake_disk(self, **kw):
        d = FakeDisk(self.clock, **kw)
        for name in ("sweep", "sweep_idle_all"):
            p = mock.patch.object(disk, name, getattr(d, name))
            p.start()
            self.addCleanup(p.stop)
        p = mock.patch.object(gate, "free_bytes", lambda path: d.free)
        p.start()
        self.addCleanup(p.stop)
        return d

    def gate(self, slots=0, wait_min=240, what="test-all", pid=ME, checkout=None, last=False):
        a = argparse.Namespace(main=self.main, checkout=checkout or self.wt, pid=pid, what=what,
                               slots=slots, wait_min=wait_min, min_gb=None, last=last, done=False)
        return gate.Gate(a)

    def record(self, pid, state, expect, ticket_ago=60, grown=0, checkout=None, harder=True, ends_in=None, what="test-all", first=False):
        """Another build's record; it ends (its pid dies) after ends_in seconds."""
        r = {"pid": pid, "what": what, "checkout": checkout or os.path.join(self.tmp, "sg-wt", "other"),
             "state": state, "ticket": self.clock.now - ticket_ago, "since": self.clock.now - ticket_ago,
             "grown": grown, "expect": expect}
        if harder:
            r["harder"] = True
        if first:
            r["first"] = True
        os.makedirs(os.path.join(self.main, "build", "gate", "run"), exist_ok=True)
        with open(os.path.join(self.main, "build", "gate", "run", f"{pid}.json"), "w") as f:
            json.dump(r, f)
        self.until[pid] = self.clock.now + ends_in if ends_in is not None else float("inf")

    def admit(self, g):
        err = io.StringIO()
        with contextlib.redirect_stderr(err), contextlib.redirect_stdout(err):
            me, slot = g.admit()
        if slot is not None:
            os.close(slot)
        return me, err.getvalue()


class GateTest(Rig):
    # -- the deadlock ---------------------------------------------------------

    def test_deadlock_alone_takes_idle_worktree(self):
        """What was reported: 12 GB free, nothing running, a test-all that
        needs 8.7 + 10 GB. The ordinary sweep (worktrees idle a day) finds
        nothing; a worktree idle 4.5 hours holds 13.6 GB. It used to wait
        240 minutes and give up; now it takes that worktree's caches, going
        no further than it must, and goes ahead without waiting."""
        d = self.fake_disk(free=12 * GB, idle=[(4.5, 13.6 * GB), (0.5, 9 * GB)])
        me, err = self.admit(self.gate())
        self.assertIsNotNone(me, err)
        self.assertEqual(me["state"], "running")
        self.assertEqual(self.clock.slept, 0, err)
        self.assertEqual(d.kinds(), [("sweep", 24.0), ("idle", 6), ("hard", None), ("idle", 3)])
        self.assertEqual(d.idle, [(0.5, 9 * GB)], "the worktree idle half an hour keeps its caches")
        self.assertIn("nothing else is running or waiting", err)
        self.assertIn("going ahead", err)

    def test_alone_and_nothing_to_take_fails_at_once(self):
        """Even the hardest sweep can't make room: it says what it needs,
        what it found and what holds the space, and fails at once."""
        d = self.fake_disk(free=12 * GB, idle=[(0.5, 9 * GB)], old_copies=1 * GB)
        me, err = self.admit(self.gate())
        self.assertIsNone(me)
        self.assertEqual(self.clock.slept, 0, err)
        self.assertEqual(d.kinds(), [("sweep", 24.0), ("idle", 6), ("hard", None), ("idle", 3), ("idle", 1)])
        self.assertIn("needs 18.7 GB free (8.7 GB", err)
        self.assertIn("13.0 GB is free", err)
        self.assertIn("5.7 GB short", err)
        self.assertIn("REPORT of " + self.main, err)
        # Its record goes with it: no one waits behind a build that gave up.
        self.assertEqual(os.listdir(os.path.join(self.main, "build", "gate", "run")), [])

    def test_slow_sweeps_still_give_up(self):
        """Sweeps that take minutes each: the ordinary sweep every ten
        minutes doesn't start the harder one over, so it ends."""
        d = self.fake_disk(free=12 * GB, cost=6 * 60)
        start = self.clock.now
        me, err = self.admit(self.gate())
        self.assertIsNone(me)
        self.assertIn("not building", err)
        self.assertLess(self.clock.now - start, 60 * 60)
        self.assertEqual([k for k, _h in d.kinds()].count("hard"), 1, d.kinds())

    def test_old_copies_before_recently_idle_worktrees(self):
        """Old build copies (superseded units, unused profiles) go before
        the caches of a worktree idle only a few hours, whose agent may be
        back: they're cheaper to lose."""
        d = self.fake_disk(free=12 * GB, idle=[(4.5, 13.6 * GB)], old_copies=7 * GB)
        me, err = self.admit(self.gate())
        self.assertIsNotNone(me, err)
        self.assertEqual(d.kinds(), [("sweep", 24.0), ("idle", 6), ("hard", None)])
        self.assertEqual(d.idle, [(4.5, 13.6 * GB)])

    def test_sweep_scope_self_stays_in_its_checkout(self):
        """SG_SWEEP_SCOPE=self: no other worktree's caches, only its own old copies."""
        os.environ["SG_SWEEP_SCOPE"] = "self"
        d = self.fake_disk(free=12 * GB, idle=[(4.5, 13.6 * GB)])
        me, err = self.admit(self.gate())
        self.assertIsNone(me)
        self.assertEqual([(k, o) for k, _h, o, _t in d.calls], [("sweep", self.wt), ("hard", self.wt)])

    def test_fits_after_ordinary_sweep(self):
        """No harder sweep when the ordinary one makes room. It says what
        it does, and the sweep is told why."""
        d = self.fake_disk(free=12 * GB, idle=[(30, 8 * GB), (4.5, 13.6 * GB)])
        me, err = self.admit(self.gate())
        self.assertIsNotNone(me, err)
        self.assertEqual(d.kinds(), [("sweep", 24.0)])
        self.assertIn("isn't enough yet: sweeping old build caches", err)
        self.assertEqual(d.whys, {"./dev test-all in wt didn't fit on the disk"})

    # -- when others can still change things, it waits as before -------------

    def test_running_build_waits_then_sweeps_harder(self):
        """A build running elsewhere may end and give back what it may
        still grow: wait for it, and take nothing harder meanwhile. Once
        it's gone and still no room, sweep harder."""
        d = self.fake_disk(free=12 * GB, idle=[(4.5, 13.6 * GB)])
        self.record(2002, "running", 2 * GB, ends_in=20 * 60)
        me, err = self.admit(self.gate())
        self.assertIsNotNone(me, err)
        harder = [(k, h, t) for k, h, _o, t in d.calls if k == "idle"]
        self.assertTrue(harder, err)
        self.assertTrue(all(t >= self.until[2002] for _k, _h, t in harder), d.calls)
        self.assertLess(self.clock.slept, 30 * 60)

    def test_waiter_ahead_sweeps_first(self):
        """First come, first served: a build waiting ahead of it that sweeps
        harder itself does that; this one waits behind it."""
        d = self.fake_disk(free=12 * GB, idle=[(4.5, 13.6 * GB)])
        self.record(3003, "waiting", 2 * GB)
        me, err = self.admit(self.gate(wait_min=30))
        self.assertIsNone(me)
        self.assertNotIn("idle", [k for k, _h in d.kinds()])
        self.assertIn("waited 30 min in vain", err)

    def test_older_gate_waiting_ahead(self):
        """A build of an older gate waiting ahead only waits: this one
        sweeps harder for both, and makes room for both."""
        d = self.fake_disk(free=12 * GB, idle=[(4.5, 13.6 * GB)])
        self.record(3003, "waiting", 2 * GB, harder=False)
        me, err = self.admit(self.gate())
        self.assertIsNotNone(me, err)
        self.assertIn(("idle", 3), d.kinds())

    def test_older_gate_ahead_no_room_keeps_waiting(self):
        """...but doesn't give up at once while it's ahead: it may give up
        itself, and then this one may fit."""
        d = self.fake_disk(free=12 * GB)
        self.record(3003, "waiting", 2 * GB, harder=False, ends_in=15 * 60)
        me, err = self.admit(self.gate())
        self.assertIsNone(me)
        self.assertGreaterEqual(self.clock.slept, 15 * 60)
        self.assertLess(self.clock.slept, 30 * 60)
        self.assertIn("needs 18.7 GB free", err)

    def test_older_gate_slot_counts_as_running(self):
        """A build of an older gate, known only by the slot it holds, is running."""
        self.fake_disk(free=12 * GB)
        slots = os.path.join(self.main, "build", "slots")
        os.makedirs(slots)
        with open(os.path.join(slots, "1"), "w") as f:
            f.write(f"4004 apk {self.main}\n")
        fd = os.open(os.path.join(slots, "1"), os.O_RDWR)
        self.addCleanup(os.close, fd)
        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        self.until[4004] = float("inf")
        g = self.gate()
        me = {"pid": ME, "ticket": self.clock.now, "state": "waiting"}
        self.assertFalse(g.alone(g.records(), me))
        self.until[4004] = 0
        self.assertTrue(g.alone(g.records(), me))

    # -- the CPU ---------------------------------------------------------------

    def test_small_builds_wait_at_the_cap_too(self):
        self.fake_disk(free=200 * GB)
        for pid, ends in ((2001, 100), (2002, 500), (2003, 900)):
            self.record(pid, "running", 1 * GB, ends_in=ends)
        me, err = self.admit(self.gate(what="test"))
        self.assertIsNotNone(me)
        self.assertIn("at most 3 at once", err)
        self.assertTrue(100 <= self.clock.slept < 130, self.clock.slept)

    def test_an_open_flutter_run_isnt_a_build(self):
        self.fake_disk(free=200 * GB)
        for pid in (2001, 2002, 2003):
            self.record(pid, "running", 1 * GB, what="mobile-run")
        self.assertIsNotNone(self.admit(self.gate(what="test"))[0])
        self.assertEqual(self.clock.slept, 0)

    def test_mains_builds_go_first(self):
        """A release's build that came later: a big build waits for it, and
        a small one only leaves it a place."""
        self.fake_disk(free=200 * GB)
        self.record(2001, "running", 1 * GB)
        self.record(3001, "waiting", 1 * GB, ticket_ago=-5, checkout=self.main, ends_in=300, first=True)
        me, err = self.admit(self.gate(slots=2))
        self.assertIsNotNone(me)
        self.assertIn("main's test-all, which goes first", err)
        self.assertTrue(300 <= self.clock.slept < 330, self.clock.slept)

    def test_a_small_build_leaves_main_a_place(self):
        self.fake_disk(free=200 * GB)
        self.record(3001, "waiting", 1 * GB, ticket_ago=-5, checkout=self.main, first=True)
        self.record(2001, "running", 1 * GB)
        g = self.gate(what="test")
        me = {"pid": ME, "ticket": self.clock.now, "state": "waiting", "checkout": g.a.checkout}
        self.assertIsNone(g.crowded(g.records(), me))
        self.record(2002, "running", 1 * GB)
        self.assertIn("goes first", g.crowded(g.records(), me))

    def test_an_older_gates_build_in_main_goes_by_its_ticket(self):
        """It waits for who came before it: were this one to wait for it
        too, neither would ever sweep or go in."""
        d = self.fake_disk(free=12 * GB, old_copies=30 * GB)
        self.record(3001, "waiting", 9 * GB, ticket_ago=-5, checkout=self.main)
        self.assertIsNotNone(self.admit(self.gate(slots=2))[0])
        self.assertIn(("hard", None), d.kinds())
        self.assertLess(self.clock.slept, 60)

    def test_a_warm_goes_last(self):
        """`./dev warm` held a place for 23 minutes while four builds waited.
        Now it lets in those that came after it too, main's own warm as well,
        and nobody waits behind it."""
        self.fake_disk(free=200 * GB)
        for checkout in (self.wt, self.main):
            self.record(3001, "waiting", 1 * GB, ticket_ago=-5, ends_in=300)
            self.clock.slept = 0
            me, err = self.admit(self.gate(what="warm-core", checkout=checkout, last=True))
            self.assertIsNotNone(me)
            self.assertIn("they go first", err)
            self.assertTrue(300 <= self.clock.slept < 330, self.clock.slept)
            # Older gates go by the ticket alone.
            other = {"pid": 3002, "ticket": self.clock.now + 86400}
            self.assertEqual(self.gate(pid=3002).ahead([me | {"state": "waiting"}], other), [])
            me, err = self.admit(self.gate(what="warm-core", checkout=checkout, last=True))
            self.assertEqual(err, "", "nobody waits: at once")

    def test_main_doesnt_wait_for_who_came_before(self):
        self.fake_disk(free=200 * GB)
        self.record(2001, "running", 1 * GB)
        self.record(3001, "waiting", 1 * GB, ticket_ago=600)
        self.assertIsNotNone(self.admit(self.gate(slots=2, checkout=self.main))[0])
        self.assertEqual(self.clock.slept, 0)

    # -- the slot wait, and builds that go on to run an app -------------------

    def test_done_ends_the_build(self):
        """./dev ui and signal run the app they built in the same process:
        once they say the build is over, it no longer counts as building,
        though the process lives on."""
        self.fake_disk(free=100 * GB)
        g = self.gate(what="ui")
        me, err = self.admit(g)
        self.assertTrue(g.building(ME))
        g.finish(ME)
        self.assertFalse(g.building(ME))
        g.remove(ME)
        self.assertEqual(os.listdir(g.run), [])
        # A marker left by an earlier process with this pid doesn't end a new build.
        open(g.done_path(ME), "w").close()
        me, err = self.admit(g)
        self.assertTrue(g.building(ME))

    def test_done_without_a_build_leaves_nothing(self):
        g = self.gate(what="ui")
        g.finish(ME)
        self.assertFalse(os.path.exists(g.done_path(ME)))


class RoomTest(Rig):
    """Room for a whole release, asked before it starts."""

    WHATS = ["test-all", "mac-build", "itest"]  # 8.7 + 5 + 7 GB, and 10 kept free

    def room(self, whats=None):
        err = io.StringIO()
        with contextlib.redirect_stderr(err):
            ok = self.gate(what="room").room_for(whats or self.WHATS)
        self.assertEqual(self.clock.slept, 0, "it never waits")
        self.assertEqual(os.listdir(os.path.join(self.main, "build", "gate", "run")), self.running)
        return ok, err.getvalue()

    running = []

    def test_enough_for_each_but_not_for_all(self):
        d = self.fake_disk(free=29.3 * GB)
        ok, err = self.room()
        self.assertFalse(ok)
        self.assertIn("1.4 GB short after sweeping", err)
        self.assertEqual(d.kinds(), [("sweep", 24.0), ("idle", 6), ("hard", None), ("idle", 3), ("idle", 1)])
        self.assertTrue(self.room(["itest"])[0], "what's left of it fits")

    def test_room_at_once_or_after_a_sweep(self):
        d = self.fake_disk(free=30.8 * GB)
        self.assertTrue(self.room()[0])
        self.assertEqual(d.kinds(), [])
        d.free, d.idle = 20 * GB, [(4.5, 13.6 * GB), (2, 9 * GB)]
        self.assertTrue(self.room()[0])
        self.assertEqual(d.idle, [(2, 9 * GB)], "no more than it must")

    def test_beside_another_build_it_only_sweeps_what_is_old(self):
        d = self.fake_disk(free=31 * GB, idle=[(4.5, 13.6 * GB)])
        self.record(2002, "running", 3 * GB)
        self.running = ["2002.json"]
        ok, err = self.room()
        self.assertFalse(ok)
        self.assertIn("other builds 3.0 GB", err)
        self.assertEqual(d.kinds(), [("sweep", 24.0)])


class WorktreesTest(unittest.TestCase):
    """Whose caches rule 4 takes, on a repository of one file with a few
    worktrees."""

    def setUp(self):
        self.tmp = os.path.realpath(tempfile.mkdtemp(prefix="worktrees-test-"))
        self.addCleanup(shutil.rmtree, self.tmp, ignore_errors=True)
        self.main = os.path.join(self.tmp, "main")
        os.makedirs(self.main)
        for k, v in {"SG_WHOLE_DISK": "1", "GIT_AUTHOR_NAME": "a", "GIT_AUTHOR_EMAIL": "a@example.com", "GIT_COMMITTER_NAME": "a", "GIT_COMMITTER_EMAIL": "a@example.com",
                     "SG_WORKTREES": os.path.join(self.tmp, "wt")}.items():
            patch = mock.patch.dict(os.environ, {k: v})
            patch.start()
            self.addCleanup(patch.stop)
        disk.git(self.main, "init", "-q", "-b", "main")
        self.commit(self.main, "one")

    def commit(self, checkout, text):
        with open(os.path.join(checkout, "file"), "w") as f:
            f.write(text)
        with open(os.path.join(checkout, ".gitignore"), "w") as f:
            f.write("target\n")
        disk.git(checkout, "add", ".")
        disk.git(checkout, "commit", "-q", "-m", text)

    def worktree(self, name, commits=0, merged=False):
        path = os.path.join(self.tmp, "wt", name)
        disk.git(self.main, "worktree", "add", "-q", "-b", name, path)
        for n in range(commits):
            self.commit(path, f"{name} {n}")
        if merged:
            disk.git(self.main, "merge", "-q", "--no-ff", "-m", f"Merge {name}", name)
        os.makedirs(os.path.join(path, "target", "debug", "build"))
        return path

    def idle(self, hours, path):
        then = time.time() - hours * 3600
        for top in (path, disk.git_dir(path)):
            for d, dirs, files in os.walk(top):
                for f in files + dirs:
                    os.utime(os.path.join(d, f), (then, then))

    def left(self):
        disk.sweep_idle_all(self.main, 24)
        return self.warm()

    def warm(self):
        return [os.path.basename(c) for c in disk.worktrees(self.main) if disk.warm(c)]

    def test_a_finished_worktree_lets_its_caches_go(self):
        done = self.worktree("done", commits=2, merged=True)
        todo = self.worktree("todo", commits=1)
        new = self.worktree("new")
        more = self.worktree("more", commits=1, merged=True)
        with open(os.path.join(more, "file"), "w") as f:
            f.write("not committed yet")
        self.assertEqual(self.left(), ["done", "more", "new", "todo"])
        for path in (done, todo, new, more):
            self.idle(1, path)
        self.assertEqual(self.left(), ["more", "new", "todo"])
        self.assertTrue(os.path.exists(os.path.join(done, "file")), "never the sources")

    def test_looking_isnt_activity(self):
        path = self.worktree("todo", commits=1)
        self.idle(3, path)
        os.utime(os.path.join(path, "file"))
        disk.finished(path, self.main)
        self.assertGreater(time.time() - disk.last_activity(path, self.main), 2 * 3600)

    def test_all_of_them_together_stay_under_the_limit(self):
        """The one idle longest goes first, whoever holds most; never one
        built in within the hour, nor main's."""
        mb = 1 << 20
        for path, size in [(self.main, 3)] + [(self.worktree(f"w{n}", commits=1), size) for n, size in enumerate((5, 1, 2, 4))]:
            unit = os.path.join(path, "target", "debug", "build", "app", "aaaa")
            os.makedirs(unit)
            with open(os.path.join(unit, "app"), "wb") as f:
                f.write(os.urandom(size * mb))
        for n, hours in enumerate((0.2, 5, 2, 3)):
            self.idle(hours, os.path.join(self.tmp, "wt", f"w{n}"))
        hold = lambda limit, **how: disk.hold_to(self.main, limit * mb, **how) // mb
        free = mock.patch.object(disk.shutil, "disk_usage", lambda p: mock.Mock(free=20 * mb))
        free.start()
        self.addCleanup(free.stop)
        self.assertEqual(hold(16), 15)
        self.assertEqual(self.warm(), ["w0", "w1", "w2", "w3"])
        self.assertEqual(hold(1, dry_run=True), 8, "what it would come to")
        self.assertEqual(self.warm(), ["w0", "w1", "w2", "w3"])
        self.assertEqual(hold(16, room=20 * mb), 15, "20 are free")
        self.assertEqual(hold(16, room=21 * mb), 14, "one short: w1, idle for five hours")
        self.assertEqual(self.warm(), ["w0", "w2", "w3"])
        with open(LOG) as f:
            log = f.read().splitlines()[-3:]
        self.assertRegex(log[0], r"^20\d\d-.* test_gate.py .*whole disk: all caches together 0.0 GB, 0.0 GB allowed$")
        self.assertRegex(log[1], r"  w1: target \(idle longest, for 5 hours\): 0.0 GB own, ")
        self.assertRegex(log[2], r"  whole disk: 0.0 GB now$")
        self.assertEqual(hold(11), 10, "then w3")
        self.assertEqual(self.warm(), ["w0", "w2"])
        self.assertEqual(hold(1), 8)
        self.assertEqual(self.warm(), ["w0"])
        self.assertTrue(os.path.isdir(os.path.join(self.main, "target", "debug")))

    def test_one_kept_or_in_use_is_left_alone(self):
        """A paused worktree (git worktree lock), and one whose test or app
        still runs, with no build and no shell in it."""
        kept, runs = self.worktree("kept", commits=1, merged=True), self.worktree("runs", commits=1)
        program = os.path.join(runs, "target", "debug", "app")
        shutil.copy("/bin/sleep", program)
        for path in (kept, runs):
            self.idle(50, path)
        disk.git(self.main, "worktree", "lock", "--reason", "paused", kept)
        app = subprocess.Popen([program, "60"], cwd="/")
        self.addCleanup(app.wait)
        self.addCleanup(app.kill)
        self.assertEqual(self.left(), ["kept", "runs"])
        disk.hold_to(self.main, 0)
        self.assertEqual(self.warm(), ["kept", "runs"])
        app.kill()
        app.wait()
        disk.git(self.main, "worktree", "unlock", kept)
        self.assertEqual(self.left(), [])

    def test_after_a_build(self):
        """It sweeps its own checkout, and nobody else's: the objects at
        once, the rest at most every ten minutes."""
        path, did = self.worktree("busy", commits=1), []
        stamps = os.path.join(self.main, "build", "gate")
        for name in ("sweep", "sweep_idle_all", "hold_to", "whole_disk"):
            p = mock.patch.object(disk, name, lambda *a, name=name, **k: did.append((name, k.get("only"))))
            p.start()
            self.addCleanup(p.stop)

        def after(minutes):
            self.later(stamps, minutes)
            did.clear()
            disk.after_build(self.main, path)
            return list(did)

        self.assertEqual(after(0), [("sweep", path)])
        self.assertEqual(after(5), [])
        self.assertEqual(after(6), [("sweep", path)])
        # And it counts as use, for a build that ./dev doesn't know of.
        self.idle(30, path)
        disk.after_build(self.main, path)
        self.assertLess(time.time() - disk.last_activity(path, self.main), 60)
        did.clear()
        disk.after_build(self.main, self.tmp)
        self.assertEqual(did, [], "not a checkout of ours")

    def later(self, folder, minutes):
        for d, _, files in os.walk(folder):
            for f in files:
                t = os.lstat(os.path.join(d, f)).st_mtime - minutes * 60
                os.utime(os.path.join(d, f), (t, t))

    def test_the_whole_disk_when_its_due(self):
        """Hourly, and every ten minutes while the disk is short."""
        free, did = 100e9, []
        for name in ("sweep", "hold_to"):
            p = mock.patch.object(disk, name, lambda *a, name=name, **k: did.append(name))
            p.start()
            self.addCleanup(p.stop)
        p = mock.patch.object(disk.shutil, "disk_usage", lambda p: mock.Mock(free=free))
        p.start()
        self.addCleanup(p.stop)

        def look(minutes):
            self.later(os.path.join(self.main, "build", "gate"), minutes)
            did.clear()
            disk.whole_disk(self.main, quiet=True, if_due=True)
            return list(did)

        self.assertEqual(look(0), ["sweep", "hold_to"])
        self.assertEqual(look(50), [])
        self.assertEqual(look(11), ["sweep", "hold_to"])
        free = 30e9
        self.assertEqual(look(5), [])
        self.assertEqual(look(6), ["sweep", "hold_to"])

    def test_a_worktrees_copy_leaves_the_whole_disk_alone(self):
        """This is such a copy, or main's own of another repository."""
        for path in (self.worktree("one", commits=1), self.worktree("two", commits=1)):
            self.idle(50, path)
        os.environ.pop("SG_WHOLE_DISK")
        with contextlib.redirect_stdout(io.StringIO()) as said:
            disk.whole_disk(self.main)
        self.assertIn("main's disk.py only", said.getvalue())
        disk.hold_to(self.main, 0)
        self.assertEqual(self.warm(), ["one", "two"])
        os.environ["SG_WHOLE_DISK"] = "1"
        disk.whole_disk(self.main, quiet=True)
        self.assertEqual(self.warm(), [])

    def test_what_never_goes(self):
        """The releases' app, zips and APK, the signing keys, the sources,
        and whatever a link in a cache folder leads to, by every rule and
        with no room at all."""
        home = os.path.join(self.tmp, "home")
        work = self.worktree("work", commits=1, merged=True)
        never = [os.path.join(home, ".config/sigcord/android-signing/release.p12"), os.path.join(self.tmp, "other/target/debug/build/app/aaaa/app")]
        never += [os.path.join(c, f) for c in (self.main, work) for f in
                  ("build/out/sigcord-release.apk", "build/published.json", "apps/desktop/target-signal/update/sigcord.app/Contents/MacOS/sigcord",
                   *(f"apps/desktop/target-signal/update/sigcord-mac-0.1.0-2026122{i}.zip" for i in range(5)),
                   "mobile/app/android/key.properties", "crates/target.rs")]
        goes = [os.path.join(work, f) for f in
                ("target/debug/build/app/aaaa/app", "mobile/rust/target/debug/build/app/aaaa/app", "mobile/app/build/app/outputs/app.apk", "mobile/app/.dart_tool/flutter_build/aaaa/app.dill")]
        for f in never + goes:
            os.makedirs(os.path.dirname(f), exist_ok=True)
            with open(f, "w") as out:
                out.write("here")
        os.symlink(os.path.join(self.tmp, "other"), os.path.join(work, "target", "debug", "elsewhere"))
        os.symlink(os.path.join(self.tmp, "other", "target"), os.path.join(work, "fuzz-target"))
        os.makedirs(os.path.join(work, "fuzz"))
        os.symlink(os.path.join(self.tmp, "other", "target"), os.path.join(work, "fuzz", "target"))
        for c in (self.main, work, home, os.path.join(self.tmp, "other")):
            for d, dirs, files in os.walk(c):
                for f in files + dirs:
                    os.utime(os.path.join(d, f), (time.time() - 50 * 86400,) * 2, follow_symlinks=False)
        self.idle(50 * 24, work)
        left = lambda files: [f for f in files if not os.path.exists(f)]
        # Told to, one by one, with what each is in.
        for at in (self.main, work):
            sw = disk.Sweep(quiet=True, main=self.main)
            sw.at = at
            for f in never:
                while len(f) > len(self.tmp):
                    sw.delete([f], "told to")
                    f = os.path.dirname(f)
            self.assertEqual(left(never), [])
        disk.sweep(self.main, unit_hours=0, profile_days=0, idle_hours=0, quiet=True)
        disk.hold_to(self.main, 0, room=1e18)
        disk.after_build(self.main, work)
        disk.after_build(self.main, self.main)
        self.assertEqual(left(never), [])
        self.assertEqual(left(goes), goes)

    def test_nothing_goes_that_cant_be_written_down(self):
        path = self.worktree("work", commits=1)
        self.idle(50, path)
        with mock.patch.dict(os.environ, {"SG_SWEEP_LOG": os.path.join(self.tmp)}):
            disk.whole_disk(self.main, quiet=True)
            self.assertEqual(self.warm(), ["work"])
        disk.whole_disk(self.main, quiet=True)
        self.assertEqual(self.warm(), [])

    def test_who_lost_something_hears_why(self):
        """In the log, and once in the next build there; nothing of a
        checkout's own sweep after its build."""
        lost, other = self.worktree("lost", commits=1), self.worktree("other", commits=1)
        for path in (lost, other):
            self.idle(30, path)
        disk.sweep_idle_all(self.main, 24, why="./dev apk in big didn't fit on the disk")
        self.assertEqual(self.warm(), [])
        with open(LOG) as f:
            self.assertRegex(f.read().splitlines()[-1], r"  other: .* shared \(\./dev apk in big didn't fit on the disk\)$")

        def says(checkout):
            a = argparse.Namespace(main=self.main, checkout=checkout, pid=ME, what="test", slots=0, wait_min=1, min_gb=None, last=False, done=False)
            with contextlib.redirect_stderr(io.StringIO()) as err, mock.patch.object(gate, "free_bytes", lambda path: 1e12):
                gate.Gate(a).admit()
            return err.getvalue()

        self.assertRegex(says(lost), r"^gate: 0.0 GB of this checkout's old build caches went at \d\d:\d\d, \./dev apk in big didn't fit on the disk\. What they held builds again\n$")
        self.assertEqual(says(lost), "")
        self.assertEqual(says(self.worktree("busy", commits=1)), "")
        self.assertIn("big didn't fit", says(other))

    def test_the_log_stays_small(self):
        for n in range(3000):
            disk.note(self.main, f"line {n} " + "x" * 100)
        with open(LOG) as f:
            lines = f.read().splitlines()
        self.assertLess(os.path.getsize(LOG), 310_000)
        self.assertIn("line 2999 ", lines[-1])
        self.assertTrue(all(l.startswith("20") for l in lines))

    def test_what_clones_share_counts_once(self):
        main, one, two = (10, {"a": 30, "b": 5}), (1, {"a": 30}), (2, {"a": 20, "c": 7})
        self.assertEqual(disk.together([main, one, two]), 13 + 30 + 5 + 7)
        # Taking one's away frees what was its own.
        self.assertEqual(disk.together([main, two]), 12 + 42)


@unittest.skipUnless(shutil.which("cargo"), "no cargo")
class NewWorktreeTest(unittest.TestCase):
    """What cargo itself does in a worktree whose caches were cloned: two
    small crates, one of which reads files beside its own folder, and a
    workspace elsewhere that reaches it through a link, as the desktop's does."""

    FILES = {
        ".gitignore": "target\n",
        "Cargo.toml": '[workspace]\nmembers = ["one", "two"]\nexclude = ["apps"]\nresolver = "2"\n',
        "one/Cargo.toml": '[package]\nname = "one"\nversion = "0.1.0"\nedition = "2021"\n',
        # As guild-core-base's: watches a folder, and reads another crate's file.
        "one/build.rs": '#[path = "../two/src/shared.rs"]\nmod shared;\nfn main() {\n    println!("cargo:rerun-if-changed=../words");\n'
                        '    println!("cargo:rerun-if-changed=build.rs");\n    println!("cargo:rustc-env=SHARED={}", shared::shared());\n}\n',
        "one/src/lib.rs": 'pub const ONE: &str = concat!(env!("SHARED"), include_str!("../../words/a.po"));\n',
        "two/Cargo.toml": '[package]\nname = "two"\nversion = "0.1.0"\nedition = "2021"\n[dependencies]\none = { path = "../one" }\n',
        "two/src/shared.rs": 'pub fn shared() -> &\'static str { "shared:" }\n',
        "two/src/main.rs": 'fn main() { print!("{}", one::ONE); }\n',
        "two/src/bin/where.rs": 'fn main() { print!("{}", env!("CARGO_MANIFEST_DIR")); }\n',
        "words/a.po": "words",
        "apps/desktop/Cargo.toml": '[workspace]\nexclude = ["repo"]\n[package]\nname = "app"\nversion = "0.1.0"\nedition = "2021"\n'
                                   '[dependencies]\none = { path = "repo/one" }\n',
        "apps/desktop/src/main.rs": 'fn main() { print!("{}", one::ONE); }\n',
    }
    LINKS = {"apps/desktop/repo/Cargo.toml": "../../../Cargo.toml", "apps/desktop/repo/one": "../../../one"}

    def setUp(self):
        self.tmp = os.path.realpath(tempfile.mkdtemp(prefix="new-worktree-test-"))
        self.addCleanup(shutil.rmtree, self.tmp, ignore_errors=True)
        self.main, self.wt = os.path.join(self.tmp, "main"), os.path.join(self.tmp, "wt", "new")
        patch = mock.patch.dict(os.environ, {k: v for k in ("AUTHOR", "COMMITTER") for k, v in ((f"GIT_{k}_NAME", "a"), (f"GIT_{k}_EMAIL", "a@example.com"))})
        patch.start()
        self.addCleanup(patch.stop)
        for name, text in self.FILES.items():
            self.write(self.main, name, text)
        os.makedirs(os.path.join(self.main, "apps/desktop/repo"))
        for name, to in self.LINKS.items():
            os.symlink(to, os.path.join(self.main, name))
        disk.git(self.main, "init", "-q", "-b", "main")
        self.cargo(self.main, "build")
        disk.git(self.main, "add", ".")
        disk.git(self.main, "commit", "-q", "-m", "all")

    def write(self, checkout, name, text):
        path = os.path.join(checkout, name)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w") as f:
            f.write(text)

    def cargo(self, checkout, *args):
        """(what it printed, the crates it compiled)"""
        env = {k: v for k, v in os.environ.items() if not k.startswith("CARGO_") or k == "CARGO_HOME"}
        r = subprocess.run(["cargo", *args, "--offline"], cwd=checkout, env=env, capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stderr)
        return r.stdout, [l.split()[1] for l in r.stderr.splitlines() if l.startswith("   Compiling ")]

    def worktree(self, adopt=True):
        disk.git(self.main, "worktree", "add", "-q", "-b", "new", self.wt)
        for target in ("target", "apps/desktop/target"):
            disk.clone(os.path.join(self.main, target), os.path.join(self.wt, target))
        if adopt:
            disk.adopt_mtimes(self.wt, [self.main])
            return disk.adopt_units(self.main, self.wt)

    def test_it_builds_only_what_knows_where_it_is(self):
        self.worktree()
        _, built = self.cargo(self.wt, "build")
        self.assertEqual(built, ["two"])  # its `where`, and with it the crate
        self.assertEqual(self.cargo(self.wt, "run", "--bin", "where")[0], os.path.join(self.wt, "two"))
        self.assertEqual(self.cargo(self.wt, "build")[1], [])
        # And main's own is as it was.
        self.assertEqual(self.cargo(self.main, "build")[1], [])

    def test_an_edit_outside_the_crates_folder_is_seen(self):
        self.worktree()
        self.write(self.wt, "words/a.po", "other words")
        self.assertEqual(self.cargo(self.wt, "run", "--bin", "two")[0], "shared:other words")
        self.write(self.wt, "two/src/shared.rs", self.FILES["two/src/shared.rs"].replace("shared:", "also:"))
        self.assertEqual(self.cargo(self.wt, "run", "--bin", "two")[0], "also:other words")
        self.assertEqual(self.cargo(self.main, "run", "--bin", "two")[0], "shared:words")

    def test_a_file_in_mains_changed_is_not_this_ones(self):
        self.worktree()
        self.cargo(self.wt, "build")
        self.write(self.main, "words/a.po", "main's words")
        out, built = self.cargo(self.wt, "run", "--bin", "two")
        self.assertEqual((out, built), ("shared:words", []))

    def app(self, checkout, *args):
        return self.cargo(os.path.join(checkout, "apps/desktop"), *args)

    def test_a_workspace_elsewhere_finds_our_crates_built(self):
        """A new worktree's first desktop build took 20 minutes: to cargo each
        crate outside the workspace's folder was another one there."""
        self.app(self.main, "build")
        self.worktree()
        self.assertEqual(self.app(self.wt, "run"), ("shared:words", []))
        toml = self.FILES["apps/desktop/Cargo.toml"].replace("repo/one", "../../one")
        for checkout in (self.main, self.wt):
            self.write(checkout, "apps/desktop/Cargo.toml", toml)
        self.app(self.main, "build")
        shutil.rmtree(os.path.join(self.wt, "apps/desktop/target"))
        disk.clone(os.path.join(self.main, "apps/desktop/target"), os.path.join(self.wt, "apps/desktop/target"))
        disk.adopt_mtimes(self.wt, [self.main])
        disk.adopt_units(self.main, self.wt)
        self.assertIn("one", self.app(self.wt, "build")[1], "without the link")

    def test_each_checkout_sees_its_own_edits_through_the_link(self):
        self.app(self.main, "build")
        self.worktree()
        lib = self.FILES["one/src/lib.rs"]
        self.write(self.wt, "one/src/lib.rs", lib.replace('env!("SHARED")', '"here:"'))
        self.assertEqual(self.app(self.main, "run"), ("shared:words", []))
        self.assertEqual(self.app(self.wt, "run"), ("here:words", ["one", "app"]))
        self.write(self.main, "one/src/lib.rs", lib.replace('env!("SHARED")', '"mains:"'))
        self.write(self.main, "words/a.po", "main's words")
        self.assertEqual(self.app(self.wt, "run"), ("here:words", []))
        self.assertEqual(self.app(self.main, "run"), ("mains:main's words", ["one", "app"]))

    def test_our_workspaces_name_our_crates_by_the_links(self):
        """One by `../../` builds, if nothing else names it, and is built
        again in every new worktree."""
        root = os.path.dirname(HERE)
        for w in ("apps/desktop", "mobile/rust"):
            with open(os.path.join(root, w, "Cargo.toml")) as f:
                paths = re.findall(r'^[^#\n]*\bpath = "([^"]+)"', f.read(), re.M)
            self.assertTrue(paths, w)
            for p in paths:
                self.assertFalse(p.startswith(".."), f"{w}/Cargo.toml: {p} (docs/design/build-disk.md, Worktrees)")
                self.assertTrue(os.path.exists(os.path.join(root, w, p)), f"{w}: no {p}: git checkout -- apps/desktop/repo mobile/rust/repo")

    def test_a_record_we_dont_know(self):
        here, elsewhere = b"/wt/new/", disk.re.compile(rb"(?:/main|/wt/[^/\0-\x1f]+)/")
        path = lambda p: len(p).to_bytes(4, "little") + p
        self.assertEqual(disk.readdress(b"\1" + path(b"/main/a.rs") + b"\0" + path(b"src/b.rs") + path(b"/wt/old/c/../d.rs") + path(b"/wt/new/e"), elsewhere, here),
                         b"\1" + path(b"/wt/new/a.rs") + b"\0" + path(b"src/b.rs") + path(b"/wt/new/c/../d.rs") + path(b"/wt/new/e"))
        for odd in (b"/main/a.rs", b"\1\0\0\0/main/a.rs", b"\xff\0\0\0/main/a.rs", b"\5\0\0\0/main/a.rs"):
            self.assertIsNone(disk.readdress(odd, elsewhere, here), odd)


class SweepAgesTest(unittest.TestCase):
    """disk.sweep with shorter ages, on a fake cargo target folder of a few
    bytes in a temporary checkout."""

    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="sweep-test-")
        self.addCleanup(shutil.rmtree, self.tmp, ignore_errors=True)
        self.co = os.path.join(self.tmp, "wt")
        self.now = time.time()

    def unit(self, profile, crate, h, hours_ago, own=0, deps=(), target="target", **more):
        """A unit of `crate`; `own` is its fingerprint's hash and `deps` the
        hashes of those it was built from."""
        fp = os.path.join(self.co, target, profile, "build", crate, h, "fingerprint")
        os.makedirs(fp)
        p = os.path.join(fp, f"lib-{crate}.json")
        with open(p, "w") as f:
            json.dump({"profile": 1, "features": "[]", "compile_kind": 0, "target": 2, "local": [],
                       "deps": [[0, "dep", False, d] for d in deps], **more}, f)
        with open(p[:-len(".json")], "w") as f:
            f.write(own.to_bytes(8, "little").hex())
        t = self.now - hours_ago * 3600
        for f in (p, p[:-len(".json")]):
            os.utime(f, (t, t))
        return os.path.dirname(fp)

    def test_superseded_units(self):
        old = self.unit("debug", "foo", "aaaa", 3)
        new = self.unit("debug", "foo", "bbbb", 2)
        disk.sweep(self.tmp, only=self.co, quiet=True)
        self.assertTrue(os.path.isdir(old), "kept: superseded less than two days ago")
        disk.sweep(self.tmp, only=self.co, quiet=True, unit_hours=1)
        self.assertFalse(os.path.isdir(old))
        self.assertTrue(os.path.isdir(new), "the newest stays")

    def built(self, unit, build, minutes_ago, linked=True, named=None):
        """One more build of the app into its unit: two objects of its own,
        and the program linked from them over the last one (or stopped
        before that). Returns the objects' names."""
        out = os.path.join(unit, "out")
        os.makedirs(out, exist_ok=True)
        t = self.now - minutes_ago * 60
        names = [f"app.{part}.{build}.rcgu.o" for part in ("8oin1d1835m87bogmz64w6kp8", "dcjepw3xshsy86nwtirn8t6k4")]
        for n in names:
            open(os.path.join(out, n), "w").close()
            os.utime(os.path.join(out, n), (t, t))
        if linked:
            # A Mac program of nothing but its table of names.
            table = b"\0_main\0" + b"".join(f"/x/{unit}/out/{n}\0".encode() for n in (names if named is None else named))
            with open(os.path.join(out, "app"), "wb") as f:
                f.write(struct.pack("<8I", 0xFEEDFACF, 0x100000C, 0, 2, 2, 40, 0, 0) + struct.pack("<4I", 0x1B, 16, 7, 7)
                        + struct.pack("<6I", 2, 24, 72, 0, 72, len(table)) + table)
        return names

    def left(self, unit, **how):
        disk.sweep(self.tmp, only=self.co, quiet=True, **how)
        return sorted(n for n in os.listdir(os.path.join(unit, "out")) if n.endswith(".o"))

    def test_objects_of_earlier_builds(self):
        """An app edited and built again: the objects it's linked from stay,
        as its debug info is in them, and the ones from before go."""
        app = self.unit("debug", "app", "aaaa", 0)
        first = self.built(app, "0oxs9qb", 30)
        self.assertEqual(self.left(app), first)
        second = self.built(app, "1irkpqs", 20)
        self.assertEqual(self.left(app, dry_run=True), sorted(first + second))
        self.assertEqual(self.left(app), second)
        # Stopped before the link: the app is still the second build's.
        third = self.built(app, "0u5zdkc", 10, linked=False)
        self.assertEqual(self.left(app), sorted(second + third))
        fourth = self.built(app, "1bok1m2", 5)
        self.assertEqual(self.left(app), fourth)

    def test_objects_right_after_a_build(self):
        """Not only once its checkout is swept again, ten minutes later."""
        app = self.unit("debug", "app", "aaaa", 0)
        with mock.patch.object(disk, "checkouts", lambda main: [main, self.co]):
            self.built(app, "0oxs9qb", 3)
            disk.after_build(self.tmp, self.co)
            second = self.built(app, "1irkpqs", 1)
            disk.after_build(self.tmp, self.co)
        self.assertEqual(sorted(n for n in os.listdir(os.path.join(app, "out")) if n.endswith(".o")), second)

    def test_objects_nothing_says_whose(self):
        """No program to ask, or not a Mac's: they all stay."""
        app = self.unit("debug", "app", "aaaa", 0)
        both = self.built(app, "0oxs9qb", 30, linked=False) + self.built(app, "1irkpqs", 20, linked=False)
        self.assertEqual(self.left(app), sorted(both))
        with open(os.path.join(app, "out", "app"), "wb") as f:
            f.write(b"\x7fELF" + bytes(100))
        self.assertEqual(self.left(app), sorted(both))

    def test_objects_while_it_builds(self):
        app = self.unit("debug", "app", "aaaa", 0)
        both = self.built(app, "0oxs9qb", 30) + self.built(app, "1irkpqs", 20)
        open(os.path.join(self.co, "target", "debug", ".cargo-lock"), "w").close()
        held = disk.lock(os.path.join(self.co, "target", "debug"))
        try:
            self.assertEqual(self.left(app), sorted(both))
        finally:
            disk.unlock(held)
        self.assertEqual(len(self.left(app)), 2)

    def test_a_superseded_unit_still_built_from_stays(self):
        """Two toolchains in one target folder: the newer's builds don't
        take the dependencies from under the older's, still in use, however
        deep, nor from another profile (a cross build's proc macros)."""
        dep = self.unit("debug", "syn", "aaaa", 90, own=1, rustc=100)
        mid = self.unit("debug", "serde", "aaaa", 90, own=2, deps=[1], rustc=100)
        app = self.unit("debug", "app", "aaaa", 80, own=3, deps=[2], rustc=100)
        for crate, own in (("syn", 11), ("serde", 12)):
            self.unit("debug", crate, "bbbb", 60, own=own, rustc=101)
        host = self.unit("debug", "quote", "aaaa", 90, own=4)
        self.unit("debug", "quote", "bbbb", 60, own=14)
        self.unit("aarch64-linux-android/release", "ffi", "aaaa", 60, own=5, deps=[4])
        disk.sweep(self.tmp, only=self.co, quiet=True)
        self.assertTrue(all(map(os.path.isdir, (dep, mid, app, host))))
        # Its app rebuilt by the newer one: nothing wants them now.
        self.unit("debug", "app", "bbbb", 50, own=13, deps=[12], rustc=101)
        disk.sweep(self.tmp, only=self.co, quiet=True)
        self.assertFalse(any(map(os.path.isdir, (dep, mid, app))))
        self.assertTrue(os.path.isdir(host))

    def test_a_dependency_whose_hash_changed_stays(self):
        """A build script that ran again has another hash than the one its
        dependents noted: any unit of that crate may be the one."""
        old = self.unit("debug", "dep", "aaaa", 90, own=1)
        self.unit("debug", "dep", "bbbb", 60, own=2)
        self.unit("debug", "app", "aaaa", 60, own=3, deps=[99])
        disk.sweep(self.tmp, only=self.co, quiet=True)
        self.assertTrue(os.path.isdir(old))

    def test_what_the_mac_app_was_built_from_before(self):
        """target-signal: a build with other features leaves everything
        under it behind, though nothing there has a newer copy."""
        sig = "apps/desktop/target-signal"
        one = [self.unit("debug", "gpui", "aaaa", 90, own=1, features="[a]", target=sig),
               self.unit("debug", "guild-desktop", "aaaa", 90, own=2, deps=[1], features="[a]", target=sig)]
        two = [self.unit("debug", "gpui", "bbbb", 60, own=3, features="[b]", target=sig),
               self.unit("debug", "guild-calls", "aaaa", 95, own=4, target=sig),
               self.unit("debug", "guild-desktop", "bbbb", 60, own=5, deps=[3, 4], features="[b]", target=sig)]
        fresh = self.unit("debug", "regex", "aaaa", 1, own=6, target=sig)
        # The same in a folder several commands share: all of it stays.
        shared = [self.unit("debug", "gpui", "aaaa", 90, own=1, features="[a]"),
                  self.unit("debug", "guild-desktop", "aaaa", 90, own=2, deps=[1], features="[a]"),
                  self.unit("debug", "guild-desktop", "bbbb", 60, own=5, features="[b]")]
        disk.sweep(self.tmp, only=self.co, quiet=True)
        self.assertFalse(any(map(os.path.isdir, one)))
        self.assertTrue(all(map(os.path.isdir, [*two, fresh, *shared])))

    def test_unused_profiles(self):
        stale = self.unit("release", "foo", "aaaa", 48)
        self.unit("debug", "foo", "bbbb", 1)
        disk.sweep(self.tmp, only=self.co, quiet=True)
        self.assertTrue(os.path.isdir(stale), "kept: unused for less than four days")
        disk.sweep(self.tmp, only=self.co, quiet=True, profile_days=1)
        self.assertFalse(os.path.isdir(os.path.join(self.co, "target", "release")))
        self.assertTrue(os.path.isdir(os.path.join(self.co, "target", "debug")))

    def weigh(self, unit, blocks):
        """`unit` with an output of `blocks` 4 KB blocks, as old as it."""
        t = os.lstat(os.path.join(unit, "fingerprint", os.listdir(os.path.join(unit, "fingerprint"))[0])).st_mtime
        p = os.path.join(unit, "out")
        with open(p, "wb") as f:
            f.write(os.urandom(blocks * 4096))
        os.utime(p, (t, t))

    def test_a_target_kept_under_a_cap(self):
        """The build server's one target folder: under the cap only the
        usual goes; over it superseded units of any age, then the profile
        longest unused; what was built last stays."""
        target = os.path.join(self.co, "target")
        old = self.unit("debug", "foo", "aaaa", 3)
        new = self.unit("debug", "foo", "bbbb", 1)
        win = self.unit("x86_64-pc-windows-gnu/debug", "foo", "cccc", 5)
        for u in (old, new, win):
            self.weigh(u, 50)
        all_of_it = disk.sizes(target)[1]
        self.assertGreaterEqual(all_of_it, 3 * 50 * 4096)
        self.assertEqual(disk.sweep_to_cap(target, all_of_it, quiet=True), all_of_it)
        self.assertTrue(all(map(os.path.isdir, (old, new, win))), "under the cap, and all of today's")
        size = disk.sweep_to_cap(target, all_of_it - 1, quiet=True)
        self.assertFalse(os.path.isdir(old), "superseded, though only hours old")
        self.assertTrue(os.path.isdir(new) and os.path.isdir(win))
        disk.sweep_to_cap(target, size - 1, quiet=True)
        self.assertFalse(os.path.isdir(win), "the profile longest unused")
        self.assertTrue(os.path.isdir(new))

    def test_a_cap_leaves_a_running_build(self):
        target = os.path.join(self.co, "target")
        unit = self.unit("debug", "foo", "aaaa", 1)
        self.weigh(unit, 10)
        with open(os.path.join(target, "debug", ".cargo-lock"), "w") as f:
            fcntl.flock(f, fcntl.LOCK_EX)
            disk.sweep_to_cap(target, 0, quiet=True)
        self.assertTrue(os.path.isdir(unit))

    def test_sizes_without_apfs(self):
        """Linux has no getattrlist: a file's blocks are its own."""
        self.weigh(self.unit("debug", "foo", "aaaa", 1), 10)
        with mock.patch.object(disk, "_libc", object()):
            private, allocated = disk.sizes(self.co)
        self.assertEqual(private, allocated)
        self.assertGreaterEqual(allocated, 10 * 4096)


if __name__ == "__main__":
    unittest.main(verbosity=2)
