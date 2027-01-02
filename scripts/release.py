"""The whole release of main: test, build, try, publish (./dev release-all).

  test-all           (only what a Mac alone can test, when GitHub has passed
                     the whole suite for this very tree: ./dev ci passed)
  then side by side: mac-build
                     demo itest, apk, smoke, update itest   (emulator 1)
                     bot test                               (after the apk)
  then, with --yes:  publish the Mac app, let in who waits, publish the APK,
                     build and publish for the iPhones signed up (if
                     .dev.local has the team that signs for them)

Nothing is published before every check has passed, and without --yes
nothing is at all: this stops there, and says so.

- One failure stops it: steps running end (each cleans up after itself, and
  a pass counts next time), no others start. A publish that says ✗ has
  failed whatever it returned.
- Run again on the same commit, it goes on from the step that failed. What
  passed is kept per commit (build/release/COMMIT/), so a new commit starts
  from the tests. The builds' checksums are kept with it: one that has
  changed since is built, and tried, again.
- It starts only if the disk has room for every build still to come (the
  gate's own estimates, after its sweeps). Each asks the gate again when its
  turn comes; one refused then is a failed step, gone on from like any.
- The checkout must be clean and stay on its commit: looked at before each
  step.
- Before publishing it waits up to --wait minutes for an open lid and the
  bot's server to answer, then stops; running it again goes on from there.

Only one at a time, and with --yes only on the branch main. Each step runs
./dev, so builds queue at the gate as always; logs are in build/logs/release/.
SG_RELEASE_ADB, SG_RELEASE_AWAKE and SG_RELEASE_ONLINE are stand-ins for the
tests (scripts/test_release.py), which never reach a device or a server.
"""

import argparse
import fcntl
import hashlib
import json
import os
import re
import shlex
import subprocess
import sys
import threading
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
APK = "build/out/sigcord-release.apk"
APP = "apps/desktop/target-signal/update/sigcord.app"
ACTIVITY = "org.signalguilds.signal_guilds/.MainActivity"


class Failed(Exception):
    pass


def checksum(path):
    """Of a file, or of a folder's names, links and contents."""
    h = hashlib.sha256()
    files = [path]
    if os.path.isdir(path):
        files = sorted(os.path.join(d, f) for d, _, fs in os.walk(path) for f in fs)
    for f in files:
        h.update(os.path.relpath(f, path).encode() + b"\0")
        if os.path.islink(f):
            h.update(os.readlink(f).encode())
            continue
        with open(f, "rb") as r:
            while block := r.read(1 << 20):
                h.update(block)
    return h.hexdigest()


def slept_since(t):
    """Whether the Mac woke from sleep after time t."""
    try:
        out = subprocess.run(["/usr/sbin/sysctl", "-n", "kern.waketime"], capture_output=True, text=True).stdout
        return int(re.search(r"sec = (\d+)", out)[1]) > t
    except (OSError, TypeError):
        return False


