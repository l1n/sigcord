"""Tests for public.py, on made-up repositories, keys and people:
python3 -I scripts/test_public.py (./dev test-all runs them in its core group).

What the check must find is spelled in two halves here, so that it doesn't
find it in this file."""

import base64
import contextlib
import gzip
import hashlib
import io
import os
import re
import struct
import subprocess
import sys
import tempfile
import unittest
import zlib

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.dont_write_bytecode = True
import public  # noqa: E402
import public_pictures as pictures  # noqa: E402

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SEED = bytes(range(7, 256, 7))[:32]  # a made-up key's 32 bytes, all different
NOISE = hashlib.sha512(b"made up").digest()
PKCS8 = bytes.fromhex("302e0201003005" + "06032b657004220420") + SEED
UUID4 = "9f1c02ab-" + "7e35-4d86-b1f0-" + "5ac3e8d2470b"
CELL = "415" + "867" + "5309"
AT = "@"


def lines(*parts):
    return "\n".join(parts) + "\n"


def pem(kind, data):
    b = base64.b64encode(data).decode()
    return lines("-----BEGIN " + kind + "-----", *re.findall(".{1,64}", b), "-----END " + kind + "-----")


def chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))


def png(*parts):
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", bytes(13)) + b"".join(parts) + chunk(b"IDAT", zlib.compress(b"\0")) + chunk(b"IEND", b"")


def tiff(tag, value=1, kind=3):
    """EXIF with one tag."""
    return b"II*\0" + struct.pack("<IHHHIII", 8, 1, tag, kind, 1, value, 0)


def box(kind, data):
    return struct.pack(">I", len(data) + 8) + kind + data


class Case(unittest.TestCase):
    def setUp(self):
        t = tempfile.TemporaryDirectory()
        self.addCleanup(t.cleanup)
        self.dir = os.path.realpath(t.name)
        self.repo = os.path.join(self.dir, "repo")
        self.list = os.path.join(self.dir, "private.txt")
        self.private("Wilhelmina Quux")
        env = {"HOME": self.dir, "GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_NOSYSTEM": "1", "GIT_AUTHOR_NAME": "a", "GIT_COMMITTER_NAME": "a", "GIT_AUTHOR_EMAIL": "a" + AT + "example.org", "GIT_COMMITTER_EMAIL": "a" + AT + "example.org"}
        old = {k: os.environ.get(k) for k in [*env, "GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_ALTERNATE_OBJECT_DIRECTORIES"]}
        for k in old:
            os.environ.pop(k, None)
        os.environ.update(env)
        self.addCleanup(lambda: [os.environ.pop(k, None) if v is None else os.environ.update({k: v}) for k, v in old.items()])
        self.git("init", "-q", "-b", "main", self.repo, at=self.dir)
        self.allow = ""
        self.base = self.commit({"README": "sigcord\n"})

    def git(self, *args, at=None, data=None):
        return subprocess.run(["git", "-C", at or self.repo, *args], input=data, check=True, capture_output=True).stdout.decode().strip()

    def private(self, *values, mode=0o600):
        with open(self.list, "w", encoding="utf-8") as f:
            f.write(lines(*values))
        os.chmod(self.list, mode)

    def commit(self, files, message="x", clean=True):
        """A commit of exactly these files (and the allow list), on main."""
        if clean:
            self.git("rm", "-rfq", "--ignore-unmatch", ".")
        for path, data in {public.ALLOW: self.allow, **files}.items():
            p = os.path.join(self.repo, path)
            os.makedirs(os.path.dirname(p), exist_ok=True)
            if isinstance(data, tuple):
                os.symlink(data[0], p)
                continue
            with open(p, "wb") as f:
                f.write(data if isinstance(data, bytes) else data.encode())
        self.git("add", "-Af")
        self.git("commit", "-qm", message, "--allow-empty")
        return self.git("rev-parse", "HEAD")

    def says(self, ref="HEAD", **more):
        """What check() says of it: "" if it's fit."""
        try:
            public.check(self.repo, ref, self.base, more.pop("rules", "main"), private=self.list, **more)
            return ""
        except public.Refused as e:
            return str(e)

    def all_kinds(self, files):
        """{path: the kinds found in it}, of a commit of these files."""
        self.commit(files)
        said = self.says()
        for bad in ("Wilhelmina", CELL, UUID4):
            self.assertNotIn(bad, said, "a value was printed")
        out = {p: set() for p in files}
        for line in said.splitlines()[1:]:
            path = next(p for p in files if line.startswith(f"  {p}: "))
            out[path] |= set(re.findall(r"\[([a-z-]+)\]", line))
        return out

    def kinds(self, data, path="a.txt"):
        """The kinds found in a file with these contents."""
        return self.all_kinds({path: data})[path]


