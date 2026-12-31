"""The people in the stores' pictures, drawn: nobody real, no photos.

Each is a bust on a 400×400 board, head around (200, 180), as an SVG group
without a background, so the same person is a profile picture, a face in a
video call (scenes.py) and a friend leaning on the phone's edge
(pictures.py). Profile pictures are read at 40 points: few shapes, one
thing each that nobody else has.
"""

INK, CORAL, YELLOW, CREAM = "#17181C", "#E8503A", "#FFC53D", "#FFF1DC"
LEAF, POND, PLUM, SKY, BLUSH, MOSS = "#5E9E62", "#2F7F79", "#6B4A8E", "#A9D8EA", "#FFB3A0", "#3E6B48"

HEAD = "M134,172C134,112 160,90 200,90C240,90 266,112 266,172C266,230 238,262 200,262C162,262 134,230 134,172Z"
BODY = "M58,560V424C58,346 104,312 170,298L200,304L230,298C296,312 342,346 342,424V560Z"


def _dark(hexa, by=0.9):
    """In its own shade: a little redder, not greyer."""
    return "#" + "".join(f"{int(int(hexa[i:i + 2], 16) * by * k):02X}" for i, k in ((1, 1), (3, 0.9), (5, 0.84)))


def petals(n, rx, ry, color):
    return "".join(f'<ellipse rx="{rx}" ry="{ry}" cy="{-ry}" fill="{color}" transform="rotate({a * 360 / n})"/>' for a in range(n))


def _eyes(kind, y=186):
    if kind == "happy":  # Laughing: shut.
        return "".join(f'<path d="M{x - 14},{y + 4}Q{x},{y - 14} {x + 14},{y + 4}" fill="none" stroke="{INK}" stroke-width="7" stroke-linecap="round"/>' for x in (170, 230))
    if kind == "side":
        return "".join(f'<ellipse cx="{x}" cy="{y}" rx="13" ry="14" fill="#fff"/><circle cx="{x + 5}" cy="{y + 1}" r="8" fill="{INK}"/>' for x in (170, 230))
    return "".join(f'<ellipse cx="{x}" cy="{y}" rx="8" ry="10" fill="{INK}"/><circle cx="{x + 3}" cy="{y - 4}" r="2.8" fill="#fff"/>' for x in (170, 230))


def _mouth(kind, skin):
    if kind == "grin":
        return ('<path d="M168,216Q200,226 232,216Q230,250 200,250Q170,250 168,216Z" fill="#6E1F24"/>'
                '<path d="M172,218.500Q200,227 228,218.500L226,227Q200,235 174,227Z" fill="#fff"/>'
                f'<path d="M184,245Q200,232 216,245Q209,250 200,250Q191,250 184,245Z" fill="{CORAL}"/>')
    if kind == "oh":
        return '<ellipse cx="200" cy="232" rx="11" ry="14" fill="#6E1F24"/>'
    if kind == "smirk":
        return f'<path d="M184,228Q206,238 224,220" fill="none" stroke="{_dark(skin, 0.45)}" stroke-width="7" stroke-linecap="round"/>'
    return f'<path d="M174,220Q200,246 226,220" fill="none" stroke="{_dark(skin, 0.45)}" stroke-width="7" stroke-linecap="round"/>'


def _brows(color, y=158, tilt=0):
    return "".join(f'<path d="M{x - 15},{y + (tilt if x < 200 else 0) + 3}Q{x},{y - 9} {x + 15},{y + (0 if x < 200 else tilt) + 3}" fill="none" stroke="{color}" stroke-width="7" stroke-linecap="round"/>' for x in (170, 230))


def person(skin, top, behind="", front="", brow=INK, eyes="dot", mouth="smile", over="", collar="", ears=True, cheeks=0.28, tilt=0, chin=""):
    """`behind` the head (long hair), `chin` over the lower face (a beard),
    `front` over the brow (a fringe, a hat), `over` last (glasses)."""
    dark = _dark(skin)
    ear = f'<circle cx="133" cy="186" r="17" fill="{skin}"/><circle cx="267" cy="186" r="17" fill="{skin}"/><circle cx="133" cy="187" r="8" fill="{dark}"/><circle cx="267" cy="187" r="8" fill="{dark}"/>' if ears else ""
    return (f'{behind}<g transform="translate(0 -26)"><path d="{BODY}V600H58Z" fill="{top}"/>{collar}</g>'
            f'<path d="M172,236H228V276Q226,298 200,298Q174,298 172,276Z" fill="{dark}"/>{ear}'
            f'<path d="{HEAD}" fill="{skin}"/>'
            f'<g fill="{CORAL}" opacity="{cheeks}"><circle cx="152" cy="214" r="15"/><circle cx="248" cy="214" r="15"/></g>{chin}'
            f'{_brows(brow, tilt=tilt)}{_eyes(eyes)}'
            f'<path d="M201,190Q211,206 197,210" fill="none" stroke="{_dark(skin, 0.74)}" stroke-width="6" stroke-linecap="round"/>'
            f'{_mouth(mouth, skin)}{front}{over}')


