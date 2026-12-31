#!/usr/bin/env python3
"""The README's GIFs (docs/media/), made again from the demo: ./dev gifs.

  ./dev gifs [--out DIR] [NAME...]   build the desktop app, play each
                                     docs/media/reels/NAME.reel (all of them by
                                     default) and make NAME.gif of it
  ./dev gifs phone [--out DIR] [--apk APK] [NAME...]
                                     docs/media/reels/phone/NAME.reel, on
                                     emulator 2: a debug or profile build is
                                     installed if --apk names one (its package
                                     in SG_APP_ID, if not com.noblejury.sigcord). `open`
                                     clears that app's data there first
  ... --keep DIR                     keep the frames, and a sheet of them to
                                     look over, in DIR/NAME

Only the demo's made-up people are ever recorded: the desktop app's own
renderer, off screen, or an emulator. apps/desktop/src/shots/reel.rs says what
a desktop reel can do, `phone_step` below what a phone's can.
"""
import argparse
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile
import time

ROOT = pathlib.Path(__file__).resolve().parent.parent
REELS = ROOT / "docs/media/reels"
APP = ROOT / "apps/desktop/target/debug/guild-desktop"
SERIAL = "emulator-5556"
FPS = 15
LIMIT = 3_000_000


def tool(name, attr=None):
    """A program on PATH, else nixpkgs'."""
    found = shutil.which(name)
    if found:
        return found
    out = subprocess.run(["nix", "build", "--no-link", "--print-out-paths", f"nixpkgs#{attr or name}"], check=True, capture_output=True, text=True).stdout
    for p in out.split():
        if (pathlib.Path(p) / "bin" / name).exists():
            return str(pathlib.Path(p) / "bin" / name)
    sys.exit(f"nixpkgs#{attr or name} has no {name}")


def encode(shown, gif, width, quality):
    """`shown`: (picture, ms) in order. Only what changed is kept in a GIF,
    so a still moment costs nothing."""
    with tempfile.TemporaryDirectory() as tmp:
        at, n = 0.0, 0
        for png, ms in shown:
            at += ms * FPS / 1000
            while n < round(at):
                os.symlink(png, f"{tmp}/{n:05}.png")
                n += 1
        subprocess.run([tool("gifski"), "--quiet", "--fps", str(FPS), "--width", str(width), "--quality", str(quality), "-o", str(gif), *sorted(str(p) for p in pathlib.Path(tmp).iterdir())], check=True)
    size = gif.stat().st_size
    print(f"  {gif}  {size / 1e6:.2f} MB, {n / FPS:.1f} s{'  TOO BIG' if size > LIMIT else ''}", flush=True)


