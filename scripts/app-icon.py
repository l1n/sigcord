"""sigcord's app icons, from the logo kit in assets/brand.

Writes SVGs to OUT; render them with resvg (`nix build nixpkgs#resvg`):

    python3 -I scripts/app-icon.py assets/brand OUT

then, from OUT:
  - ios.svg at 1024 px, flattened (no alpha), to every size in
    mobile/app/ios/Runner/Assets.xcassets/AppIcon.appiconset (the Mac
    app's icon is made from the 1024 one by apps/desktop/bundle.sh);
  - legacy.svg at 48 dp to Android's mipmap-*dpi/ic_launcher (Android 7);
  - foreground.svg and monochrome.svg at 108 dp to mipmap-*dpi
    (ic_launcher_foreground, ic_launcher_monochrome: Android 8+ adaptive
    and Android 13 themed icons; the background is a colour);
  - stat.svg at 24 dp to drawable-*dpi/ic_stat_sigcord.png (notifications);
  - glyph.svg at 168 px to mobile/app/assets/brand/glyph.png (the link
    screen's tile);
  - ios.svg at 192 px to mobile/app/assets/brand/home.png (Home's button on
    the rail, 48 points at 4x: both apps draw this file and round it);
  - mac.svg at 1024 px to apps/desktop/AppIcon-1024.png (bundle.sh makes
    the .icns; macOS doesn't round icons, so this one comes rounded, on
    Apple's grid: an 824 px square with 185 px corners).
"""
import re, sys, pathlib

kit, out = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])
CORAL, INK, YELLOW = "#E8503A", "#17181C", "#FFC53D"

def paths(name):
    """The kit file's <path> elements."""
    return re.findall(r"<path[^>]*/>", (kit / name).read_text())

rings, centre = paths("sigcord-mark.svg")        # nested rings (ink), centre bubble
simple = paths("sigcord-favicon.svg")            # two-bubble version for tiny sizes
def fill(p, colour):
    return re.sub(r'fill="#[0-9A-Fa-f]+"', f'fill="{colour}"', p)

# The mark spans x 24..216, y 34..216 in the kit's 240 grid; centre (120, 125).
def placed(body, cx, cy, width):
    s = width / 192
    return f'<g transform="translate({cx} {cy}) scale({s:.5f}) translate(-120 -125)">{body}</g>'

glyph = fill(rings, INK) + fill(centre, YELLOW)
files = {
    "ios.svg": (kit / "sigcord-icon.svg").read_text(),
    "legacy.svg": (kit / "sigcord-favicon.svg").read_text(),
    # Adaptive: the visible circle is 72 of 108 units, the safe zone 66.
    "foreground.svg": f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 108 108">{placed(glyph, 54, 54, 60)}</svg>',
    "monochrome.svg": f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 108 108">{placed(fill(rings, "#FFF") + fill(centre, "#FFF"), 54, 54, 60)}</svg>',
    # Status bar: white on transparent, the simpler two bubbles.
    "stat.svg": f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">{placed("".join(fill(p, "#FFF") for p in simple), 12, 12.5, 22)}</svg>',
    "glyph.svg": f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 240 240">{placed(glyph, 120, 120, 200)}</svg>',
    "mac.svg": f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024"><rect x="100" y="100" width="824" height="824" rx="185" fill="{CORAL}"/>{placed(glyph, 512, 512, 824 * 0.82 * 192 / 240)}</svg>',
}
out.mkdir(parents=True, exist_ok=True)
for name, svg in files.items():
    (out / name).write_text(svg)
print("wrote", len(files))