class Release:
    def __init__(self, root, yes, wait):
        self.root, self.yes, self.wait = root, yes, wait
        self.dev = os.path.join(root, "dev")
        self.logs = os.path.join(root, "build/logs/release")
        self.stop = threading.Event()
        self.mutex = threading.Lock()
        self.commit = self.git("rev-parse", "HEAD")
        self.dir = os.path.join(root, "build/release", self.commit[:12])

    def say(self, text):
        with self.mutex:
            print(f"{time.strftime('%H:%M')} {text}", flush=True)

    def git(self, *args):
        env = {k: v for k, v in os.environ.items() if k not in ("DEVELOPER_DIR", "SDKROOT")}
        r = subprocess.run(["/usr/bin/git", "-C", self.root, *args], env=env, capture_output=True, text=True)
        if r.returncode:
            raise Failed(f"git {args[0]}: {r.stderr.strip()}")
        return r.stdout.strip()

    def unmoved(self):
        if self.git("rev-parse", "HEAD") != self.commit:
            raise Failed("the checkout moved to another commit: run it again, from the tests")
        if self.git("status", "--porcelain"):
            raise Failed("the checkout has changes that aren't committed")

    # --- what's done ---

    def record(self, name):
        return os.path.join(self.dir, name + ".json")

    def done(self, name, *files):
        """Whether the step passed at this commit, with the same `files`."""
        try:
            with open(self.record(name), encoding="utf-8") as f:
                was = json.load(f)
        except (OSError, ValueError):
            return False
        return was == self.sums(files)

    def sums(self, files):
        return {f: checksum(os.path.join(self.root, f)) if os.path.exists(os.path.join(self.root, f)) else None for f in files}

    def step(self, name, work, files=(), needs=(), sends=False):
        """Runs `work` unless it has passed; `files` it made, `needs` it tried.
        One that `sends` is done once sent, whatever the checkout does."""
        if self.done(name, *files, *needs):
            self.say(f"✓ {name} (already)")
            return
        if self.stop.is_set():
            raise Failed("")
        self.unmoved()
        self.say(f"… {name}")
        t0, clock = time.time(), time.monotonic()
        try:
            work()
            if not sends:
                self.unmoved()
        except Failed as e:
            slept = " The Mac slept meanwhile, which can be why." if slept_since(t0) else ""
            raise Failed(f"{name}: {e}{slept}") from None
        os.makedirs(self.dir, exist_ok=True)
        with open(self.record(name) + ".new", "w", encoding="utf-8") as f:
            json.dump(self.sums([*files, *needs]), f)
        os.replace(self.record(name) + ".new", self.record(name))
        self.say(f"✓ {name} ({time.monotonic() - clock:.0f}s)")

    # --- the steps ---

    def run(self, log, *cmd, tail=8):
        """A command into its log; its output, or Failed with its last words."""
        path = os.path.join(self.logs, log + ".log")
        with open(path, "wb") as f:
            rc = subprocess.run(cmd, cwd=self.root, stdin=subprocess.DEVNULL, stdout=f, stderr=subprocess.STDOUT).returncode
        with open(path, encoding="utf-8", errors="replace") as f:
            out = f.read()
        if rc:
            lines = out.splitlines()
            telling = [l for l in lines if re.search(r"✗|^gate: (not building|waited|no room)|FAIL|FLAKY|\[E\]|error:", l)] or lines
            raise Failed("\n".join([f"exit {rc} (log: {path})", *("    " + l for l in telling[-tail:])]))
        return out

    def tests(self):
        there = subprocess.run([self.dev, "ci", "passed"], cwd=self.root, stdin=subprocess.DEVNULL, capture_output=True, text=True)
        if there.returncode == 0:
            self.say("  " + there.stdout.strip() + "; here only what a Mac alone can test")
        else:
            # Minutes more, and maybe only for a push somebody forgot.
            self.say("  ✗ THE LONG WAY: all of test-all runs on this Mac, because GitHub's word for it is missing:\n    "
                     + ((there.stderr + there.stdout).strip() or f"./dev ci passed: exit {there.returncode}").replace("\n", "\n    "))
        self.run("test-all", self.dev, "test-all", *(["--mac"] if there.returncode == 0 else []))

    def smoke(self):
        """The release APK opens on emulator 1 and is still there after 15 s."""
        adb = shlex.split(os.environ.get("SG_RELEASE_ADB") or os.environ["SG_ADB"]) + ["-s", "emulator-5554"]

        def sh(*a):
            r = subprocess.run([*adb, *a], capture_output=True, text=True, errors="replace")
            if r.returncode:
                raise Failed(f"adb {a[0]}: {(r.stderr or r.stdout).strip()[-300:]}")
            return r.stdout

        try:
            self.run("emu-start", self.dev, "emu", "1", "start")
            self.run("emu-install", self.dev, "emu", "1", "install", os.path.join(self.root, APK))
            sh("logcat", "-c")
            sh("shell", "am", "start", "-n", ACTIVITY)
            time.sleep(float(os.environ.get("SG_RELEASE_SMOKE_WAIT", "15")))
            focus = re.search(r"mCurrentFocus.*", sh("shell", "dumpsys", "window"))
            crashes = len(re.findall(r"FATAL EXCEPTION|Fatal signal", sh("logcat", "-d")))
            if not focus or "MainActivity" not in focus[0] or crashes:
                raise Failed(f"in front: {focus[0].strip() if focus else 'nothing'}; crashes: {crashes}")
        finally:
            self.run("emu-stop", self.dev, "emu", "1", "stop")

    def update_itest(self):
        """Once more only when Gradle or the emulator ran out of memory."""
        try:
            self.run("itest-update", self.dev, "itest", "android", "update")
        except Failed:
            path = os.path.join(self.logs, "itest-update.log")
            with open(path, encoding="utf-8", errors="replace") as f:
                if "Out of memory" not in f.read():
                    raise
            os.replace(path, os.path.join(self.logs, "itest-update-memory.log"))
            self.say("  update itest ran out of memory: once more")
            self.run("itest-update", self.dev, "itest", "android", "update")

    def bot_test(self):
        if not re.search(r"\b0 failed", self.run("bot-test", self.dev, "bot", "test").splitlines()[-1]):
            raise Failed("its last line doesn't say 0 failed")

    def iphone(self):
        out = self.run("publish-iphone", self.dev, "ios-adhoc", "sync", "--release")
        if "✗" in out:
            raise Failed(next(l for l in out.splitlines() if "✗" in l))

    def setting(self, name):
        """One of .dev.local's, or ""."""
        conf = os.path.join(self.root, ".dev.local")
        return subprocess.run(["bash", "-c", '[ ! -f "$1" ] || . "$1" >/dev/null; echo "${!2:-}"', "-", conf, name],
                              capture_output=True, text=True).stdout.strip()

    def publish(self, log, *args):
        out = self.run(log, self.dev, *args, "--yes")
        if "✗" in out:
            raise Failed(next(l for l in out.splitlines() if "✗" in l))

    # --- the order ---

    def android(self, built):
        try:
            self.step("demo itest", lambda: self.run("itest-demo", self.dev, "itest", "android", "integration_test/demo_test.dart"))
            self.step("apk", lambda: self.run("apk", self.dev, "apk", "release"), files=[APK])
        finally:
            built.set()
        self.step("smoke", self.smoke, needs=[APK])
        self.step("update itest", self.update_itest)

    def bot(self, built):
        built.wait()
        # Its publish checks read the APK.
        if self.done("apk", APK):
            self.step("bot test", self.bot_test, needs=[APK])

    def side_by_side(self, *lanes):
        failures = []

        def lane(work):
            try:
                work()
            except Exception as e:  # any: the other lanes must hear of it
                first = not self.stop.is_set()
                self.stop.set()
                if str(e):
                    failures.append(str(e))
                    self.say(f"✗ {e}")
                    if first:
                        self.say("  stopping: what's running ends first, nothing else starts")

        threads = [threading.Thread(target=lane, args=(w,)) for w in lanes]
        for t in threads:
            t.start()
        try:
            for t in threads:
                t.join()
        except KeyboardInterrupt:
            self.stop.set()
            raise
        if self.stop.is_set():
            raise Failed("" if failures else "stopped")

    def ready(self):
        """An open lid and the bot's server answering, or Failed."""
        def awake():
            if cmd := os.environ.get("SG_RELEASE_AWAKE"):
                return subprocess.run(shlex.split(cmd)).returncode == 0
            out = subprocess.run(["/usr/sbin/ioreg", "-r", "-k", "AppleClamshellState", "-d", "4"], capture_output=True, text=True).stdout
            return '"AppleClamshellState" = Yes' not in out

        def online():
            if cmd := os.environ.get("SG_RELEASE_ONLINE"):
                return subprocess.run(shlex.split(cmd)).returncode == 0
            # The bot's own setting (scripts/bot.sh); without one it's here.
            host = self.setting("SG_BOT_REMOTE").rpartition("@")[2]
            return not host or subprocess.run(["/usr/bin/nc", "-z", "-G", "5", host, "22"], capture_output=True).returncode == 0

        until, said = time.time() + self.wait * 60, False
        while not (awake() and online()):
            if time.time() >= until:
                raise Failed("the lid is shut or the server doesn't answer. Nothing more was published; run it again to go on from here")
            if not said:
                self.say(f"… waiting for an open lid and the server (up to {self.wait:g} min)")
                said = True
            time.sleep(min(30, max(0.1, until - time.time())))

    def room(self):
        """Room on the disk for the builds still to come, or Failed."""
        left = [what for name, what, files in (("test-all", "test-all", []), ("mac-build", "mac-build", [APP]), ("demo itest", "itest", []),
                                               ("apk", "apk", [APK]), ("update itest", "itest", [])) if not self.done(name, *files)]
        if not left:
            return
        try:
            out = self.run("room", self.dev, "room", *left)
        except Failed as e:
            raise Failed(f"nothing started, there may not be room for all of it: {e}") from None
        for l in out.splitlines():
            if l.startswith("gate: room"):
                self.say(l)

    def all(self):
        self.unmoved()
        if self.yes and self.git("rev-parse", "--abbrev-ref", "HEAD") != "main":
            raise Failed("--yes publishes, from the branch main only")
        os.makedirs(self.logs, exist_ok=True)
        self.say(f"release of {self.commit[:12]}")
        self.room()
        self.step("test-all", self.tests)
        built = threading.Event()
        self.side_by_side(
            lambda: self.step("mac-build", lambda: self.run("mac-build", self.dev, "mac-build"), files=[APP]),
            lambda: self.android(built),
            lambda: self.bot(built))
        # What's published is what was built and tried, byte for byte.
        if not self.done("mac-build", APP) or not self.done("smoke", APK) or not self.done("bot test", APK):
            raise Failed("a build changed since it was tried: run it again")
        if not self.yes:
            self.say("✓ all passed. Nothing was published: ./dev release-all --yes does, from here")
            return
        for name, log, args in (("publish mac", "publish-mac", ["publish", "--mac", os.path.join(self.root, APP)]),
                                ("approve", "approve", ["bot", "approve", "all"]),
                                ("publish apk", "publish-apk", ["publish", os.path.join(self.root, APK)])):
            if not self.done(name):
                self.ready()
            self.step(name, lambda: self.publish(log, *args), sends=True)
        # Last, since it builds, signs and sends in one go: whatever it meets,
        # everyone else has the release.
        if self.setting("SG_IOS_TEAM") and self.setting("SG_IOS_OTA_REMOTE"):
            if not self.done("publish iphone"):
                self.ready()
            self.step("publish iphone", self.iphone, sends=True)
        self.say("✓ released")


def main():
    ap = argparse.ArgumentParser(prog="./dev release-all")
    ap.add_argument("--yes", action="store_true", help="publish once everything passed")
    ap.add_argument("--wait", type=float, default=60, help="minutes to wait for the lid and the server before publishing (60)")
    a = ap.parse_args()
    os.makedirs(os.path.join(ROOT, "build/release"), exist_ok=True)
    lock = open(os.path.join(ROOT, "build/release/.lock"), "w")
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError:
        sys.exit("✗ another release-all is running in this checkout")
    # No idle sleep meanwhile; a shut lid still sleeps.
    if os.path.exists("/usr/bin/caffeinate"):
        subprocess.Popen(["/usr/bin/caffeinate", "-i", "-w", str(os.getpid())])
    try:
        Release(ROOT, a.yes, a.wait).all()
    except Failed as e:
        if str(e):
            print(f"✗ {e}", flush=True)
        sys.exit(1)
    except KeyboardInterrupt:
        sys.exit("✗ stopped; run it again to go on from the step it was at")


if __name__ == "__main__":
    main()
