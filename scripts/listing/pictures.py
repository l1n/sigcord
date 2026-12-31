"""The stores' pictures put together: a caption in the wordmark's typeface
(Bricolage Grotesque, assets/listing/), the app's screen as large as it
goes, and somebody from the garden looking over the top of the phone.

Sizes are in the board's own pixels. The screen inside is drawn at exactly
the pixels it gets here (`Board.screen`), so nothing is scaled and small
text stays sharp."""
import base64
import json
from pathlib import Path

import scenes
from people import CORAL, CREAM, INK, PEOPLE, YELLOW
from words import BANNER, LOOKS, PICTURES

ROOT = Path(__file__).resolve().parents[2]
FONT = "sigcord caption"

# The logo's nested speech bubbles, one ring at a time (assets/brand/sigcord-mark.svg).
RINGS = ["M62 34H178A38 38 0 0 1 216 72V142A38 38 0 0 1 178 180H104L58 216V180A38 38 0 0 1 24 142V72A38 38 0 0 1 62 34Z",
         "M77.08 54.28H162.92A28.12 28.12 0 0 1 191.04 82.4V134.2A28.12 28.12 0 0 1 162.92 162.32H108.16L74.12 188.96V162.32A28.12 28.12 0 0 1 48.96 134.2V82.4A28.12 28.12 0 0 1 77.08 54.28Z",
         "M89.26 70.66H150.74A20.14 20.14 0 0 1 170.88 90.8V127.9A20.14 20.14 0 0 1 150.74 148.04H111.52L87.14 167.12V148.04A20.14 20.14 0 0 1 69.12 127.9V90.8A20.14 20.14 0 0 1 89.26 70.66Z",
         "M100.28 85.48H139.72A12.92 12.92 0 0 1 152.64 98.4V122.2A12.92 12.92 0 0 1 139.72 135.12H114.56L98.92 147.36V135.12A12.92 12.92 0 0 1 87.36 122.2V98.4A12.92 12.92 0 0 1 100.28 85.48Z"]


def rings(ink, opacity):
    """Tone on tone: every second bubble filled, as in the mark."""
    return "".join(f'<path d="{RINGS[i]}{RINGS[i + 1]}" fill="{ink}" fill-rule="evenodd" opacity="{opacity}"/>' for i in (0, 2))


def light(color):
    r, g, b = (int(color[i:i + 2], 16) for i in (1, 3, 5))
    return r * 0.299 + g * 0.587 + b * 0.114 > 140


