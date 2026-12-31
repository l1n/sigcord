"""The stores' pictures, made again from the app (docs/release/play-listing/README.md):

    ./dev listing [play] [iphone] [--only NAME,...] [--same-core | --redraw]

play (the default): docs/release/play-listing/, the icon, the banner
(feature-graphic.png) and eight phone pictures at 1080×1920. iphone: the same
eight for the App Store at 1320×2868, in docs/release/app-store-listing/.
Each set also gets a contact sheet, beside it in build/listing/.

1. The garden's people and photos are drawn, and the town on the map
   (people.py, scenes.py, town.py).
2. The app draws its screens itself on the garden's world, on this Mac with no
   phone or emulator (mobile/app/listing/shots.dart), at exactly the size they
   have in the picture. It's the shipped app's code and core's; only the
   phone's own top line is ours (pictures.py).
3. Captions, boards and the banner go round them (words.py, pictures.py).

--only: just those pictures (1-place, ...). --same-core: core as it was built
last time, for a change to the app's Dart. --redraw: the screens of last time,
for a change to a caption or a board.
"""
import argparse, json, os, re, shutil, subprocess, sys, time
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.dont_write_bytecode = True  # no __pycache__ in the checkout
import people, pictures, scenes, town  # noqa: E402
from words import PICTURES  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
WORK = ROOT / "build/listing"
OUT = {"play": ROOT / "docs/release/play-listing/screenshots", "iphone": ROOT / "docs/release/app-store-listing/screenshots/iphone"}
CLOCK = 17 * 60 + 42  # What the phone's top line says (Board.clock).


def tool(name, package):
    found = shutil.which(name)
    return [found] if found else ["nix", "shell", f"nixpkgs#{package}", "-c", name]


def fonts():
    return Path(shutil.which("flutter")).resolve().parent / "cache/artifacts/material_fonts"


def draw(svg, out, width=None):
    """An SVG as a PNG without see-through parts, as the stores want them."""
    out.parent.mkdir(parents=True, exist_ok=True)
    src, rgba = WORK / "picture.svg", WORK / "picture.png"
    src.write_text(svg)
    subprocess.run([*tool("resvg", "resvg"), "--skip-system-fonts", "--use-fonts-dir", fonts(), "--use-font-file", ROOT / "assets/listing/caption.ttf",
                    *(["-w", str(width)] if width else []), src, rgba], check=True)
    subprocess.run([*tool("ffmpeg", "ffmpeg"), "-loglevel", "error", "-y", "-i", rgba, "-pix_fmt", "rgb24", out], check=True)


def art():
    for name in people.PEOPLE:
        draw(people.portrait(name, 320), WORK / f"art/faces/{name}.png")
    for name in ("kevin", "scarecrow", "harvest", "evening"):
        draw(getattr(scenes, name)(), WORK / f"art/photos/{name}.png")
    for name in ("Marge", "Teo", "Juno", "Robin"):
        draw(scenes.camera(name), WORK / f"art/cameras/{name}.png")
    town.write(WORK / "art/map")


def library(again):
    """Core for this Mac, with the garden in it; the crates and features are
    test-all's (one more), so its build is shared."""
    kept = WORK / "library.txt"
    if not again:
        return kept.read_text()
    r = subprocess.run(["cargo", "test", "--no-run", "-p", "guild-presage", "-p", "guild-ffi", "--features", "guild-ffi/presage,guild-ffi/pictures",
                        "--offline", "--test", "props", "--message-format", "json-render-diagnostics"], cwd=ROOT / "mobile/rust", stdout=subprocess.PIPE, text=True, check=True)
    built = [m for line in r.stdout.splitlines() if line.startswith("{") for m in [json.loads(line)] if m.get("reason") == "compiler-artifact"]
    kept.write_text([f for m in built if m["target"]["name"] == "guild_ffi" and not m["profile"]["test"] for f in m["filenames"] if f.endswith((".dylib", ".so"))][-1])
    return kept.read_text()


