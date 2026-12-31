#!/usr/bin/env python3
"""What mustn't become public, looked for in exactly what's about to be: a git
tree, the branch name and the commit message (docs/design/ci.md, The check).
Never the working files. `./dev ci push` runs it on the tree it pushes.

  public.py [REF] --base COMMIT [--rules REF] [--new] [--name NAME] [--message TEXT]
  public.py --history REF...   the private list, looked for in all that was
                               ever public (./dev ci history, before a release)

  REF      what would be pushed (default HEAD)
  --base   the last public commit, whose objects are here (ci.py fetches it)
  --rules  whose scripts/public-allow.toml counts (default main: a branch
           can't allow itself something; `REF` itself with --rules REF)
  --new    only the files that aren't public yet; without it, the whole tree.
           The private list is looked for in the whole tree either way

Refuses keys, tokens, credentials, databases, backups, archives, apps, new
random-looking strings, e-mail addresses, phone numbers, exact places, home
folders' names, serial numbers, Signal links, what pictures and videos say
about where and with what they were made, every value in the private list
(~/.config/sigcord/public-check.txt, mode 600, one a line), and whatever it
can't read or doesn't know. A finding names the file, line and kind, never
the value.

What's allowed is in scripts/public-allow.toml, each with a reason: a file by
its contents' SHA-256, or exact strings, most only in the file they were
looked at in. Nothing allows a private value.

Tests: scripts/test_public.py (./dev test-all runs them)."""

import argparse
import base64
import collections
import hashlib
import math
import os
import re
import stat
import subprocess
import sys
import tomllib
import zlib

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.dont_write_bytecode = True
import public_pictures as pictures  # noqa: E402

ALLOW = "scripts/public-allow.toml"
PRIVATE = os.path.expanduser("~/.config/sigcord/public-check.txt")

Finding = collections.namedtuple("Finding", "path line kind value", defaults=(None,))


class Refused(Exception):
    """The check couldn't be done, so the answer is no."""


# --- git: objects only, as they are -----------------------------------------

def git(repo, *args, data=None):
    """Its output, in bytes. No replaced objects: what's read is what's pushed."""
    env = {k: v for k, v in os.environ.items() if k not in ("DEVELOPER_DIR", "SDKROOT")}
    env["GIT_NO_REPLACE_OBJECTS"] = "1"
    r = subprocess.run(["git", "-C", repo, *args], env=env, input=data, capture_output=True)
    if r.returncode:
        raise Refused(f"git {args[0]} failed")
    return r.stdout


def entries(repo, tree):
    """(mode, type, id, path as bytes) of everything in the tree."""
    for e in git(repo, "ls-tree", "-r", "-z", "--full-tree", tree).split(b"\0"):
        if e:
            meta, path = e.split(b"\t", 1)
            yield (*meta.decode().split(), path)


def blobs(repo, ids):
    """{id: contents}, a batch at a time."""
    ids = list(dict.fromkeys(ids))
    for i in range(0, len(ids), 400):
        out, at = git(repo, "cat-file", "--batch", data="\n".join(ids[i:i + 400]).encode() + b"\n"), 0
        for want in ids[i:i + 400]:
            end = out.index(b"\n", at)
            head = out[at:end].decode().split()
            if len(head) != 3 or head[0] != want or head[1] != "blob":
                raise Refused(f"object {want} can't be read")
            size = int(head[2])
            yield want, out[end + 1:end + 1 + size]
            at = end + 2 + size


# --- what bytes are ----------------------------------------------------------

# Private keys as DER, anywhere in the bytes: PKCS#8 (RSA, EC, Ed25519,
# X25519…), the same with a password, RSA's and EC's own, PKCS#12.
DER = [
    re.compile(rb"\x02\x01[\x00\x01]\x30[\x03-\x40]\x06(?:\x09\x2a\x86\x48\x86\xf7\x0d\x01\x01[\x01\x07\x0a]|\x07\x2a\x86\x48\xce\x3d\x02\x01|\x07\x2a\x86\x48\xce\x38\x04\x01|\x03\x2b\x65[\x6e-\x71])", re.S),
    re.compile(rb"\x30.{1,4}\x30.{1,3}\x06\x09\x2a\x86\x48\x86\xf7\x0d\x01\x05[\x01-\x0d]\x30", re.S),
    re.compile(rb"\x30\x82..\x02\x01[\x00\x01]\x02\x82..\x00", re.S),
    re.compile(rb"\x30(?:[\x25-\x7f]|\x81.|\x82..)\x02\x01\x01\x04[\x1c\x20\x30\x42]", re.S),
    re.compile(rb"\x02\x01\x03\x30.{1,5}\x06\x09\x2a\x86\x48\x86\xf7\x0d\x01\x07[\x01\x02]", re.S),
]
STARTS = [
    ("key", b"\xfe\xed\xfe\xed"), ("key", b"\xce\xce\xce\xce"),  # Java's keystores
    ("key", b"\0\0\0\2\0\0\0\x14"), ("key", b"\0\0\0\1\0\0\0\x14"),  # Bouncy Castle's
    ("database", b"SQLite format 3\0"), ("database", b"redb\x1a\x0a\xa9\x0d\x0a"), ("database", b"sigcord sealed1"),
    ("backup", b"signal-guilds backup 1\n"),
    ("archive", b"PK\3\4"), ("archive", b"PK\5\6"), ("archive", b"\x1f\x8b"), ("archive", b"\xfd7zXZ\0"), ("archive", b"BZh"),
    ("archive", b"7z\xbc\xaf\x27\x1c"), ("archive", b"Rar!"), ("archive", b"\x28\xb5\x2f\xfd"), ("archive", b"!<arch>\n"), ("archive", b"xar!"),
    ("program", b"\x7fELF"), ("program", b"\xcf\xfa\xed\xfe"), ("program", b"\xce\xfa\xed\xfe"), ("program", b"\xca\xfe\xba\xbe"), ("program", b"dex\n"), ("program", b"\0asm"),
]
# Found anywhere in any file: a key or database stuck inside another file.
# ([Y] is Y, and keeps this file from finding itself.)
ANYWHERE = [
    ("key", re.compile(rb"-----BEGIN (?:[A-Z0-9]+ )*PRIVATE KE[Y](?: BLOCK)?-----|---- BEGIN SSH2 ENCRYPTED PRIVATE KE[Y]|PuTTY-User-Key-Fil[e]-|openssh-key-v1\0|minisign encrypted secret ke[y]|AGE-SECRET-KE[Y]-1", re.I)),
    ("key", re.compile(rb"<key>(?:ProvisionedDevices|DeveloperCertificates|ProvisionsAllDevices)</key>")),
    ("database", re.compile(rb"SQLite format 3\0|redb\x1a\x0a\xa9\x0d\x0a")),
    ("backup", re.compile(rb"signal-guilds backup 1\n.{32}", re.S)),
]
START = re.compile(b"|".join(re.escape(start) for _, start in STARTS))
APP = re.compile(rb"AndroidManifest\.xml|BundleConfig\.pb|Payload/[^/]+\.app/")

