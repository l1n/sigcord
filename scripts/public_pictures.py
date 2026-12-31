"""What a picture or video says beside its pixels, for scripts/public.py:
where it was taken, with what, and any text. Reads the containers itself and
knows the parts it lets through: a part it doesn't know is found too, and
one it can't read is an Unreadable, which the check refuses.

findings(data) gives None for what isn't a picture or video it knows, else a
list of (kind, what), and the texts it unpacked, for the check's text rules.
"""

import re
import struct
import zlib

# What the makers of our pictures sign them with: gifski, ffmpeg.
ENCODER = re.compile(rb"gif\.ski|Lav[cf][0-9.]+\0?")
PLACE, DEVICE, TEXT = "picture-place", "picture-device", "picture-text"
MOST = 64 << 20  # unpacked, of one part


class Unreadable(Exception):
    pass


def inflate(data):
    d = zlib.decompressobj()
    out = d.decompress(data, MOST)
    if d.unconsumed_tail or not d.eof:
        raise Unreadable("a packed part that's cut short or too big")
    return out


# EXIF tags that name a device or a person (TIFF 6.0 and Exif 3.0), and
# those that hold free text. 0x8825 is the folder of GPS tags.
DEVICES = {0x010F, 0x0110, 0x013C, 0x8830, 0xA430, 0xA431, 0xA432, 0xA433, 0xA434, 0xA435, 0xC614, 0xC615, 0xC62F, 0x927C, 0xA436, 0xA437, 0xA438, 0xA439, 0xA43A}
TEXTS = {0x010D, 0x010E, 0x013B, 0x02BC, 0x8298, 0x83BB, 0x8649, 0x9286, 0x9C9B, 0x9C9C, 0x9C9D, 0x9C9E, 0x9C9F, 0xA420}


def exif(data):
    """An EXIF block's findings, every folder of tags in it followed."""
    if data[:6] == b"Exif\0\0":
        data = data[6:]
    end = {b"II*\0": "<", b"MM\0*": ">"}.get(data[:4])
    if not end:
        raise Unreadable("EXIF that doesn't start as EXIF does")
    found, todo, seen = [], [struct.unpack_from(end + "I", data, 4)[0]], set()
    while todo:
        at = todo.pop()
        if at in seen or not at:
            continue
        seen.add(at)
        try:
            n = struct.unpack_from(end + "H", data, at)[0]
            for i in range(n):
                tag, _, count, value = struct.unpack_from(end + "HHII", data, at + 2 + 12 * i)
                if tag == 0x8825:
                    found.append((PLACE, "EXIF's GPS part"))
                elif tag in DEVICES and count:
                    found.append((DEVICE, f"EXIF tag {tag:#06x}"))
                elif tag in TEXTS and count:
                    found.append((TEXT, f"EXIF tag {tag:#06x}"))
                elif tag in (0x8769, 0xA005, 0x014A):
                    todo.append(value)
            todo.append(struct.unpack_from(end + "I", data, at + 2 + 12 * n)[0])
        except struct.error:
            raise Unreadable("EXIF cut short") from None
    return found


# PNG's own parts and APNG's, which hold no words; iCCP, eXIf and the text
# parts are read below.
PNG_PLAIN = {b"IHDR", b"PLTE", b"IDAT", b"IEND", b"tRNS", b"gAMA", b"cHRM", b"sRGB", b"sBIT", b"bKGD", b"hIST", b"pHYs", b"tIME", b"cICP", b"mDCV", b"cLLI", b"acTL", b"fcTL", b"fdAT"}


