"""Drawn "photos" for the garden's chat, and the rooms people call from.
SVG, made here: no photographs, so there's nobody's picture and no licence
to keep."""
import math
import random

from people import BLUSH, CORAL, CREAM, INK, LEAF, MOSS, PEOPLE, PLUM, POND, SKY, YELLOW, petals


def svg(w, h, inner):
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}">{inner}</svg>'


def leaf(x, y, size, turn, color=LEAF, rib="#7DB980"):
    return (f'<g transform="translate({x} {y}) rotate({turn}) scale({size})"><path d="M0,0C-34,-20 -34,-74 0,-100C34,-74 34,-20 0,0Z" fill="{color}"/>'
            f'<path d="M0,-4V-84M0,-30L14,-44M0,-30L-14,-44M0,-54L10,-66M0,-54L-10,-66" stroke="{rib}" stroke-width="5" stroke-linecap="round" fill="none"/></g>')


def flower(x, y, size, petal, heart=YELLOW, n=6):
    return f'<g transform="translate({x} {y}) scale({size})">' + petals(n, 9, 17, petal) + f'<circle r="11" fill="{heart}"/></g>'


def grass(y, w, color, seed=1, tall=26):
    r = random.Random(seed)
    d = f"M0,{y + 60}"
    x = 0
    while x < w:
        s = r.randint(9, 17)
        d += f"L{x},{y + 8}L{x + s / 2},{y - r.randint(tall // 2, tall)}L{x + s},{y + 8}"
        x += s
    return f'<path d="{d}L{w},{y + 60}Z" fill="{color}"/>'


def cloud(x, y, s, color="#fff", o=0.85):
    return f'<g transform="translate({x} {y}) scale({s})" fill="{color}" opacity="{o}"><circle cx="0" cy="0" r="34"/><circle cx="42" cy="-16" r="44"/><circle cx="92" cy="-2" r="36"/><rect x="-34" y="-4" width="162" height="38" rx="19"/></g>'


MARROW = (f'<g transform="translate(500 318) rotate(-9)">'
          f'<path d="M-392,10C-400,-78 -300,-116 -130,-122C60,-132 270,-120 350,-66C402,-28 402,52 344,84C250,132 40,130 -130,122C-300,114 -384,90 -392,10Z" fill="{MOSS}"/>'
          f'<path d="M-392,10C-400,-78 -300,-116 -130,-122C60,-132 270,-120 350,-66C372,-50 384,-28 387,-6C300,-66 60,-82 -130,-74C-290,-68 -376,-40 -392,10Z" fill="#558A5B"/>'
          '<g stroke="#86B96F" stroke-width="10" stroke-linecap="round" fill="none" opacity=".8"><path d="M-340,-10Q-100,-46 330,-14"/><path d="M-346,40Q-60,16 344,36"/><path d="M-300,84Q-40,70 300,82" opacity=".7"/></g>'
          + "".join(f'<circle cx="{x}" cy="{y}" r="{r}" fill="#A9D08E" opacity=".8"/>' for x, y, r in ((-250, -50, 6), (-120, -14, 7), (20, -58, 6), (130, 8, 7), (250, -40, 6), (-60, 52, 6), (200, 60, 7), (-210, 16, 5), (80, 92, 5)))
          + '<path d="M372,-30C402,-52 424,-46 446,-62L462,-30C440,-14 420,-2 392,20Z" fill="#8A9A4B"/>'
          # His face.
          f'<g><circle cx="-238" cy="0" r="25" fill="#fff"/><circle cx="-160" cy="-6" r="25" fill="#fff"/><circle cx="-232" cy="4" r="13" fill="{INK}"/><circle cx="-154" cy="-2" r="13" fill="{INK}"/><path d="M-226,52Q-192,78 -156,46" stroke="{INK}" stroke-width="10" stroke-linecap="round" fill="none"/></g></g>')


def marrow():
    """Kevin."""
    return MARROW


