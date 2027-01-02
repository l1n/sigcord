"""What ./dev says before it builds, and what its scripts do around a build:
python3 -I scripts/test_dev.py (./dev test-all runs them in its core group).

On copies and with stand-ins: no build, server or emulator."""

import os
import re
import shutil
import subprocess
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)


def read(path):
    with open(os.path.join(ROOT, path), encoding="utf-8") as f:
        return f.read()


class Stand(unittest.TestCase):
    def setUp(self):
        self.dir = os.path.realpath(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.dir)

    def stand_in(self, name, text):
        path = os.path.join(self.dir, name)
        with open(path, "w", encoding="utf-8") as f:
            f.write("#!/bin/bash\n" + text)
        os.chmod(path, 0o755)
        return path

    def run_(self, *args, **env):
        r = subprocess.run(args, env=os.environ | {"PATH": self.dir + ":" + os.environ["PATH"], "HOME": self.dir} | env,
                           cwd=self.dir, stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=60)
        return r.returncode, r.stdout + r.stderr


class Help(Stand):
    def test_of_each_command_and_nothing_runs(self):
        """`./dev test --help` started the tests."""
        # Alone in a folder: whatever it went on to would be missing there.
        dev = shutil.copy(os.path.join(ROOT, "dev"), self.dir)
        does = re.findall(r'^case "\$cmd" in\n(.*?)^esac', read("dev"), re.M | re.S)[-1]
        commands = [c for names in re.findall(r"^  ([a-z|-]+)\) ", does + " ", re.M) + re.findall(r"^  ([a-z|-]+)\)\n", does, re.M) for c in names.split("|")]
        self.assertGreater(len(commands), 40)
        for c in commands:
            if c in ("help", "-h", "--help"):
                continue
            for args in ((c, "--help"), (c, "one", "-h", "two")):
                code, out = self.run_(dev, *args)
                self.assertEqual(code, 0, f"{args}: {out}")
                self.assertIn(c, re.split(r"[ |]", out.split("  ")[0]), args)
        out = self.run_(dev, "test", "--help")[1]
        self.assertIn("one file of core's tests/", out)
        self.assertNotIn("test-all [group", out)
        self.assertEqual(self.run_(dev, "nothing", "--help")[0], 2)
        # Without it, it goes on, and here to nothing.
        self.assertNotEqual(self.run_(dev, "disk")[0], 0)


class Warm(Stand):
    def setUp(self):
        super().setUp()
        for d in ("scripts", "apps/desktop", "mobile/rust", "assets/twemoji/72x72"):
            os.makedirs(os.path.join(self.dir, d))
        for name in ("dev", "scripts/test-all.sh"):
            shutil.copy(os.path.join(ROOT, name), os.path.join(self.dir, name))
        for name in ("scripts/env.sh", "scripts/cutout-model.sh"):
            self.stand_in(name, "")
        with open(os.path.join(self.dir, "scripts/gate.py"), "w", encoding="utf-8") as f:
            f.write("import os, sys\nopen(os.environ['HOME'] + '/did', 'a').write('gate ' + ' '.join(sys.argv[1:]) + '\\n')\n")
        self.stand_in("cargo-nextest", "")
        self.stand_in("cargo", 'echo "cargo in ${PWD#"$HOME"}" >> "$HOME/did"; [ "$PWD" != "$HOME/${BREAKS:-none}" ] || { echo "error: no"; exit 1; }\n')
        self.stand_in("apps/desktop/build.sh", 'echo "app" >> "$HOME/did"\n')

    def warm(self, *args, **env):
        did = os.path.join(self.dir, "did")
        open(did, "w").close()
        code, out = self.run_(os.path.join(self.dir, "dev"), "warm", "--anyway", *args, **env)
        with open(did, encoding="utf-8") as f:
            return code, out, f.read().splitlines()

    def test_each_step_asks_for_a_place_of_its_own(self):
        """It held one place from its first step to its last."""
        code, out, did = self.warm(SG_NO_GATE="")
        self.assertEqual(code, 0, out)
        asked = [re.search(r"--pid (\d+) --what warm --what (\S+) --last$", line) for line in did[::2]]
        self.assertEqual([m and m[2] for m in asked], ["warm-core", "warm-desktop", "warm-app", "warm-mobile"], did)
        self.assertEqual(len({m[1] for m in asked}), 4, "the gate takes a place back when its process ends")
        self.assertEqual(did[1::2], ["cargo in ", "cargo in /apps/desktop", "app", "cargo in /mobile/rust"])
        self.assertEqual(re.findall(r"^✓ (\S+)", out, re.M), ["core", "desktop", "app", "mobile"])

    def test_a_step_that_fails(self):
        code, out, did = self.warm("desktop", "mobile", BREAKS="apps/desktop", SG_NO_GATE="1")
        self.assertEqual((code, did), (1, ["cargo in /apps/desktop", "cargo in /mobile/rust"]), out)
        self.assertRegex(out, r"✗ desktop .*; error: no\n✓ mobile ")
        code, out, did = self.warm("core", "flutter")
        self.assertEqual((code, did), (2, []), out)


