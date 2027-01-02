"""A stand-in for `signal-cli jsonRpc` speaking the same JSON shapes (0.14.11).

signal_cli_shapes.json has them, from its source: a call may have only what
the command of that name takes, and what we tell or answer only what
signal-cli's records have, with all that it always writes. A test that plays
an envelope need only say what it's about.

Only what guild-signalcli uses. Messages that start with "echo:" make a fake
"Bob" answer in the same group, so tests can see incoming envelopes. Ones
that start with "dm-log:" make Bob send us a debug log 1:1 (and Carol a
picture), as testers' apps do (guild-admind's dev bot keeps the log).
Tests may call two methods of the fake's own: fakeConflicts (the next n
changes to a group meet another admin's, as signal-cli reports a 409 once
its own retry is spent) and fakeCounts (how often each method was called).
"dm-iphone:" makes Carol message us "iphone" 1:1 (the dev bot's iPhone
sign-ups), and "dm-say:TEXT" anywhere in one makes Bob write us TEXT 1:1
(a code for the bridge). With FAKE_SIGNAL_GROUP set, a group with that id (Carol in it)
is there from the start; with FAKE_SIGNAL_SENT, every send is appended to
that file as a JSON line {"to": group id, recipient or "self", "message"},
a group's with "at" too.

Our own identity as signal-cli 0.14.11 gives it: getUserStatus on our own
number asks contact discovery, which without the number's access key names
its PNI, so that's what it answers; listContacts on our number reads
signal-cli's store, whose `uuid` is always the ACI.

Others, played by tests: fakeGroup {id, name, description, members,
admins, by, quiet} puts us in a group as `by` (an admin) would, with the
UPDATE envelope that brings (none if quiet: added while we were away);
fakeReceive {envelopes, files} delivers envelopes, with files (base64 by
attachment id) for getAttachment; fakeSent answers every group send so far
as {"to", "message", "at", and if any "files" (base64), "names", "card",
"quote", "voice", "edit", "sticker"}, and fakeDeleted when those deleted were sent; fakeFail
{method, n, error, files} makes the next n calls of a method fail (only those
with files), as signal-cli answers when it can't; fakeRoom {files, each}
has Signal take so many uploads now and one more each `each` seconds, and
refuse others as signal-cli says it ({"files": null}: no limit, as at first;
FAKE_SIGNAL_ROOM=files,each: that from the start).
FAKE_SIGNAL_SLOW=words: a group send with these, or with a file of such a
name, is answered 1.5 s after it has gone.
FAKE_SIGNAL_KEEP=file: the groups and sticker packs are kept there, for the
next of us. fakeActed answers every sendReaction, remoteDelete, updateGroup
and addStickerPack so far, as {"method", ...its parameters}.

With `--config DIR`, what we receive is kept in DIR/attachments under its
id, for good, as signal-cli does, and getAttachment has only what's there.
fakeArgs answers the arguments we were started with.
"""
import base64, json, os, re, sys, time, uuid

ME_NUM = "+15550000001"
ME = "00000000-0000-4000-8000-000000000001"
ME_PNI = "00000000-0000-4000-8000-0000000000f1"
BOB = "00000000-0000-4000-8000-00000000000b"
CAROL = "00000000-0000-4000-8000-00000000000c"
groups = {}
packs = {}
files = {}
FOLDER = os.path.join(sys.argv[sys.argv.index("--config") + 1], "attachments") if "--config" in sys.argv else None
sent = []
deleted = []
acted = []
clock = [int(time.time() * 1000)]
conflicts = {"n": 0, "member": None}
counts = {}
fails = {}
room = {"files": None, "each": 1.0, "at": time.time()}
if os.environ.get("FAKE_SIGNAL_ROOM"):
    room["files"], room["each"] = (float(n) for n in os.environ["FAKE_SIGNAL_ROOM"].split(","))