def kevin(w=960, h=720, sky=150, foot=24):
    """The zucchini that got out of hand, in a wheelbarrow, with a rosette.
    `sky` and `foot`: cut off the top and the bottom, so the chat has room
    for what they say of it."""
    fence = "".join(f'<path d="M{x},440V250L{x + 32},214L{x + 64},250V440Z" fill="{c}"/>' for x, c in ((i * 84 - 20, "#F6E3C5" if i % 2 else "#FBEBD2") for i in range(13)))
    fence += f'<rect y="290" width="{w}" height="26" fill="#E6CDA4"/><rect y="384" width="{w}" height="26" fill="#E6CDA4"/>'
    rosette = (f'<g transform="translate(610 330)"><path d="M-24,30L-44,140L-10,118L4,146L14,30ZM10,30L34,138L44,108L74,122L40,24Z" fill="#B93A28"/>'
               + "".join(f'<circle cx="{58 * math.cos(a):.1f}" cy="{58 * math.sin(a):.1f}" r="17" fill="{CORAL}"/>' for a in (i * math.tau / 14 for i in range(14)))
               + f'<circle r="58" fill="{CORAL}"/><circle r="42" fill="{YELLOW}"/><path d="M-10,-14L4,-24V24M-12,24H18" stroke="{INK}" stroke-width="10" stroke-linecap="round" stroke-linejoin="round" fill="none"/></g>')
    barrow = (f'<path d="M150,420H800L716,590H290Z" fill="{CORAL}"/><path d="M150,420H800L788,446H162Z" fill="#C93E2B"/>'
              f'<path d="M716,560L930,470M716,592L880,640" stroke="#7A5638" stroke-width="22" stroke-linecap="round"/><path d="M640,590L690,684" stroke="#3B3F46" stroke-width="16" stroke-linecap="round"/><path d="M330,590L226,640" stroke="#3B3F46" stroke-width="16" stroke-linecap="round"/>'
              f'<circle cx="222" cy="628" r="62" fill="{INK}"/><circle cx="222" cy="628" r="36" fill="#D9DDE2"/><circle cx="222" cy="628" r="10" fill="{INK}"/>')
    return svg(w, h - sky - foot, f'<g transform="translate(0 {-sky})"><rect width="{w}" height="{h}" fill="#9CD3E6"/><circle cx="852" cy="212" r="50" fill="{YELLOW}"/>{cloud(130, 232, 0.9)}'
               f'{fence}<rect y="430" width="{w}" height="300" fill="#7DB980"/>{grass(470, w, "#6CAB70", 3)}'
               + "".join(flower(x, y, s, c) for x, y, s, c in ((60, 500, 1, "#fff"), (890, 560, 1.1, "#fff"), (840, 690, 0.9, BLUSH), (420, 680, 0.8, "#fff"), (60, 660, 0.9, BLUSH)))
               + MARROW + rosette + barrow + grass(700, w, LEAF, 5, 34) + "</g>")