class Board:
    """One store's size. `side`: the board left and right of the phone."""

    def __init__(self, width, height, dp, top, caption, side, ios=False):
        self.w, self.h, self.top, self.caption, self.side, self.ios = width, height, top, caption, side, ios
        self.edge = round(width * 0.013)  # The phone's rim.
        self.sw = width - 2 * (side + self.edge)
        # Down to the bottom of the board: the phone's chin is below it.
        self.sh = height - top - self.edge
        self.dpr = self.sw / dp
        self.bar = round((50 if ios else 38) * self.dpr)

    @property
    def screen(self):
        return {"width": self.sw, "height": self.sh, "dpr": self.dpr, "top": self.bar / self.dpr, "bottom": 14, "ios": self.ios}

    def status(self, ink):
        """The phone's own top line, over the app's."""
        y, u = self.bar * (0.60 if self.ios else 0.58), self.dpr
        right = self.sw - 22 * u
        bars = "".join(f'<rect x="{right - (62 - i * 4.6) * u}" y="{y - (3.5 + i * 2.2) * u}" width="{3 * u}" height="{(3.5 + i * 2.2) * u}" rx="{u * .8}"/>' for i in range(4))
        wifi = f'<g transform="translate({right - 33 * u} {y + 0.5 * u}) scale({u})" fill="none" stroke="{ink}" stroke-width="2.1" stroke-linecap="round"><path d="M-6.500,-6.200A9.200,9.200 0 0 1 6.500,-6.200M-3.600,-3.400A5,5 0 0 1 3.600,-3.400"/><circle r=".8" cy="-1" fill="{ink}" stroke-width="1"/></g>'
        cell = f'<rect x="{right - 20 * u}" y="{y - 10.500 * u}" width="{19 * u}" height="{10.500 * u}" rx="{3 * u}" fill="none" stroke="{ink}" stroke-width="{1.2 * u}"/><rect x="{right - 18 * u}" y="{y - 8.500 * u}" width="{12.500 * u}" height="{6.500 * u}" rx="{1.4 * u}"/><rect x="{right + 0.2 * u}" y="{y - 7.200 * u}" width="{1.8 * u}" height="{4 * u}" rx="{0.9 * u}"/>'
        return f'<g fill="{ink}"><text x="{24 * u}" y="{y}" font-family="Roboto" font-weight="500" font-size="{14.5 * u}">{self.clock}</text>{bars}{wifi}{cell}</g>'

    clock = "5:42"

    def shown(self, name, raw):
        """The screen as `raw` has it; for the looks a band of each, parted
        between two messages so that no word is cut."""
        def image(shot):
            return f'<image width="{self.sw}" height="{self.sh}" xlink:href="data:image/png;base64,{base64.b64encode((raw / f"{shot}.png").read_bytes()).decode()}"/>'
        if name != "7-looks":
            return image(name) + self.status("#fff")
        # Leaning no more than the gap between two cards is high.
        out, lean = "", 3 * self.dpr
        parted = json.loads((raw / "7-looks.json").read_text())
        cuts = [-lean, *(parted[look][said["iphone" if self.ios else "play"]] for look, said in LOOKS[:-1]), self.sh + lean]
        for i, (look, _) in enumerate(LOOKS):
            a, b = cuts[i], cuts[i + 1]
            out += (f'<clipPath id="look{i}"><path d="M0,{a + lean}L{self.sw},{a - lean}V{b - lean}L0,{b + lean}Z"/></clipPath>'
                    f'<g clip-path="url(#look{i})">{image(f"{name}-{look}")}</g>')
        return out + self.status(INK if "light" in LOOKS[0][0] else "#fff")

    def picture(self, name, raw):
        lines, board, ink, friend = PICTURES[name]
        fs = self.caption
        x, y = self.side + self.edge, self.top
        text = "".join(f'<tspan x="{x}" dy="{0 if i == 0 else fs * 0.98:.1f}">{t.replace("&", "&amp;")}</tspan>' for i, t in enumerate(lines))
        base = y - self.edge - fs * 0.62 - fs * 0.98 * (len(lines) - 1)
        radius = self.sw * 0.075
        clip = f'M0,{self.sh}V{radius}Q0,0 {radius},0H{self.sw - radius}Q{self.sw},0 {self.sw},{radius}V{self.sh}Z'
        big = self.w / 200
        dark = "#000" if light(board) else "#fff"
        # How far right they stand, and how much of them shows past the
        # phone's round corner: Marge's hat is wide, Kevin leans.
        right, low = {"Marge": (34, 0.12), "Kevin": (2, 0.7)}.get(friend, (10, 0.35))
        return (f'<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 {self.w} {self.h}" width="{self.w}" height="{self.h}">'
                f'<rect width="{self.w}" height="{self.h}" fill="{board}"/>'
                f'<g transform="translate({self.w * 0.5} {self.h * 0.30}) scale({big * 1.35}) translate(-120 -118)">{rings(dark, 0.06)}</g>'
                # Behind the phone, down to where its round corner has them.
                f'<clipPath id="behind"><path d="M0,0H{self.w}V{y - self.edge}H{self.w - self.side}V{y + radius * low}H0Z"/></clipPath><g clip-path="url(#behind)"><g transform="translate({self.w - self.side + right * self.w / 1080} {y})">{self.friend(friend)}</g></g>'
                f'<text y="{base:.1f}" font-family="{FONT}" font-size="{fs}" letter-spacing="{-fs * 0.022:.2f}" fill="{ink}">{text}</text>'
                f'<g transform="translate({x} {y})"><path d="{clip}" fill="#0B0C0F" stroke="#0B0C0F" stroke-width="{self.edge * 2}" stroke-linejoin="round"/>'
                f'<clipPath id="screen"><path d="{clip}"/></clipPath><g clip-path="url(#screen)">{self.shown(name, raw)}</g></g></svg>')

    def friend(self, who):
        """Standing behind the phone's top right corner; drawn from there."""
        k = self.caption / 112
        if who == "Kevin":
            return f'<g transform="scale({k}) translate(-112 0) rotate(76) scale(.74) translate(-400 -318)">{scenes.marrow()}</g>'
        return f'<g transform="scale({k}) translate(-118 58) scale(.98) translate(-200 -330)">{PEOPLE[who][0]()}</g>'


BOARDS = {
    "play": Board(1080, 1920, 384, top=400, caption=118, side=58),
    "iphone": Board(1320, 2868, 430, top=620, caption=144, side=76, ios=True),
}


ON_BANNER = ("1-place", "3-voice")


def banner(raw, logo):
    """Play's 1024×500: what it is on the left, a look at it on the right,
    nothing in the middle, where Play may lay a button."""
    w, h, x = 1024, 500, 54
    fs = 70
    words = "".join(f'<tspan x="{x}" dy="{0 if i == 0 else fs}">{t}</tspan>' for i, t in enumerate(BANNER))

    def phone(px, py, wide, shot, turn):
        tall, r, rim = wide * 1.56, wide * 0.09, 9
        name = f"p{px}"
        return (f'<g transform="translate({px} {py}) rotate({turn})"><rect x="{-rim}" y="{-rim}" width="{wide + 2 * rim}" height="{tall + 2 * rim}" rx="{r + rim}" fill="#0B0C0F"/>'
                f'<clipPath id="{name}"><rect width="{wide}" height="{tall}" rx="{r}"/></clipPath><g clip-path="url(#{name})"><image width="{wide}" height="{tall}" xlink:href="data:image/png;base64,{base64.b64encode((raw / f"{shot}.png").read_bytes()).decode()}"/></g></g>')

    def look(who, px, py, k, turn=0):
        return f'<g transform="translate({px} {py}) rotate({turn}) scale({k}) translate(-200 -330)">{PEOPLE[who][0]()}</g>'

    return (f'<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 {w} {h}" width="{w}" height="{h}"><rect width="{w}" height="{h}" fill="{CORAL}"/>'
            f'<g transform="translate(790 262) scale(4.3) translate(-120 -118)">{rings("#000", 0.07)}</g>'
            f'<g transform="translate({x} 84) scale(.40) translate(-16 -26)">{logo}</g>'
            f'<text y="272" font-family="{FONT}" font-size="{fs}" letter-spacing="-1.6" fill="{INK}">{words}</text>'
            f'{look("Priya", 668, 214, .54, -7)}{look("Marge", 902, 158, .50, 6)}{phone(612, 188, 238, ON_BANNER[0], -5)}{phone(784, 142, 246, ON_BANNER[1], 4)}</svg>')