# Files refused by their name, whatever is in them.
NAMES = re.compile(
    r"(?:^|/)(?:\.env(?:\.[^/]*)?|\.netrc|\.npmrc|\.pypirc|\.git-credentials|\.dev\.local|key\.properties|local\.properties|credentials\.json"
    r"|google-services\.json|GoogleService-Info\.plist|id_(?:rsa|dsa|ecdsa|ed25519)|update-ed25519[^/]*|public-check\.txt"
    r"|[^/]+\.(?:jks|keystore|bks|p12|pfx|p8|key|ppk|kdbx|mobileprovision|provisionprofile|sgbackup|redb|sqlite3?|db|apk|apks|aab|ipa|dmg|pkg|dSYM))$", re.I)


def is_key_bytes(data):
    return b"\x30" in data and any(r.search(data) for r in DER)


def bytes_kinds(data, text=False):
    """The kinds of thing these bytes are, or have in them, by content. In a
    text, what's in it is found by the line (Check.blob)."""
    out = {kind for kind, start in STARTS if data.startswith(start)} if START.match(data) else set()
    if "archive" in out and APP.search(data):
        out.add("app")
    if data[257:262] == b"ustar":
        out.add("archive")
    if data[-512:-508] == b"koly":
        out.add("archive")
    return out if text else out | {kind for kind, r in ANYWHERE if r.search(data)}


def packed(data):
    """What's in a gzip file, None if it isn't one or can't be read."""
    if data[:2] != b"\x1f\x8b":
        return None
    try:
        d = zlib.decompressobj(31)
        out = d.decompress(data, pictures.MOST)
        return out if d.eof and not d.unused_data else None
    except zlib.error:
        return None


def as_text(data):
    """The text, or None if these bytes aren't text."""
    for bom, codec in ((b"\xff\xfe", "utf-16"), (b"\xfe\xff", "utf-16"), (b"", "utf-8")):
        if data.startswith(bom):
            try:
                text = data.decode(codec)
            except UnicodeDecodeError:
                return None
            return None if "\0" in text else text
    return None


# --- what text says ----------------------------------------------------------

def nanp_fiction(digits):
    """North America's 555-0100 to 0199, kept for fiction, and the area code
    555, which is nobody's."""
    d = digits[1:] if len(digits) == 11 and digits[0] == "1" else digits
    return len(d) == 10 and (d[:3] == "555" or d[3:8] == "55501")


def nobodys(digits):
    """A bare number that can't be a phone's: made up, for fiction, or not
    of a length its first digits have (1 is North America's, 11 in all)."""
    d = digits
    if len(set(d)) < 4 or d in "01234567890123456789" or d in "98765432109876543210":
        return True
    if d[0] == "1" or len(d) == 10 and d[0] != "0":
        d = d[1:] if d[0] == "1" else d
        return len(d) != 10 or not re.fullmatch(r"[2-9]\d\d[2-9]\d{6}", d) or nanp_fiction(d)
    return bool(UK_FICTION.fullmatch(re.sub(r"^0", "44", d)))


# Ofcom's numbers for drama.
UK_FICTION = re.compile(r"44(?:7700900|2079460|1632960|1134960|1144960|1154960|1164960|1174960|1184960|1214960|1314960|1414960|1514960|1614960|1914980|2890180|2920180|8081570|9098790|3069990)\d+")


def phone(m):
    n = m[0].replace("%2B", "+").removeprefix("tel:")
    d = re.sub(r"\D", "", n)
    if n[0] != "+":
        return not nanp_fiction(d)
    if not 8 <= len(d) <= 15 or d[0] == "0" or len(set(d)) < 3 or re.match(r"\+\d+\.\d+[+-]", n):
        return False  # the last is a place (ISO 6709), found as one
    if d[0] == "1":
        return len(d) == 11 and not nanp_fiction(d)
    return not UK_FICTION.fullmatch(d)


# Names nobody can have (RFC 2606 and 6761), and pictures' names
# (Icon-20x20@2x.png), which look like addresses.
NOBODY = re.compile(r"(?:^|\.)(?:example(?:\.(?:com|net|org))?|test|invalid|localhost)$|^\d+(?:\.\d+)?x\.(?:png|jpe?g|webp|gif)$", re.I)


def email(m):
    # this@Outer.field is Kotlin.
    return not NOBODY.search(m[2]) and not re.fullmatch(r"(?:this|super|return)@.*", m[1])


def place(m):
    """Exact to about ten metres: four decimals or more in one of the two,
    zeros at the end not counted (tests are full of 37.7700)."""
    n = [abs(float(g)) for g in m.groups()]
    # Within a degree of 0, 0 there's only sea: fractions, not places.
    return any(re.search(r"\.\d*[1-9]$", g.rstrip("0")) and len(g.rstrip("0").split(".")[1]) >= 4 for g in m.groups() if "." in g) and (
        len(n) == 1 or min(n) <= 90 and max(n) <= 180 and max(n) >= 1)


def spot(m):
    """A place as the allow list spells it: 37.802, -122.4477."""
    return ", ".join(repr(float(g)) for g in m.groups())