class BuildServer(Stand):
    """What scripts/desktop-port.sh has the server do around each command."""

    def setUp(self):
        super().setUp()
        text = read("scripts/desktop-port.sh")
        code, self.there = self.run_("bash", "-c", "channel=1.0 jobs=6\n" + re.search(r"^preamble\(\) \{\n.*?^EOF\n\}\n", text, re.M | re.S)[0] + "preamble")
        self.assertEqual(code, 0)
        self.jobs = re.search(r'^jobs="\$\{SG_BUILD_JOBS.*\n.*\n', text, re.M)[0]
        self.stand_in("setsid", 'echo setsid >> "$HOME/did"; exec "$@"\n')
        self.stand_in("systemd-run", '[ ! -e "$HOME/refuse" ] || { echo "Failed to connect to bus" >&2; exit 1; }\n'
                      'echo "systemd-run $*" >> "$HOME/did"\nwhile [[ "$1" == -* ]]; do [ "$1" != -p ] || shift; shift; done\nexec "$@"\n')

    def part(self, first, last):
        return re.search(rf"^{first}.*?^{last}\n", self.there, re.M | re.S)[0]

    def did(self):
        with open(os.path.join(self.dir, "did"), encoding="utf-8") as f:
            return f.read().splitlines()

    def test_a_build_has_a_limit(self):
        limit = self.part(r"limit=\(", r'"\$\{limit\[@\]\}" true [^\n]*')
        script = "set -euo pipefail\n" + limit + "guard() { sleep 30; }\n" + self.part(r"niced\(\) \{", r"\}")
        code, out = self.run_("bash", "-c", script + "rc=0; niced sh -c 'echo built; exit 7' || rc=$?; echo \"rc $rc\"")
        self.assertEqual((code, out), (0, "built\nrc 7\n"))
        scope = "systemd-run --user --scope --quiet -p MemoryHigh=8G -p MemoryMax=10G -p MemorySwapMax=0 "
        self.assertEqual(self.did(), [scope + "true", "setsid", scope + "nice -n 10 sh -c echo built; exit 7"])
        # No limit, no build.
        os.remove(os.path.join(self.dir, "did"))
        open(os.path.join(self.dir, "refuse"), "w").close()
        code, out = self.run_("bash", "-c", script + "niced sh -c 'echo built'")
        self.assertEqual(code, 1)
        self.assertIn("✗ systemd-run gives no scope", out)
        self.assertNotIn("built\n", out)
        # And no cargo that builds goes past it.
        for line in read("scripts/desktop-port.sh").splitlines():
            if re.search(r"\bcargo (build|check|test|run)\b", line) and not line.lstrip().startswith("#"):
                self.assertRegex(line, r'(niced |"\$\{limit\[@\]\}" )[^;]*cargo (build|check|test)', line)

    def test_jobs(self):
        for asked, gives in (("", "6"), ("3", "3"), ("16", "6")):
            self.assertEqual(self.run_("bash", "-c", self.jobs + "echo $jobs", SG_BUILD_JOBS=asked)[1], gives + "\n")

    def test_temporary_files_on_the_disk(self):
        tmp = os.path.join(self.dir, ".cache/sigcord/tmp")
        os.makedirs(tmp)
        open(os.path.join(tmp, "last-run"), "w").close()
        code, out = self.run_("bash", "-c", self.part(r"export TMPDIR=", r"rm -rf [^\n]*") + 'ls "$TMPDIR"; mktemp', TMPDIR="/nowhere")
        self.assertEqual(code, 0, out)
        self.assertEqual(os.path.dirname(out.strip()), tmp)
        self.assertLess(self.there.index("export TMPDIR="), self.there.index("headless="))


class Started(Stand):
    def test_a_start_ends(self):
        """am start -W never came back when the home screen came over the app
        as it started, and an evening's release stood still."""
        adb = self.stand_in("adb", 'echo "$*" >> "$HOME/asked"\ncase "$*" in *"dumpsys window"*) echo "  mCurrentFocus=Window{1 u0 home.screen/.Home}" ;;\n'
                            '  *"am start"*) echo "Starting: Intent"; exit "$(cat "$HOME/rc")" ;; esac\n')
        ui = os.path.join(HERE, "ui.sh")
        for rc, code, says in ((0, 0, ""), (124, 1, "not up after 90 s. Starting: Intent home.screen/.Home is in front"), (1, 1, "am start -n a/.B --es k v: Starting: Intent home.screen/.Home is in front")):
            with open(os.path.join(self.dir, "rc"), "w", encoding="utf-8") as f:
                f.write(str(rc))
            got, out = self.run_(ui, "emulator-5556", "start", "-n", "a/.B", "--es", "k", "v", SG_ADB=adb)
            self.assertEqual(got, code, out)
            self.assertIn(says, out)
            self.assertEqual(out == "", rc == 0)
        with open(os.path.join(self.dir, "asked"), encoding="utf-8") as f:
            self.assertEqual(f.readline(), "-s emulator-5556 shell timeout 90 am start -W -n a/.B --es k v\n")
        # Through this alone, everywhere.
        for name in sorted(os.listdir(HERE)):
            if name.endswith((".sh", ".py")) and name not in ("ui.sh", "test_dev.py"):
                self.assertNotIn("am start -W", read(f"scripts/{name}"), name)


if __name__ == "__main__":
    unittest.main()