class Finds(Case):
    def found(self, kind, *texts, path="a.txt"):
        for p, kinds in self.all_kinds({f"{i}/{path}": t for i, t in enumerate(texts)}).items():
            with self.subTest(kind=kind, text=texts[int(p.split("/")[0])][:90]):
                self.assertIn(kind, kinds)

    def passes(self, *texts, path="a.txt"):
        for p, kinds in self.all_kinds({f"{i}/{path}": t for i, t in enumerate(texts)}).items():
            with self.subTest(text=texts[int(p.split("/")[0])][:90]):
                self.assertEqual(kinds, set())

    def test_private_keys_by_what_they_are(self):
        key = "PRIVATE" + " KEY"
        rsa = b"\x30\x82\x01\x22\x02\x01\x00\x02\x82\x01\x01\x00" + NOISE * 4
        p12 = b"\x30\x82\x01\x22\x02\x01\x03\x30\x82\x01\x00\x06\x09" + b"\x2a\x86\x48\x86\xf7\x0d\x01\x07\x01" + NOISE
        self.found("key", pem(key, PKCS8), pem("RSA " + key, rsa), pem("ENCRYPTED " + key, NOISE), pem("OPENSSH " + key, b"openssh-" + b"key-v1\0" + NOISE), "-----BEGIN PGP " + key + " BLOCK-----\n")
        # Without its first and last lines, in one string, as hex, in JSON.
        b = base64.b64encode(PKCS8).decode()
        self.found("key", b, f'let k = "{b}";', PKCS8.hex(), '{"k": "-----BEGIN ' + key + "-----\\n" + b + '\\n"}', ":".join(f"{x:02x}" for x in PKCS8), ", ".join(f"0x{x:02x}" for x in PKCS8))
        for data in (PKCS8, rsa, p12, b"\xfe\xed\xfe\xed\0\0\0\2" + NOISE, b"\xce\xce\xce\xce" + NOISE):
            self.assertIn("key", self.kinds(data, "innocent.dat"))
        self.found("key", "<plist><key>Provisioned" + "Devices</key></plist>")

    def test_our_update_keys_own_format(self):
        seed = base64.b64encode(SEED).decode()
        self.found("key", seed + "\n", lines("# sigcord's key", "", seed))
        # 31 bytes, or two lines, isn't one; it's still a random string.
        self.assertEqual(self.kinds(base64.b64encode(SEED[:31]).decode()), {"random"})

    def test_tokens(self):
        a = "Ab1Cd2Ef3Gh4Ij5Kl6" + "Mn7Op8Qr9St0Uv1Wx2Yz3"
        self.found("token", "gh" + "p_" + a, "github" + "_pat_" + a + a, "glp" + "at-" + a, "AKI" + "AIOSFODNN7EXAMPLE", "AIz" + "a" + a[:35], "xox" + "b-1234567890-abc", "sk" + "_live_" + a, "sk" + "-ant-api03-" + a, "np" + "m_" + a, "hf" + "_" + a,
                   "https://discord.com/api/web" + "hooks/123456789/" + a, "https://bob:" + "hunter22" + AT + "host.example/x", "Authorization: Bear" + "er " + a, "eyJ" + a + ".eyJ" + a + "." + a)

    def test_credentials(self):
        self.found("credentials", '{"type": "service' + '_account", "project": "x"}', '"private' + '_key_id": "0a1b2c3d4e5f"', "client" + "_secret = 'abcdefgh12345678'", "store" + "Password=hunter2")
        self.passes("keyPassword = releaseKey.password\n")

    def test_databases_backups_archives_programs(self):
        for kind, data in {
            "database": b"SQLite for" + b"mat 3\0" + NOISE, "backup": b"signal-guilds " + b"backup 1\n" + NOISE, "archive": b"PK\3\4" + NOISE, "app": b"PK\3\4" + NOISE + b"AndroidManifest.xml",
            "program": b"\x7fELF" + NOISE, "unknown-binary": NOISE}.items():
            self.assertIn(kind, self.kinds(data, "a.bin"))
        self.assertIn("database", self.kinds(b"red" + b"b\x1a\x0a\xa9\x0d\x0a" + NOISE, "a.bin"))
        self.assertIn("database", self.kinds(b"sigcord " + b"sealed1" + b"\0" + NOISE, "a.bin"))
        self.assertIn("archive", self.kinds(gzip.compress(b"hello")))
        # A key in a gzip file is a key.
        self.assertIn("key", self.kinds(gzip.compress(pem("PRIVATE" + " KEY", PKCS8).encode())))
        # Names alone, too.
        names = ("x.jks", "a/.env", "key.properties", "b/x.mobileprovision", "update-ed25519", "x.sqlite3", ".dev.local")
        for name, kinds in self.all_kinds({n: "# nothing in it\n" for n in names}).items():
            self.assertEqual(kinds, {"name"}, name)

    def test_random_strings_and_ids_that_are_new(self):
        r = base64.b64encode(NOISE[:33]).decode()
        self.found("random", r, f"x = '{NOISE[:16].hex()}'", NOISE[:20].hex(":"), NOISE[:20].hex(" "), "".join(f"\\x{b:02x}" for b in NOISE[:20]), ", ".join(map(str, NOISE[:32])))
        self.passes("aVeryLongCamelCaseNameOfAFunctionWith2Numbers", "crates/guild-core/src/client/new_group.rs", "0" * 64, "abababababababababababababababababab", ", ".join(map(str, range(40))), "12 34 56 78 90 12 34 56 78 90 12 34 56 78 90 12 34 56")
        # Lock files' checksums and actions' pins, by their own line alone.
        self.passes(f'checksum = "{(NOISE[:32]).hex()}"', path="x/Cargo.lock")
        self.found("random", f'secret = "{(NOISE[:32]).hex()}"', path="x/Cargo.lock")
        pin = f"      - uses: actions/checkout@{NOISE[:20].hex()} # v6"
        self.assertEqual(self.all_kinds({".github/workflows/a.yml": pin, "b/a.yml": pin}), {".github/workflows/a.yml": set(), "b/a.yml": {"random"}})

    def test_signal_ids(self):
        b = base64.b64encode(f'{{"aci":"{UUID4}"}}'.encode()).decode()
        self.found("id", UUID4, UUID4.upper(), f'{{"aci":"{UUID4}"}}', f"12:01 sent to <PNI:{UUID4}>", f"user-{UUID4}-log", b)
        self.assertIn("id", self.kinds(b"\xff\xfe\0\1" + UUID4.encode() + b"\0" + NOISE, "a.bin"))
        self.passes("11111111-1111-4111-8111-111111111111", "12345678-1234-4234-8234-123456789abc", "00000000-0000-4000-8000-00000000abcd", "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee")
        # Not a random one (version 5): no Signal account's.
        self.passes(UUID4.replace("-4d", "-5d"))

    def test_what_is_public_already_isnt_new(self):
        text = f"{UUID4} {base64.b64encode(NOISE[:33]).decode()}"
        self.base = self.commit({"old.txt": text})
        self.assertEqual(self.kinds(text + " and more", "elsewhere.txt"), set())

    def test_people(self):
        self.found("email", "ask jo" + AT + "gmail.com", f'"jo.b+x{AT}mail.quux.dev"', base64.b64encode(f"mail wilma{AT}quux.dev about the thing".encode()).decode())
        self.passes(f"a{AT}example.org", f"b{AT}x.test", f"c{AT}host.invalid", f"Icon-20x20{AT}2x.png", f"this{AT}Side.camera")
        self.found("home", "/Use" + "rs/wilma/x", "file:///ho" + "me/wilma/x", "C:\\Use" + "rs\\wilma")
        self.passes("/Users/Shared/x", "$HOME/x", "https://example.org/home/page")

    def test_phone_numbers(self):
        self.found("phone", "+1" + CELL, "+1 415 " + "867-5309", "(415) " + "867-5309", "tel:" + "+1" + CELL, "%2B1" + CELL, "+4179" + "1112233",
                   # Without a plus: in a string, after a word, in JSON and logs.
                   f'"{CELL}"', f'"1{CELL}"', f'{{"e164": 1{CELL}}}', f'{{\\"number\\":\\"1{CELL}\\"}}', f"call from 1{CELL}: missed", f"phone {CELL}", f"'0{'791112233'}'",
                   base64.b64encode(f'{{"number":"+1{CELL}"}}'.encode()).decode())
        self.passes("+1 415 555 0123", "+15551234567", '"4155550123"', "+447700900123", '"07700900123"', '"1234567890"', '"1700000000000"', '"read_up_to": 1700000000000', "phone 0000000000", f"id{CELL}", "+2 more", "x+1234567890y")

    def test_places(self):
        self.found("place", "47.6205, " + "-122.3493", '"lat": 47.' + '62051, "lon"' + ": -122.34931", "ge" + "o:47.6205" + ",-122.3493", "#map=17/47.6205" + "/-122.3493", "+47.6205" + "-122.3493/", "latitude = 47.62" + "051", "latitudeE7: 4762" + "05100", "(47.62f32" + ", 9.0), (47.6205, " + "-122.3493)")
        self.passes("47.62, -122.35", "47.6200, -122.3500", "0.2126, 0.7152", "1920.0000, 1080.0000", "v1.2.3, 4.5.6")

    def test_serials(self):
        self.found("serial", "0000" + "8110-001A2B3C4D5E001E", "adb -s " + "R5CT30" + "ABCDE shell", "serial: " + "C02XK1" + "ABJG5J", "im" + "ei: " + "490154" + "203237518", " 31071" + "FDH2001AB ")
        self.passes("adb -s emulator-5556 shell", "adb -s 127.0.0.1:5555 shell", "serialNumber = 0", "12345678901234")

    def test_signal_links(self):
        key = "CjQKIHq7Rk2mWx9TzPa4Lc8N"
        self.found("signal-link", "https://signal.gro" + "up/#" + key, "sgnl://signal.gro" + "up/#" + key, "https://signal.m" + "e/#eu/" + key * 2, "sgnl://link" + "device?uuid=x&pub_key=" + key, "signal.li" + "nk/call/#key=" + "-".join(["bcdf"] * 8), "https://signal.art/addstickers/#pack" + "_id=" + "ab" * 16 + "&pack" + "_key=" + "cd" * 32)
        self.passes("https://signal.group/#", "signal.group/#{key}", "https://signal.me/#eu/…")

    def test_pictures(self):
        gps, make = tiff(0x8825, 26, 4), tiff(0x010F, 0x41, 2)
        self.assertEqual(self.kinds(png(), "a.png"), set())
        self.assertEqual(self.kinds(png(chunk(b"eXIf", tiff(0x0112))), "a.png"), set(), "which way up isn't a secret")
        self.assertIn("picture-place", self.kinds(png(chunk(b"eXIf", gps)), "a.png"))
        self.assertIn("picture-device", self.kinds(png(chunk(b"eXIf", make)), "a.png"))
        for kind, data in ((b"tEXt", b"Comment\0hello"), (b"zTXt", b"Comment\0\0" + zlib.compress(b"hello")), (b"iTXt", b"Comment\0\1\0\0\0" + zlib.compress(b"hello")), (b"pRVt", b"x")):
            self.assertIn("picture-text", self.kinds(png(chunk(kind, data)), "a.png"))
        self.assertIn("picture-text", self.kinds(png() + b"more", "a.png"))
        jpeg = lambda *p: b"\xff\xd8" + b"".join(p) + b"\xff\xda\0\2\1\2\3\xff\0\4\xff\xd9"  # noqa: E731
        part = lambda kind, d: bytes([0xFF, kind]) + struct.pack(">H", len(d) + 2) + d  # noqa: E731
        self.assertEqual(self.kinds(jpeg(part(0xE0, b"JFIF\0" + bytes(9))), "a.jpg"), set())
        self.assertIn("picture-place", self.kinds(jpeg(part(0xE1, b"Exif\0\0" + gps)), "a.jpg"))
        self.assertIn("picture-text", self.kinds(jpeg(part(0xFE, b"by Wilma")), "a.jpg"))
        gif = lambda *p: b"GIF89a" + bytes(7) + b"".join(p) + b"\x3b"  # noqa: E731
        self.assertEqual(self.kinds(gif(b"\x21\xfe\x07gif.ski\0"), "a.gif"), set())
        self.assertIn("picture-text", self.kinds(gif(b"\x21\xfe\x05hello\0"), "a.gif"))
        webp = lambda k, d: b"RIFF\0\0\0\0WEBP" + k + struct.pack("<I", len(d)) + d  # noqa: E731
        self.assertIn("picture-place", self.kinds(webp(b"EXIF", gps + b"\0" * (len(gps) % 2)), "a.webp"))
        video = lambda *p: box(b"ftyp", b"isom\0\0\0\0") + box(b"moov", b"".join(p))  # noqa: E731
        self.assertEqual(self.kinds(video(box(b"udta", box(b"\xa9too", b"Lavf62.1"))), "a.mp4"), set())
        self.assertIn("picture-place", self.kinds(video(box(b"udta", box(b"\xa9xyz", b"+47-122/"))), "a.mp4"))
        self.assertIn("picture-device", self.kinds(video(box(b"udta", box(b"\xa9mod", b"Phone 9"))), "a.mp4"))
        # Cut short, or not what it says: no.
        for data in (png()[:-20], b"\xff\xd8\xff\xe0", b"GIF89a\1\0", video()[:-3] + b"\0\0\0\xffx", png(chunk(b"eXIf", b"junk"))):
            self.assertIn("unreadable-picture", self.kinds(data, "a.png"))

    def test_words_in_a_picture_are_read(self):
        data = png(chunk(b"zTXt", b"Comment\0\0" + zlib.compress(b"by jo" + b"@gmail.com")))
        self.assertIn("email", self.kinds(data, "a.png"))