def png(data):
    found, texts, at, end = [], [], 8, False
    while at < len(data):
        if end:
            found.append((TEXT, "bytes after the picture's end"))
            texts.append(data[at:])
            break
        if at + 12 > len(data):
            raise Unreadable("a PNG cut short")
        size, kind = struct.unpack_from(">I4s", data, at)
        part = data[at + 8:at + 8 + size]
        if len(part) != size:
            raise Unreadable("a PNG cut short")
        at += 12 + size
        if kind == b"IEND":
            end = True
        elif kind == b"eXIf":
            found += exif(part)
        elif kind == b"iCCP":
            texts.append(part.split(b"\0", 1)[0])
            texts.append(profile(inflate(part.split(b"\0", 1)[1][1:])))
        elif kind in (b"tEXt", b"zTXt", b"iTXt"):
            found.append((TEXT, f"a {kind.decode()} part"))
            name, _, rest = part.partition(b"\0")
            texts += [name, rest]
            if kind == b"zTXt":
                texts.append(inflate(rest[1:]))
            elif kind == b"iTXt" and rest[:1] == b"\1":
                texts.append(inflate(rest[2:].split(b"\0", 2)[2]))
        elif kind not in PNG_PLAIN:
            found.append((TEXT, "a part PNG doesn't have"))
            texts.append(part)
    if not end:
        raise Unreadable("a PNG cut short")
    return found, texts


def profile(data):
    """A colour profile's words: a screen's own profile can carry its
    owner's name for it. UTF-16, so without its zeros."""
    return data.replace(b"\0", b"")


def jpeg(data):
    found, texts, at = [], [], 2
    while True:
        if data[at:at + 1] != b"\xff":
            raise Unreadable("a JPEG with something else between its parts")
        while data[at:at + 1] == b"\xff":
            at += 1
        kind = data[at] if at < len(data) else 0
        at += 1
        if kind == 0xD9:
            break
        if kind == 0x01 or 0xD0 <= kind <= 0xD7:
            continue
        if at + 2 > len(data):
            raise Unreadable("a JPEG cut short")
        size = struct.unpack_from(">H", data, at)[0]
        part = data[at + 2:at + size]
        at += size
        if kind == 0xE1 and part[:6] == b"Exif\0\0":
            found += exif(part)
        elif kind == 0xE2 and part[:12] == b"ICC_PROFILE\0":
            texts.append(profile(part[14:]))
        elif kind == 0xE0 and part[:5] in (b"JFIF\0", b"JFXX\0") or kind == 0xEE and part[:5] == b"Adobe":
            pass
        elif kind == 0xFE and ENCODER.fullmatch(part):
            pass
        elif kind == 0xFE or 0xE0 <= kind <= 0xEF:
            found.append((TEXT, "a comment" if kind == 0xFE else f"an APP{kind - 0xE0} part"))
            texts.append(part)
        elif kind == 0xDA:
            # The picture's data, up to a marker that isn't part of it.
            m = re.compile(rb"\xff[^\x00\xd0-\xd7\xff]").search(data, at)
            if not m:
                raise Unreadable("a JPEG cut short")
            at = m.start()
    if data[at:].strip(b"\0"):
        found.append((TEXT, "bytes after the picture's end"))
        texts.append(data[at:])
    return found, texts


def gif(data):
    def table(flags):
        return 3 * (2 << (flags & 7)) if flags & 0x80 else 0

    def blocks(at):
        out = b""
        while size := data[at]:
            out += data[at + 1:at + 1 + size]
            at += 1 + size
        return out, at + 1

    found, texts = [], []
    try:
        at = 13 + table(data[10])
        while data[at] != 0x3B:
            if data[at] == 0x2C:
                _, at = blocks(at + 11 + table(data[at + 9]))
            elif data[at] == 0x21:
                kind = data[at + 1]
                part, at = blocks(at + 2)
                if kind == 0xFE and ENCODER.fullmatch(part):
                    continue
                if kind == 0xFE or kind == 0x01 or kind == 0xFF and part[:11] not in (b"NETSCAPE2.0", b"ANIMEXTS1.0"):
                    found.append((TEXT, "a comment or an application's part"))
                    texts.append(part)
                elif kind not in (0xF9, 0xFF):
                    raise Unreadable("a GIF part of no known kind")
            else:
                raise Unreadable("a GIF part of no known kind")
    except IndexError:
        raise Unreadable("a GIF cut short") from None
    if data[at + 1:]:
        found.append((TEXT, "bytes after the picture's end"))
        texts.append(data[at + 1:])
    return found, texts