def luhn(m):
    d = [int(c) for c in m[1]][::-1]
    return sum(d[::2]) + sum(sum(divmod(2 * x, 10)) for x in d[1::2]) and (sum(d[::2]) + sum(sum(divmod(2 * x, 10)) for x in d[1::2])) % 10 == 0


NUM = r"(-?\d{1,3}\.\d{3,})"
# (kind, what a file must have in it to be worth the regex (lower case), regex,
# a second look at a match or None). A match's value, for the allow list, is
# its group 1, else all of it; a place's is spot()'s.
RULES = [
    ("token", "", re.compile(
        r"\b(?:gh[pousr]_[A-Za-z0-9]{30,}|github_pat_\w{40,}|glpat-[\w-]{20,}|(?:AKIA|ASIA)[0-9A-Z]{16}|AIza[\w-]{35}|ya29\.[\w-]{30,}|GOCSPX-[\w-]{20,}|1//0[\w-]{30,}"
        r"|xox[abeoprs]-[\w-]{10,}|xapp-\d-[\w-]{20,}|(?:sk|rk)_(?:live|test)_\w{16,}|whsec_[A-Za-z0-9+/]{20,}|SG\.[\w-]{16,}\.[\w-]{30,}|npm_[A-Za-z0-9]{30,}|pypi-AgE[\w-]{30,}|cio[A-Za-z0-9]{32}\b"
        r"|sk-(?:ant-|proj-|svcacct-)?[\w-]{32,}|hf_[A-Za-z0-9]{30,}|\d{8,10}:AA[\w-]{32,}|[ps]k\.eyJ[\w-]{20,}\.[\w-]{10,}|eyJ[\w-]{10,}\.eyJ[\w-]{10,}\.[\w-]{10,}"
        r"|do[opr]_v1_[0-9a-f]{40,}|tskey-[\w-]{16,}|[MNO][\w-]{23,27}\.[\w-]{6}\.[\w-]{27,}|lin_api_\w{30,}|secret_\w{40,}|ntn_\w{40,}|glsa_\w{30,}|dckr_pat_[\w-]{20,}|AQ\.[\w-]{30,})")),
    ("token", "", re.compile(r"hooks\.slack\.com/services/T\w+/B\w+/\w+|discord(?:app)?\.com/api/(?:v\d+/)?webhooks/\d+/[\w-]{20,}", re.I)),
    ("token", "://", re.compile(r"\b[a-z][a-z0-9+.-]*://([^\s/:@'\"<>{}$()]+:[^\s/@'\"<>{}$()]{3,})@[\w.-]+")),
    ("token", "earer", re.compile(r"\bBearer ([A-Za-z0-9._~+/-]{20,}=*)")),
    ("credentials", "service_account", re.compile(r"[\"']type[\"']\s*:\s*[\"']service_account[\"']")),
    ("credentials", "private_key", re.compile(r"[\"']private_key(?:_id)?[\"']\s*:\s*[\"']([^\"'\s]{8,})")),
    ("credentials", "secret", re.compile(r"[\"']?(?:client_secret|clientSecret|aws_secret_access_key|refresh_token|secret_key)[\"']?\s*[:=]\s*[\"']?([\w/+.-]{16,})", re.I)),
    ("credentials", "password", re.compile(r"^\s*(?:storePassword|keyPassword|MYAPP_\w*PASSWORD)(?![=\s]*\w+\.\w+[ \t]*$)[ \t]*[= ][ \t]*([^\s=]\S*)", re.M)),
    ("email", "@", re.compile(r"(?<![\w.%+/-])((?:[\w][\w.%+-]*)@((?:[A-Za-z0-9](?:[A-Za-z0-9-]*[A-Za-z0-9])?\.)+[A-Za-z]{2,}))(?![\w@])"), email),
    ("phone", "", re.compile(r"(?<![\w+./-])(?:\+|%2B)\d{1,3}(?:[ .()-]{0,2}\d){7,13}(?![\w.]*\d)"), phone),
    ("phone", "", re.compile(r"(?<![\w.+/-])\(?[2-9]\d\d\)?[ .-][2-9]\d\d[ .-]\d{4}(?![\w.-]*\d)"), phone),
    ("phone", "tel:", re.compile(r"\btel:(\+?[\d-]{7,})"), phone),
    # Without a + or gaps: alone in quotes, or after a word that says so.
    ("phone", "", re.compile(r"(?<=[\"'`])(\d{10,15})(?=\\?[\"'`])"), lambda m: not nobodys(m[1])),
    ("phone", "", re.compile(r"(?:(?:phone|number|\btel|e164|mobile|\bsms|\bcall(?:er|s)?|contact|sender|recipient)\w{0,12}|\b(?:from|to))\\?[\"'`]?\s{0,2}(?:[:=(,]|is|at)?\s{0,2}(?:Some\()?\\?[\"'`]?(\d{10,15})(?!\w|\.\d)", re.I), lambda m: not nobodys(m[1])),
    ("place", ".", re.compile(r"(?<![\w.])" + NUM + r"(?:f(?:32|64)?)?[\"')\]]*\s{0,3}(?:[,;/ :]|%2C)\s{0,3}(?:[\"']?\w{1,12}[\"']?\s*[:=(]\s*)?[\"']?" + NUM + r"(?![\w.]*\d)"), place),
    ("place", ".", re.compile(r"(?<![\w.])([+-]\d{2}(?:\d\d){0,2}\.\d{3,})([+-]\d{3}(?:\d\d){0,2}\.\d{3,})"), place),
    ("place", "lat", re.compile(r"\b(?:lat|latitude)(?:_?e7)?[\"']?\s*[:=(]+\s*[\"']?(-?\d{1,2}\.\d{4,}|-?\d{8,9})\b", re.I), lambda m: "." not in m[1] or place(m)),
    ("home", "users", re.compile(r"(?:(?<![\w.])|(?<=file://))(/Users/(?!Shared\b)[\w.-]+)")),
    ("home", "home/", re.compile(r"(?:(?<![\w.}\])*~-])|(?<=file://))(/home/[\w.-]+)")),
    ("home", "users", re.compile(r"\b([A-Za-z]:\\{1,2}Users\\{1,2}(?!Public\b)[\w.-]+)")),
    # A Pixel's and a Samsung's serial numbers, an iPhone's and Mac's ids.
    ("serial", "", re.compile(r"(?<![\w/+=-])((?=[A-Z]*\d{3})(?=\d+[A-Z])\d{4,5}[A-Z0-9]{6,8}\d{0,3}[0-9A-Z]?|R[0-9A-Z]{2}[A-Z]\d{2}[0-9A-Z]{5})(?![\w/+=-])"), lambda m: 11 <= len(m[1]) <= 14 and len(re.findall(r"[A-Z]", m[1])) >= 3),
    ("serial", "0000", re.compile(r"\b(0000[0-9A-Fa-f]{4}-[0-9A-Fa-f]{16})\b")),
    ("serial", "serial", re.compile(r"\b(?:ro\.serialno|(?:device|hardware)?[ _-]?serial(?:[ _-]?(?:no|number))?)\b[\"']?\s*[:=]\s*[\"']?((?=\w*\d)[0-9A-Z]{8,20})\b", re.I)),
    ("serial", "adb", re.compile(r"\badb[\"']?,?\s+[\"']?-s[\"']?,?\s+[\"']?((?!emulator-|127\.0\.0\.1|localhost)(?=[\w.:-]*\d)[\w.:-]{6,})")),
    ("serial", "imei", re.compile(r"\bimei\W{1,6}(\d{15})\b", re.I), luhn),
    ("signal-link", "signal.group", re.compile(r"((?:signal\.group|signal\.group/)/?#[A-Za-z0-9_-]{16,})")),
    ("signal-link", "signal.me", re.compile(r"(signal\.me/?#(?:eu/[A-Za-z0-9_-]{32,}|p/\+\d{8,}))")),
    ("signal-link", "pub_key", re.compile(r"((?:linkdevice|tsdevice:)[^\s\"'<>]*pub_key=[A-Za-z0-9_%+/-]{20,})")),
    ("signal-link", "signal.link", re.compile(r"(signal\.link/call/?#[\w=&]*key=(?:[bcdfghkmnpqrstxz]{4}-){7}[bcdfghkmnpqrstxz]{4})")),
    ("signal-link", "pack_key", re.compile(r"(pack_id=[0-9a-f]{32}&(?:amp;)?pack_key=[0-9a-f]{64})")),
]

