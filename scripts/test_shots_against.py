#!/usr/bin/env python3
"""shots_against.py on small made-up pictures."""

import contextlib
import io
import os
import struct
import sys
import tempfile
import unittest
import zlib

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.dont_write_bytecode = True
import shots_against as against  # noqa: E402

GREY = (50, 50, 50, 255)


def drawn(wide=60, high=40, box=None, color=(250, 50, 50, 255)):
    """Rows of grey, with `box` in another colour."""
    left, top, right, bottom = box or (0, 0, 0, 0)
    return [[color if left <= x < right and top <= y < bottom else GREY for x in range(wide)] for y in range(high)]


def bmp(rows):
    """What macOS makes of a PNG: 32 bits a pixel, from the top."""
    body = b"".join(bytes((b, g, r, a)) for row in rows for r, g, b, a in row)
    return b"BM" + struct.pack("<IHHI", 54 + len(body), 0, 0, 54) + struct.pack("<IiiHHIIiiII", 40, len(rows[0]), -len(rows), 1, 32, 0, len(body), 0, 0, 0, 0) + body


def png(rows):
    def part(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    raw = b"".join(b"\0" + b"".join(bytes(p) for p in row) for row in rows)
    return b"\x89PNG\r\n\x1a\n" + part(b"IHDR", struct.pack(">IIBBBBB", len(rows[0]), len(rows), 8, 6, 0, 0, 0)) + part(b"IDAT", zlib.compress(raw)) + part(b"IEND", b"")


class AgainstTest(unittest.TestCase):
    def setUp(self):
        d = tempfile.TemporaryDirectory()
        self.addCleanup(d.cleanup)
        self.was, self.now, self.page = (os.path.join(d.name, x) for x in ("was", "now", "page"))
        os.makedirs(self.was)
        os.makedirs(self.now)

    def put(self, name, was, now, as_=bmp):
        for folder, rows in ((self.was, was), (self.now, now)):
            if rows:
                with open(os.path.join(folder, name + ".png"), "wb") as f:
                    f.write(as_(rows))

    def run_it(self, names=None):
        said = io.StringIO()
        with contextlib.redirect_stdout(said):
            n = against.run(self.was, self.now, names, self.page)
        return n, said.getvalue()

    def test_the_biggest_first_and_what_is_no_difference_not(self):
        self.put("01-same", drawn(), drawn())
        self.put("02-a-little", drawn(), drawn(box=(0, 0, 10, 10)))
        self.put("03-a-lot", drawn(), drawn(box=(10, 5, 50, 35)))
        # A letter's soft edge, and a few pixels.
        self.put("04-softer", drawn(), drawn(box=(0, 0, 60, 40), color=(60, 60, 60, 255)))
        self.put("05-few", drawn(), drawn(box=(0, 0, 5, 8)))
        self.put("06-new", None, drawn())
        self.put("07-gone", drawn(), None)
        n, said = self.run_it()
        self.assertEqual(n, 2, said)
        self.assertRegex(said, r"(?s)^2 of 5 pictures changed:\n +50\.00%  03-a-lot\n +4\.17%  02-a-little\n  new: 06-new\n  gone: 07-gone\n  side by side: ")
        with open(os.path.join(self.page, "index.html"), encoding="utf-8") as f:
            page = f.read()
        self.assertLess(page.index("03-a-lot"), page.index("02-a-little"))
        # The box round it, where it is in the picture.
        self.assertIn("left:16.67%;top:12.50%;width:66.67%;height:75.00%", page)
        self.assertEqual(sorted(os.listdir(os.path.join(self.page, "was"))), ["02-a-little.png", "03-a-lot.png"])

    def test_only_those_just_drawn(self):
        # The folder keeps what an earlier run drew.
        for name in ("01-a", "02-b"):
            self.put(name, drawn(), drawn(box=(0, 0, 20, 20)))
        self.put("03-c", drawn(), None)
        n, said = self.run_it(["02-b.png"])
        self.assertEqual(n, 1)
        self.assertNotIn("01-a", said)
        self.assertNotIn("03-c", said)

    def test_sets_of_two_systems(self):
        self.put("01-a", drawn(), drawn(wide=120, high=80))
        n, said = self.run_it()
        self.assertIsNone(n)
        self.assertIn("60x40, now 120x80", said)

    def test_nothing_to_compare(self):
        self.put("01-a", drawn(), None)
        self.assertIsNone(self.run_it()[0])

    @unittest.skipUnless(sys.platform == "darwin", "macOS reads the PNGs")
    def test_real_ones(self):
        self.put("01-a", drawn(), drawn(box=(10, 5, 50, 35)), png)
        self.put("02-b", drawn(), drawn(box=(0, 0, 4, 4)), png)
        n, said = self.run_it()
        self.assertEqual(n, 1, said)
        self.assertIn("50.00%  01-a", said)


if __name__ == "__main__":
    unittest.main()