def webp(data):
    found, texts, at = [], [], 12
    while at + 8 <= len(data):
        kind, size = struct.unpack_from("<4sI", data, at)
        part = data[at + 8:at + 8 + size]
        if len(part) != size:
            raise Unreadable("a WebP cut short")
        at += 8 + size + (size & 1)
        if kind == b"EXIF":
            found += exif(part)
        elif kind == b"ICCP":
            texts.append(profile(part))
        elif kind not in (b"VP8 ", b"VP8L", b"VP8X", b"ALPH", b"ANIM", b"ANMF"):
            found.append((TEXT, "a part with words in it"))
            texts.append(part)
    if data[at:]:
        raise Unreadable("a WebP cut short")
    return found, texts


# MP4 and QuickTime. Boxes that hold boxes, and those that hold only what
# plays the tracks; any other is found.
BOXES = {b"moov", b"trak", b"mdia", b"minf", b"stbl", b"edts", b"dinf", b"moof", b"traf", b"mvex", b"mfra"}
PLAIN = {b"ftyp", b"styp", b"mdat", b"free", b"skip", b"wide", b"mvhd", b"tkhd", b"mdhd", b"hdlr", b"vmhd", b"smhd", b"nmhd", b"dref", b"elst", b"stsd", b"stts", b"ctts", b"stsc", b"stsz", b"stco", b"co64", b"stss", b"sgpd", b"sbgp", b"sdtp", b"mfhd", b"tfhd", b"tfdt", b"trun", b"trex", b"mehd", b"sidx", b"tfra", b"mfro", b"cslg"}


def mp4(data):
    found, texts = [], []

    def walk(at, end):
        while at < end:
            if at + 8 > end:
                raise Unreadable("a video cut short")
            size, kind = struct.unpack_from(">I4s", data, at)
            head = 8
            if size == 1 and at + 16 <= end:
                size, head = struct.unpack_from(">Q", data, at + 8)[0], 16
            elif size == 0:
                size = end - at
            if size < head or at + size > end:
                raise Unreadable("a video cut short")
            part = data[at + head:at + size]
            if kind in BOXES:
                walk(at + head, at + size)
            elif kind in (b"free", b"skip", b"wide"):
                if part.strip(b"\0"):
                    texts.append(part)
            elif kind in (b"udta", b"meta", b"uuid") or kind not in PLAIN:
                # The encoder's own name is all ffmpeg puts here.
                if re.search(rb"\xa9xyz|loci|location|GPS", part):
                    found.append((PLACE, "a video's own notes"))
                if re.search(rb"\xa9(?:mak|mod)|(?:quicktime|android)\.(?:make|model|manufacturer|version)", part):
                    found.append((DEVICE, "a video's own notes"))
                rest = re.sub(rb"Lav[fc][0-9.]*|\xa9too|mdirappl|mdtacom\.apple\.quicktime|data|ilst|hdlr|meta|udta", b"", part)
                if re.search(rb"[ -~]{4,}", rest) or kind not in (b"udta", b"meta"):
                    found.append((TEXT, "a video's own notes"))
                texts.append(part)
            at += size

    walk(0, len(data))
    return found, texts


def findings(data):
    """((kind, what)…, texts) of a picture or video, None for anything else."""
    try:
        if data[:8] == b"\x89PNG\r\n\x1a\n":
            return png(data)
        if data[:3] == b"\xff\xd8\xff":
            return jpeg(data)
        if data[:6] in (b"GIF87a", b"GIF89a"):
            return gif(data)
        if data[:4] == b"RIFF" and data[8:12] == b"WEBP":
            return webp(data)
        # HEIC and AVIF are boxes too, of kinds not in the lists: refused.
        if data[4:8] in (b"ftyp", b"styp"):
            return mp4(data)
    except (struct.error, zlib.error, IndexError):
        raise Unreadable("a picture that isn't what it says") from None
    return None