if os.environ.get("FAKE_SIGNAL_GROUP"):
    _g = os.environ["FAKE_SIGNAL_GROUP"]
    groups[_g] = {"id": _g, "name": "sigcord updates", "description": "", "members": {ME, CAROL}, "admins": {ME}, "announce": True}


def received(name, data):
    """A file that came with a message, which is there before we say so."""
    if FOLDER is None:
        files[name] = data
        return
    os.makedirs(FOLDER, mode=0o700, exist_ok=True)
    part = os.path.join(FOLDER, name + ".1234.tmp")
    with open(part, "wb") as f:
        f.write(data)
    os.replace(part, os.path.join(FOLDER, name))


def reached(p):
    """Who got a message: a group's other members, each by themselves."""
    gid = as_list(p, "groupId")
    who = sorted(groups[gid[0]]["members"] - {ME}) if gid and gid[0] in groups else as_list(p, "recipient")
    return [{"recipientAddress": {"uuid": w, "number": None, "username": None}, "type": "SUCCESS", **({"groupId": gid[0]} if gid else {})} for w in who]


def record(to, message, **more):
    path = os.environ.get("FAKE_SIGNAL_SENT")
    if path:
        with open(path, "a") as f:
            f.write(json.dumps({"to": to, "message": message, **more}) + "\n")


def tick():
    clock[0] = max(clock[0] + 1, int(time.time() * 1000))
    return clock[0]


