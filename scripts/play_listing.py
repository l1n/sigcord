"""The store page on Google Play, from docs/release/play-listing/ (its
README says which file is which): `./dev play listing`, in play-upload.py's
edit. Only what differs is sent; Play knows its pictures by SHA-256."""
import hashlib, struct

TEXTS = {"title": ("title.txt", 30), "shortDescription": ("short-description.txt", 80), "fullDescription": ("full-description.txt", 4000)}
# Play's name for them: the files, how many, their size.
PICTURES = {
    "icon": ("icon-512.png", (1, 1), (512, 512)),
    "featureGraphic": ("feature-graphic.png", (1, 1), (1024, 500)),
    "phoneScreenshots": ("screenshots/*.png", (2, 8), (1080, 1920)),
}


def read(folder):
    """(texts, pictures' files in the page's order), or ValueError with all
    that Play would refuse, before anything is sent."""
    wrong, texts, files = [], {}, {}
    for field, (name, most) in TEXTS.items():
        text = texts[field] = (folder / name).read_text().strip()
        if not 0 < len(text) <= most:
            wrong.append(f"{name}: {len(text)} characters, Play takes 1 to {most}")
    for kind, (pattern, (least, most), size) in PICTURES.items():
        files[kind] = sorted(folder.glob(pattern))
        if not least <= len(files[kind]) <= most:
            wrong.append(f"{pattern}: {len(files[kind])} files, Play takes {least} to {most}")
        for f in files[kind]:
            head = f.read_bytes()[:26]
            if head[:8] != b"\x89PNG\r\n\x1a\n" or struct.unpack(">II", head[16:24]) != size:
                wrong.append(f"{f.name}: not a PNG of {size[0]}×{size[1]}")
            elif kind != "icon" and head[25] in (4, 6):
                wrong.append(f"{f.name}: see-through, which Play takes only for the icon")
    if wrong:
        raise ValueError("\n".join(wrong))
    return texts, files


def put(play, edit, texts, files, say=print):
    """Make the edit's page these; what had to change. `play` asks (method,
    path, body, file, kind) as play-upload.py's Play does; `edit` is the
    edit's path."""
    language = play.ask("GET", f"{edit}/details")["defaultLanguage"]
    page = f"{edit}/listings/{language}"
    there = next((p for p in play.ask("GET", f"{edit}/listings").get("listings", []) if p["language"] == language), {})
    changed = [field for field, text in texts.items() if there.get(field, "").strip() != text]
    if changed:
        # The whole page's words at once: a PUT without the video would drop it.
        play.ask("PUT", page, {**{k: there[k] for k in ("video",) if there.get(k)}, "language": language, **texts})
    for field in texts:
        say(f"  {field:<18} {'differs' if field in changed else 'the same'}")
    for kind, wanted in files.items():
        up = [i.get("sha256", "").lower() for i in play.ask("GET", f"{page}/{kind}").get("images", [])]
        ours = [hashlib.sha256(f.read_bytes()).hexdigest() for f in wanted]
        if up == ours:
            say(f"  {kind:<18} the same")
            continue
        changed.append(kind)
        say(f"  {kind:<18} differs: {len(up)} there, {len(ours)} here, {len(set(up) & set(ours))} of them the same")
        if up:
            play.ask("DELETE", f"{page}/{kind}")
        for f in wanted:
            play.ask("POST", f"/upload{page}/{kind}?uploadType=media", file=f, kind="image/png")
    return changed