class PrivateList(Case):
    def finds(self, value, *texts):
        self.private("nothing like it", value)
        self.commit({f"{i}.txt": t for i, t in enumerate(texts)})
        said = self.says()
        self.assertNotIn(value, said)
        for i, t in enumerate(texts):
            with self.subTest(text=t):
                self.assertIn(f"{i}.txt: a value from the private list, line 2", said)

    def test_however_its_written(self):
        name = "Wilhelmina Quux"
        self.finds(name, name, name.upper(), "x" + name.lower() + "x", name.encode("utf-16-le"), name.encode().hex(), "wilhelmina%20quux", *(base64.b64encode(b"." * n + name.encode() + b"..").decode() for n in range(3)), gzip.compress(name.encode()), png(chunk(b"pRVt", name.encode())))
        self.finds("+1 " + CELL, "+1" + CELL, CELL, "415-867" + "-5309", "(415) 867" + ".5309")
        self.finds(UUID4, UUID4.upper(), UUID4.replace("-", ""), bytes.fromhex(UUID4.replace("-", "")))
        self.finds("https://signal.gro" + "up/#CjQKIabcdefgh0123", "the key is CjQKIabcdefgh0123")

    def test_in_names_messages_and_public_files_too(self):
        self.commit({"notes/wilhelmina quux.txt": "x"})
        said = self.says()
        self.assertIn("private list, line 1", said)
        self.assertNotIn("wilhelmina", said.lower())
        self.commit({"a.txt": "x"})
        for more in ({"name": "wt/wilhelmina quux"}, {"message": "For Wilhelmina Quux"}):
            said = self.says(**more)
            self.assertIn("private list, line 1", said)
            self.assertNotIn("uux", said)
        self.assertIn("[email]", self.says(message="for jo" + AT + "gmail.com"))
        self.base = self.commit({"old.txt": "Wilhelmina Quux"})
        self.assertIn("private list, line 1", self.says(new=True), "public or not, it's said")

    def test_a_link_and_a_folder_in_a_file(self):
        self.commit({"a.txt": "x", "link": ("/Use" + "rs/wilhelmina quux/x",)})
        said = self.says()
        self.assertIn("private list, line 1", said)
        self.assertIn("[home]", said)

    def test_nothing_allows_one(self):
        self.allow = '[[text]]\nkind = "private"\nvalues = ["Wilhelmina Quux"]\nwhy = "I would like to"\n'
        self.commit({"a.txt": "x"})
        self.assertIn(public.ALLOW, self.says())
        digest = hashlib.sha256(b"Wilhelmina Quux").hexdigest()
        self.allow = f'[[file]]\npath = "a.txt"\nsha256 = "{digest}"\nkinds = {sorted(public.SAYS.keys() - {"unreadable-picture", "submodule"})}\nwhy = "all it may allow"\n'
        self.commit({"a.txt": "Wilhelmina Quux"})
        self.assertIn("private list, line 1", self.says())

    def test_a_list_that_cant_do_its_work_refuses(self):
        self.commit({"a.txt": "x"})
        self.assertEqual(self.says(), "")
        for values in (["'Wilhelmina Quux'"], ["ok here", '"quoted"'], ["ends in a blank "], ["\tx y z"], ["abc"], [""], []):
            with self.subTest(values=values):
                self.private(*values)
                said = self.says()
                self.assertIn("the private list", said)
                self.assertNotIn("Quux", said)
        self.private("Wilhelmina Quux", mode=0o644)
        self.assertIn("chmod 600", self.says())
        os.remove(self.list)
        self.assertIn("can't be read", self.says())


