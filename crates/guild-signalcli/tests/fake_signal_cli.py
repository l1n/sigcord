"""A stand-in for `signal-cli jsonRpc` speaking the same JSON shapes (0.14.2).

Only what guild-signalcli uses. Messages that start with "echo:" make a fake
"Bob" answer in the same group, so tests can see incoming envelopes. Ones
that start with "dm-log:" make Bob send us a debug log 1:1 (and Carol a
picture), as testers' apps do (guild-admind's dev bot keeps the log).
"""
import base64, json, os, sys, time, uuid

ME_NUM = "+15550000001"
ME = "00000000-0000-4000-8000-000000000001"
BOB = "00000000-0000-4000-8000-00000000000b"
CAROL = "00000000-0000-4000-8000-00000000000c"
groups = {}
packs = {}
files = {}
clock = [int(time.time() * 1000)]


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


def handle(method, p):
    if method == "listAccounts":
        return [{"number": ME_NUM}]
    if method == "getUserStatus":
        return [{"recipient": ME_NUM, "number": ME_NUM, "uuid": ME, "isRegistered": True}]
    if method == "listContacts":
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
        groups[p["groupId"]]["members"].discard(ME)
        return {"timestamp": tick(), "results": []}
    if method == "listDevices":
        return [{"id": 1, "name": None, "createdTimestamp": 1765000000000, "lastSeenTimestamp": 1765800000000},
                {"id": 2, "name": "bridge", "createdTimestamp": 1765100000000, "lastSeenTimestamp": 1765800000000}]
    if method == "getAttachment":
        return {"data": base64.b64encode(files[p["id"]]).decode()}
    if method == "send":
        gid = p["groupId"]
        if ME not in groups[gid]["members"]:
            raise PermissionError("User is not a member in group")
        for a in as_list(p, "attachment"):
            if not os.path.isfile(a):
                raise FileNotFoundError(a)
        ts = tick()
        msg = p.get("message", "")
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
    if method in ("sendReaction", "remoteDelete", "sendTyping"):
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


for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    req = json.loads(line)
    try:
        out({"jsonrpc": "2.0", "result": handle(req["method"], req.get("params") or {}), "id": req["id"]})
    except Exception as e:  # noqa: BLE001
        out({"jsonrpc": "2.0", "error": {"code": -1, "message": str(e), "data": None}, "id": req["id"]})
