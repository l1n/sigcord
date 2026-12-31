"""The town on the friend map in the stores' pictures. There is no such
place: a few streets, a river, a park and the garden, written as the vector
tiles the app's map draws (guild_map::mvt, OpenMapTiles' layers). It lies
where the garden's people are (demo/garden.rs), so the pictures show no
real town, and nobody's real map."""
import math, random, struct

LAT, LON = 37.80195, -122.44770  # Where you stand: the garden's gate.
UNITS = 4096


def world(x, y):
    """Metres east and south of the gate, on the world map (0 to 1)."""
    k = 1 / (40075016.7 * math.cos(math.radians(LAT)))
    lat = math.radians(LAT)
    return (LON + 180) / 360 + x * k, (1 - math.asinh(math.tan(lat)) / math.pi) / 2 + y * k


def curve(points, step=0.1):
    """Through all the points, smoothly."""
    p = [points[0], *points, points[-1]]
    out = []
    for a, b, c, d in zip(p, p[1:], p[2:], p[3:]):
        for i in range(round(1 / step)):
            t = i * step
            out.append(tuple(.5 * (2 * b[k] + (c[k] - a[k]) * t + (2 * a[k] - 5 * b[k] + 4 * c[k] - d[k]) * t * t + (3 * b[k] - a[k] - 3 * c[k] + d[k]) * t ** 3) for k in (0, 1)))
    return out + [points[-1]]


def blob(cx, cy, rx, ry, wobble=0.12, seed=1):
    r = random.Random(seed)
    a, b = r.random() * 6, r.random() * 6
    return [(cx + rx * k * math.cos(t), cy + ry * k * math.sin(t)) for i in range(48) for t in [i * math.tau / 48] for k in [1 + wobble * (math.sin(2 * t + a) + .6 * math.sin(3 * t + b))]]


def inside(p, ring):
    hit = False
    for (ax, ay), (bx, by) in zip(ring, ring[1:] + ring[:1]):
        if (ay > p[1]) != (by > p[1]) and p[0] < (bx - ax) * (p[1] - ay) / (by - ay) + ax:
            hit = not hit
    return hit


def bank(line, half):
    """A line as wide as a river."""
    left, right = [], []
    for i, (x, y) in enumerate(line):
        (ax, ay), (bx, by) = line[max(i - 1, 0)], line[min(i + 1, len(line) - 1)]
        n = math.hypot(bx - ax, by - ay) or 1
        w = half * (1 + .18 * math.sin(i / 5))
        nx, ny = -(by - ay) / n * w, (bx - ax) / n * w
        left.append((x + nx, y + ny))
        right.append((x - nx, y - ny))
    return left + right[::-1]


# Streets cross at these: along and across the town, metres.
ACROSS = [-2100, -1880, -1690, -1480, -1300, -1090, -900, -720, -520, -330, -130, 60, 260, 440, 640, 850, 1030, 1240, 1430, 1640, 1850, 2060]
DOWN = [-2000, -1850, -1700, -1530, -1380, -1210, -1060, -900, -740, -600, -430, -280, -120, 30, 190, 330, 500, 640, 800, 960, 1110, 1280, 1440, 1600, 1760, 1930]
NAMES_DOWN = ["Kettle Lane", "Marmalade Street", "Button Row", "Lantern Street", "Plum Street", "Thimble Lane", "Bellows Street", "Clover Road", "Teacup Lane", "Finch Street", "Barrow Road"]
NAMES_ACROSS = ["Pudding Lane", "Wicket Street", "Bramble Road", "Gander Street", "Mitten Lane", "Rhubarb Street", "Sparrow Road", "Biscuit Row", "Nettle Lane", "Cobble Street", "Hollyhock Road", "Pepper Lane", "Ladder Street"]


def at(u, v):
    """The town's own grid, a little crooked as towns are."""
    x = u + 46 * math.sin(v / 520 + .6) + 14 * math.sin(v / 170)
    y = v + 52 * math.sin(u / 610) + 12 * math.sin(u / 190 + 1)
    c, s = math.cos(-.21), math.sin(-.21)
    return x * c - y * s, x * s + y * c