class Allowing(Case):
    PLACE = "47.6205, " + "-122.3493"

    def entry(self, path, kind, value, why="a made-up one, for the test"):
        return f"[[text]]\npath = \"{path}\"\nkind = \"{kind}\"\nvalues = ['{value}']\nwhy = \"{why}\"\n"

    def test_a_place_is_allowed_in_its_file_only(self):
        self.allow = self.entry("map.rs", "place", self.PLACE)
        self.assertEqual(self.kinds("at " + self.PLACE, "map.rs"), set())
        self.assertEqual(self.kinds("at 47.6205" + "0, -122.3493" + "0 and an edit", "map.rs"), set(), "zeros at the end are no other place")
        self.assertEqual(self.kinds("at " + self.PLACE + "\nand 47.6206" + ", -122.3493", "map.rs"), {"place"})
        self.assertEqual(self.kinds("at 47.6206" + ", -122.3493", "other.rs"), {"place"})
        # In another file while the first is there: just found.
        self.commit({"map.rs": self.PLACE, "other.rs": self.PLACE})
        self.assertIn("other.rs: an exact place [place]", self.says())

    def test_a_file_that_only_moved_says_so(self):
        self.allow = self.entry("old/map.rs", "place", self.PLACE)
        self.commit({"new/map.rs": "at " + self.PLACE})
        said = self.says()
        self.assertIn("new/map.rs: an exact place, allowed in old/map.rs, which is gone: if the file only moved, change its path in " + public.ALLOW, said)
        self.commit({"new/map.rs": f"at {self.PLACE} and 48.1234" + ", 11.5678"})
        self.assertNotIn("moved", self.says(), "it has another place too")

    def test_kinds_that_need_a_path(self):
        e = self.entry("map.rs", "place", self.PLACE)
        for bad in (e.replace('path = "map.rs"\n', ""), e.replace("made-up one, for the test", ""), e.replace("place", "plaice"), e + 'more = 1\n', "[[text]\n", "[other]\n", e.replace("'" + self.PLACE + "'", ""),
                    f'[[file]]\npath = "a"\nsha256 = "ab"\nkinds = ["key"]\nwhy = "a good enough reason"\n', f'[[file]]\npath = "a"\nsha256 = "{"ab" * 32}"\nkinds = ["unreadable-picture"]\nwhy = "a good enough reason"\n'):
            with self.subTest(allow=bad):
                self.allow = bad
                self.commit({"a.txt": "x"})
                self.assertIn(public.ALLOW + " can't be read", self.says())

    def test_a_file_by_its_contents(self):
        key = pem("PRIVATE" + " KEY", PKCS8)
        self.allow = f'[[file]]\npath = "k.pem"\nsha256 = "{hashlib.sha256(key.encode()).hexdigest()}"\nkinds = ["key", "random"]\nwhy = "a made-up key for a test"\n'
        self.assertEqual(self.kinds(key, "k.pem"), set())
        self.assertIn("key", self.kinds(key + "\n", "k.pem"))
        self.assertIn("email", self.kinds(key, "jo" + AT + "gmail.com"), "its name is looked at still")

    def test_a_branch_cant_allow_itself(self):
        self.commit({"a.txt": "x"})
        self.git("checkout", "-qb", "wt/x")
        self.allow = self.entry("map.rs", "place", self.PLACE)
        self.commit({"map.rs": self.PLACE})
        said = self.says("wt/x")
        self.assertIn("map.rs: an exact place", said)
        self.assertIn(public.ALLOW + ": an exact place", said, "its new entry is seen too")
        self.assertEqual(self.says("wt/x", rules="wt/x"), "", "and counts once it's main's")

    def test_proptests_own_files(self):
        cc = "cc " + NOISE[:32].hex() + " # shrinks to a = (" + self.PLACE + ")"
        at = "crates/x/proptest-regressions/map/tests.txt"
        self.assertEqual(self.kinds(lines("# Seeds for failure cases", "", cc), at), set())
        self.assertEqual(self.kinds(lines(cc, "home: " + self.PLACE), at), {"place", "random"})
        self.assertEqual(self.kinds(lines(cc), "notes.txt"), {"place", "random"})
        self.assertEqual(self.kinds(lines(cc + " jo" + AT + "gmail.com"), at), {"email"})