def scarecrow(w=960, h=720):
    """Meant to keep the birds away."""
    face = (f'<circle cx="480" cy="230" r="92" fill="#F0D6A4"/><path d="M396,196L432,184M400,262L424,250M540,150L552,172" stroke="#D4B377" stroke-width="7" stroke-linecap="round"/>'
            f'<circle cx="448" cy="222" r="15" fill="{INK}"/><path d="M500,208L528,236M528,208L500,236" stroke="{INK}" stroke-width="9" stroke-linecap="round"/>'
            f'<path d="M430,270Q480,306 532,264" stroke="{INK}" stroke-width="8" fill="none" stroke-linecap="round"/><path d="M452,270V290M480,278V300M508,270V290" stroke="{INK}" stroke-width="6" stroke-linecap="round"/><path d="M470,236L516,250L472,256Z" fill="#E08A2E"/>')
    hat = f'<path d="M352,166Q480,120 612,170L604,190Q480,150 358,188Z" fill="#6B4A2E"/><path d="M400,158L428,52Q490,28 540,64L566,160Q480,128 400,158Z" fill="#7F5A3A"/><path d="M403,146L408,124Q480,98 556,126L564,152Q480,122 403,146Z" fill="{YELLOW}"/>'
    straw = lambda x, y, turn: f'<g transform="translate({x} {y}) rotate({turn})" stroke="{YELLOW}" stroke-width="9" stroke-linecap="round">' + "".join(f'<path d="M0,0L{54 * math.cos(math.radians(a)):.0f},{54 * math.sin(math.radians(a)):.0f}"/>' for a in (-36, -18, 0, 18, 36)) + "</g>"
    body = (f'<path d="M480,300V720" stroke="#7F5A3A" stroke-width="26"/>{straw(150, 372, 180)}{straw(812, 372, 0)}{straw(430, 596, 100)}{straw(530, 596, 80)}'
            f'<path d="M150,336H812V410H600L612,600H350L362,410H150Z" fill="{CORAL}"/>'
            + "".join(f'<path d="M{x},336V{410 if x < 362 or x > 600 else 600}" stroke="#B93A28" stroke-width="9"/>' for x in range(190, 800, 58)) + "".join(f'<path d="M{150 if y < 410 else 356},{y}H{812 if y < 410 else 606}" stroke="{YELLOW}" stroke-width="6" opacity=".75"/>' for y in (360, 388, 446, 504, 560))
            + f'<rect x="520" y="470" width="70" height="66" fill="{POND}"/><path d="M528,478H582M528,528H582" stroke="#fff" stroke-width="4" stroke-dasharray="9 7"/><path d="M420,316Q480,352 544,312L520,344H446Z" fill="{YELLOW}"/>')

    def crow(x, y, flip=1, s=1.0, extra=""):
        return (f'<g transform="translate({x} {y}) scale({s * flip} {s})"><path d="M-14,38V62M10,38V62" stroke="#E08A2E" stroke-width="7" stroke-linecap="round"/>'
                f'<path d="M-96,26L-40,-6C-30,-50 0,-64 24,-62C52,-62 66,-42 64,-20C62,22 30,46 -8,46C-34,46 -50,34 -60,24Z" fill="#23252E"/><path d="M-48,8Q-14,34 22,8Q-6,-24 -48,8Z" fill="#3B3F4E"/>'
                f'<path d="M60,-40L98,-26L60,-18Z" fill="#E08A2E"/><circle cx="38" cy="-34" r="11" fill="#fff"/><circle cx="41" cy="-33" r="6" fill="{INK}"/>{extra}</g>')
    party = f'<path d="M8,-58L26,-112L46,-58Z" fill="{YELLOW}"/><circle cx="26" cy="-114" r="8" fill="{CORAL}"/>'
    rows = "".join(leaf(x, 712, 0.72, t, LEAF if i % 2 else MOSS) for i, (x, t) in enumerate((x + d, d * 1.1) for x in range(40, 960, 126) for d in (-26, 0, 26)))
    return svg(w, h, f'<rect width="{w}" height="{h}" fill="#FFD98A"/><circle cx="170" cy="150" r="78" fill="#FFF1DC"/><path d="M0,470Q240,400 480,462T960,440V720H0Z" fill="#8CC28C"/><path d="M0,560Q300,510 560,560T960,540V720H0Z" fill="#6CAB70"/>'
               f'<g transform="translate(480 720) scale(.88) translate(-480 -720)">{body}{face}{hat}{crow(236, 276, 1, 1.05)}{crow(716, 274, -1, 1.1, party)}{crow(486, 6, 1, 0.8)}</g>{rows}')


def harvest(w=960, h=720):
    """Saturday's crate."""
    tomato = lambda x, y, r: f'<circle cx="{x}" cy="{y}" r="{r}" fill="{CORAL}"/><path d="M{x - r * .6},{y - r * .35}Q{x - r * .3},{y - r * .75} {x},{y - r * .7}" stroke="#fff" stroke-width="8" fill="none" stroke-linecap="round" opacity=".5"/>' + "".join(f'<ellipse cx="{x}" cy="{y - r}" rx="7" ry="22" fill="{MOSS}" transform="rotate({a} {x} {y - r * .82})"/>' for a in (-80, -40, 0, 40, 80))
    carrot = lambda x, y, t: f'<g transform="translate({x} {y}) rotate({t})">{leaf(0, -150, .8, -18)}{leaf(0, -150, .8, 18)}{leaf(0, -150, .95, 0, MOSS)}<path d="M-34,-150C-30,-176 30,-176 34,-150L8,60Q0,80 -8,60Z" fill="#F08A32"/><path d="M-24,-112H0M4,-70H20M-14,-30H4" stroke="#D06E1C" stroke-width="7" stroke-linecap="round"/></g>'
    aub = lambda x, y, t: f'<g transform="translate({x} {y}) rotate({t})"><path d="M-30,-120C-70,-20 -76,70 0,80C76,70 70,-20 30,-120Z" fill="{PLUM}"/><path d="M-34,-20Q-46,30 -22,52" stroke="#A98BCB" stroke-width="10" stroke-linecap="round" fill="none"/><path d="M-40,-116Q0,-150 40,-116L26,-84L8,-106L-8,-80L-22,-104Z" fill="{LEAF}"/><path d="M0,-130V-160" stroke="{LEAF}" stroke-width="14" stroke-linecap="round"/></g>'
    crate = "".join(f'<rect x="120" y="{y}" width="720" height="70" rx="8" fill="{c}"/><path d="M150,{y + 24}H420M480,{y + 44}H800" stroke="#B98E5A" stroke-width="5" stroke-linecap="round"/>' for y, c in ((430, "#DDB27C"), (512, "#D3A56C"), (594, "#C9985D"))) + '<rect x="140" y="416" width="52" height="262" rx="8" fill="#B98247"/><rect x="768" y="416" width="52" height="262" rx="8" fill="#B98247"/>'
    veg = (carrot(250, 440, -14) + carrot(340, 420, 4) + leaf(470, 440, 2.4, -16, MOSS) + leaf(520, 440, 2.6, 8) + leaf(570, 440, 2.3, 28, MOSS) + aub(690, 390, 14) + aub(790, 420, 32)
           + tomato(440, 400, 62) + tomato(560, 408, 58) + tomato(300, 420, 46) + tomato(660, 424, 44))
    gingham = "".join(f'<rect x="{x}" y="0" width="60" height="{h}" fill="{CORAL}" opacity=".16"/>' for x in range(0, w, 120)) + "".join(f'<rect x="0" y="{y}" width="{w}" height="60" fill="{CORAL}" opacity=".16"/>' for y in range(0, h, 120))
    return svg(w, h, f'<rect width="{w}" height="{h}" fill="{CREAM}"/>{gingham}<ellipse cx="480" cy="672" rx="400" ry="34" fill="#C9A77A" opacity=".5"/>{veg}{crate}<g transform="translate(480 560) rotate(-3)"><rect x="-150" y="-44" width="300" height="92" rx="12" fill="{CREAM}"/><path d="M-110,-6H110M-80,22H80" stroke="{INK}" stroke-width="9" stroke-linecap="round"/></g>')