def _glasses(color, r=27, fill="none"):
    return (f'<g fill="{fill}" fill-opacity=".12" stroke="{color}" stroke-width="7"><circle cx="168" cy="187" r="{r}"/><circle cx="232" cy="187" r="{r}"/></g>'
            f'<path d="M{168 + r},184Q200,176 {232 - r},184M{168 - r},184L132,178M{232 + r},184L268,178" fill="none" stroke="{color}" stroke-width="7" stroke-linecap="round"/>')


def marge(**k):
    grey, light = "#CFCBD6", "#E6E3EA"
    puff = "".join(f'<circle cx="{x}" cy="{y}" r="{r}" fill="{grey}"/>' for x, y, r in ((126, 170, 32), (274, 170, 32), (128, 206, 26), (272, 206, 26), (136, 134, 32), (264, 134, 32)))
    hat = (f'<ellipse cx="200" cy="124" rx="142" ry="27" fill="#E9B949"/><ellipse cx="200" cy="118" rx="142" ry="25" fill="{YELLOW}"/>'
           f'<path d="M126,114C126,50 150,30 200,30C250,30 274,50 274,114Q238,128 200,128Q162,128 126,114Z" fill="{YELLOW}"/>'
           f'<path d="M126,114L127,88Q200,110 273,88L274,114Q238,128 200,128Q162,128 126,114Z" fill="{CORAL}"/>'
           f'<g transform="translate(262 92)">{petals(6, 7, 13, "#fff")}<circle r="8" fill="#E9A21F"/></g>')
    fringe = f'<path d="M136,150C140,132 170,128 200,138C230,128 260,132 264,150C240,140 222,146 200,156C178,146 160,140 136,150Z" fill="{light}"/>'
    collar = f'<path d="M150,306Q200,350 250,306L262,322Q200,378 138,322Z" fill="{CREAM}"/>'
    return person("#F3CBAA", LEAF, puff, fringe + hat, brow="#B7B2C0", over=_glasses(CORAL), collar=collar, **{"mouth": "grin", **k})


def teo(**k):
    hair, skin = "#2B1B17", "#C98A5E"
    curls = "".join(f'<circle cx="{x}" cy="{y}" r="{r}" fill="{hair}"/>' for x, y, r in ((134, 150, 22), (266, 150, 22), (128, 176, 14), (272, 176, 14)))
    beard = f'<path d="M134,184C138,204 150,206 164,206Q200,196 236,206C250,206 262,204 266,184C270,238 238,272 200,272C162,272 130,238 134,184Z" fill="{hair}"/>'
    beanie = (f'<path d="M126,142C120,70 156,42 200,42C244,42 280,70 274,142Z" fill="{CORAL}"/><rect x="118" y="116" width="164" height="38" rx="18" fill="#C93E2B"/>'
              + "".join(f'<path d="M{x},120V150" stroke="{CORAL}" stroke-width="5" stroke-linecap="round"/>' for x in range(138, 270, 18)) + f'<circle cx="200" cy="38" r="17" fill="{YELLOW}"/>')
    return person(skin, "#33507A", curls, beanie, brow=hair, chin=beard, cheeks=0.2, **{"mouth": "grin", **k})


def priya(**k):
    hair, skin = "#1E1620", "#B97848"
    back = f'<path d="M118,190C110,96 150,66 200,66C250,66 290,96 282,190C284,250 300,300 292,350Q262,366 246,340L154,340Q138,366 108,350C100,300 116,250 118,190Z" fill="{hair}"/>'
    fringe = f'<path d="M130,186C126,112 158,82 204,82C250,82 276,116 270,186C262,150 246,128 206,112C186,132 146,140 130,186Z" fill="{hair}"/><g transform="translate(262 128)">{petals(5, 9, 15, YELLOW)}<circle r="9" fill="{CORAL}"/></g>'
    hoops = f'<g fill="none" stroke="{YELLOW}" stroke-width="6"><circle cx="130" cy="220" r="15"/><circle cx="270" cy="220" r="15"/></g>'
    return person(skin, YELLOW, back, fringe, brow=hair, over=hoops, collar=f'<path d="M160,300L200,356L240,300" fill="none" stroke="{CORAL}" stroke-width="12"/>', cheeks=0.22, **k)


