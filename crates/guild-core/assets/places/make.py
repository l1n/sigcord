#!/usr/bin/env python3
"""Makes places.bin (see README.md) from Natural Earth's GeoJSON:

    python3 make.py admin_1.geojson populated_places_simple.geojson places.bin

The format, all numbers LEB128 varints (zigzag where signed), then deflated:
countries (code, name), regions (id, country, name, rings of points, each a
step from the last), cities (id, country, name, population, point). Points
are in 1/500 of a degree.
"""
import json, sys, zlib

UNIT = 500  # to a degree, about 220 m
TOLERANCE = 0.015  # degrees, about a zoom-15 square
SMALL = 0.02


def simplify(pts):
    """Douglas-Peucker, without recursion."""
    keep = [False] * len(pts)
    keep[0] = keep[-1] = True
    stack = [(0, len(pts) - 1)]
    while stack:
        a, b = stack.pop()
        if b - a < 2:
            continue
        (ax, ay), (bx, by) = pts[a], pts[b]
        dx, dy = bx - ax, by - ay
        ll = dx * dx + dy * dy
        best, at = -1.0, a
        for i in range(a + 1, b):
            px, py = pts[i][0] - ax, pts[i][1] - ay
            t = 0.0 if ll == 0 else max(0.0, min(1.0, (px * dx + py * dy) / ll))
            ex, ey = px - t * dx, py - t * dy
            d = ex * ex + ey * ey
            if d > best:
                best, at = d, i
        if best > TOLERANCE * TOLERANCE:
            keep[at] = True
            stack += [(a, at), (at, b)]
    return [p for p, k in zip(pts, keep) if k]


out = bytearray()


def num(n):
    while n >= 0x80:
        out.append(n & 0x7F | 0x80)
        n >>= 7
    out.append(n)


def signed(n):
    num(n << 1 if n >= 0 else (-n << 1) - 1)


def text(s):
    b = s.encode()
    num(len(b))
    out.extend(b)


def main(admin1, cities, dest):
    regions = [f for f in json.load(open(admin1))["features"] if f["geometry"]]
    cities = json.load(open(cities))["features"]
    countries = {}
    for f in regions:
        p = f["properties"]
        code = p["iso_a2"] if len(p["iso_a2"] or "") == 2 and p["iso_a2"] != "-1" else ""
        countries.setdefault(p["adm0_a3"], [p["admin"], code])
    ix = {a3: i for i, a3 in enumerate(sorted(countries))}
    num(len(ix))
    for a3 in sorted(countries):
        name, code = countries[a3]
        text(a3), text(code), text(name)
    num(len(regions))
    points = 0
    for f in sorted(regions, key=lambda f: f["properties"]["ne_id"]):
        p, g = f["properties"], f["geometry"]
        polys = g["coordinates"] if g["type"] == "MultiPolygon" else [g["coordinates"]]
        rings = [r for poly in polys for r in poly]
        size = lambda r: max(max(x for x, _ in r) - min(x for x, _ in r), max(y for _, y in r) - min(y for _, y in r))
        big = [r for r in rings if size(r) >= SMALL] or [max(rings, key=size)]
        num(p["ne_id"]), num(ix[p["adm0_a3"]]), text(p["name_en"] or p["name"] or p["admin"])
        kept = []
        for r in big:
            # From the two points furthest apart along it, so a ring closes.
            r = [tuple(q[:2]) for q in r[:-1]]
            m = max(range(len(r)), key=lambda i: (r[i][0] - r[0][0]) ** 2 + (r[i][1] - r[0][1]) ** 2)
            s = simplify(r[: m + 1])[:-1] + simplify(r[m:] + [r[0]])[:-1]
            q = [(round(y * UNIT), round(x * UNIT)) for x, y in s]
            q = [a for i, a in enumerate(q) if i == 0 or a != q[i - 1]]
            if len(q) >= 3:
                kept.append(q)
        num(len(kept))
        for q in kept:
            num(len(q))
            points += len(q)
            y = x = 0
            for a, b in q:
                signed(a - y), signed(b - x)
                y, x = a, b
    cities = [f for f in cities if f["properties"]["adm0_a3"] in ix]
    num(len(cities))
    for f in sorted(cities, key=lambda f: f["properties"]["ne_id"]):
        p = f["properties"]
        x, y = f["geometry"]["coordinates"][:2]
        num(p["ne_id"]), num(ix[p["adm0_a3"]]), text(p["name"]), num(max(0, p["pop_max"]))
        signed(round(y * UNIT)), signed(round(x * UNIT))
    c = zlib.compressobj(9, zlib.DEFLATED, -15)
    packed = c.compress(bytes(out)) + c.flush()
    open(dest, "wb").write(packed)
    print(f"{len(ix)} countries, {len(regions)} regions, {points} points, {len(cities)} cities: {len(packed)} bytes ({len(out)} unpacked)")


main(*sys.argv[1:])