# Random-looking strings: 32 or more hex digits, or 24 or more letters of
# base64's two cases and digits mixed as chance mixes them, not as names are.
WORD = re.compile(r"[A-Za-z0-9+/_-]{24,}={0,2}")
HEX = re.compile(r"[0-9a-fA-F]{32,}")
UUID = re.compile(r"[0-9a-fA-F]{8}(?:-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}")
# A random UUID (version 4), as a Signal account's id is.
ID = re.compile(r"(?<![0-9a-f])[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}(?![0-9a-f])", re.I)
ARRAY = re.compile(r"(?:\b(?:0x[0-9a-fA-F]{1,2}|\d{1,3})(?:u8)?\s*,\s*){15,}(?:0x[0-9a-fA-F]{1,2}|\d{1,3})\b")
# 16 bytes or more in hex with something between them: ab:cd:…, ab cd …,
# \\xab\\xcd…, abcd ef01 ….
APART = re.compile(r"(?<![\w:-])(?:(?:[0-9a-fA-F]{2}(?::|-|,? {1,2}|\s*\n\s*)){15,}[0-9a-fA-F]{2}|(?:[0-9a-fA-F]{4}(?::|-| |\s*\n\s*)){7,}[0-9a-fA-F]{4}|(?:\\x[0-9a-fA-F]{2}(?:\\?\s*\n\s*)?){16,})(?![\w:-])")

# Where a random-looking string is a public checksum or commit by the file's
# own format, and nothing else can be: lock files, and actions' pins.
CHECKSUMS = [
    (re.compile(r"(?:^|/)Cargo\.lock$"), re.compile(r'^(?:checksum = "[0-9a-f]{64}"|source = "git\+https://[^"#]*(?:#[0-9a-f]{40})?")$', re.M)),
    (re.compile(r"(?:^|/)pubspec\.lock$"), re.compile(r'^ +(?:sha256|resolved-ref|ref): "?[0-9a-f]{40,64}"?$', re.M)),
    (re.compile(r"(?:^|/)Podfile\.lock$"), re.compile(r"^(?:  \S+|PODFILE CHECKSUM): [0-9a-f]{40}$", re.M)),
    (re.compile(r"(?:^|/)flake\.lock$"), re.compile(r'^ +"(?:narHash": "sha256-[A-Za-z0-9+/=]{44}|rev": "[0-9a-f]{40})",?$', re.M)),
    (re.compile(r"^\.github/workflows/[^/]+\.yml$"), re.compile(r"^ +(?:- )?uses: [\w./-]+@[0-9a-f]{40}(?: #.*)?$", re.M)),
]


def bits(s):
    n = len(s)
    return -sum(c / n * math.log2(c / n) for c in collections.Counter(s).values())


def random_looking(s):
    core = s.rstrip("=")
    if HEX.fullmatch(core):
        return bits(core.lower()) > 3
    if len(core) < 24 or not (re.search(r"[A-Z]", core) and re.search(r"[a-z]", core) and re.search(r"\d", core)):
        # One case and digits (base32, base36): longer, to tell.
        return len(core) >= 32 and bool(re.fullmatch(r"[a-z0-9]+|[A-Z0-9]+", core)) and len(re.findall(r"\d", core)) >= 4 and bits(core) > 3.8
    # Names have runs of small letters; chance rarely makes one of three.
    runs = sum(len(r) for r in re.findall(r"[a-z]{3,}", core))
    return bits(core) > 3.9 and runs / len(core) < 0.4


def made_up(uuid):
    """Whether a UUID is plainly a made-up one: few different digits, or most
    of them following the one or two before by the same step (0123…,
    1a2b3c…). One in ten thousand real ones looks like that."""
    d = [int(c, 16) for c in uuid.replace("-", "")]
    del d[16], d[12]  # the version and the variant
    if len(set(d)) <= 8:
        return True
    return any(max(collections.Counter((b - a) % 16 for a, b in zip(d, d[lag:])).values()) >= 10 for lag in (1, 2))