def oskar(**k):
    beard, skin = "#C4622D", "#F1C3A0"
    chin = (f'<path d="M132,176C134,206 148,210 166,208Q200,190 234,208C252,210 266,206 268,176C284,262 262,322 200,322C138,322 116,262 132,176Z" fill="{beard}"/>'
            f'<path d="M160,290Q180,306 200,304M240,286Q226,304 208,306" fill="none" stroke="#A84E20" stroke-width="6" stroke-linecap="round"/>')
    tash = f'<path d="M200,208C186,198 160,206 150,224C170,230 190,226 200,216C210,226 230,230 250,224C240,206 214,198 200,208Z" fill="#D9753C"/>'
    shine = '<path d="M160,116Q176,102 196,102" fill="none" stroke="#fff" stroke-width="9" stroke-linecap="round" opacity=".55"/>'
    stripes = "".join(f'<path d="M{70 - i * 3},{372 + i * 46}Q200,{336 + i * 46} {330 + i * 3},{372 + i * 46}" fill="none" stroke="{CREAM}" stroke-width="15"/>' for i in range(4))
    return person(skin, "#24435E", "", tash + shine, brow=beard, chin=chin, collar=stripes, **{"mouth": "smile", **k})


def juno(**k):
    hair, skin = "#F2709C", "#F6D2B4"
    back = f'<path d="M110,196C104,100 146,64 200,64C254,64 296,100 290,196C292,232 284,256 262,262H138C116,256 108,232 110,196Z" fill="{hair}"/>'
    fringe = f'<path d="M126,172C122,108 156,78 200,78C244,78 278,108 274,172C266,158 262,150 258,146Q246,158 230,146Q214,160 200,146Q184,160 170,146Q154,158 142,146C136,152 130,160 126,172Z" fill="{hair}"/>'
    phones = f'<path d="M112,186C104,40 296,40 288,186" fill="none" stroke="{INK}" stroke-width="14"/><rect x="94" y="164" width="34" height="60" rx="16" fill="{YELLOW}"/><rect x="272" y="164" width="34" height="60" rx="16" fill="{YELLOW}"/>'
    straps = f'<path d="M122,330L138,560H262L278,330L254,322L242,410H158L146,322Z" fill="#4C74A8"/><circle cx="150" cy="418" r="8" fill="{YELLOW}"/><circle cx="250" cy="418" r="8" fill="{YELLOW}"/>'
    freckles = "".join(f'<circle cx="{x}" cy="{y}" r="3" fill="#C98864"/>' for x, y in ((146, 206), (156, 212), (164, 204), (236, 204), (244, 212), (254, 206)))
    return person(skin, CREAM, back, fringe, brow="#C94E7B", over=freckles + phones, collar=straps, ears=False, **{"mouth": "smirk", **k})


def femi(**k):
    hair, skin = "#15100F", "#7A4A2C"
    top = f'<path d="M130,162C122,92 132,48 200,46C268,48 278,92 270,162C262,134 250,126 200,124C150,126 138,134 130,162Z" fill="{hair}"/>'
    shirt = f'<path d="M170,298L200,352L230,298L262,312L226,372L200,352L174,372L138,312Z" fill="#fff"/>' + "".join(f'<circle cx="{x}" cy="{y}" r="9" fill="{YELLOW}"/>' for x, y in ((100, 400), (140, 440), (90, 470), (300, 400), (262, 440), (312, 470), (180, 480), (224, 500)))
    return person(skin, CORAL, "", top, brow=hair, over=_glasses("#F7E3B5", 28, "#fff"), collar=shirt, cheeks=0.3, **{"mouth": "grin", **k})


def amina(**k):
    skin, cloth = "#D9A274", "#1F8A84"
    back = f'<path d="M104,214C92,104 138,58 200,58C262,58 308,104 296,214C300,280 324,316 318,372Q200,440 82,372C76,316 100,280 104,214Z" fill="{cloth}"/>'
    front = (f'<path fill-rule="evenodd" d="M108,200C100,104 142,64 200,64C258,64 300,104 292,200C292,272 262,308 200,312C138,308 108,272 108,200ZM140,184C140,234 164,260 200,260C236,260 260,234 260,184C260,134 236,112 200,112C164,112 140,134 140,184Z" fill="{cloth}"/>'
             f'<path d="M124,262Q190,332 296,300Q300,346 262,372Q170,366 112,322Q110,290 124,262Z" fill="#17736E"/>'
             f'<path d="M140,176C140,134 164,112 200,112C236,112 260,134 260,176C250,138 230,124 200,124C170,124 150,138 140,176Z" fill="#17736E"/>'
             f'<circle cx="282" cy="318" r="9" fill="{YELLOW}"/>')
    return person(skin, "#E9896A", back, front, brow="#3A2418", ears=False, **k)


