#!/usr/bin/env python3
"""Tests for from-another.sh: what another checkout built is taken only when
it's from the same sources. Run by test-all's core group, or by hand:
python3 -I scripts/test_from_another.py"""

import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
RECORD, LIB = "build/stamps/lib", "out/maven"


class FromAnother(unittest.TestCase):
    def setUp(self):
        t = tempfile.TemporaryDirectory()
        self.addCleanup(t.cleanup)
        self.main, self.mine = Path(t.name).resolve() / "main", Path(t.name).resolve() / "mine"
        (self.main / "scripts").mkdir(parents=True)
        shutil.copy(HERE / "from-another.sh", self.main / "scripts")
        for cmd in (["init", "-q"], ["add", "."], ["-c", "user.name=t", "-c", "user.email=t@example.org", "commit", "-qm", "one"], ["worktree", "add", "-q", self.mine]):
            subprocess.run(["git", "-C", self.main, *cmd], check=True, env={k: v for k, v in os.environ.items() if not k.startswith("GIT_") and k not in ("DEVELOPER_DIR", "SDKROOT")})

    def built(self, at, record, what="lib"):
        (at / LIB).mkdir(parents=True, exist_ok=True)
        (at / LIB / "lib.aar").write_text(what)
        (at / RECORD).parent.mkdir(parents=True, exist_ok=True)
        (at / RECORD).write_text(record + "\n")

    def take(self, want):
        return subprocess.run([self.mine / "scripts/from-another.sh", RECORD, want, LIB], stdout=subprocess.DEVNULL).returncode

    def test_from_the_same_sources(self):
        self.built(self.main, "new", "theirs")
        self.built(self.mine, "old", "mine")
        (self.mine / LIB / "left.pom").write_text("")
        self.assertEqual(self.take("new"), 0)
        self.assertEqual([p.name for p in (self.mine / LIB).iterdir()], ["lib.aar"])
        self.assertEqual((self.mine / LIB / "lib.aar").read_text(), "theirs")
        self.assertEqual((self.mine / RECORD).read_text(), "new\n")
        self.assertEqual([p.name for p in (self.mine / "out").iterdir()], ["maven"])

    def test_from_others_not(self):
        self.built(self.mine, "old", "mine")
        self.assertEqual(self.take("new"), 1, "nobody has built it")
        self.built(self.main, "older")
        self.assertEqual(self.take("new"), 1, "from other sources")
        # Its record is there, and the files have gone.
        self.built(self.main, "new")
        shutil.rmtree(self.main / LIB)
        self.assertEqual(self.take("new"), 1)
        # Its own isn't another's.
        self.assertEqual(self.take("old"), 1)
        self.assertEqual((self.mine / LIB / "lib.aar").read_text(), "mine")
        self.assertEqual((self.mine / RECORD).read_text(), "old\n")


if __name__ == "__main__":
    unittest.main()