# ---- Rooms people call from: 3 by 4, the person in front. -----------------

def evening(w=1200, h=2340):
    """The garden as the sun goes, as tall as a phone: the wallpaper."""
    back = "#EFA02F"

    def sunflower(x, y, s, turn=0):
        return (f'<g transform="translate({x} {y}) rotate({turn}) scale({s})"><path d="M0,0Q14,300 0,900" stroke="#2F6B43" stroke-width="20" fill="none"/>{leaf(4, 250, 1.5, 62, LEAF)}{leaf(4, 340, 1.5, -64, MOSS)}'
                f'<g transform="rotate(14)">{petals(13, 19, 66, back)}</g>{petals(13, 18, 64, YELLOW)}<circle r="58" fill="#6B4A2E"/><circle r="34" fill="#4E3420"/></g>')
    posts = "".join(f'<path d="M{x},1700V1420L{x + 36},1378L{x + 72},1420V1700Z" fill="#7A3F55"/>' for x in range(-20, w, 118))
    return svg(w, h, '<defs><linearGradient id="dusk" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#3D2C5E"/><stop offset=".26" stop-color="#B4476B"/><stop offset=".46" stop-color="#F0784F"/><stop offset=".62" stop-color="#FFC36B"/></linearGradient></defs>'
               f'<rect width="{w}" height="{h}" fill="url(#dusk)"/>'
               + "".join(f'<circle cx="{x}" cy="{y}" r="{r}" fill="#FFE9C9" opacity=".8"/>' for x, y, r in ((130, 120, 5), (320, 250, 4), (560, 90, 6), (770, 210, 4), (980, 130, 6), (1100, 300, 4), (220, 420, 4), (680, 360, 5)))
               + f'<circle cx="820" cy="1010" r="250" fill="#FFE08A" opacity=".25"/><circle cx="820" cy="1010" r="170" fill="#FFE08A"/>'
               + cloud(190, 700, 1.9, "#FF9E7A", .75) + cloud(760, 540, 1.5, "#D9607A", .8) + cloud(500, 900, 1.3, "#FFC79A", .8)
               + '<path d="M0,1230Q240,1080 520,1190T1200,1120 V1700 H0 Z" fill="#A4526B"/><path d="M0,1350Q330,1230 640,1330T1200,1270 V1800 H0 Z" fill="#7F4163"/>'
               + posts + '<path d="M0,1470H1200V1510H0ZM0,1590H1200V1630H0Z" fill="#6A3550"/>'
               + grass(1690, w, "#3F7A4C", 11, 70) + f'<rect y="1730" width="{w}" height="{h - 1730}" fill="#3F7A4C"/>'
               + sunflower(150, 1480, 1.15, -4) + sunflower(1040, 1400, 1.3, 5) + sunflower(420, 1720, .9, 3) + sunflower(790, 1790, .85, -5)
               + grass(2130, w, "#2F6B43", 8, 90) + f'<rect y="2170" width="{w}" height="{h - 2170}" fill="#2F6B43"/>'
               + "".join(flower(x, y, s, c) for x, y, s, c in ((250, 2190, 1.7, "#fff"), (600, 2230, 1.9, BLUSH), (930, 2180, 1.6, "#fff"), (1110, 2250, 1.8, BLUSH), (70, 2270, 1.8, BLUSH))))