RIVER = bank(curve([(-2600, -260), (-1500, -640), (-820, -560), (-380, -330), (60, -390), (560, -620), (1200, -560), (1900, -860), (2700, -760)]), 46)
PARK = blob(-330, 150, 250, 215, .10, 4)
POND = blob(-400, 190, 88, 58, .16, 9)
GARDEN = [at(u, v) for u, v in ((-112, -100), (40, -100), (40, 12), (-112, 12))]
GREEN = blob(690, 420, 120, 90, .1, 7)
WOOD = blob(-1150, -1100, 520, 380, .14, 3)


# Where these have their names, so that no picture's edge, button or sheet
# cuts one in half.
WHERE = {"Orchard Road": lambda x, y: x > 0, "Mill Road": lambda x, y: y < 0, "Station Road": lambda x, y: False}


def streets():
    """(class, name, line) of each."""
    def cut(line, cls, name):
        part = []
        for p in line:
            if inside(p, PARK) or inside(p, GREEN) or inside(p, WOOD) or cls == "minor" and inside(p, RIVER):
                if len(part) > 3:
                    yield cls, name, part
                part = []
            else:
                part.append(p)
        if len(part) > 3:
            yield cls, name, part

    for i, u in enumerate(ACROSS):
        cls, name = {260: ("secondary", "Mill Road"), -900: ("tertiary", "Ferry Road"), 1240: ("tertiary", "Quarry Road")}.get(u, ("minor", NAMES_ACROSS[i % len(NAMES_ACROSS)]))
        yield from cut([at(u, v) for v in range(-2000, 1931, 20)], cls, name)
    for i, v in enumerate(DOWN):
        cls, name = {190: ("tertiary", "Station Road"), 640: ("primary", "High Street"), -900: ("tertiary", "Orchard Road")}.get(v, ("minor", NAMES_DOWN[i % len(NAMES_DOWN)]))
        yield from cut([at(u, v) for u in range(-2100, 2061, 20)], cls, name)


def houses():
    r = random.Random(12)
    for left, right in zip(ACROSS, ACROSS[1:]):
        for top, bottom in zip(DOWN, DOWN[1:]):
            for row in (0, 1):
                u = left + 13
                while u < right - 22:
                    wide, deep = r.uniform(11, 21), r.uniform(11, 17)
                    v = top + 13 if row == 0 else bottom - 13 - deep
                    if r.random() < .9 and u + wide < right - 11:
                        home = [at(u, v), at(u + wide, v), at(u + wide, v + deep), at(u, v + deep)]
                        if not any(inside(p, ring) for p in home for ring in (RIVER, PARK, GARDEN, GREEN, WOOD)):
                            yield home
                    u += wide + r.uniform(2, 9)


def features():
    """(layer, geometry kind, parts, tags); a ring is a polygon's part."""
    out = [
        ("landcover", 3, [WOOD], {"class": "wood"}),
        ("park", 3, [PARK], {"class": "park"}),
        ("park", 3, [GREEN], {"class": "park"}),
        ("landuse", 3, [GARDEN], {"class": "pitch"}),
        ("water", 3, [RIVER], {"class": "river"}),
        ("water", 3, [POND], {"class": "pond"}),
    ]
    out += [("building", 3, [h], {}) for h in houses()]
    for cls, name, line in streets():
        out.append(("transportation", 2, [line], {"class": cls}))
        named = [q for q in line if WHERE.get(name, lambda x, y: True)(*q)]
        if len(named) > 1:
            out.append(("transportation_name", 2, [named], {"class": cls, "name": name}))
    for path in ([(-560, 60), (-470, 90), (-330, 80), (-230, 150), (-110, 190)], [(-330, 80), (-290, 170), (-330, 270), (-300, 360)]):
        out.append(("transportation", 2, [curve(path)], {"class": "path"}))
    for x, y, cls, name in ((-38, -36, "garden", "Community Garden"), (150, 66, "bakery", "The Crumb"), (330, 190, "library", "Library"), (-560, -130, "school", "Hilltop School"), (420, -90, "cafe", "Café Pigeon"), (90, 300, "shop", "Odds & Ends"), (520, 210, "railway", "Station"), (-120, 420, "theatre", "Little Theatre"), (250, -230, "museum", "Museum of Spoons")):
        out.append(("poi", 1, [[(x, y)]], {"class": cls, "name": name, "rank": 1}))
    out.append(("park", 1, [[(-300, 140)]], {"class": "park", "name": "Acorn Park", "rank": 1}))
    out.append(("park", 1, [[(690, 420)]], {"class": "park", "name": "Goose Green", "rank": 2}))
    out.append(("water_name", 1, [[(500, -592)]], {"class": "river", "name": "River Dawdle"}))
    out.append(("place", 1, [[(700, 640)]], {"class": "town", "name": "Little Dawdling", "rank": 5}))
    return out