def ids(text):
    """(where, UUID) of each random UUID that isn't plainly made up."""
    for m in ID.finditer(text):
        if not made_up(m[0]):
            yield m.start(), m[0]


def random_strings(path, text):
    """(where, string) of each random-looking string that isn't a lock
    file's checksum. UUIDs are ids()'s."""
    for m in APART.finditer(text):
        h = re.sub(r"\\x|[^0-9a-fA-F]", "", m[0]).lower()
        if re.search(r"[a-f]", h) and re.search(r"\d", h) and bits(h) > 3:
            yield m.start(), m[0]
    if not re.search(r"[A-Za-z0-9+/_-]{24}|(?:\d{1,3}(?:u8)?\s*,\s*){15}|0x[0-9a-fA-F]{1,2}\s*,", text):
        return
    known = [m.span() for name, line in CHECKSUMS if name.search(path) for m in line.finditer(text)]
    for m in WORD.finditer(text):
        whole = m[0]
        # The hex inside a longer word (a name, a path, a URL), and the parts
        # of a path, each by itself.
        parts = [(m.start() + h.start(), h[0]) for h in HEX.finditer(whole)] or [(m.start(), whole)]
        if len(parts) == 1 and parts[0][1] == whole and "/" in whole and not random_looking(whole):
            parts, at = [], m.start()
            for p in whole.split("/"):
                parts.append((at, p))
                at += len(p) + 1
        for at, s in parts:
            if random_looking(s) and not UUID.search(s) and not any(a <= at < b for a, b in known):
                yield at, s
    for m in ARRAY.finditer(text):
        values = [int(v, 0) for v in re.findall(r"0x[0-9a-fA-F]+|\d+", m[0].replace("u8", ""))]
        head = values[:32]
        # A table goes up, or repeats; a key doesn't.
        ups = sum(b > a for a, b in zip(head, head[1:]))
        n = len(head)
        if max(values) < 256 and len(set(head)) >= 0.8 * n and max(head) > 127 and n / 4 <= ups <= 3 * n / 4:
            yield m.start(), m[0]


def fresh(path, data, text):
    """(kind, where, string) of what's only fine if it's public already.
    `text`: the data's, None if it isn't text."""
    if text is None:
        for inner in (data, packed(data) or b""):
            yield from (("id", 0, s) for _, s in ids(printed(inner)))
        return
    yield from (("random", at, s) for at, s in random_strings(path, text))
    yield from (("id", at, s) for at, s in ids(text))
    for at, inner in decoded(text):
        yield from (("id", at, s) for _, s in ids(printed(inner)))


def proptest(path, text):
    """A file proptest writes the tries that failed to, each a random seed
    and random values: its folder, and nothing but its lines."""
    return bool(re.search(r"(?:^|/)proptest-regressions/[^\n]+\.txt$|\.proptest-regressions$", path)) and all(
        re.fullmatch(r"(?:#.*|cc [0-9a-f]{64}(?: # shrinks to .*)?)?", line) for line in text.split("\n"))


def key_file(text):
    """Our update key's own format (apps/desktop/src/updates/key.rs): one
    line of base64, 32 bytes, and comments."""
    lines = [x.strip() for x in text.splitlines() if x.strip() and not x.strip().startswith("#")]
    if len(lines) != 1 or not re.fullmatch(r"[A-Za-z0-9+/]{43}=", lines[0]):
        return False
    return len(base64.b64decode(lines[0])) == 32


def printed(data):
    """Bytes as text, what isn't ASCII left out: for looking in what base64,
    hex or a binary file holds."""
    return data.decode("ascii", errors="replace")


# What to look for in what base64 and hex hold: not places and serials, only
# digits and capitals. In a picture's or video's own bytes, megabytes of
# them, chance spells short things too: only what's long. (What a picture
# says in words is read as words.)
INSIDE = ("token", "credentials", "email", "phone", "home", "signal-link")
SECRETS = ("token", "credentials", "signal-link")


def decoded(text):
    """(where, bytes) of the base64 and hex in a text, wrapped over lines too."""
    for m in APART.finditer(text):
        yield m.start(), bytes.fromhex(re.sub(r"\\x|[^0-9a-fA-F]", "", m[0]))
    for m in ARRAY.finditer(text):
        values = [int(v, 0) for v in re.findall(r"0x[0-9a-fA-F]+|\d+", m[0].replace("u8", ""))]
        if max(values) < 256:
            yield m.start(), bytes(values)
    for m in re.finditer(r"[A-Za-z0-9+/_-]{16,}={0,2}(?:(?:\\n|\s)+[A-Za-z0-9+/_-]{16,}={0,2})*", text):
        if not (re.search(r"\d", m[0]) and re.search(r"[A-Za-z]", m[0])):
            continue
        s = re.sub(r"\\n|\s", "", m[0])
        for t in {s, m[0].split()[0]}:
            if re.fullmatch(r"(?:[0-9a-fA-F]{2})+", t):
                yield m.start(), bytes.fromhex(t)
            t = t.rstrip("=").replace("-", "+").replace("_", "/")
            t = t[:len(t) - (len(t) % 4 == 1)]
            yield m.start(), base64.b64decode(t + "=" * (-len(t) % 4))


# --- the private list --------------------------------------------------------