def _shelf(y, seed):
    r = random.Random(seed)
    out, x = f'<rect x="20" y="{y}" width="560" height="16" rx="6" fill="#8A5F3C"/>', 40
    while x < 540:
        k = r.choice(("pot", "book", "book", "jar"))
        c = r.choice((CORAL, YELLOW, POND, CREAM, PLUM, "#8ECDB4"))
        if k == "pot":
            out += leaf(x + 26, y - 40, 0.5, -22) + leaf(x + 26, y - 40, 0.5, 20) + leaf(x + 26, y - 40, 0.6, 0, MOSS) + f'<path d="M{x},{y - 44}H{x + 54}L{x + 46},{y}H{x + 8}Z" fill="#C9663B"/>'
            x += 72
        elif k == "jar":
            out += f'<rect x="{x}" y="{y - 54}" width="42" height="54" rx="8" fill="{c}" opacity=".85"/><rect x="{x + 4}" y="{y - 64}" width="34" height="13" rx="4" fill="{INK}" opacity=".6"/>'
            x += 58
        else:
            tall = r.randint(62, 90)
            out += f'<rect x="{x}" y="{y - tall}" width="22" height="{tall}" rx="4" fill="{c}"/>'
            x += 26
    return out


def _room(name):
    if name == "Marge":  # The greenhouse.
        panes = "".join(f'<path d="M{x},0V620" stroke="#fff" stroke-width="12"/>' for x in range(0, 640, 150)) + '<path d="M0,210H600M0,420H600" stroke="#fff" stroke-width="10"/>'
        return f'<rect width="600" height="800" fill="#BFE3D0"/>{cloud(60, 120, 1)}{cloud(380, 300, 0.8)}{panes}<rect y="600" width="600" height="200" fill="#B98247"/>' + "".join(leaf(x, 640, s, t, c) for x, s, t, c in ((40, 2.6, -14, LEAF), (110, 2.1, 16, MOSS), (500, 2.3, -14, MOSS), (570, 2.9, 10, LEAF))) + flower(66, 360, 1.7, CORAL) + flower(548, 330, 1.7, "#fff")
    if name == "Teo":  # His kitchen.
        tiles = "".join(f'<path d="M0,{y}H600" stroke="#F0CF87" stroke-width="5"/>' for y in range(60, 620, 76)) + "".join(f'<path d="M{x},0V620" stroke="#F0CF87" stroke-width="5"/>' for x in range(40, 600, 104))
        pans = "".join(f'<g transform="translate({x} 60)"><path d="M0,0V70" stroke="{INK}" stroke-width="12"/><circle cy="118" r="{r}" fill="{c}"/><circle cy="118" r="{r - 12}" fill="#fff" opacity=".14"/></g>' for x, r, c in ((80, 52, "#3B3F46"), (520, 60, CORAL)))
        return f'<rect width="600" height="800" fill="#FFE2A3"/>{tiles}<rect y="30" width="600" height="16" fill="#8A5F3C"/>{pans}<rect y="610" width="600" height="190" fill="#C9985D"/>'
    if name == "Priya":  # On the allotment, at sunset.
        return f'<rect width="600" height="800" fill="#FFB37E"/><circle cx="440" cy="250" r="96" fill="#FFE08A"/>{cloud(60, 180, 1.1, "#FFD9B8")}<path d="M0,470Q160,400 330,450T600,420V800H0Z" fill="#7E9E5B"/><path d="M0,560Q200,510 380,550T600,530V800H0Z" fill="{MOSS}"/>' + "".join(flower(x, y, s, YELLOW, "#7A4A1E", 9) + f'<path d="M{x},{y + 20}V800" stroke="{LEAF}" stroke-width="10"/>' + flower(x, y, s, YELLOW, "#7A4A1E", 9) for x, y, s in ((60, 470, 2.1), (540, 500, 2.3), (130, 560, 1.6)))
    if name == "Femi":
        return f'<rect width="600" height="800" fill="#3E5C76"/>{_shelf(210, 4)}{_shelf(390, 9)}{_shelf(570, 2)}'
    if name == "Juno":  # Fairy lights.
        bulbs = "".join(f'<circle cx="{x}" cy="{70 + 46 * math.sin(x / 90) + (x % 3) * 4:.0f}" r="11" fill="{c}"/><circle cx="{x}" cy="{70 + 46 * math.sin(x / 90) + (x % 3) * 4:.0f}" r="24" fill="{c}" opacity=".25"/>' for x, c in ((20 + i * 62, (YELLOW, CORAL, "#8ECDB4")[i % 3]) for i in range(10)))
        poster = f'<g transform="rotate(-4 120 330)"><rect x="40" y="230" width="150" height="200" fill="{CREAM}"/><circle cx="115" cy="310" r="42" fill="{CORAL}"/><path d="M66,390H164" stroke="{INK}" stroke-width="10"/></g><rect x="440" y="250" width="130" height="170" fill="{YELLOW}"/>' + leaf(505, 400, 1.3, 0, MOSS)
        return f'<rect width="600" height="800" fill="#4B3A78"/>{poster}{bulbs}'
    if name == "Robin":
        return f'<rect width="600" height="800" fill="#7FBFB4"/><rect x="60" y="90" width="230" height="300" rx="10" fill="{CREAM}"/><rect x="78" y="108" width="194" height="264" fill="{SKY}"/><path d="M175,108V372M78,240H272" stroke="{CREAM}" stroke-width="12"/>{cloud(100, 190, 0.6)}' + leaf(500, 560, 3.4, -18, MOSS) + leaf(520, 560, 3.8, 6) + leaf(540, 560, 3.2, 26, MOSS) + '<path d="M430,540H610L590,700H450Z" fill="#C9663B"/>'
    return f'<rect width="600" height="800" fill="{POND}"/>{_shelf(260, 7)}{_shelf(470, 3)}'