class Fails(Case):
    """Whatever can't be looked at is refused."""

    def test_not_files(self):
        c = self.commit({"a.txt": "x"})
        self.git("update-index", "--add", "--cacheinfo", f"160000,{c},sub")
        self.git("commit", "-qm", "x")
        self.assertIn("sub: something that isn't a file", self.says())

    def test_missing_things(self):
        self.commit({"a.txt": "x"})
        self.assertIn("nowhere has no " + public.ALLOW, self.says(rules="nowhere"))
        self.assertIn("failed", self.says("nowhere"))
        self.base = "0" * 40
        self.assertIn("failed", self.says())

    def test_a_blob_that_isnt_there(self):
        self.commit({"a.txt": "x marks"})
        b = self.git("rev-parse", "HEAD:a.txt")
        os.remove(os.path.join(self.repo, ".git/objects", b[:2], b[2:]))
        self.assertTrue(self.says())

    def test_what_git_would_show_instead_isnt_believed(self):
        """A replaced object: git show says the harmless one, a push sends
        the other."""
        self.commit({"a.txt": "Wilhelmina Quux"})
        bad = self.git("rev-parse", "HEAD:a.txt")
        self.git("replace", bad, self.git("hash-object", "-w", "--stdin", data=b"harmless"))
        self.assertEqual(self.git("show", "HEAD:a.txt"), "harmless")
        self.assertIn("private list, line 1", self.says())

    def test_the_working_files_dont_count(self):
        self.commit({"a.txt": "fine"})
        with open(os.path.join(self.repo, "a.txt"), "w") as f:
            f.write("Wilhelmina Quux")
        self.git("add", "a.txt")
        self.assertEqual(self.says(), "")

    def test_its_own_failure_is_a_no_and_says_no_value(self):
        self.commit({"a.txt": "x"})
        def broken(*_):
            raise ValueError("Wilhelmina Quux")
        old, public.entries = public.entries, broken
        self.addCleanup(setattr, public, "entries", old)
        home, public.PRIVATE = public.PRIVATE, self.list
        self.addCleanup(setattr, public, "PRIVATE", home)
        was = os.getcwd()
        os.chdir(self.repo)
        self.addCleanup(os.chdir, was)
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            self.assertEqual(public.main(["HEAD", "--base", self.base]), 1)
        self.assertIn("nothing is fit to be public", out.getvalue())
        self.assertNotIn("Quux", out.getvalue())


