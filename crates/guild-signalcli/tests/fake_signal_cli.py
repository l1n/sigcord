"""A stand-in for `signal-cli jsonRpc` speaking the same JSON shapes (0.14.2).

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
FAKE_SIGNAL_KEEP=file: the groups are kept there, for the next of us.
"""
import base64, json, os, sys, time, uuid

ME_NUM = "+15550000001"
ME = "00000000-0000-4000-8000-000000000001"
ME_PNI = "00000000-0000-4000-8000-0000000000f1"
BOB = "00000000-0000-4000-8000-00000000000b"
CAROL = "00000000-0000-4000-8000-00000000000c"
groups = {}
packs = {}
files = {}
sent = []
deleted = []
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
            json.dump(groups, f, default=sorted)


def kept():
    path = os.environ.get("FAKE_SIGNAL_KEEP")
    if path and os.path.exists(path):
        with open(path) as f:
            for gid, g in json.load(f).items():
                groups[gid] = {k: set(v) if isinstance(v, list) else v for k, v in g.items()}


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
    if method == "fakeGroup":
        gid, by = p["id"], p["by"]
        groups[gid] = {"id": gid, "name": p.get("name", ""), "description": p.get("description", ""),
                       "members": set(p["members"]), "admins": set(p["admins"]), "announce": False}
        if not p.get("quiet"):
            ts = tick()
            out({"jsonrpc": "2.0", "method": "receive", "params": {"envelope": {
                "sourceUuid": by, "sourceNumber": None, "sourceDevice": 1, "timestamp": ts,
                "dataMessage": {"timestamp": ts, "groupInfo": {"groupId": gid, "groupName": groups[gid]["name"],
                                                               "revision": 2, "type": "UPDATE"}}},
                "account": ME_NUM}})
        return {}
    if method == "fakeReceive":
        for k, v in (p.get("files") or {}).items():
            files[k] = base64.b64decode(v)
        for env in p.get("envelopes", []):
            out({"jsonrpc": "2.0", "method": "receive", "params": {"envelope": env, "account": ME_NUM}})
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
            return {"groupId": gid, "timestamp": tick(), "results": []}
        return {"timestamp": tick(), "results": []}
    if method == "quitGroup":
        meet_another_change(p["groupId"])
        groups[p["groupId"]]["members"].discard(ME)
        return {"timestamp": tick(), "results": []}
    if method == "listDevices":
        return [{"id": 1, "name": None, "createdTimestamp": 1765000000000, "lastSeenTimestamp": 1765800000000},
                {"id": 2, "name": "bridge", "createdTimestamp": 1765100000000, "lastSeenTimestamp": 1765800000000}]
    if method == "getAttachment":
        if p["id"] not in files:
            raise FileNotFoundError(f"Could not find attachment with ID: {p['id']}")
        return {"data": base64.b64encode(files[p["id"]]).decode()}
    if method == "send" and "groupId" not in p:
        to = as_list(p, "recipient")
        if p.get("noteToSelf"):
            to = ["self"]
        if len(to) != 1:
            raise ValueError("one recipient or noteToSelf")
        record(to[0], p.get("message", ""))
        return {"timestamp": tick(), "results": [{"type": "SUCCESS"}]}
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
            out({"jsonrpc": "2.0", "method": "receive", "params": {"envelope": {
                "sourceUuid": CAROL, "sourceNumber": "+15550000003", "sourceName": "Carol", "timestamp": ts + 1,
                "dataMessage": {"timestamp": ts + 1, "message": "iphone"}}, "account": ME_NUM}})
        if "dm-say:" in msg:
            out({"jsonrpc": "2.0", "method": "receive", "params": {"envelope": {
                "source": "+15550000002", "sourceNumber": "+15550000002", "sourceUuid": BOB, "sourceName": "Bob",
                "sourceDevice": 1, "timestamp": ts + 1, "serverReceivedTimestamp": ts + 2, "serverDeliveredTimestamp": ts + 3,
                "dataMessage": {"timestamp": ts + 1, "message": msg.split("dm-say:", 1)[1], "expiresInSeconds": 0,
                                "isExpirationUpdate": False, "viewOnce": False}}, "account": ME_NUM}})
        if msg.startswith("dm-log:"):
            files["LOG1"] = b"sigcord debug log\nApp:     sigcord 1.0.0 (1001)\n----\n" + msg[7:].encode() + b"\n"
            files["PIC1"] = b"not a log"
            out({"jsonrpc": "2.0", "method": "receive", "params": {"envelope": {
                "sourceUuid": BOB, "sourceNumber": "+15550000002", "timestamp": ts + 1,
                "dataMessage": {"timestamp": ts + 1, "message": "sigcord debug log 1.0.0 (1001) Android",
                                "attachments": [{"contentType": "text/plain", "filename": "sigcord-debug-2026-12-15.txt",
                                                 "id": "LOG1", "size": len(files["LOG1"])}]}},
                "account": ME_NUM}})
            out({"jsonrpc": "2.0", "method": "receive", "params": {"envelope": {
                "sourceUuid": CAROL, "timestamp": ts + 2,
                "dataMessage": {"timestamp": ts + 2, "message": "a cat",
                                "attachments": [{"contentType": "image/jpeg", "filename": "cat.jpg", "id": "PIC1", "size": 9}]}},
                "account": ME_NUM}})
        if msg.startswith("echo:"):
            out({"jsonrpc": "2.0", "method": "receive", "params": {"envelope": {
                "source": "+15550000002", "sourceNumber": "+15550000002", "sourceUuid": BOB, "sourceName": "Bob",
                "sourceDevice": 1, "timestamp": ts + 1, "serverReceivedTimestamp": ts + 2, "serverDeliveredTimestamp": ts + 3,
                "dataMessage": {"timestamp": ts + 1, "message": msg[5:], "expiresInSeconds": 0, "viewOnce": False,
                                "groupInfo": {"groupId": gid, "groupName": groups[gid]["name"], "revision": 1, "type": "DELIVER"},
                                "quote": {"id": ts, "authorNumber": ME_NUM, "authorUuid": ME, "text": msg, "attachments": []}}},
                "account": ME_NUM}})
            out({"jsonrpc": "2.0", "method": "receive", "params": {"envelope": {
                "sourceUuid": BOB, "timestamp": ts + 4,
                "dataMessage": {"timestamp": ts + 4, "groupInfo": {"groupId": gid, "type": "DELIVER"},
                                "reaction": {"emoji": "🔥", "targetAuthorUuid": ME, "targetSentTimestamp": ts, "isRemove": False}}},
                "account": ME_NUM}})
        return {"timestamp": ts, "results": []}
    if method == "fakeDeleted":
        return deleted
    if method in ("sendReaction", "remoteDelete", "sendTyping"):
        if method == "remoteDelete":
            deleted.append(p["targetTimestamp"])
        return {"timestamp": tick(), "results": []}
    if method == "uploadStickerPack":
        path = p["path"]
        man = json.load(open(path))
        base = os.path.dirname(path)
        pid, key = os.urandom(16).hex(), os.urandom(32).hex()
        packs[pid] = [open(os.path.join(base, s["file"]), "rb").read() for s in man["stickers"]]
        return {"url": f"https://signal.art/addstickers/#pack_id={pid}&pack_key={key}"}
    if method == "addStickerPack":
        return {}
    if method == "getSticker":
        return {"data": base64.b64encode(packs[p["packId"]][int(p["stickerId"])]).decode()}
    raise ValueError(f"Method not implemented: {method}")


kept()
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    req = json.loads(line)
    try:
        result = handle(req["method"], req.get("params") or {})
        keep()
        out({"jsonrpc": "2.0", "result": result, "id": req["id"]})
    except Exception as e:  # noqa: BLE001
        out({"jsonrpc": "2.0", "error": {"code": -1, "message": str(e), "data": None}, "id": req["id"]})