def _arm(sleeve, skin, x=0, y=0):
    """A forearm up into view from the right, its hand closed at (462, 556)."""
    return (f'<g transform="translate({x} {y})"><path d="M452,600L520,612L520,820H392Z" fill="{sleeve}"/><path d="M446,592L526,600L522,634L442,626Z" fill="{sleeve}"/>'
            f'<path d="M452,596C440,566 446,536 470,534H498C522,538 528,566 520,602Z" fill="{skin}"/></g>')


HANDS = {
    # Marge shows a seedling, Teo has his tea, Juno waves.
    "Marge": lambda: leaf(482, 500, 0.9, -26) + leaf(482, 500, 0.9, 26) + leaf(482, 500, 1.0, 0, MOSS) + '<path d="M436,498H528L514,588H450Z" fill="#C9663B"/><path d="M430,488H534V514H430Z" fill="#DB7A4C"/>' + _arm("#4C8450", "#F3CBAA", 4, 22),
    "Teo": lambda: f'<path d="M428,486H524V572Q524,592 504,592H448Q428,592 428,572Z" fill="{YELLOW}"/><path d="M524,506Q560,506 560,536T524,566" fill="none" stroke="{YELLOW}" stroke-width="14"/><path d="M456,466q-9,-18 4,-36M494,466q-9,-18 4,-36" stroke="#fff" stroke-width="8" stroke-linecap="round" fill="none" opacity=".85"/>' + _arm("#2A4468", "#C98A5E", -2, 18),
    "Juno": lambda: f'<g transform="translate(494 500) rotate(12)"><path d="M-32,24L-40,330H40L32,24Z" fill="{CREAM}"/><path d="M-34,-10C-40,34 40,38 36,-14L30,-40H-26Z" fill="#F6D2B4"/><g stroke="#F6D2B4" stroke-width="19" stroke-linecap="round"><path d="M-24,-30L-34,-78M-6,-36L-10,-94M12,-36L16,-92M28,-28L40,-72M-30,4L-58,-18"/></g><path d="M-38,18H38V44H-38Z" fill="#E9D8BE"/></g>',
}


def camera(name, look=None):
    """`name` in a video call: 600×800, fit to fill a tile."""
    hand = HANDS[name]() if name in HANDS else ""
    return svg(600, 800, f'{_room(name)}<g transform="translate(290 420) scale(1.42) translate(-200 -186)">{PEOPLE[name][0](**(look or {}))}</g>{hand}')