class History(Case):
    def test_everything_ever_public(self):
        self.commit({"a.txt": "Wilhelmina Quux"})
        self.commit({"wilhelmina quux.txt": "x"})
        c = self.commit({"b.txt": "x"}, message="Thanks, Wilhelmina Quux")
        self.commit({"b.txt": "y"})
        self.assertEqual(self.says(), "", "the tree itself is fine")
        found, n = public.history(self.repo, ["HEAD"], set(), self.list)
        said = "\n".join(found)
        self.assertEqual(len(found), 3, said)
        self.assertNotIn("uux", said)
        self.assertIn("commit " + c[:12], said)
        self.assertGreater(n, 10)
        self.assertEqual(len(public.history(self.repo, ["HEAD"], {c}, self.list)[0]), 2, "one that's known")


class TheRepositorysOwnList(unittest.TestCase):
    def test_it_names_files_that_are_here(self):
        """A file that moved or changed since it was looked at."""
        with open(os.path.join(ROOT, public.ALLOW), encoding="utf-8") as f:
            text = f.read()
        a = public.Allowed(text)
        for sha, e in a.files.items():
            if e["path"] in a.coming:
                continue
            with open(os.path.join(ROOT, e["path"]), "rb") as f:
                self.assertEqual(hashlib.sha256(f.read()).hexdigest(), sha, f"{e['path']} changed: look at it again, then change its sha256 in {public.ALLOW}")
        for kind, path in a.paths:
            if path not in a.coming:
                self.assertTrue(os.path.exists(os.path.join(ROOT, path)), f"{path} is gone: if it moved, change its path in {public.ALLOW}, else take the entry out")

    def test_only_a_file_can_be_coming(self):
        entry = '[[text]]\nkind = "words"\nvalues = ["a"]\nwhy = "long enough"\ncoming = "wt/x"\n'
        kind = next(k for k in public.SAYS if k not in public.BY_PATH and k not in ("unreadable-picture", "submodule"))
        with self.assertRaises(public.Refused):
            public.Allowed(entry.replace("words", kind))
        self.assertEqual(public.Allowed(entry.replace("words", kind) + 'path = "new.rs"\n').coming, {"new.rs"})
        binary = f'[[file]]\npath = "new.ttf"\nsha256 = "{"0" * 64}"\nkinds = ["unknown-binary"]\nwhy = "long enough"\n'
        self.assertEqual(public.Allowed(binary).coming, set())
        self.assertEqual(public.Allowed(binary + 'coming = "wt/x"\n').coming, {"new.ttf"})


if __name__ == "__main__":
    unittest.main()
