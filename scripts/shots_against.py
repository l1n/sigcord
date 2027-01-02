#!/usr/bin/env python3
"""Which of the desktop's pictures changed since another set of them:
`./dev shots --against DIR`, `./dev ci shots BRANCH '*' --against DIR`
(docs/design/edit-loop.md, Which pictures changed).

  scripts/shots_against.py WAS NOW [--page DIR] [PICTURE...]

Lists those that differ in more than a few pixels, the biggest difference
first, and lays them side by side on a page in DIR (build/shots-against).
Of the PICTUREs named, or of all in the two folders; then those in only one
of them are named too."""

import concurrent.futures
import html
import os
import shutil
import struct
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
# What's no difference: a colour this much off, of 255 (a letter's soft edge),
# and this many pixels in all.
SHADE = 16
FEW = 40


def pixels(path):
    """A picture's (width, height, its rows from the top, 4 bytes a pixel)."""
    with open(path, "rb") as f:
        data = f.read()
    if not data.startswith(b"BM"):
        # macOS turns a PNG into plain rows in 40 ms. Python alone takes
        # seconds to undo a PNG's filters, and there are 365.
        with tempfile.TemporaryDirectory() as d:
            plain = os.path.join(d, "x.bmp")
            subprocess.run(["/usr/bin/sips", "-s", "format", "bmp", path, "--out", plain], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
            with open(plain, "rb") as f:
                data = f.read()
    start, _, wide, high, _, bits = struct.unpack("<IIiiHH", data[10:30])
    if bits not in (24, 32):
        raise ValueError(f"{path}: {bits} bits a pixel")
    size, row = bits // 8, (wide * bits + 31) // 32 * 4
    rows = [data[start + y * row:start + y * row + wide * size] for y in range(abs(high))]
    if size == 3:
        rows = [b"".join(r[i:i + 3] + b"\xff" for i in range(0, len(r), 3)) for r in rows]
    return wide, abs(high), rows if high < 0 else rows[::-1]


def differ(was, now):
    """How many pixels do, and the box round them: (n, (left, top, right, bottom))."""
    n, left, top, right, bottom = 0, 1 << 30, 1 << 30, 0, 0
    for y, (a, b) in enumerate(zip(was, now)):
        if a == b:
            continue
        # Most of a row is the same: 32 pixels at a time.
        for at in range(0, len(a), 128):
            if a[at:at + 128] == b[at:at + 128]:
                continue
            for i in range(at, min(at + 128, len(a)), 4):
                if abs(a[i] - b[i]) > SHADE or abs(a[i + 1] - b[i + 1]) > SHADE or abs(a[i + 2] - b[i + 2]) > SHADE:
                    n += 1
                    left, right, top, bottom = min(left, i // 4), max(right, i // 4 + 1), min(top, y), y + 1
    return n, (left, top, right, bottom) if n else None


def compare(was, now):
    """(the share that differs, its box, the size), None if it's the same, or
    both sizes if they aren't."""
    with open(was, "rb") as f, open(now, "rb") as g:
        if f.read() == g.read():
            return None
    (w1, h1, a), (w2, h2, b) = pixels(was), pixels(now)
    if (w1, h1) != (w2, h2):
        return (w1, h1), (w2, h2)
    n, box = differ(a, b)
    return (n / (w1 * h1), box, (w1, h1)) if n > FEW else None


def page(changed, was, now, into):
    """The pictures that changed, in `into`, with the pictures beside it."""
    os.makedirs(into, exist_ok=True)
    for side, of in (("was", was), ("now", now)):
        shutil.rmtree(os.path.join(into, side), ignore_errors=True)
        os.makedirs(os.path.join(into, side))
        for name, *_ in changed:
            shutil.copyfile(os.path.join(of, name), os.path.join(into, side, name))
    parts = []
    for name, share, box, (wide, high) in changed:
        n = html.escape(name)
        left, top, right, bottom = box
        mark = f'<i style="left:{100 * left / wide:.2f}%;top:{100 * top / high:.2f}%;width:{100 * (right - left) / wide:.2f}%;height:{100 * (bottom - top) / high:.2f}%"></i>'
        parts.append(f'<section><h2>{html.escape(os.path.splitext(name)[0])} <small>{share:.2%}</small></h2><div>'
                     f'<figure><img src="was/{n}" loading="lazy">{mark}<figcaption>was</figcaption></figure>'
                     f'<figure><img src="now/{n}" loading="lazy">{mark}<figcaption>now</figcaption></figure>'
                     f'<figure class="both"><span><img src="was/{n}" loading="lazy"><img src="now/{n}" loading="lazy"></span><figcaption>what differs</figcaption></figure></div></section>')
    with open(os.path.join(into, "index.html"), "w", encoding="utf-8") as f:
        f.write("""<!doctype html><meta charset="utf-8"><title>What changed in the pictures</title><style>
body{font:14px system-ui;background:#1e1f22;color:#dbdee1;margin:16px}h2{font-size:15px;margin:24px 0 6px}small{color:#949ba4;font-weight:400}
section>div{display:grid;grid-template-columns:repeat(3,1fr);gap:8px}figure{position:relative;margin:0}img{width:100%;display:block}
figcaption{color:#949ba4}i{position:absolute;outline:2px solid #f23f43;outline-offset:3px}
/* The box is placed in the picture, not in its caption. */
figure{display:grid;grid-template-rows:auto auto}figure>i{position:relative;grid-area:1/1}figure>img,figure>span{grid-area:1/1}
.both span{position:relative;isolation:isolate;filter:brightness(4)}.both img+img{position:absolute;inset:0;mix-blend-mode:difference}
</style>""" + "\n".join(parts) + "\n")
    return os.path.join(into, "index.html")


def run(was, now, names=None, into=None):
    """Compares, writes the page and says what changed; how many did."""
    into = into or os.path.join(ROOT, "build/shots-against")
    have = [{f for f in os.listdir(d) if f.endswith(".png")} for d in (was, now)]
    both = sorted((have[0] & have[1]) if names is None else (set(names) & have[0] & have[1]))
    if not both:
        print(f"✗ no picture is both in {was} and in {now}")
        return None
    with concurrent.futures.ProcessPoolExecutor() as pool:
        found = list(zip(both, pool.map(compare, (os.path.join(was, f) for f in both), (os.path.join(now, f) for f in both))))
    sizes = [(name, *r) for name, r in found if r and len(r) == 2]
    if sizes:
        name, a, b = sizes[0]
        print(f"✗ {len(sizes)} of {len(both)} are of another size, such as {name}: {a[0]}x{a[1]}, now {b[0]}x{b[1]}. A Mac's pictures and a Linux runner's can't be compared: their letters differ too")
        if len(sizes) == len(both):
            return None
    changed = sorted(((name, *r) for name, r in found if r and len(r) == 3), key=lambda c: -c[1])
    print(f"{len(changed)} of {len(both)} pictures changed" + (":" if changed else ""))
    for name, share, *_ in changed:
        print(f"  {share:7.2%}  {os.path.splitext(name)[0]}")
    for what, some in (("new", (have[1] if names is None else set(names)) - have[0]), ("gone", have[0] - have[1] if names is None else ())):
        if some:
            print(f"  {what}: " + " ".join(sorted(os.path.splitext(f)[0] for f in some)))
    if changed:
        print(f"  side by side: {page(changed, was, now, into)}")
    return len(changed)


def main(argv):
    into = None
    if "--page" in argv[:-1]:
        i = argv.index("--page")
        into = argv[i + 1]
        del argv[i:i + 2]
    if len(argv) < 2 or any(a.startswith("-") for a in argv) or not all(os.path.isdir(d) for d in argv[:2]):
        print(__doc__, file=sys.stderr)
        return 2
    return 1 if run(*argv[:2], [os.path.basename(p) for p in argv[2:]] or None, into) is None else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
