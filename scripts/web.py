#!/usr/bin/env python3
"""./dev web: the demo in a browser (docs/design/web.md).

  build [--quick]   the page and all it needs -> build/out/web, static files
                    for any web server, under any path; --quick skips wasm-opt
  page              only the page round the demo, into the last build
  serve [PORT]      show build/out/web on this computer only (default 8137)
  test [args]       core's web tests, in node

Compiles two jobs at a time (SG_WEB_JOBS), niced, into build/web/, so another
build keeps the machine.
"""

import functools
import gzip
import html
import http.server
import json
import os
import re
import shutil
import struct
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DESK = ROOT / "apps/desktop"
OUT = ROOT / "build/out/web"
TARGET = "wasm32-unknown-unknown"
JOBS = os.environ.get("SG_WEB_JOBS", "2")

# SETTING: where the page sends people for the desktop app. Empty: it says
# the app is in private testing.
DESKTOP_LINK = ""

# SETTING: where sigcord's source is published, linked at the page's foot.
# Empty: no link. The app's own About has its own (src/about.rs, SOURCE_URL).
SOURCE_LINK = "https://github.com/l1n/sigcord"

# Upright, the weights the app draws, and code.
FONTS = ["IBMPlexSans-Regular", "IBMPlexSans-Italic", "IBMPlexSans-Medium", "IBMPlexSans-SemiBold", "IBMPlexSans-Bold", "IBMPlexMono-Regular", "IBMPlexMono-Bold"]


def run(*args, cwd=ROOT, **env):
    r = subprocess.run([str(a) for a in args], cwd=cwd, env={**os.environ, **env})
    if r.returncode:
        sys.exit(r.returncode)


def said(*args, cwd=ROOT):
    return subprocess.run([str(a) for a in args], cwd=cwd, check=True, capture_output=True, text=True).stdout


def tools():
    """The flake's web-tools, kept from nix's garbage collection."""
    link = ROOT / ".tools/nix-web-tools"
    script = f'source "{ROOT}/scripts/env.sh" && sg_nix_out web-tools'
    said("bash", "-c", script)
    return link.resolve()


def bindgen(lock):
    """wasm-bindgen's own tools, which must be the lockfile's version."""
    want = re.search(r'name = "wasm-bindgen"\nversion = "([^"]+)"', lock.read_text())[1]
    exe = ROOT / ".tools/bin/wasm-bindgen"
    have = said(exe, "--version").split()[1] if exe.exists() else None
    if have != want:
        print(f"installing wasm-bindgen {want} (once per version)…", file=sys.stderr)
        run("nice", "-n", "10", "cargo", "install", "-q", "-j", JOBS, "--locked", "--force", "--root", ROOT / ".tools", "wasm-bindgen-cli", "--version", want,
            CARGO_TARGET_DIR=str(ROOT / "build/web/tools"))
        shutil.rmtree(ROOT / "build/web/tools", ignore_errors=True)
    return exe


def cargo(verb, *args, cwd=ROOT, **env):
    # In the folder whose rust-toolchain.toml it builds with; a target
    # already there is left alone.
    run("rustup", "-q", "target", "add", TARGET, cwd=cwd)
    run("nice", "-n", "10", "cargo", verb, "-j", JOBS, "--target", TARGET, "--target-dir", ROOT / "build/web/target", *args, cwd=cwd, **env)


def no_paths():
    """This computer's folders, which say whose it is, kept out of the wasm."""
    home = os.environ.get("CARGO_HOME") or Path.home() / ".cargo"
    names = {ROOT: "sigcord", Path(home): "cargo", Path(os.environ.get("RUSTUP_HOME") or Path.home() / ".rustup"): "rustup", Path.home(): "home"}
    # The last that fits wins, so the shortest goes first.
    return "\x1f".join(f"--remap-path-prefix={p}=/{n}" for p, n in sorted(names.items(), key=lambda kv: len(str(kv[0]))))


def check_private(out):
    """Nothing that's put on the web says whose computer made it."""
    marks = {str(Path.home()).encode(), Path.home().name.encode()}
    for p in out.rglob("*"):
        if p.is_file() and any(m in p.read_bytes() for m in marks):
            sys.exit(f"web: {p.name} has this computer's home folder or account name in it: not finished")


def pack(into, files):
    """What the app has beside its binary, in one file (src/web.rs reads it)."""
    with open(into, "wb") as f:
        for name, path in sorted(files.items()):
            for part in (name.encode(), path.read_bytes()):
                f.write(struct.pack("<I", len(part)))
                f.write(part)