def wen(**k):
    hair, skin = "#201A1E", "#F0C79C"
    back = f'<path d="M120,176C116,110 150,84 200,84C250,84 284,110 280,176V214Q270,226 256,220H144Q130,226 120,214Z" fill="{hair}"/>'
    hat = f'<path d="M142,112C146,66 168,52 200,52C232,52 254,66 258,112Z" fill="{MOSS}"/><path d="M142,100L258,100L292,152Q200,126 108,152Z" fill="{LEAF}"/><path d="M143,96H257L258,112H142Z" fill="{CREAM}"/>'
    fringe = f'<path d="M134,176C136,150 146,136 156,130H244C254,136 264,150 266,176Q258,152 240,148Q200,156 160,148Q142,152 134,176Z" fill="{hair}"/>'
    return person(skin, PLUM, back, fringe + hat, brow=hair, collar=f'<path d="M152,304Q200,336 248,304L256,330Q200,366 144,330Z" fill="#8A67AF"/>', **{"eyes": "happy", "mouth": "smile", **k})


def robin(**k):
    """You: the one holding the phone."""
    hair, skin = "#A8482B", "#F0BE98"
    tuft = f'<path d="M126,176C116,104 142,66 188,64C196,48 218,44 232,50C226,56 224,62 226,68C262,76 282,112 272,176C266,152 258,138 246,128C222,136 184,132 166,116C158,138 134,148 126,176Z" fill="{hair}"/>'
    freckles = "".join(f'<circle cx="{x}" cy="{y}" r="3" fill="#BF7C55"/>' for x, y in ((146, 204), (156, 211), (166, 203), (234, 203), (244, 211), (254, 204)))
    coat = f'<path d="M150,304L200,366L250,304L276,316L214,420V560H186V420L124,316Z" fill="#E9A21F"/><circle cx="200" cy="446" r="8" fill="{INK}"/><circle cx="200" cy="500" r="8" fill="{INK}"/>'
    return person(skin, YELLOW, "", tuft, brow="#8A3A22", over=freckles, collar=coat, **k)


def biscuit(**_):
    """Gus's profile picture is his cat."""
    fur, dark = "#F0A04B", "#D9822B"
    return (f'<path d="M96,560C84,400 130,320 200,320C270,320 316,400 304,560Z" fill="{fur}"/><path d="M158,560C150,440 170,390 200,390C230,390 250,440 242,560Z" fill="{CREAM}"/>'
            f'<path d="M106,190L104,70Q108,58 120,66L186,116ZM294,190L296,70Q292,58 280,66L214,116Z" fill="{fur}"/><path d="M122,140L120,92L160,120ZM278,140L280,92L240,120Z" fill="{BLUSH}"/>'
            f'<path d="M96,212C96,136 142,104 200,104C258,104 304,136 304,212C304,282 258,316 200,316C142,316 96,282 96,212Z" fill="{fur}"/>'
            f'<path d="M200,104V150M172,108L178,144M228,108L222,144M98,200L132,208M98,232L130,232M302,200L268,208M302,232L270,232" stroke="{dark}" stroke-width="11" stroke-linecap="round" fill="none"/>'
            f'<ellipse cx="200" cy="262" rx="54" ry="40" fill="{CREAM}"/>'
            f'<g fill="{INK}"><ellipse cx="156" cy="206" rx="13" ry="17"/><ellipse cx="244" cy="206" rx="13" ry="17"/></g><circle cx="161" cy="199" r="5" fill="#fff"/><circle cx="249" cy="199" r="5" fill="#fff"/>'
            f'<path d="M186,238H214L200,254Z" fill="{CORAL}"/><path d="M200,254V264M176,268Q190,280 200,264Q210,280 224,268" fill="none" stroke="{INK}" stroke-width="6" stroke-linecap="round" stroke-linejoin="round"/>'
            f'<path d="M142,316Q200,346 258,316L254,338Q200,366 146,338Z" fill="{CORAL}"/><circle cx="200" cy="350" r="15" fill="{YELLOW}"/><circle cx="200" cy="354" r="4" fill="{INK}"/>')


# Name: (drawing, behind them).
PEOPLE = {
    "Robin": (robin, POND),
    "Marge": (marge, BLUSH),
    "Teo": (teo, YELLOW),
    "Priya": (priya, "#E8503A"),
    "Oskar": (oskar, SKY),
    "Juno": (juno, "#3D2C5E"),
    "Femi": (femi, "#8ECDB4"),
    "Amina": (amina, "#FFD98A"),
    "Wen": (wen, "#F7B7C8"),
    "Gus": (biscuit, "#4F7CAC"),
}


def portrait(name, size=400):
    """A profile picture, as an SVG document."""
    draw, sky = PEOPLE[name]
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 400" width="{size}" height="{size}"><rect width="400" height="400" fill="{sky}"/>'
            f'<circle cx="200" cy="190" r="168" fill="#fff" opacity=".16"/><g transform="translate(200 206) scale(1.2) translate(-200 -186)">{draw()}</g></svg>')