def out(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()


def as_list(p, k):
    v = p.get(k + "s", p.get(k))
    if v is None:
        return []
    return v if isinstance(v, list) else [v]


def group_json(g):
    return {
        "id": g["id"], "name": g["name"], "description": g["description"], "isMember": ME in g["members"],
        "isBlocked": False, "messageExpirationTime": 0,
        "members": [{"number": None, "uuid": m, "isAdmin": m in g["admins"]} for m in sorted(g["members"])],
        "pendingMembers": [], "requestingMembers": [{"number": None, "uuid": m} for m in sorted(g.get("requesting", ()))],
        "admins": [{"number": None, "uuid": m} for m in sorted(g["admins"])], "banned": [],
        "permissionAddMember": "ONLY_ADMINS", "permissionEditDetails": "ONLY_ADMINS",
        "permissionSendMessage": "ONLY_ADMINS" if g["announce"] else "EVERY_MEMBER", "groupInviteLink": g.get("link"),
    }


def meet_another_change(gid):
    """A conflict, if fakeConflicts asked for one: another admin's change
    (adding `member`) took the revision first."""
    if conflicts["n"] <= 0:
        return
    conflicts["n"] -= 1
    if conflicts["member"]:
        groups[gid]["members"].add(conflicts["member"])
        conflicts["member"] = None
    raise IOError("Failed to send message: [409] Conflict (ConflictException)")


def upload(what):
    """signal-cli asks for a place for each of a message's files, and for
    words too long for one, before it uploads or sends any. A refusal leaves
    those it got before unused, but counted."""
    if room["files"] is None:
        return
    now = time.time()
    room["files"] += (now - room["at"]) / room["each"]
    room["at"] = now
    if room["files"] < 1:
        wait = int((1 - room["files"]) * room["each"])
        raise IOError(f"Failed to send message: {what}: org.signal.libsignal.net.RetryLaterException: "
                      f"Retry after {wait} seconds (AttachmentInvalidException) (UnexpectedErrorException)")
    room["files"] -= 1


def keep():
    path = os.environ.get("FAKE_SIGNAL_KEEP")
    if path:
        with open(path, "w") as f:
            json.dump({"groups": groups, "packs": {k: [base64.b64encode(s).decode() for s in v] for k, v in packs.items()}}, f, default=sorted)


def kept():
    path = os.environ.get("FAKE_SIGNAL_KEEP")
    if path and os.path.exists(path):
        with open(path) as f:
            had = json.load(f)
        for gid, g in had["groups"].items():
            groups[gid] = {k: set(v) if isinstance(v, list) else v for k, v in g.items()}
        packs.update({k: [base64.b64decode(s) for s in v] for k, v in had["packs"].items()})


def handle(method, p):
    counts[method] = counts.get(method, 0) + 1
    if method == "fakeConflicts":
        conflicts["n"], conflicts["member"] = int(p.get("n", 1)), p.get("member")
        return {}
    if method == "fakeCounts":
        return counts
    if method == "fakeFail":
        fails[p["method"]] = [int(p.get("n", 1)), p.get("error") or f"{p['method']} failed (fakeFail)", p.get("files")]
        return {}
    if method == "fakeRoom":
        room.update(files=p.get("files"), each=p.get("each", 1.0), at=time.time())
        return {}
    if fails.get(method, [0])[0] > 0 and (not fails[method][2] or as_list(p, "attachment")):
        fails[method][0] -= 1
        raise IOError(fails[method][1])
    if method == "fakeSent":
        return sent
    if method == "fakeActed":
        return acted
    if method in ("sendReaction", "remoteDelete", "updateGroup", "addStickerPack"):
        acted.append({"method": method, **p})
    if method == "fakeArgs":
        return sys.argv[1:]
    if method == "fakeGroup":
        gid, by = p["id"], p["by"]
        groups[gid] = {"id": gid, "name": p.get("name", ""), "description": p.get("description", ""),
                       "members": set(p["members"]), "admins": set(p["admins"]), "announce": False}
        if not p.get("quiet"):
            ts = tick()
            tell({
                "sourceUuid": by, "sourceNumber": None, "sourceDevice": 1, "timestamp": ts,
                "dataMessage": {"timestamp": ts, "groupInfo": {"groupId": gid, "groupName": groups[gid]["name"],
                                                               "revision": 2, "type": "UPDATE"}}})
        return {}
    if method == "fakeReceive":
        for k, v in (p.get("files") or {}).items():
            received(k, base64.b64decode(v))
        for env in p.get("envelopes", []):
            tell(env)
        return {}
    if method == "listAccounts":
        return [{"number": ME_NUM, "aci": ME}]
    if method == "getUserStatus":
        return [{"recipient": r, "number": r, "uuid": ME_PNI if r == ME_NUM else BOB, "isRegistered": True}
                for r in as_list(p, "recipient")]
    if method == "listContacts":
        if ME_NUM in as_list(p, "recipient"):
            return [{"number": ME_NUM, "uuid": ME, "name": "", "profile": None}]
        return [{"number": "+15550000002", "uuid": BOB, "name": "Bob", "profile": None}]
    if method == "listGroups":
        ids = as_list(p, "groupId")
        return [group_json(g) for g in groups.values() if not ids or g["id"] in ids]
    if method == "updateGroup":
        gid = p.get("groupId")
        made = gid is None
        if made:
            gid = base64.b64encode(os.urandom(32)).decode()
            groups[gid] = {"id": gid, "name": p.get("name", ""), "description": p.get("description", ""),
                           "members": {ME} | set(as_list(p, "member")), "admins": {ME}, "announce": False}
            # Made with its link and permissions, as signal-cli does.
            p = {k: v for k, v in p.items() if k in ("link", "setPermissionSendMessages")}
        if not made:
            meet_another_change(gid)
        g = groups[gid]
        if ME not in g["admins"] and (as_list(p, "member") or as_list(p, "removeMember")):
            raise PermissionError("Not an admin")
        req = g.setdefault("requesting", set())
        # Like signal-cli: naming someone who asked approves them; removing turns them down.
        req -= set(as_list(p, "member")) | set(as_list(p, "removeMember"))
        g["members"] |= set(as_list(p, "member"))
        g["members"] -= set(as_list(p, "removeMember"))
        new_link = lambda: "https://signal.group/#fake" + os.urandom(8).hex()
        if p.get("link") in ("enabled", "enabled-with-approval"):
            if not g.get("link"):
                g["link"] = new_link()
                # Carol has the link and asks to join right away.
                if CAROL not in g["members"]:
                    req.add(CAROL)
        elif p.get("link") == "disabled":
            g["link"] = None
        if p.get("resetLink") and g.get("link"):
            g["link"] = new_link()
        g["admins"] |= set(as_list(p, "admin")) & g["members"]
        g["admins"] -= set(as_list(p, "removeAdmin"))
        for k in ("name", "description"):
            if k in p:
                g[k] = p[k]
        if "setPermissionSendMessages" in p:
            g["announce"] = p["setPermissionSendMessages"] == "only-admins"
        if made:
            return {"groupId": gid, "timestamp": tick(), "results": reached(p)}
        return {"timestamp": tick(), "results": reached(p)}
    if method == "quitGroup":
        meet_another_change(p["groupId"])
        groups[p["groupId"]]["members"].discard(ME)
        return {"timestamp": tick(), "results": reached(p)}
    if method == "listDevices":
        return [{"id": 1, "name": None, "createdTimestamp": 1765000000000, "lastSeenTimestamp": 1765800000000},
                {"id": 2, "name": "bridge", "createdTimestamp": 1765100000000, "lastSeenTimestamp": 1765800000000}]
    if method == "getAttachment":
        name = re.sub(r"[^A-Za-z0-9_.-]", "_", p["id"])
        there = FOLDER and os.path.join(FOLDER, name)
        if there and os.path.isfile(there):
            with open(there, "rb") as f:
                return {"data": base64.b64encode(f.read()).decode()}
        if there or p["id"] not in files:
            raise FileNotFoundError(f"Could not find attachment with ID: {p['id']}")
        return {"data": base64.b64encode(files[p["id"]]).decode()}
    if method == "send" and "groupId" not in p:
        to = as_list(p, "recipient")
        if p.get("noteToSelf"):
            to = ["self"]
        if len(to) != 1:
            raise ValueError("one recipient or noteToSelf")
        record(to[0], p.get("message", ""))
        return {"timestamp": tick(), "results": reached(p)}
    if method == "send":
        gid = p["groupId"]
        if ME not in groups[gid]["members"]:
            raise PermissionError("User is not a member in group")
        for a in as_list(p, "attachment"):
            if not os.path.isfile(a):
                raise FileNotFoundError(a)
        msg = p.get("message", "")
        if len(msg.encode()) > 2000:
            upload("long text attachment")
        for a in as_list(p, "attachment"):
            upload(a)
        if p.get("previewUrl") and not (p["previewUrl"] in msg and p.get("previewTitle")):
            raise ValueError("a card's link has to be in the message, and it needs a title")
        if p.get("previewImage"):
            if not p["previewImage"].startswith("data:image/"):
                raise ValueError("inline only here")
            upload("link preview image #1")
        if p.get("timestamp") and (p.get("editTimestamp") or p["timestamp"] >= time.time() * 1000):
            raise ValueError("Timestamp must be in the past")
        ts = p.get("timestamp") or tick()
        record(gid, msg, at=ts)
        if any(os.environ.get("FAKE_SIGNAL_SLOW", "\0") in s for s in [msg, *as_list(p, "attachment")]):
            print("a slow send", file=sys.stderr, flush=True)
            time.sleep(1.5)
        sent.append({"to": gid, "message": msg, "at": ts})
        if p.get("voiceNote"):
            sent[-1]["voice"] = True
        for name, of in (("url", "previewUrl"), ("title", "previewTitle"), ("words", "previewDescription"), ("image", "previewImage")):
            if of in p:
                sent[-1].setdefault("card", {})[name] = p[of]
        for name, of in (("quote", "quoteTimestamp"), ("edit", "editTimestamp")):
            if of in p:
                sent[-1][name] = p[of]
        if p.get("sticker"):
            pack, n = p["sticker"].split(":")
            packs[pack][int(n)]
            sent[-1]["sticker"] = p["sticker"]
        if as_list(p, "attachment"):
            sent[-1]["files"] = [base64.b64encode(open(a, "rb").read()).decode() for a in as_list(p, "attachment")]
            sent[-1]["names"] = [os.path.basename(a) for a in as_list(p, "attachment")]
        if msg.startswith("dm-iphone:"):
            tell({
                "sourceUuid": CAROL, "sourceNumber": "+15550000003", "sourceName": "Carol", "timestamp": ts + 1,
                "dataMessage": {"timestamp": ts + 1, "message": "iphone"}})
        if "dm-say:" in msg:
            tell({
                "source": "+15550000002", "sourceNumber": "+15550000002", "sourceUuid": BOB, "sourceName": "Bob",
                "sourceDevice": 1, "timestamp": ts + 1, "serverReceivedTimestamp": ts + 2, "serverDeliveredTimestamp": ts + 3,
                "dataMessage": {"timestamp": ts + 1, "message": msg.split("dm-say:", 1)[1], "expiresInSeconds": 0,
                                "isExpirationUpdate": False, "viewOnce": False}})
        if msg.startswith("dm-log:"):
            log = b"sigcord debug log\nApp:     sigcord 1.0.0 (1001)\n----\n" + msg[7:].encode() + b"\n"
            received("LOG1", log)
            received("PIC1", b"not a log")
            tell({
                "sourceUuid": BOB, "sourceNumber": "+15550000002", "timestamp": ts + 1,
                "dataMessage": {"timestamp": ts + 1, "message": "sigcord debug log 1.0.0 (1001) Android",
                                "attachments": [{"contentType": "text/plain", "filename": "sigcord-debug-2026-12-15.txt",
                                                 "id": "LOG1", "size": len(log)}]}})
            tell({
                "sourceUuid": CAROL, "timestamp": ts + 2,
                "dataMessage": {"timestamp": ts + 2, "message": "a cat",
                                "attachments": [{"contentType": "image/jpeg", "filename": "cat.jpg", "id": "PIC1", "size": 9}]}})
        if msg.startswith("echo:"):
            tell({
                "source": "+15550000002", "sourceNumber": "+15550000002", "sourceUuid": BOB, "sourceName": "Bob",
                "sourceDevice": 1, "timestamp": ts + 1, "serverReceivedTimestamp": ts + 2, "serverDeliveredTimestamp": ts + 3,
                "dataMessage": {"timestamp": ts + 1, "message": msg[5:], "expiresInSeconds": 0, "viewOnce": False,
                                "groupInfo": {"groupId": gid, "groupName": groups[gid]["name"], "revision": 1, "type": "DELIVER"},
                                "quote": {"id": ts, "authorNumber": ME_NUM, "authorUuid": ME, "text": msg, "attachments": []}}})
            tell({
                "sourceUuid": BOB, "timestamp": ts + 4,
                "dataMessage": {"timestamp": ts + 4, "groupInfo": {"groupId": gid, "type": "DELIVER"},
                                "reaction": {"emoji": "🔥", "targetAuthorUuid": ME, "targetSentTimestamp": ts, "isRemove": False}}})
        return {"timestamp": ts, "results": reached(p)}
    if method == "fakeDeleted":
        return deleted
    if method in ("sendReaction", "remoteDelete", "sendTyping"):
        if method == "remoteDelete":
            deleted.append(p["targetTimestamp"])
        return {"timestamp": tick(), "results": reached(p)}
    if method == "uploadStickerPack":
        path = p["path"]
        man = json.load(open(path))
        base = os.path.dirname(path)
        pid, key = os.urandom(16).hex(), os.urandom(32).hex()
        packs[pid] = [open(os.path.join(base, s["file"]), "rb").read() for s in man["stickers"]]
        return {"url": f"https://signal.art/addstickers/#pack_id={pid}&pack_key={key}"}
    if method == "addStickerPack":
        for uri in as_list(p, "uri"):
            packs[re.fullmatch(r"https://signal\.art/addstickers/#pack_id=([0-9a-f]{32})&pack_key=[0-9a-f]{64}", uri)[1]]
        return {}
    if method == "getSticker":
        return {"data": base64.b64encode(packs[p["packId"]][int(p["stickerId"])]).decode()}
    raise ValueError(f"Method not implemented: {method}")


with open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "signal_cli_shapes.json")) as _f:
    SHAPES = json.load(_f)
