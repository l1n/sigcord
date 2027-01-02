"""Tests for release.py: python3 -I scripts/test_release.py (./dev test-all
runs them in its core group). In a git repo made for each, with a stand-in
./dev that notes how it was called and does what the test says: no build,
device, server or account."""

import os
import shutil
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
DEV = """#!/bin/bash
cd "$(dirname "$0")"
echo "$(date +%s) $*" >> build/calls
case "$*" in
  "apk release") mkdir -p build/out; echo apk > build/out/sigcord-release.apk ;;
  mac-build) mkdir -p apps/desktop/target-signal/update/sigcord.app; echo app > apps/desktop/target-signal/update/sigcord.app/x ;;
  "ci passed") [ -f build/passed-there ] && echo "✓ GitHub passed" || { echo "ci: no run has this tree" >&2; exit 2; } ;;
  "bot test") echo "12 passed, 0 failed" ;;
esac
name="$(echo "$*" | tr -c 'a-zA-Z\\n' _)"
for f in build/do/*; do
  [ -f "$f" ] || continue
  case "$name" in "$(basename "$f")"*) . "$f" ;; esac
done
exit 0
"""
ADB = """#!/bin/bash
echo "adb $*" >> "$SG_TEST_ROOT/build/calls"
case "$*" in *"dumpsys window"*) echo "  mCurrentFocus=Window{1 u0 $(cat "$SG_TEST_ROOT/build/focus" 2>/dev/null || echo x/x.MainActivity)}" ;; esac
"""


