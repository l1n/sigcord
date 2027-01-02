#!/usr/bin/env python3
"""The desktop's pictures, or the phone app's, on one of GitHub's Linux
runners, for `./dev ci shots` (docs/design/ci.md, Pictures): builds the demo,
draws the states that were asked for and leaves them in OUT.

  scripts/ci_shots.py OUT

What was asked for is in the pushed commit's message (scripts/ci.py wrote
it), a line each: "only: GLOB,…" or "phone: NAME,…", "lang: CODE" and so on
(ASKED). Linux reads a window back
from its X server, so every program gets a display of its own, and the parts
shots.rs keeps apart (APART) draw beside the long main one instead of after
it."""

import concurrent.futures
import os
import re
import subprocess
import sys
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
DESK = os.path.join(ROOT, "apps/desktop")
# As scripts/test-all.sh builds the tests: the same crates and features, or
# what the cache holds of our dependencies would be built again.
BUILD = ["cargo", "build", "--locked", "-p", "guild-desktop", "-p", "guild-map", "-p", "guild-keystore", "--features", "guild-desktop/screenshot", "--config", "dev-loop.toml"]
# How many draw at once, on four processors which also play the GPU.
AT_ONCE = int(os.environ.get("SG_SHOTS_AT_ONCE", "3"))
# What the demo logs of a wait that gave up, a key that did nothing or a
# control that can't be got at (`dev`, shots()).
WRONG = re.compile(r"^.* guild_desktop::shots[a-z:]*: ((?:SGSHOT (?:not rendered|waited)|SGTRY FAIL|SGCUT).*)$", re.M)
# The parts that play sound, which get a sound server of their own: ALSA's null
# device, the others', takes all of a sound at once, and a video that keeps
# time by its sound was over as it began.
SOUND = ("94", "96")
# The display, as big as the window; for the map's part with room for its
# biggest, which grows from where the small one stood, in the middle: what's
# outside can't be read back.
SCREEN, SCREENS = (1320, 868), {"83": (2200, 1400)}
# A part that hangs is stopped: the others' pictures still count.
MOST = 20 * 60


# What the commit's message can ask for: the desktop's states or the phone's,
# and how they're to look.
ASKED = {
    "only": r"[a-z0-9*?-]+(,[a-z0-9*?-]+)*",
    "phone": r"[a-z0-9-]+(,[a-z0-9-]+)*",
    "lang": r"[A-Za-z]{2,3}(-[A-Za-z]{2,4})?",
    "size": r"\d{3,4}x\d{3,4}|small",
    "text": r"\d(\.\d+)?",
    "theme": r"[a-z]+",
}


def asked(message):
    """{"only": …, "lang": …} from the commit's message; what isn't a list
    of states, a language's code and so on is refused, whoever wrote it."""
    found = dict(re.findall(rf"^({'|'.join(ASKED)}): (.*)$", message, re.M))
    for k, v in found.items():
        if not re.fullmatch(ASKED[k], v):
            sys.exit(f"the commit's message asks for no {k} there is")
    return found


def phone(want, out):
    """The phone app's: as ./dev shot --phone draws them here, on core built
    for Linux."""
    print("== phone: " + ", ".join(f"{k} {v}" for k, v in want.items()), flush=True)
    look = [x for k in ("lang", "size", "text", "theme") if k in want for x in (f"--{k}", want[k])]
    return subprocess.run([sys.executable, "-I", os.path.join(ROOT, "scripts/phone_shots.py"), want["phone"], "--out", out, *look]).returncode


def apart():
    """What the states of the parts shots.rs keeps apart begin with, and the
    one beginning that only looks like it (its `apart`)."""
    with open(os.path.join(DESK, "src/shots.rs"), encoding="utf-8") as f:
        text = f.read()
    return (re.findall(r'"(\w+)"', re.search(r"^const APART: \[&str; \d+\] = \[(.*?)\];", text, re.M | re.S)[1]),
            re.search(r'^fn apart\(name: &str\) -> bool \{[^}]*&& !name\.starts_with\("([^"]+)"\)\n\}', text, re.M)[1])


def parts(names, prefixes, but):
    """The states by who draws them: [(part, its states)], the main run
    first, since it's the longest."""
    found = {}
    for n in names:
        found.setdefault(next((p for p in prefixes if n.startswith(p) and not n.startswith(but)), ""), []).append(n)
    return sorted(found.items(), key=lambda x: (x[0] != "", x[0]))


def pick(only, names):
    """The states that `only` asks for, as shots.rs reads it: a number or a
    word of a name does for it (`29`, `polls`)."""
    def wide(g):
        return g if "*" in g or "?" in g or g in names else f"{g}*" if g[0].isdigit() else f"*{g}*"
    globs = [re.compile("".join({"*": ".*", "?": "."}.get(c, re.escape(c)) for c in wide(g))) for g in only.split(",")]
    return [n for n in names if any(g.fullmatch(n) for g in globs)]