NUMBERS, FLAGS = {"int", "long", "Integer", "Long"}, {"boolean", "Boolean"}
GROUP = {"send", "sendReaction", "remoteDelete", "sendTyping", "updateGroup", "quitGroup", "joinGroup"}
ANSWERS = {"listAccounts": "List<JsonAccount>", "getUserStatus": "List<JsonUserStatus>", "listContacts": "List<JsonContact>",
           "listGroups": "List<JsonGroup>", "getAttachment": "JsonAttachmentData", "getSticker": "JsonAttachmentData"}


def shaped(v, kind, at):
    """`v` as signal-cli writes a `kind`, at `at` in what it's in."""
    kind = kind.rstrip("?")
    if v is None and kind not in ("int", "long", "boolean"):
        return v
    if kind.startswith(("List<", "Set<")):
        if not isinstance(v, list):
            raise TypeError(f"{at}: signal-cli gives a list")
        return [shaped(x, kind[kind.index("<") + 1:-1], f"{at}[{i}]") for i, x in enumerate(v)]
    want = str if kind == "String" else int if kind in NUMBERS else bool if kind in FLAGS else dict if kind in SHAPES["records"] else None
    if want and (not isinstance(v, want) or (want is int and isinstance(v, bool))):
        raise TypeError(f"{at}: signal-cli gives a {kind}")
    if want is not dict:
        return v
    has = SHAPES["records"][kind]
    if set(v) - set(has):
        raise TypeError(f"{at}: signal-cli's {kind} has no {sorted(set(v) - set(has))}")
    none = lambda t: 0 if t in ("int", "long") else False if t == "boolean" else [] if t.startswith(("List<", "Set<")) else None
    return {k: shaped(v[k], t, f"{at}.{k}") if k in v else none(t) for k, t in has.items() if v.get(k) is not None or not t.endswith("?")}


