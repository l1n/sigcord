"""What a store's build mustn't carry: the update group and the updater
(docs/release/google-play.md, Two builds; docs/release/apple.md). The store
updates its build, and anyone can unpack it: a Signal group's invite link in
there is an invitation to whoever reads it.

  store_check.py blank FROM [TO]   write update.json without the update group
                                   (TO: in place): "developer" stays, for
                                   Settings > Debug log > Send to developer
  store_check.py check BUILD [--config FILE]
                                   BUILD is an .aab, .apk or .ipa, or a folder
                                   (.app, .xcarchive). Fails, naming each thing
                                   found. FILE: the full update.json, whose
                                   publishers mustn't be in there either. An
                                   iPhone's .app also needs a reason in its
                                   PrivacyInfo.xcprivacy, and each extension's,
                                   for every API it uses that Apple wants one for

Tests: scripts/test_store_check.py (./dev test-all runs them)."""

import json
import mmap
import os
import plistlib
import re
import sys
import zipfile

# An invite link with a group's key. The bare host is fine: the link filters
# and the code that reads links name it.
LINK = re.compile(rb"signal\.group/#[A-Za-z0-9_-]{16}")
CONFIG = "flutter_assets/assets/update.json"
# Said only by the desktop's updater (apps/desktop/src/updates/): a store
# build has none of it, not even switched off.
UPDATER = [b"Restart to update", b"Install updates automatically", b"first-run.pid", b"com.apple.quarantine", b"/AppTranslocation/"]

# The C functions and classes Apple wants a reason for on the iPhone, by the
# category a PrivacyInfo.xcprivacy names (Apple's "Describing use of required
# reason API"), as a binary's symbol table and selectors spell them.
REASONS = {
    "FileTimestamp": rb"_(?:f|l)?stat|_fstatat|_f?getattrlist(?:at|bulk)?|_NSFile(?:Creation|Modification)Date|_NSURL(?:Creation|ContentModification)DateKey",
    "SystemBootTime": rb"_mach_absolute_time|systemUptime",
    "DiskSpace": rb"_f?statv?fs|_NSFileSystem(?:Free)?Size|_NSURLVolume(?:Available|Total)Capacity\w*Key",
    "ActiveKeyboards": rb"activeInputModes",
    "UserDefaults": rb"_OBJC_CLASS_\$_NSUserDefaults",
}


def blank(text):
    """update.json's text with no update group."""
    j = json.loads(text)
    if not isinstance(j, dict):
        raise ValueError("update.json isn't a JSON object")
    j["invite_link"] = ""
    j["publishers"] = []
    return json.dumps(j, indent=2, ensure_ascii=False) + "\n"


def names_no_group(text):
    try:
        j = json.loads(text)
        return isinstance(j, dict) and not j.get("invite_link") and not j.get("publishers")
    except ValueError:
        return False


def files(build):
    """(path inside, bytes) of everything in the build."""
    if os.path.isdir(build):
        for at, _, names in sorted(os.walk(build)):
            for n in sorted(names):
                p = os.path.join(at, n)
                if os.path.islink(p) or not os.path.getsize(p):
                    continue
                with open(p, "rb") as f, mmap.mmap(f.fileno(), 0, access=mmap.ACCESS_READ) as m:
                    yield os.path.relpath(p, build).replace(os.sep, "/"), m
    else:
        with zipfile.ZipFile(build) as z:
            for i in z.infolist():
                if i.file_size:
                    yield i.filename, z.read(i)


def is_mac_app(build):
    try:
        with open(os.path.join(build, "Contents/Info.plist"), "rb") as f:
            return bool(plistlib.load(f).get("CFBundleIdentifier"))
    except OSError:
        return False


def unexplained(app):
    """What an iPhone app and its extensions use that Apple wants a reason
    for, and their privacy manifests don't mention. (Frameworks bring their
    own manifests.) [] for anything but an iPhone's .app."""
    said = []
    if not os.path.isfile(os.path.join(app, "Info.plist")):
        return said
    plugins = os.path.join(app, "PlugIns")
    inside = sorted(os.listdir(plugins)) if os.path.isdir(plugins) else []
    for at in [app] + [os.path.join(plugins, n) for n in inside if n.endswith(".appex")]:
        name = os.path.basename(at)
        with open(os.path.join(at, "Info.plist"), "rb") as f:
            exe = plistlib.load(f).get("CFBundleExecutable")
        try:
            with open(os.path.join(at, "PrivacyInfo.xcprivacy"), "rb") as f:
                listed = plistlib.load(f).get("NSPrivacyAccessedAPITypes", [])
        except OSError:
            said.append(f"{name} has no PrivacyInfo.xcprivacy")
            continue
        given = {t["NSPrivacyAccessedAPIType"] for t in listed if t.get("NSPrivacyAccessedAPITypeReasons")}
        with open(os.path.join(at, exe), "rb") as f, mmap.mmap(f.fileno(), 0, access=mmap.ACCESS_READ) as m:
            for kind, names in REASONS.items():
                used = re.search(rb"\0(" + names + rb")\0", m)
                if used and "NSPrivacyAccessedAPICategory" + kind not in given:
                    said.append(f"{name} uses {used[1].decode().lstrip('_')}, and its PrivacyInfo.xcprivacy gives no reason ({kind})")
    return said


def problems(build, config=None):
    """Everything in the build that mustn't be, one line each."""
    said, configs, seen = [], 0, 0
    mac = is_mac_app(build)
    people = []
    if config:
        # The developer's stays (blank, above), and may be a publisher's too.
        people = [p for p in config.get("publishers", []) if p and p != config.get("developer")]
    for path, data in files(build):
        seen += 1
        if path.endswith(CONFIG):
            configs += 1
            if not names_no_group(bytes(data[:])):
                said.append(f"{path} still names the update group")
        if LINK.search(data):
            said.append(f"{path} carries a Signal group's invite link")
        for p in people:
            if data.find(p.encode()) >= 0:
                said.append(f"{path} names an update publisher")
        if mac:
            said += [f"{path} has the updater in it ({w.decode()!r})" for w in UPDATER if data.find(w) >= 0]
    if not seen:
        said.append("there's nothing in it")
    # The Mac app has the file's text inside its binary.
    if not mac and not configs:
        said.append(f"there's no {CONFIG}: has Flutter moved its assets?")
    return said + unexplained(build)


def main(args):
    if args[:1] == ["blank"] and len(args) in (2, 3):
        with open(args[1], encoding="utf-8") as f:
            text = blank(f.read())
        with open(args[-1], "w", encoding="utf-8") as f:
            f.write(text)
        return 0
    if args[:1] == ["check"] and (len(args) == 2 or (len(args) == 4 and args[2] == "--config")):
        config = None
        if len(args) == 4:
            with open(args[3], encoding="utf-8") as f:
                config = json.load(f)
        said = problems(args[1], config)
        for s in said:
            print(f"✗ {args[1]}: {s}: a store's build mustn't", file=sys.stderr)
        if not said:
            print("  no update group, invite link or updater in it")
        return 1 if said else 0
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
