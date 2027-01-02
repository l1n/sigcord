#!/usr/bin/env python3
"""The phone app's screens as pictures, without a phone or an emulator:
./dev shot --phone NAME[,NAME...] (docs/design/edit-loop.md, One phone
picture).

  NAME             a state in mobile/app/shots/states.txt: a whole name or a
                   word in it; `all` for all of them
  --steps 'STEPS'  those steps instead of a state's, `;` between them; the
                   picture is NAME.png
  --lang CODE      the app's language: en-XA
  --text SIZE      the phone's text size: 1 as it comes, 2 twice that
  --theme NAME     nested (as it comes), dark, light, ...
  --size WxH       the screen in points: 412x915 (or `small`: 320x568)
  --ios            as an iPhone draws it
  --out DIR        build/phone-shots, unless said
  --list           the states there are"""

import argparse
import json
import os
import re
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
APP = ROOT / "mobile/app"
STATES = APP / "shots/states.txt"
STEPS = {"tap": 1, "hold": 1, "wait": 1, "gone": 1, "find": 1, "shot": 1, "back": 0, "down": None, "up": None, "left": 0, "right": 0, "type": 1, "dump": 0}
SIZES = {"small": "320x568"}


def step(line, where):
    verb, _, rest = line.strip().partition(" ")
    rest = rest.strip()
    takes = STEPS.get(verb, -1)
    if takes == -1 or takes == 0 and rest or takes == 1 and not rest or takes is None and not re.fullmatch(r"\d{0,2}", rest):
        raise SystemExit(f"{where} isn't a step: {line.strip()}")
    return [verb, rest]


def read(text, name="states.txt"):
    """{state: its steps}, in the file's order."""
    states, now = {}, None
    for n, line in enumerate(text.splitlines(), 1):
        line = re.sub(r"(^|\s)#.*", "", line).strip()
        if m := re.fullmatch(r"\[([a-z0-9][a-z0-9-]*)\]", line):
            if m[1] in states:
                raise SystemExit(f"{name}:{n}: {m[1]} is there twice")
            now = states[m[1]] = []
        elif line:
            if now is None:
                raise SystemExit(f"{name}:{n}: a step before the first [NAME]")
            now.append(step(line, f"{name}:{n}"))
    return states


def pick(states, asked):
    """The states asked for: a whole name, else every one with that word."""
    out = []
    for a in asked.split(","):
        hit = [a] if a in states else [s for s in states if a == "all" or re.search(rf"(^|-){re.escape(a)}(-|$)", s)] or [s for s in states if a in s]
        if not hit:
            raise SystemExit(f"no state {a} (./dev shot --phone --list)")
        out += [h for h in hit if h not in out]
    return out


def library():
    """guild-ffi for this Mac, as a debug build without presage: what the
    demo needs, and quickest to build again."""
    subprocess.run(["cargo", "build", "-q", "-p", "guild-ffi", "--offline"], cwd=ROOT / "mobile/rust", check=True)
    target = Path(os.environ.get("CARGO_TARGET_DIR") or ROOT / "mobile/rust/target")
    return target / "debug" / ("libguild_ffi.dylib" if sys.platform == "darwin" else "libguild_ffi.so")


def main(argv):
    p = argparse.ArgumentParser(prog="./dev shot --phone", usage=__doc__.split("\n\n", 1)[1], add_help=False)
    p.add_argument("names", nargs="?")
    p.add_argument("--steps")
    p.add_argument("--lang", default="en")
    p.add_argument("--text", type=float, default=1)
    p.add_argument("--theme", default="nested")
    p.add_argument("--size", default="412x915")
    p.add_argument("--ios", action="store_true")
    p.add_argument("--out", default=str(ROOT / "build/phone-shots"))
    p.add_argument("--list", action="store_true")
    a = p.parse_args(argv)
    states = read(STATES.read_text())
    if a.list:
        print("\n".join(states))
        return 0
    if not a.names:
        p.error("which state?")
    if a.steps is not None:
        states = {a.names: [step(s, "--steps:") for s in a.steps.split(";") if s.strip()]}
    names = pick(states, a.names)
    size = re.fullmatch(r"(\d{3,4})x(\d{3,4})", SIZES.get(a.size, a.size)) or p.error("--size is WxH")
    out = Path(a.out).resolve()
    out.mkdir(parents=True, exist_ok=True)
    began = time.monotonic()
    lib = library()
    print(f"✓ core for this Mac ({time.monotonic() - began:.0f}s)", flush=True)
    began = time.monotonic()
    asked = {"states": [{"name": n, "steps": states[n]} for n in names], "lang": a.lang, "text": a.text, "theme": a.theme, "ios": a.ios, "dpr": 2,
             "width": int(size[1]), "height": int(size[2]), "out": str(out)}
    r = subprocess.run(["flutter", "test", "--no-pub", "--reporter", "expanded", "shots/shots.dart"], cwd=APP, env={**os.environ, "SG_FFI_HOST_LIB": str(lib), "SG_SHOT": json.dumps(asked)})
    print(f"{'✓' if r.returncode == 0 else '✗'} {len(names)} phone pictures in {out} ({time.monotonic() - began:.0f}s)")
    return r.returncode


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