def tell(envelope):
    d = envelope.get("dataMessage") or {}
    if d.get("adminDelete") and envelope["sourceUuid"] not in groups[d["groupInfo"]["groupId"]]["admins"]:
        return  # as signal-cli does
    out({"jsonrpc": "2.0", "method": "receive", "params": {"envelope": shaped(envelope, "JsonMessageEnvelope", "envelope"), "account": ME_NUM}})


def takes(method, p):
    """Only what the command takes, as signal-cli's JsonRpcNamespace finds it."""
    of = SHAPES["takes"].get(method)
    for k, v in p.items() if of is not None else ():
        kind = of.get(k) or (of.get(k[:-1]) if k.endswith("s") and of.get(k[:-1]) == "list" else None)
        want = {"list": (list, str), "bool": bool, "long": int, "String": (str, list)}.get(kind)
        if want is None or not isinstance(v, want):
            raise TypeError(f"signal-cli's {method} doesn't take {k}: {type(v).__name__}")


kept()
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    req = json.loads(line)
    try:
        takes(req["method"], req.get("params") or {})
        result = handle(req["method"], req.get("params") or {})
        if req["method"] in ANSWERS:
            result = shaped(result, ANSWERS[req["method"]], req["method"])
        if req["method"] in GROUP:
            result["results"] = shaped(result["results"], "List<JsonSendMessageResult>", "results")
        keep()
        out({"jsonrpc": "2.0", "result": result, "id": req["id"]})
    except Exception as e:  # noqa: BLE001
        out({"jsonrpc": "2.0", "error": {"code": -1, "message": str(e), "data": None}, "id": req["id"]})