# The tiles' bytes: protobuf, by hand (vector_tile.proto).
def varint(n):
    out = b""
    while n > 127:
        out, n = out + bytes([n & 127 | 128]), n >> 7
    return out + bytes([n])


def field(n, data):
    return varint(n << 3 | 2) + varint(len(data)) + data if isinstance(data, bytes) else varint(n << 3) + varint(data)


def geometry(kind, parts):
    out, x, y = [], 0, 0
    for part in parts:
        moves = [(1, part[:1]), (2, part[1:])] if len(part) > 1 else [(1, part)]
        for cmd, points in moves:
            out.append(len(points) << 3 | cmd)
            for px, py in points:
                out += [(d << 1) ^ (d >> 31) for d in (px - x, py - y)]
                x, y = px, py
        if kind == 3:
            out.append(15)
    return b"".join(map(varint, out))


def tile(z, tx, ty, placed):
    layers = {}
    for name, kind, parts, tags, (x0, y0, x1, y1) in placed:
        n, edge = 1 << z, 1 / 32
        if x1 * n < tx - edge or x0 * n > tx + 1 + edge or y1 * n < ty - edge or y0 * n > ty + 1 + edge:
            continue
        at_tile = [[(round((x * n - tx) * UNITS), round((y * n - ty) * UNITS)) for x, y in part] for part in parts]
        keys, values, features = layers.setdefault(name, ([], [], []))
        pairs = b""
        for k, v in tags.items():
            value = field(1, v.encode()) if isinstance(v, str) else field(4, v)
            for table, item in ((keys, k), (values, value)):
                if item not in table:
                    table.append(item)
                pairs += varint(table.index(item))
        features.append(field(2, pairs) + field(3, kind) + field(4, geometry(kind, at_tile)))
    return b"".join(field(3, field(15, 2) + field(1, name.encode()) + b"".join(field(2, f) for f in features) + b"".join(field(3, k.encode()) for k in keys) + b"".join(field(4, v) for v in values) + field(5, UNITS)) for name, (keys, values, features) in layers.items())


def write(folder):
    """`<zoom>/<x>/<y>.mvt`, as guild_map keeps the tiles it has."""
    placed = []
    for name, kind, parts, tags in features():
        parts = [[world(*p) for p in part] for part in parts]
        xs, ys = [x for part in parts for x, _ in part], [y for part in parts for _, y in part]
        placed.append((name, kind, parts, tags, (min(xs), min(ys), max(xs), max(ys))))
    x, y = world(0, 0)
    for z in range(8, 15):
        for tx in range(int(x * 2 ** z) - 4, int(x * 2 ** z) + 5):
            for ty in range(int(y * 2 ** z) - 4, int(y * 2 ** z) + 5):
                out = folder / f"{z}/{tx}/{ty}.mvt"
                out.parent.mkdir(parents=True, exist_ok=True)
                out.write_bytes(tile(z, tx, ty, placed if z > 11 else [p for p in placed if p[0] in ("water", "landcover", "place")]))