def sheet(shown, out, columns):
    """Every so many of the frames, side by side."""
    pngs = list(dict.fromkeys(p for p, _ in shown))
    some = pngs[:: max(1, len(pngs) // 24)]
    rows = [some[i : i + columns] for i in range(0, len(some), columns)]
    grid = [a for row in rows for a in ("(", *map(str, row), "-resize", "640x960>", "+append", ")")]
    subprocess.run([tool("magick", "imagemagick"), *grid, "-append", str(out)], check=True)


def desktop(name, work):
    # Super reactions burst even on a Mac with Reduce Motion on.
    env = {**os.environ, "SIGNAL_GUILDS_REEL": str(REELS / f"{name}.reel"), "SIGNAL_GUILDS_REDUCE_MOTION": "0"}
    log = work / "app.log"
    with open(log, "w") as f:
        done = subprocess.run([APP, "--demo", "--screenshot", work], env=env, stdout=f, stderr=f, timeout=600)
    said = [line for line in log.read_text().splitlines() if "SGREEL" in line]
    if done.returncode or not said:
        sys.exit(f"{name}: {said[-1] if said else 'the app stopped'} ({log})")
    rows = [line.split("\t") for line in (work / "frames.tsv").read_text().splitlines()]
    return [(work / png, int(ms)) for png, ms in rows]


# --------------------------------------------------------------- the phone
def adb(*args, **kw):
    return subprocess.run([os.environ["SG_ADB"], "-s", SERIAL, *args], check=True, **kw)


def shell(command):
    return adb("shell", command, capture_output=True, text=True).stdout


def ui(*args):
    subprocess.run([ROOT / "scripts/ui.sh", SERIAL, *args], check=True, stdout=subprocess.DEVNULL)


def status_bar():
    """Android's demo mode: noon, full signal and battery, no notifications."""
    shell("settings put global sysui_demo_allowed 1")
    for command in ("enter", "network -e fully true", "clock -e hhmm 1200", "battery -e level 100 -e plugged false",
                    "network -e wifi show -e level 4", "network -e mobile show -e datatype none -e level 4", "notifications -e visible false"):
        shell(f"am broadcast -a com.android.systemui.demo -e command {command}")


def phone_step(w, state):
    match w:
        case ["open", screen]:  # the demo from the start, at an SG_OPEN screen (home.dart) or "chat"
            pkg = state["pkg"]
            shell(f"am force-stop {pkg}")
            shell(f"pm clear {pkg}")
            shell(f"pm grant {pkg} android.permission.POST_NOTIFICATIONS")
            activity = shell(f"cmd package resolve-activity --brief {pkg}").split()[-1]
            extra = "" if screen == "chat" else f" --es sg_open {screen}"
            shell(f"am start -W -n {activity}{extra}")
            ui("wait", "Try the demo server", "120")
            ui("tap", "Try the demo server")
        case ["wait-for", label]:
            ui("wait", label, "90")
        case ["wait", ms]:
            time.sleep(int(ms) / 1000)
        case ["record"]:
            shell("rm -f /data/local/tmp/reel.mp4")
            state["rec"] = subprocess.Popen([os.environ["SG_ADB"], "-s", SERIAL, "shell", "screenrecord --size 540x1200 --bit-rate 8000000 --time-limit 60 /data/local/tmp/reel.mp4"])
            time.sleep(1.2)
        case ["tap", x, y]:
            shell(f"input tap {x} {y}")
        case ["press", x, y]:
            shell(f"input swipe {x} {y} {x} {y} 700")
        case ["swipe", x, y, x2, y2, ms]:
            shell(f"input swipe {x} {y} {x2} {y2} {ms}")
        case ["type", *words]:
            for c in " ".join(words):
                shell("input keyevent 62" if c == " " else f"input text '{c}'")
        case ["back"]:
            shell("input keyevent 4")
        case ["look", name]:
            with open(state["work"] / f"look-{name}.png", "wb") as f:
                adb("exec-out", "screencap", "-p", stdout=f)
        case _:
            sys.exit(f"no such phone command: {' '.join(w)}")


def phone(name, work, pkg):
    state = {"work": work, "pkg": pkg}
    trim, hold = 0.0, 1.5
    for line in (REELS / "phone" / f"{name}.reel").read_text().splitlines():
        w = line.split()
        if w[:1] == ["trim"]:  # seconds off the start
            trim = float(w[1])
        elif w[:1] == ["last"]:  # seconds the last frame stays (a still screen records nothing)
            hold = float(w[1])
        elif w and not w[0].startswith("#"):
            phone_step(w, state)
    if "rec" not in state:
        return []
    time.sleep(2)  # a busy emulator's encoder runs behind
    shell("pkill -INT screenrecord")
    state["rec"].wait(timeout=30)
    time.sleep(1)
    adb("pull", "/data/local/tmp/reel.mp4", str(work / "reel.mp4"), capture_output=True)
    subprocess.run([tool("ffmpeg"), "-loglevel", "error", "-y", "-ss", str(trim), "-i", work / "reel.mp4", "-vf", f"tpad=stop_mode=clone:stop_duration={hold},fps={FPS}", work / "%04d.png"], check=True)
    return [(p, 1000 / FPS) for p in sorted(work.glob("[0-9]*.png"))]


def main():
    ap = argparse.ArgumentParser(prog="./dev gifs")
    ap.add_argument("names", nargs="*")
    ap.add_argument("--out", type=pathlib.Path, default=ROOT / "docs/media")
    ap.add_argument("--keep", type=pathlib.Path)
    ap.add_argument("--apk")
    a = ap.parse_intermixed_args()
    on_phone = a.names[:1] == ["phone"]
    names = a.names[1:] if on_phone else a.names
    names = names or sorted(p.stem for p in (REELS / "phone" if on_phone else REELS).glob("*.reel"))
    a.out.mkdir(parents=True, exist_ok=True)
    pkg = os.environ.get("SG_APP_ID", "com.noblejury.sigcord")
    if on_phone:
        if a.apk:
            subprocess.run([ROOT / "scripts/emu.sh", "2", "install", a.apk], check=True)
        shell("settings put global heads_up_notifications_enabled 0")
        status_bar()
    for name in names:
        with tempfile.TemporaryDirectory() as tmp:
            work = (a.keep / f"{'phone-' if on_phone else ''}{name}").resolve() if a.keep else pathlib.Path(tmp)
            shutil.rmtree(work, ignore_errors=True)
            work.mkdir(parents=True)
            shown = phone(name, work, pkg) if on_phone else desktop(name, work)
            if not shown:
                print(f"  {name}: nothing recorded ({work})")
                continue
            if a.keep:
                sheet(shown, work / "sheet.png", 6 if on_phone else 4)
            encode(shown, a.out / f"{'phone-' if on_phone else ''}{name}.gif", 320 if on_phone else 960, 90)


main()
