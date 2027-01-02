"""Tests for the build gate (gate.py) and the sweep's ages (disk.py), on fake
disk numbers, build records and a fake clock: nothing is built, no space is
used, and nothing outside a temporary folder is touched.

    python3 -I scripts/test_gate.py
"""

import argparse
import contextlib
import fcntl
import io
import json
import os
import shutil
import struct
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

    def _idle(self, hours):
        for w in list(self.idle):
            if w[0] >= hours:
                self.free += w[1]
                self.idle.remove(w)

    def sweep(self, main, only=None, idle_hours=None, dry_run=False, quiet=False,
              unit_hours=disk.UNIT_HOURS, profile_days=disk.PROFILE_DAYS):
        hard = unit_hours < disk.UNIT_HOURS or profile_days < disk.PROFILE_DAYS
        self.calls.append(("hard" if hard else "sweep", idle_hours, only, self.clock.now))
        self.clock.now += self.cost
        if idle_hours is not None and only is None:
            self._idle(idle_hours)
        if hard:
            self.free += self.old_copies
            self.old_copies = 0
        return 0

    def sweep_idle_all(self, main, idle_hours, dry_run=False, quiet=True):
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

    def gate(self, slots=0, wait_min=240, what="test-all", pid=ME, checkout=None):
        a = argparse.Namespace(main=self.main, checkout=checkout or self.wt, pid=pid, what=what,
                               slots=slots, wait_min=wait_min, min_gb=None, done=False)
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
        """No harder sweep when the ordinary one makes room."""
        d = self.fake_disk(free=12 * GB, idle=[(30, 8 * GB), (4.5, 13.6 * GB)])
        me, err = self.admit(self.gate())
        self.assertIsNotNone(me, err)
        self.assertEqual(d.kinds(), [("sweep", 24.0)])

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

    def test_old_mac_updates(self):
        d = os.path.join(self.co, disk.MAC_ZIPS)
        os.makedirs(os.path.join(d, "sigcord.app"))
        for i in range(5):
            p = os.path.join(d, f"sigcord-mac-0.1.0-2026122{i}.zip")
            open(p, "w").close()
            os.utime(p, (self.now - i * 60,) * 2)
        disk.sweep(self.tmp, only=self.co, quiet=True, dry_run=True)
        self.assertEqual(len(os.listdir(d)), 6)
        disk.sweep(self.tmp, only=self.co, quiet=True)
        self.assertEqual(sorted(os.listdir(d)), [f"sigcord-mac-0.1.0-2026122{i}.zip" for i in range(3)] + ["sigcord.app"])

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