class Private:
    """The private list's values, as they might be written: another case,
    UTF-16, base64, hex, percent signs, a number with other punctuation, a
    link's key without its host."""

    def __init__(self, path=PRIVATE):
        try:
            s = os.stat(path)
            if s.st_mode & (stat.S_IRWXG | stat.S_IRWXO) or s.st_uid != os.getuid():
                raise Refused("the private list can be read by others: chmod 600 it")
            with open(path, encoding="utf-8") as f:
                lines = f.read().splitlines()
        except (OSError, UnicodeDecodeError) as e:
            raise Refused(f"the private list can't be read ({type(e).__name__})") from None
        self.plain, self.exact, self.loose = [], [], []
        for n, value in enumerate(lines, 1):
            if not value:
                continue
            # Looked for with its quotes, a value is never found: once six
            # of twelve lines were like that, and the check said all was well.
            if re.search(r"^[\s'\"`]|[\s'\"`]$", value):
                raise Refused(f"the private list's line {n} begins or ends with a quote or a blank, so it can't match: write the value alone")
            if len(value) < 4:
                raise Refused(f"the private list's line {n} is too short to look for")
            self.add(n, value)
        if not self.plain:
            raise Refused("the private list is empty")

    def add(self, n, value):
        forms = {value}
        if "#" in value and len(value.split("#", 1)[1]) >= 12:
            forms.add(value.split("#", 1)[1])
        if UUID.fullmatch(value):
            forms.add(value.replace("-", ""))
            self.exact.append((n, bytes.fromhex(value.replace("-", ""))))
        for f in forms:
            low = f.lower()
            raw = f.encode()
            self.plain += [(n, low.encode()), (n, low.encode("utf-16-le")), (n, raw.hex().encode())]
            self.plain.append((n, re.sub(r"[^a-z0-9._~-]", lambda c: "".join(f"%{b:02x}" for b in c[0].encode()), low).encode()))
            # base64 of it, wherever in the encoded text it begins.
            for skip in range(3):
                whole = base64.b64encode(b"\0" * skip + raw).decode()
                part = whole[-(-skip * 8 // 6):len(whole) - (4 if (skip + len(raw)) % 3 else 0)]
                if len(part) >= 8:
                    self.exact += [(n, part.encode()), (n, part.replace("+", "-").replace("/", "_").encode())]
        digits = re.sub(r"\D", "", value)
        if len(digits) >= 7 and re.fullmatch(r"[\d\s()+./-]+", value):
            for d in {digits, digits[1:] if len(digits) == 11 and digits[0] == "1" else digits}:
                self.loose.append((n, re.compile((r"(?<!\d)" + r"[\s().\-/]{0,3}".join(d) + r"(?!\d)").encode())))

    def lines(self, data):
        """(the list's line, where) for each value in these bytes."""
        low = data.lower()
        out = {}
        for n, v in self.plain:
            if (at := low.find(v)) >= 0:
                out.setdefault(n, at)
        for n, v in self.exact:
            if (at := data.find(v)) >= 0:
                out.setdefault(n, at)
        for n, r in self.loose:
            if m := r.search(data):
                out.setdefault(n, m.start())
        return sorted(out.items())

    def hide(self, text):
        """A file's name or a branch's, fit to print."""
        data = text.encode()
        for n, v in self.plain + self.exact:
            i = data.lower().find(v.lower())
            if i >= 0:
                data = data[:i] + b"***" + data[i + len(v):]
        for n, r in self.loose:
            data = r.sub(b"***", data)
        return data.decode(errors="replace")


# --- what's allowed ----------------------------------------------------------

# What only counts in the file it was looked at in: the same place or number
# in another file may be somebody's.
BY_PATH = {"place", "phone", "serial", "signal-link", "id", "random"}


class Allowed:
    """scripts/public-allow.toml: [[file]] is a key, archive or other binary,
    by its path's contents; [[text]] is strings of one kind, in one file or,
    for kinds not in BY_PATH, in any. [[known]] is for history() alone."""

    def __init__(self, text):
        self.files, self.strings, self.paths, self.known = {}, set(), collections.defaultdict(set), set()
        self.coming = set()
        try:
            t = tomllib.loads(text)
            if set(t) - {"file", "text", "known"}:
                raise ValueError
            for e in t.get("known", []):
                if set(e) != {"object", "why"} or not re.fullmatch(r"[0-9a-f]{40}", e["object"]):
                    raise ValueError
                self.known.add(e["object"])
            for e in t.get("file", []):
                if set(e) - {"coming"} != {"path", "sha256", "kinds", "why"} or not re.fullmatch(r"[0-9a-f]{64}", e["sha256"]):
                    raise ValueError
                self.sound(e, e["kinds"])
                self.files[e["sha256"]] = e
                if "coming" in e:
                    self.coming.add(e["path"])
            for e in t.get("text", []):
                if set(e) - {"path", "coming"} != {"kind", "values", "why"} or not e["values"] or not all(isinstance(v, str) and v for v in e["values"]):
                    raise ValueError
                self.sound(e, [e["kind"]])
                if "path" not in e and (e["kind"] in BY_PATH or "coming" in e):
                    raise ValueError
                self.strings |= {(e.get("path"), e["kind"], v) for v in e["values"]}
                if "path" in e:
                    self.paths[e["kind"], e["path"]] |= set(e["values"])
                if "coming" in e:
                    self.coming.add(e["path"])
        except (tomllib.TOMLDecodeError, ValueError, TypeError, KeyError):
            raise Refused(f"{ALLOW} can't be read, or an entry in it isn't as its first lines say") from None

    @staticmethod
    def sound(e, kinds):
        # A private value has no kind to allow; what can't be read, neither.
        if not kinds or not set(kinds) <= set(SAYS) - {"unreadable-picture", "submodule"} or len(e["why"]) < 10:
            raise ValueError

    def allows(self, sha, f):
        e = self.files.get(sha)
        if e and f.kind in e["kinds"]:
            return True
        if f.value is None:
            return False
        return (None, f.kind, f.value) in self.strings or (f.path, f.kind, f.value) in self.strings

    def without(self, text):
        """The list itself, which is in the tree too, less what it allows. A
        branch's own new entry stays, and is found."""
        for v in sorted({v for _, _, v in self.strings}, key=len, reverse=True):
            text = text.replace(f"'{v}'", "''").replace(f'"{v}"', '""')
        for i in self.known | set(self.files):
            text = text.replace(i, "")
        return text

    def moved_from(self, kind, values, tree):
        """The file these values of a new one are allowed in, if it's gone."""
        return next((p for (k, p), had in sorted(self.paths.items()) if k == kind and p not in tree and values <= had), None)


# --- the check ---------------------------------------------------------------

class Check:
    def __init__(self, repo, base, allow, private):
        """`base`: the last public commit. `allow`: public-allow.toml's text."""
        self.repo, self.base, self.private, self.moved = repo, base, private, {}
        self.allowed = Allowed(allow)

    def words(self, path, text, only=None):
        """What a text says that it mustn't (not the random strings)."""
        low = text.lower()
        for rule in RULES:
            kind, has, regex = rule[:3]
            if only and kind not in only or has.lower() not in low:
                continue
            for m in regex.finditer(text):
                if len(rule) < 4 or rule[3](m):
                    value = m[0] if not regex.groups else spot(m) if kind == "place" else m[1]
                    yield Finding(path, text.count("\n", 0, m.start()) + 1, kind, value)

    def private_in(self, path, data, text=True):
        for n, at in self.private.lines(data):
            yield Finding(path, data.count(b"\n", 0, at) + 1 if text else 0, "private", None), n

    def blob(self, path, data, text):
        """Everything found in one file, but private values. `text`: the
        data's, None if it isn't text."""
        if NAMES.search(path):
            yield Finding(path, 0, "name")
        for kind in sorted(bytes_kinds(data, text is not None)):
            yield Finding(path, 0, kind)
        if text is not None:
            # Code that reads or writes keys has a key's first line too, so
            # that line can be allowed; the key itself is found below by what
            # its base64 says.
            for kind, r in ANYWHERE:
                for m in re.finditer(r.pattern.decode("latin-1"), text, r.flags & (re.I | re.S)):
                    value = m[0] + text[m.end():m.end() + 8].split("\n", 1)[0]
                    yield Finding(path, text.count("\n", 0, m.start()) + 1, kind, value)
            if key_file(text):
                yield Finding(path, 0, "key")
            yield from self.words(path, text)
            # What's packed in base64 or hex is allowed by its own checksum.
            # What it says is read in one go, a line for each: by itself, each
            # of a hundred thousand names that could be base64 took a minute.
            starts, said = [], []
            for at, inner in decoded(text):
                starts.append(at)
                said.append(printed(inner).replace("\n", " "))
                kinds = {k for k in bytes_kinds(inner) if k in ("key", "database", "backup")} | ({"key"} if is_key_bytes(inner) else set())
                for kind in sorted(kinds):
                    yield Finding(path, text.count("\n", 0, at) + 1, kind, "sha256:" + hashlib.sha256(inner).hexdigest())
            for f in self.words(path, "\n".join(said), INSIDE):
                yield f._replace(line=text.count("\n", 0, starts[f.line - 1]) + 1)
            return
        if is_key_bytes(data[:4096]):
            yield Finding(path, 0, "key")
        yield from self.words(path, printed(data), SECRETS)
        inner = packed(data)
        if inner is not None:
            for kind in sorted(bytes_kinds(inner)):
                yield Finding(path, 0, kind)
            yield from self.words(path, printed(inner), SECRETS if as_text(inner) is None else INSIDE)
        try:
            seen = pictures.findings(data)
        except pictures.Unreadable:
            yield Finding(path, 0, "unreadable-picture")
            return
        if seen is None:
            if not bytes_kinds(data):
                yield Finding(path, 0, "unknown-binary")
            return
        for kind, _ in seen[0]:
            yield Finding(path, 0, kind)
        for t in seen[1]:
            yield from self.words(path, t.decode("latin-1"))

    def strings(self, text, where):
        """What a branch's name or a commit's message says."""
        found = [f for f in self.words(where, text) if not self.allowed.allows(None, f)]
        found += [Finding(where, 1, kind) for kind, _, _ in fresh(where, b"", text)]
        return found + [(f, n) for f, n in self.private_in(where, text.encode())]

    def tree(self, tree, new=False):
        """What's found in a tree: (Finding or (Finding, private line), …),
        and how many files were looked at. `new`: public files are read only
        for private values."""
        repo, allows = self.repo, self.allowed.allows
        base = {i: p for _, t, i, p in entries(repo, self.base) if t == "blob"}
        public = set()
        if new:
            public = {line.split()[0].decode() for line in git(repo, "rev-list", "--objects", "--no-object-names", self.base).splitlines()}
        found, paths, randoms, sums = [], collections.defaultdict(list), [], set()
        for mode, kind, i, raw in entries(repo, tree):
            try:
                path = raw.decode()
            except UnicodeDecodeError:
                raise Refused("a file's name isn't text") from None
            if kind != "blob" or mode not in ("100644", "100755", "120000"):
                found.append(Finding(path, 0, "submodule"))
                continue
            found += [(Finding(path, 0, "private"), n) for n, _ in self.private.lines(raw)]
            found += [f._replace(line=0) for f in self.words(path, path) if not self.allowed.allows(None, f)]
            paths[i].append(path)
        for i, data in blobs(repo, paths):
            sha = hashlib.sha256(data).hexdigest()
            sums |= {sha, i}
            inner, text = packed(data), as_text(data)
            if text is not None and ALLOW in paths[i]:
                text = self.allowed.without(text)
            for path in paths[i]:
                found += self.private_in(path, data, text is not None)
                if inner is not None:
                    found += self.private_in(path, inner, False)
                if i in public:
                    continue
                tries = ("place", "random") if text is not None and proptest(path, text) else ()
                found += [f for f in self.blob(path, data, text) if f.kind not in tries and not allows(sha, f)]
                if i not in base:
                    randoms += [(kind, path, text.count("\n", 0, at) + 1 if text else 0, s, sha) for kind, at, s in fresh(path, data, text) if kind not in tries]
        # A random-looking string or id is new unless the public tree has it,
        # or it names a file of this tree.
        want = {r[3] for r in randoms} - sums
        if want:
            for i, data in blobs(repo, base):
                want -= {s for s in want if s.encode() in data}
        for kind, path, line, s, sha in randoms:
            f = Finding(path, line, kind, s)
            if s in want and not allows(sha, f):
                found.append(f)
        # A file that only moved is still refused, but says so.
        names = {p for ps in paths.values() for p in ps}
        groups = collections.defaultdict(set)
        for f in found:
            if isinstance(f, Finding) and f.kind in BY_PATH and f.value and f.line:
                groups[f.path, f.kind].add(f.value)
        self.moved = {at: was for at, values in groups.items() if (was := self.allowed.moved_from(at[1], values, names))}
        return found, sum(map(len, paths.values()))


SAYS = {
    "key": "a private key, or a file that holds one",
    "token": "a service's token or password",
    "credentials": "an account's credentials",
    "database": "a database",
    "backup": "a sigcord backup",
    "archive": "an archive",
    "app": "a built app",
    "program": "a built program",
    "random": "a new random-looking string",
    "id": "a new random UUID, as a Signal account's id is",
    "email": "an e-mail address",
    "phone": "a phone number",
    "place": "an exact place",
    "home": "a home folder with its owner's name",
    "serial": "a device's serial number",
    "signal-link": "a Signal link with its key",
    "picture-place": "a picture or video that says where it was made",
    "picture-device": "a picture or video that says what made it",
    "picture-text": "a picture or video with words in it",
    "unreadable-picture": "a picture that can't be read",
    "unknown-binary": "a binary file of no known kind",
    "name": "a file whose name is one for keys, secrets, data or apps",
    "submodule": "something that isn't a file",
}


def report(found, private, moved={}):
    """Lines to print, by file and kind. Never a value."""
    by = collections.defaultdict(set)
    for f in found:
        f, n = f if isinstance(f, tuple) and not isinstance(f, Finding) else (f, None)
        says = f"a value from the private list, line {n}" if n else SAYS[f.kind]
        if (f.path, f.kind) in moved:
            says += f", allowed in {private.hide(moved[f.path, f.kind])}, which is gone: if the file only moved, change its path in {ALLOW}"
        by[private.hide(f.path), f"{says} [{f.kind}]"].add(f.line)
    out = []
    for (path, says), lines in sorted(by.items()):
        lines = sorted(x for x in lines if x)
        at = f" (line {', '.join(map(str, lines[:12]))}{f' and {len(lines) - 12} more' if len(lines) > 12 else ''})" if lines else ""
        out.append(f"  {path}: {says}{at}")
    return out


def check(repo, ref, base, rules, new=False, name="", message="", private=PRIVATE):
    """The tree that passed, by id. Raises Refused, saying what was found."""
    tree = git(repo, "rev-parse", "--verify", f"{ref}^{{tree}}").decode().strip()
    git(repo, "rev-parse", "--verify", f"{base}^{{commit}}")
    try:
        allow = git(repo, "show", f"{rules}:{ALLOW}").decode()
    except (Refused, UnicodeDecodeError):
        raise Refused(f"{rules} has no {ALLOW}") from None
    p = Private(private)
    c = Check(repo, base, allow, p)
    found, n = c.tree(tree, new)
    found += c.strings(name, "the branch's name") + c.strings(message, "the commit's message")
    if found:
        lines = report(found, p, c.moved)
        raise Refused(f"not fit to be public: {len(found)} found in {n} files\n" + "\n".join(lines))
    if not n:
        raise Refused("an empty tree")
    return tree, n


def history(repo, refs, known, private=PRIVATE):
    """The private list looked for in everything these refs ever held: files,
    their names, commits and tags. (What was found, how many objects.)
    `known`: ids of objects looked at and past taking back."""
    p, names, found = Private(private), {}, []
    # rev-list gives a file one of its names; every one is in the log.
    paths = {x for x in git(repo, "log", "-m", "--root", "--no-renames", "--name-only", "-z", "--format=", *refs).split(b"\0") if x}
    for line in git(repo, "rev-list", "--objects", *refs).split(b"\n"):
        i, _, path = line.partition(b" ")
        if i:
            names.setdefault(i.decode(), path)
    kinds = dict(line.split() for line in git(repo, "cat-file", "--batch-check=%(objectname) %(objecttype)", data="\n".join(names).encode() + b"\n").decode().splitlines())
    if set(kinds) != set(names) or "missing" in kinds.values():
        raise Refused("the public history isn't all here")

    def look(at, *datas):
        for data in datas:
            found.extend(f"{at}: a value from the private list, line {n}" for n, _ in p.lines(data))

    for path in paths:
        look("a file's name " + p.hide(path.decode(errors="replace")), path)
    for i in names:
        if kinds[i] in ("commit", "tag") and i not in known:
            look(f"{kinds[i]} {i[:12]}", git(repo, "cat-file", kinds[i], i))
    for i, data in blobs(repo, (i for i in names if kinds[i] == "blob" and i not in known)):
        look(p.hide(names[i].decode(errors="replace")) + f" (blob {i[:12]})", data, packed(data) or b"")
    return sorted(set(found)), len(names)


def main(argv):
    if argv[:1] == ["--history"]:
        try:
            refs = argv[1:] or ["HEAD"]
            found, n = history(os.getcwd(), refs, Allowed(git(os.getcwd(), "show", f"main:{ALLOW}").decode()).known, PRIVATE)
        except Refused as e:
            found, n = [f"not looked at: {e}"], 0
        print("\n".join([f"✗ {len(found)} found in {n} public objects", *("  " + f for f in found)]) if found else f"✓ nothing from the private list in {n} public objects")
        return 1 if found else 0
    a = argparse.ArgumentParser(prog="public.py", usage="public.py [REF] --base COMMIT [--rules REF] [--new] [--name NAME] [--message TEXT] | --history REF...")
    a.add_argument("ref", nargs="?", default="HEAD")
    a.add_argument("--base", required=True)
    a.add_argument("--rules", default="main")
    a.add_argument("--new", action="store_true")
    a.add_argument("--name", default="")
    a.add_argument("--message", default="")
    a = a.parse_args(argv)
    try:
        tree, n = check(os.getcwd(), a.ref, a.base, a.rules, a.new, a.name, a.message, PRIVATE)
    except Refused as e:
        print(f"✗ {e}")
        return 1
    except Exception as e:  # noqa: BLE001 - whatever it was, not its text: it may hold a value
        print(f"✗ the check itself failed ({type(e).__name__}, public.py line {e.__traceback__.tb_lineno}): nothing is fit to be public")
        return 1
    print(f"✓ tree {tree[:12]}: nothing found in {n} files")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