def page(out):
    """The landing page round the demo (apps/desktop/web), filled in."""
    web, brand = DESK / "web", ROOT / "assets/brand"
    for name in ("page.css", "page.js", "LICENSE-ibm-plex.txt"):
        shutil.copy(web / name, out / name)
    for name, mark in (("mark.svg", "mark"), ("mark-dark.svg", "mark-dark-bg"), ("favicon.svg", "favicon")):
        shutil.copy(brand / f"sigcord-{mark}.svg", out / name)
    big = ("sigcord.js", "sigcord_bg.wasm", "sigcord.files")
    download = sum(len(squeeze((out / n).read_bytes())) for n in big)
    sizes = {n: (out / n).stat().st_size for n in big[1:]}
    if DESKTOP_LINK:
        desktop = f'<a href="{html.escape(DESKTOP_LINK)}">Get the desktop app</a> for macOS, Linux or Windows. It\'s early, so keep the official Signal app for anything that matters.'
    else:
        desktop = "The desktop app is in private testing, so there's no download here yet."
    source = f' <a href="{html.escape(SOURCE_LINK)}">Get its source code</a>.' if SOURCE_LINK else ""
    said = (web / "index.html").read_text()
    for name, value in (("SIZE", str(round(download / 1e6))), ("SIZES", html.escape(json.dumps(sizes))), ("DESKTOP", desktop), ("SOURCE", source)):
        said = said.replace("{{" + name + "}}", value)
    (out / "index.html").write_text(said)
    # The privacy policy, at privacy/: Google Play's listing points there.
    (out / "privacy").mkdir(exist_ok=True)
    run(sys.executable, "-I", ROOT / "scripts/privacy_page.py", out / "privacy/index.html")


def squeeze(raw):
    return gzip.compress(raw, 9, mtime=0)


def build(quick):
    nix = tools()
    exe = bindgen(DESK / "Cargo.lock")
    cargo("build", "-p", "guild-desktop", "--bin", "guild-desktop", "--profile", "web", cwd=DESK, CARGO_ENCODED_RUSTFLAGS=no_paths())
    made = ROOT / f"build/web/target/{TARGET}/web/guild-desktop.wasm"
    new = OUT.with_name("web.new")
    shutil.rmtree(new, ignore_errors=True)
    new.mkdir(parents=True)
    run(exe, "--target", "web", "--no-typescript", "--out-dir", new, "--out-name", "sigcord", made)
    wasm = new / "sigcord_bg.wasm"
    if not quick:
        run("nice", "-n", "10", nix / "bin/wasm-opt", "-Os", "--all-features", wasm, "-o", wasm, BINARYEN_CORES=JOBS)

    meta = json.loads(said("cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", TARGET, cwd=DESK))
    kit = next(Path(p["manifest_path"]).parent for p in meta["packages"] if p["name"] == "gpui-kit-assets")
    files = {f"icons/{p.name}": p for p in (kit / "assets/icons").glob("*.svg")}
    files |= {f"twemoji/72x72/{p.name}": p for p in (ROOT / "assets/twemoji/72x72").glob("*.png")}
    files |= {f"fonts/{n}.ttf": nix / f"share/fonts/truetype/{n}.ttf" for n in FONTS}
    pack(new / "sigcord.files", files)
    # Their licences go with them.
    shutil.copy(ROOT / "LICENSE", new / "LICENSE.txt")
    shutil.copy(ROOT / "assets/twemoji/LICENSE-GRAPHICS", new / "LICENSE-twemoji.txt")
    shutil.copy(kit / "LICENSE-LUCIDE", new / "LICENSE-lucide.txt")
    page(new)
    check_private(new)
    shutil.rmtree(OUT, ignore_errors=True)
    new.rename(OUT)
    whole = packed = 0
    for p in sorted(p for p in OUT.rglob("*") if p.is_file()):
        raw = p.read_bytes()
        gz = squeeze(raw)
        # Beside each, for a server that sends it as it is (gzip_static).
        p.with_name(p.name + ".gz").write_bytes(gz)
        whole, packed = whole + len(raw), packed + len(gz)
        print(f"  {str(p.relative_to(OUT)):26} {len(raw) / 1e6:7.2f} MB {len(gz) / 1e6:7.2f} MB gzip")
    print(f"✓ {OUT.relative_to(ROOT)}: {whole / 1e6:.1f} MB, {packed / 1e6:.1f} MB to download with gzip")


class Page(http.server.SimpleHTTPRequestHandler):
    extensions_map = {**http.server.SimpleHTTPRequestHandler.extensions_map, ".wasm": "application/wasm", ".js": "text/javascript"}

    def end_headers(self):
        self.send_header("Cache-Control", "no-cache")
        super().end_headers()

    def log_message(self, *_):
        pass


def serve(port):
    if not (OUT / "index.html").exists():
        sys.exit("nothing to serve yet: ./dev web build")
    with http.server.ThreadingHTTPServer(("127.0.0.1", port), functools.partial(Page, directory=str(OUT))) as s:
        print(f"sigcord's demo: http://127.0.0.1:{s.server_port}/ (this computer only; Ctrl+C stops it)", flush=True)
        try:
            s.serve_forever()
        except KeyboardInterrupt:
            pass


def test(args):
    nix = tools()
    runner = bindgen(ROOT / "Cargo.lock").with_name("wasm-bindgen-test-runner")
    cargo("test", "-p", "web-tests", *args, PATH=f"{nix}/bin:{os.environ['PATH']}", CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER=str(runner))


def main(args):
    match args:
        case ["build", *rest] if set(rest) <= {"--quick"}:
            build("--quick" in rest)
        case ["page"]:
            page(OUT)
            for p in OUT.rglob("*.gz"):
                p.write_bytes(squeeze(p.with_suffix("").read_bytes()))
        case ["serve"]:
            serve(8137)
        case ["serve", port] if port.isdigit():
            serve(int(port))
        case ["test", *rest]:
            test(rest)
        case _:
            sys.exit(__doc__.strip())


if __name__ == "__main__":
    main(sys.argv[1:])