# Matches no state, and the demo then says their names and ends. Anything
# without a * or ? is looked for inside the names: "-" was in all of them, and
# all of them were drawn.
NONE = "?"


def draw(part, only, out, lang, display=90, most=MOST):
    """One program on a display, a home and a session bus of its own:
    (its exit code, what it logged, seconds). The display is numbered here:
    xvfb-run's own search gives two that start at once the same."""
    home = os.path.join(out, ".home", part or "main")
    for d in (".config/pulse", ".local/share", ".cache", "run"):
        os.makedirs(os.path.join(home, d), exist_ok=True)
    os.chmod(os.path.join(home, "run"), 0o700)
    if part not in SOUND:
        with open(os.path.join(home, ".asoundrc"), "w", encoding="utf-8") as f:
            f.write("pcm.!default { type null }\n")
    env = {k: v for k, v in os.environ.items() if k in ("PATH", "VK_DRIVER_FILES", "LIBGL_ALWAYS_SOFTWARE")} | {
        "HOME": home, "XDG_DATA_HOME": home + "/.local/share", "XDG_CONFIG_HOME": home + "/.config", "XDG_CACHE_HOME": home + "/.cache", "XDG_RUNTIME_DIR": home + "/run",
        "LC_TIME": "en_US.UTF-8", "RUST_LOG": "info", "SIGNAL_GUILDS_SHOTS_ONLY": only} | ({"SG_LANGUAGE": lang} if lang else {}) | ({"SIGNAL_GUILDS_SHOTS_APART": "1"} if part else {})
    t = time.monotonic()
    cmd = [*([os.path.join(DESK, "sound-sink.sh"), os.path.join(home, "sound")] if part in SOUND else []),
           "dbus-run-session", "--", "xvfb-run", "-n", str(display), "-s", "-screen 0 {}x{}x24 -nolisten tcp -noreset".format(*SCREENS.get(part, SCREEN)), os.path.join(DESK, "target/debug/guild-desktop"), "--demo", "--screenshot", out]
    r = subprocess.run(["timeout", "-k", "10", str(most), *cmd], env=env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace")
    return r.returncode, re.sub(r"\x1b\[[0-9;]*m", "", r.stdout), time.monotonic() - t


def main(argv):
    out = os.path.abspath(argv[0])
    os.makedirs(out, exist_ok=True)
    want = asked(subprocess.run(["git", "-C", ROOT, "log", "-1", "--format=%B"], check=True, capture_output=True, text=True).stdout)
    if "phone" in want:
        return phone(want, out)
    t = time.monotonic()
    if subprocess.run(BUILD, cwd=DESK).returncode:
        return 1
    # From here on `./dev ci shots` prints the log.
    print(f"== shots: the demo built in {time.monotonic() - t:.0f}s", flush=True)
    t = time.monotonic()
    _, text, _ = draw("names", NONE, out, None, most=60)
    names = re.findall(r"^  (\d\d[a-z]*-[a-z0-9-]+)$", text, re.M)
    only = want.get("only", "*")
    picked = pick(only, names)
    if not picked:
        print(text[-3000:] if not names else f"✗ no state matches {only}; the states are:\n  " + "\n  ".join(names))
        return 1
    todo = parts(picked, *apart())
    print(f"… {len(picked)} states in {len(todo)} parts, {AT_ONCE} at once ({time.monotonic() - t:.0f}s to ask)", flush=True)
    bad = 0
    with concurrent.futures.ThreadPoolExecutor(AT_ONCE) as pool:
        runs = [(p, ns, pool.submit(draw, p, ",".join(ns), out, want.get("lang"), 91 + i)) for i, (p, ns) in enumerate(todo)]
        for p, ns, run in runs:
            code, text, secs = run.result()
            missing = [n for n in ns if not os.path.exists(os.path.join(out, n + ".png"))]
            # What the picture itself doesn't say, as ./dev shots prints it.
            wrong = [m[1][:400] for m in WRONG.finditer(text)]
            bad += bool(code or missing or wrong)
            print(f"{'✗' if code or missing or wrong else '✓'} {p + '*' if p else 'main':<6} {len(ns) - len(missing)} of {len(ns)} ({secs:.0f}s)" + (f", exit {code}" if code else ""), flush=True)
            if missing:
                print("    not drawn: " + " ".join(missing))
            for w in wrong:
                print("    " + w)
            if code or missing:
                print("\n".join("    " + x for x in text.splitlines()[-40:]))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