class ReleaseTest(unittest.TestCase):
    def setUp(self):
        self.root = os.path.realpath(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.root)
        os.makedirs(self.path("scripts"))
        os.makedirs(self.path("build/do"))
        shutil.copy(os.path.join(HERE, "release.py"), self.path("scripts"))
        for name, text in (("dev", DEV), ("adb", ADB), (".gitignore", "build\ntarget-signal\n")):
            self.write(name, text)
            os.chmod(self.path(name), 0o755)
        self.git("init", "-q", "-b", "main")
        self.commit()

    def path(self, p):
        return os.path.join(self.root, p)

    def write(self, p, text):
        with open(self.path(p), "w", encoding="utf-8") as f:
            f.write(text)

    def git(self, *a):
        subprocess.run(["/usr/bin/git", "-C", self.root, "-c", "user.name=t", "-c", "user.email=t@example.com", *a], check=True, capture_output=True,
                       env={k: v for k, v in os.environ.items() if k not in ("DEVELOPER_DIR", "SDKROOT")})

    def commit(self):
        self.git("add", "-A")
        self.git("commit", "-q", "--allow-empty", "-m", "x")

    def release(self, *args, **env):
        """Its exit code and output; self.calls is what it ran this time."""
        self.write("build/calls", "")
        r = subprocess.run([sys.executable, "-I", self.path("scripts/release.py"), *args], capture_output=True, text=True, timeout=300,
                           env={**os.environ, "SG_TEST_ROOT": self.root, "SG_RELEASE_ADB": self.path("adb"), "SG_RELEASE_AWAKE": "true",
                                "SG_RELEASE_ONLINE": "true", "SG_RELEASE_SMOKE_WAIT": "0", **env})
        with open(self.path("build/calls"), encoding="utf-8") as f:
            self.calls = [l.split(" ", 1)[1].strip() for l in f]
        return r.returncode, r.stdout + r.stderr

    def sent(self):
        return [c.split(self.root)[0].strip() for c in self.calls if "--yes" in c]

    def test_all_of_it_and_nothing_sent_unasked(self):
        rc, out = self.release()
        self.assertEqual(rc, 0, out)
        self.assertEqual(self.calls[:3], ["room test-all mac-build itest apk itest", "ci passed", "test-all"])
        # The long way, and it's said why.
        self.assertRegex(out, r"THE LONG WAY: .*\n +ci: no run has this tree\n")
        for c in ("mac-build", "itest android integration_test/demo_test.dart", "apk release", "emu 1 stop", "itest android update", "bot test"):
            self.assertEqual(self.calls.count(c), 1, c)
        self.assertLess(self.calls.index("apk release"), self.calls.index("bot test"))
        self.assertEqual(self.sent(), [])
        # Then asked: only the publishing is left.
        rc, out = self.release("--yes")
        self.assertEqual(rc, 0, out)
        self.assertEqual([c.replace(self.root + "/", "") for c in self.calls],
                         ["publish --mac apps/desktop/target-signal/update/sigcord.app --yes", "bot approve all --yes", "publish build/out/sigcord-release.apk --yes"])
        # And again: nothing is sent twice.
        self.assertEqual(self.release("--yes")[0], 0)
        self.assertEqual(self.calls, [])

    def test_what_github_passed_isnt_tested_again(self):
        self.write("build/passed-there", "")
        self.write("build/do/test_all", "exit 1")
        rc, out = self.release("--yes")
        self.assertEqual((rc, self.calls[1:], self.sent()), (1, ["ci passed", "test-all --mac"], []), out)
        os.remove(self.path("build/do/test_all"))
        rc, out = self.release()
        self.assertEqual(rc, 0, out)
        self.assertIn("test-all --mac", self.calls)
        self.assertNotIn("test-all", self.calls)
        self.assertIn("GitHub passed", out)
        self.assertNotIn("LONG WAY", out)

    def test_iphones_come_last_and_only_where_they_are_set_up(self):
        self.write(".gitignore", "build\ntarget-signal\n.dev.local\n")
        self.commit()
        self.write(".dev.local", "SG_IOS_TEAM=T\nSG_IOS_OTA_REMOTE=x\n")
        self.assertEqual(self.release()[0], 0)
        self.assertNotIn("ios-adhoc sync --release", self.calls)
        self.write("build/do/ios_adhoc_sync", "echo '✗ the build failed'; exit 1")
        rc, out = self.release("--yes")
        self.assertEqual((rc, self.calls[-1]), (1, "ios-adhoc sync --release"), out)
        self.assertEqual(self.sent(), ["publish --mac", "bot approve all --yes", "publish"])
        # Mended, only that is left.
        os.remove(self.path("build/do/ios_adhoc_sync"))
        rc, out = self.release("--yes")
        self.assertEqual((rc, self.calls), (0, ["ios-adhoc sync --release"]), out)

    def test_each_check_stops_it_before_anything_is_sent(self):
        for step in ("test_all", "mac_build", "itest_android_integration", "apk_release", "emu___install", "itest_android_update", "bot_test"):
            with self.subTest(step):
                self.write("build/do/" + step, "echo '✗ broke'; exit 1")
                rc, out = self.release("--yes")
                self.assertEqual(rc, 1, out)
                self.assertIn("✗ broke", out)
                self.assertEqual(self.sent(), [])
                os.remove(self.path("build/do/" + step))
                shutil.rmtree(self.path("build/release"))

    def test_the_apk_must_open(self):
        self.write("build/focus", "com.android.launcher/.Home")
        rc, out = self.release("--yes")
        self.assertEqual(rc, 1)
        self.assertIn("✗ smoke: in front:", out)
        self.assertIn("emu 1 stop", self.calls)
        self.assertEqual(self.sent(), [])

    def test_bot_test_must_say_none_failed(self):
        self.write("build/do/bot_test", "echo '11 passed, 10 failed'")
        self.assertEqual(self.release()[0], 1)

    def test_a_publish_that_says_it_failed(self):
        self.write("build/do/publish___mac", "echo '✗ the mac post failed'")
        rc, out = self.release("--yes")
        self.assertEqual(rc, 1, out)
        self.assertEqual(self.sent(), ["publish --mac"])
        # Mended, it goes on from there.
        os.remove(self.path("build/do/publish___mac"))
        self.assertEqual(self.release("--yes")[0], 0)
        self.assertEqual(self.sent(), ["publish --mac", "bot approve all --yes", "publish"])
        self.assertEqual(len(self.calls), 3)

    def test_it_goes_on_from_what_failed_on_the_same_commit_only(self):
        self.write("build/do/itest_android_update", "exit 1")
        self.assertEqual(self.release()[0], 1)
        self.assertEqual(self.release()[0], 1)
        self.assertNotIn("test-all", self.calls)
        self.assertNotIn("apk release", self.calls)
        os.remove(self.path("build/do/itest_android_update"))
        self.commit()
        self.assertEqual(self.release()[0], 0)
        self.assertIn("test-all", self.calls)

    def test_no_room_starts_nothing(self):
        self.write("build/do/room", "echo 'gate: no room for the whole run, 1.4 GB short' >&2; exit 1")
        rc, out = self.release("--yes")
        self.assertEqual(rc, 1)
        self.assertIn("1.4 GB short", out)
        self.assertEqual(self.calls, ["room test-all mac-build itest apk itest"])

    def test_refused_by_the_gate_it_goes_on_from_there(self):
        table = "".join(f"echo '  worktree{i}  own 1 GB'; " for i in range(20))
        self.write("build/do/itest_android_update", f"echo 'gate: not building: 1.4 GB short'; {table} exit 1")
        rc, out = self.release("--yes")
        self.assertEqual(rc, 1)
        self.assertIn("update itest: exit 1", out)
        self.assertIn("1.4 GB short", out)
        self.assertEqual(self.sent(), [])
        os.remove(self.path("build/do/itest_android_update"))
        # Room is asked for what's left alone.
        self.assertEqual(self.release("--yes")[0], 0)
        self.assertEqual(self.calls[0], "room itest")
        for c in ("test-all", "mac-build", "apk release", "itest android integration_test/demo_test.dart"):
            self.assertNotIn(c, self.calls)
        self.assertEqual(len(self.sent()), 3)

    def test_a_build_replaced_since_is_built_and_tried_again(self):
        self.assertEqual(self.release()[0], 0)
        self.write("build/out/sigcord-release.apk", "another")
        self.assertEqual(self.release("--yes")[0], 0)
        self.assertIn("apk release", self.calls)

    def test_changes_and_other_branches(self):
        self.write("new", "")
        self.assertEqual(self.release()[0], 1)
        self.assertEqual(self.calls, [])
        os.remove(self.path("new"))
        self.git("checkout", "-q", "-b", "wt/x")
        self.assertEqual(self.release("--yes")[0], 1)
        self.assertEqual(self.calls, [])
        self.assertEqual(self.release()[0], 0)

    def test_a_checkout_changed_under_a_step(self):
        self.write("build/do/test_all", "touch new")
        rc, out = self.release("--yes")
        self.assertEqual(rc, 1, out)
        self.assertEqual(self.calls[1:], ["ci passed", "test-all"])

    def test_once_more_only_out_of_memory(self):
        self.write("build/do/itest_android_update", "echo no; exit 1")
        self.assertEqual(self.release()[0], 1)
        self.assertEqual(self.calls.count("itest android update"), 1)
        self.write("build/do/itest_android_update", "[ -f build/oom ] || { touch build/oom; echo 'Out of memory'; exit 1; }")
        self.assertEqual(self.release()[0], 0)
        self.assertEqual(self.calls.count("itest android update"), 2)

    def test_asleep_or_offline(self):
        for env in ({"SG_RELEASE_AWAKE": "false"}, {"SG_RELEASE_ONLINE": "false"}):
            rc, out = self.release("--yes", "--wait", "0.01", **env)
            self.assertEqual(rc, 1, out)
            self.assertIn("go on from here", out)
            self.assertEqual(self.sent(), [])
        self.assertEqual(self.release("--yes")[0], 0)
        self.assertEqual(len(self.sent()), 3)

    def test_side_by_side(self):
        # Each waits for the other to have started: one after the other
        # would never end.
        for f, other in (("mac_build", "itest"), ("itest_android_integration", "mac")):
            self.write("build/do/" + f, f"touch build/${{1%-build}}; until [ -e build/{other} ]; do sleep 0.05; done")
        rc, out = self.release()
        self.assertEqual(rc, 0, out)


if __name__ == "__main__":
    unittest.main(verbosity=2)