def screens(store, names, lib):
    raw = WORK / store
    raw.mkdir(parents=True, exist_ok=True)
    now = time.gmtime()
    east = (CLOCK - now.tm_hour * 60 - now.tm_min + 720) % 1440 - 720
    subprocess.run(["flutter", "test", "--reporter", "expanded", "listing/shots.dart"], cwd=ROOT / "mobile/app", check=True, env={
        **os.environ, "SG_FFI_HOST_LIB": lib, "SG_LISTING_FONTS": str(fonts()), "SG_LISTING_ART": str(WORK / "art"), "SG_LISTING_OUT": str(raw),
        "SG_LISTING_SCREEN": json.dumps(pictures.BOARDS[store].screen), "SG_LISTING_WHAT": ",".join(names),
        # A place where it's that time now, so the messages' times agree with the clock.
        "TZ": f"PIC{'-' if east > 0 else '+'}{abs(east) // 60}:{abs(east) % 60:02}"})


def sheet(files, out, width=300, row=4):
    """All of them side by side, about as small as a store shows them."""
    inputs = [a for f in files for a in ("-i", f)]
    cells = "".join(f"[{i}]scale={width}:-1:flags=area,pad=iw+24:ih+24:12:12:0x202124[c{i}];" for i in range(len(files)))
    rows = [range(i, min(i + row, len(files))) for i in range(0, len(files), row)]
    joined = "".join("".join(f"[c{i}]" for i in r) + (f"hstack=inputs={len(r)}" if len(r) > 1 else "null") + f",pad={(width + 24) * min(row, len(files))}:ih:0:0:0x202124[r{n}];" for n, r in enumerate(rows))
    stacked = "".join(f"[r{n}]" for n in range(len(rows))) + (f"vstack=inputs={len(rows)}" if len(rows) > 1 else "null")
    subprocess.run([*tool("ffmpeg", "ffmpeg"), "-loglevel", "error", "-y", *inputs, "-filter_complex", cells + joined + stacked, "-frames:v", "1", out], check=True)


def main():
    p = argparse.ArgumentParser(prog="./dev listing", description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("stores", nargs="*", default=["play"], metavar="play|iphone")
    p.add_argument("--only", default="")
    p.add_argument("--same-core", action="store_true")
    p.add_argument("--redraw", action="store_true")
    a = p.parse_args()
    names = [n for n in PICTURES if not a.only or n in a.only.split(",")]
    if not names or any(s not in OUT for s in a.stores):
        p.error(f"stores: {', '.join(OUT)}; pictures: {', '.join(PICTURES)}")
    WORK.mkdir(parents=True, exist_ok=True)
    art()
    lib = None if a.redraw else library(again=not a.same_core)
    logo = re.sub(r"^<svg[^>]*>|</svg>\s*$", "", (ROOT / "assets/brand/sigcord-logo.svg").read_text())
    for store in a.stores:
        if lib:
            screens(store, names, lib)
        for name in names:
            draw(pictures.BOARDS[store].picture(name, WORK / store), OUT[store] / f"{name}.png")
        if store == "play":
            subprocess.run([*tool("resvg", "resvg"), "-w", "512", "-h", "512", ROOT / "assets/brand/sigcord-icon.svg", OUT[store].parent / "icon-512.png"], check=True)
            if all((WORK / store / f"{n}.png").exists() for n in pictures.ON_BANNER):
                draw(pictures.banner(WORK / store, logo), OUT[store].parent / "feature-graphic.png")
        for old in OUT[store].glob("*.png"):
            if old.stem not in PICTURES:
                old.unlink()
        sheet(sorted(OUT[store].glob("*.png")), WORK / f"{store}-sheet.png")
        print(f"✓ {OUT[store].relative_to(ROOT)}, side by side in build/listing/{store}-sheet.png")


main()
