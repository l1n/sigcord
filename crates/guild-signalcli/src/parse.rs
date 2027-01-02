//! Mapping signal-cli's JSON (as of 0.14.11) onto guild-core types. Kept
//! separate and pure so it can be tested against captured JSON.

use guild_core_signal::rich;
use guild_core_signal::backend::*;
use guild_core_signal::ids::*;
use serde_json::Value;

#[derive(Debug, Default)]
pub struct Mapped {
    pub events: Vec<BackendEvent>,
    /// Groups whose state changed; the caller re-reads them with listGroups.
    pub group_changed: Vec<GroupId>,
    /// The group revision each group message named (revisions.rs).
    pub revisions: Vec<(GroupId, u64)>,
    /// What someone wrote to us 1:1, apart from `events`: most of who uses
    /// this backend mustn't keep it (`SignalCliOptions::direct`).
    pub direct: Vec<BackendEvent>,
}

fn s<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k).and_then(Value::as_str).filter(|x| !x.is_empty())
}
fn u(v: &Value, k: &str) -> Option<u64> {
    v.get(k).and_then(Value::as_u64)
}

pub fn envelope(env: &Value, me: &Aci) -> Mapped {
    let mut out = Mapped::default();
    let Some(author) = s(env, "sourceUuid").map(|x| Aci(x.to_string())) else { return out };
    let ts = u(env, "timestamp").unwrap_or(0);
    if let Some(dm) = env.get("dataMessage") {
        data(dm, &author, u(dm, "timestamp").unwrap_or(ts), None, &mut out);
        if author != *me {
            direct(dm, &author, u(dm, "timestamp").unwrap_or(ts), &mut out);
        }
    }
    if let Some(em) = env.get("editMessage") {
        if let (Some(target), Some(dm)) = (u(em, "targetSentTimestamp"), em.get("dataMessage")) {
            data(dm, &author, u(dm, "timestamp").unwrap_or(ts), Some(target), &mut out);
        }
    }
    if let Some(sent) = env.get("syncMessage").and_then(|m| m.get("sentMessage")) {
        // Something we sent from another device: the data message fields
        // are inlined, an edit is nested.
        if let Some(em) = sent.get("editMessage") {
            if let (Some(target), Some(dm)) = (u(em, "targetSentTimestamp"), em.get("dataMessage")) {
                data(dm, me, u(dm, "timestamp").unwrap_or(ts), Some(target), &mut out);
            }
        } else {
            data(sent, me, u(sent, "timestamp").unwrap_or(ts), None, &mut out);
        }
    }
    // Read on another of our devices.
    if let Some(reads) = env.get("syncMessage").and_then(|m| m.get("readMessages")).and_then(Value::as_array) {
        let reads: Vec<(Aci, u64)> = reads
            .iter()
            .filter_map(|r| Some((Aci(s(r, "senderUuid").or_else(|| s(r, "sender"))?.into()), u(r, "timestamp")?)))
            .collect();
        if !reads.is_empty() {
            out.events.push(BackendEvent::ReadSync { reads });
        }
    }
    if let Some(t) = env.get("typingMessage") {
        if let Some(g) = s(t, "groupId").and_then(|g| GroupId::from_base64(g).ok()) {
            let started = s(t, "action").map(|a| a.eq_ignore_ascii_case("STARTED")).unwrap_or(false);
            out.events.push(BackendEvent::Typing { group: g, author, started });
        }
    }
    out
}

/// The words of a 1:1 message to us, in the chat with its author. Only
/// those: what reads them (the bridge's codes) wants no files or reactions.
fn direct(dm: &Value, author: &Aci, sent_at: u64, out: &mut Mapped) {
    if dm.get("groupInfo").is_some_and(|g| !g.is_null()) {
        return;
    }
    let (Some(group), Some(body)) = (dm_group(author), s(dm, "message")) else { return };
    let meta = MessageMeta {
        expire_timer: u(dm, "expiresInSeconds").map(|t| t as u32),
        view_once: dm.get("viewOnce").and_then(Value::as_bool).unwrap_or(false),
        ranges: ranges(dm),
        ..Default::default()
    };
    out.direct.push(BackendEvent::Message { group, author: author.clone(), sent_at, body: body.into(), quote: None, sticker: None, attachments: vec![], edit_of: None, meta });
}

fn data(dm: &Value, author: &Aci, sent_at: u64, edit_of: Option<u64>, out: &mut Mapped) {
    let Some(gi) = dm.get("groupInfo") else { return };
    let Some(group) = s(gi, "groupId").and_then(|g| GroupId::from_base64(g).ok()) else { return };
    let kind = s(gi, "type").unwrap_or("DELIVER");
    if kind.eq_ignore_ascii_case("UPDATE") || kind.eq_ignore_ascii_case("QUIT") {
        out.group_changed.push(group);
    }
    if let Some(rev) = u(gi, "revision") {
        out.revisions.push((group, rev));
    }
    if let Some(r) = dm.get("reaction") {
        if let (Some(emoji), Some(target_author), Some(target_ts)) =
            (s(r, "emoji"), s(r, "targetAuthorUuid"), u(r, "targetSentTimestamp"))
        {
            out.events.push(BackendEvent::Reaction {
                group,
                author: author.clone(),
                target: MessageRef { group, author: Aci(target_author.into()), sent_at: target_ts },
                emoji: emoji.into(),
                remove: r.get("isRemove").and_then(Value::as_bool).unwrap_or(false),
                at: sent_at,
            });
        }
        return;
    }
    if let Some(d) = dm.get("remoteDelete") {
        // (`timestamp` says the same, and is to go.)
        if let Some(t) = u(d, "targetTimestamp").or_else(|| u(d, "timestamp")) {
            out.events.push(BackendEvent::Delete { group, author: author.clone(), target_sent_at: t });
        }
        return;
    }
    // signal-cli passes on only an admin's.
    if let Some(d) = dm.get("adminDelete") {
        if let (Some(whose), Some(t)) = (s(d, "targetAuthorUuid"), u(d, "targetTimestamp")) {
            let target = MessageRef { group, author: Aci(whose.into()), sent_at: t };
            out.events.push(BackendEvent::AdminDelete { group, author: author.clone(), target });
        }
        return;
    }
    let body = s(dm, "message").unwrap_or("").to_string();
    let sticker = dm.get("sticker").and_then(|st| {
        Some(Sticker {
            pack: PackRef { pack_id: s(st, "packId")?.into(), pack_key: String::new() },
            sticker_id: u(st, "stickerId")? as u32,
            emoji: String::new(),
        })
    });
    let attachments: Vec<Attachment> = dm
        .get("attachments")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                // A long message's words, which `message` has in full.
                .filter(|x| s(x, "contentType") != Some("text/x-signal-plain"))
                .filter_map(|x| {
                    Some(Attachment {
                        id: s(x, "id")?.into(),
                        content_type: s(x, "contentType").unwrap_or("application/octet-stream").into(),
                        file_name: s(x, "filename").map(String::from),
                        size: u(x, "size").unwrap_or(0),
                        width: u(x, "width").unwrap_or(0) as u32,
                        height: u(x, "height").unwrap_or(0) as u32,
                        voice: x.get("isVoiceNote").and_then(Value::as_bool).unwrap_or(false),
                        ..Default::default()
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let poll = dm.get("pollCreate").and_then(|p| {
        Some(PollSpec {
            question: s(p, "question")?.into(),
            options: p.get("options")?.as_array()?.iter().filter_map(Value::as_str).map(String::from).collect(),
            allow_multiple: p.get("allowMultiple").and_then(Value::as_bool).unwrap_or(false),
        })
    });
    if body.is_empty() && sticker.is_none() && attachments.is_empty() && poll.is_none() {
        return;
    }
    let quote = dm.get("quote").and_then(|q| {
        Some(Quote {
            author: Aci(s(q, "authorUuid")?.into()),
            sent_at: u(q, "id")?,
            text: s(q, "text").unwrap_or("").into(),
            ranges: ranges(q),
            group: None,
        })
    });
    let meta = MessageMeta {
        expire_timer: u(dm, "expiresInSeconds").map(|t| t as u32),
        view_once: dm.get("viewOnce").and_then(Value::as_bool).unwrap_or(false),
        ranges: ranges(dm),
        // The bridge puts it on Discord in words. Votes aren't mapped.
        poll,
        // The admin daemon has no use for these.
        previews: vec![],
        // Calls aren't mapped from signal-cli.
        call: None,
        special: None,
        server_guid: None,
    };
    out.events.push(BackendEvent::Message { group, author: author.clone(), sent_at, body, quote, sticker, attachments, edit_of, meta });
}

/// signal-cli's `mentions` and `textStyles` → body ranges.
fn ranges(v: &Value) -> Vec<rich::BodyRange> {
    let list = |k: &str| v.get(k).and_then(Value::as_array).cloned().unwrap_or_default();
    let at = |r: &Value| Some((u(r, "start")? as u32, u(r, "length")? as u32));
    let mut out: Vec<rich::BodyRange> = list("mentions")
        .iter()
        .filter_map(|m| {
            let (start, length) = at(m)?;
            Some(rich::BodyRange { start, length, kind: rich::RangeKind::Mention { aci: Aci(s(m, "uuid")?.into()) } })
        })
        .collect();
    out.extend(list("textStyles").iter().filter_map(|t| {
        let (start, length) = at(t)?;
        let kind = match s(t, "style")? {
            "BOLD" => rich::RangeKind::Bold,
            "ITALIC" => rich::RangeKind::Italic,
            "SPOILER" => rich::RangeKind::Spoiler,
            "STRIKETHROUGH" => rich::RangeKind::Strikethrough,
            "MONOSPACE" => rich::RangeKind::Monospace,
            _ => return None,
        };
        Some(rich::BodyRange { start, length, kind })
    }));
    out
}

/// Body ranges → signal-cli's `send` arguments: mentions as
/// "start:length:uuid", styles as "start:length:STYLE".
pub fn range_args(rs: &[rich::BodyRange]) -> (Vec<String>, Vec<String>) {
    let (mut mentions, mut styles) = (vec![], vec![]);
    for r in rs {
        let style = match &r.kind {
            rich::RangeKind::Mention { aci } => {
                mentions.push(format!("{}:{}:{}", r.start, r.length, aci.0));
                continue;
            }
            rich::RangeKind::Bold => "BOLD",
            rich::RangeKind::Italic => "ITALIC",
            rich::RangeKind::Spoiler => "SPOILER",
            rich::RangeKind::Strikethrough => "STRIKETHROUGH",
            rich::RangeKind::Monospace => "MONOSPACE",
        };
        styles.push(format!("{}:{}:{style}", r.start, r.length));
    }
    (mentions, styles)
}

/// A permission of `listGroups`: "EVERY_MEMBER" or "ONLY_ADMINS" (or
/// missing, which we take as admins only).
fn who_may(g: &Value, key: &str) -> WhoMay {
    match s(g, key) {
        Some(p) if p.eq_ignore_ascii_case("EVERY_MEMBER") => WhoMay::Members,
        _ => WhoMay::Admins,
    }
}

/// One entry of `listGroups`.
pub fn group(g: &Value) -> Option<GroupInfo> {
    let id = GroupId::from_base64(s(g, "id")?).ok()?;
    let mut info = GroupInfo {
        group: GroupRef { id, master_key: None },
        title: s(g, "name").unwrap_or("").into(),
        description: s(g, "description").unwrap_or("").into(),
        members: Default::default(),
        admins: Default::default(),
        announcement_only: s(g, "permissionSendMessage").map(|p| p.eq_ignore_ascii_case("ONLY_ADMINS")).unwrap_or(false),
        pending: Default::default(),
        requesting: Default::default(),
        // listGroups doesn't say whether the link needs approval; ours
        // always do (the planner turns links on with approval).
        invite_link: s(g, "groupInviteLink").filter(|u| !u.is_empty()).map(|u| GroupLink { url: u.into(), approval: true }),
        disappearing_timer: u(g, "messageExpirationTime").map(|t| t as u32).filter(|t| *t > 0),
        access: GroupAccess { details: who_may(g, "permissionEditDetails"), members: who_may(g, "permissionAddMember") },
        avatar: String::new(),
        ended: g.get("isTerminated").and_then(Value::as_bool).unwrap_or(false),
    };
    for m in g.get("members").and_then(Value::as_array).into_iter().flatten() {
        if let Some(uuid) = s(m, "uuid") {
            let a = Aci(uuid.into());
            if m.get("isAdmin").and_then(Value::as_bool).unwrap_or(false) {
                info.admins.insert(a.clone());
            }
            info.members.insert(a);
        }
    }
    // Older signal-cli versions list admins separately.
    for m in g.get("admins").and_then(Value::as_array).into_iter().flatten() {
        if let Some(uuid) = s(m, "uuid") {
            info.admins.insert(Aci(uuid.into()));
        }
    }
    for m in g.get("pendingMembers").and_then(Value::as_array).into_iter().flatten() {
        if let Some(uuid) = s(m, "uuid") {
            info.pending.insert(Aci(uuid.into()));
        }
    }
    for m in g.get("requestingMembers").and_then(Value::as_array).into_iter().flatten() {
        if let Some(uuid) = s(m, "uuid") {
            info.requesting.insert(Aci(uuid.into()));
        }
    }
    Some(info)
}

/// One entry of `listContacts`.
pub fn contact(c: &Value) -> Option<Contact> {
    let aci = Aci(s(c, "uuid")?.into());
    let profile = c.get("profile");
    let profile_name = profile.map(|p| {
        [s(p, "givenName"), s(p, "familyName")].into_iter().flatten().collect::<Vec<_>>().join(" ")
    });
    let joined = [s(c, "givenName"), s(c, "familyName")].into_iter().flatten().collect::<Vec<_>>().join(" ");
    let name = s(c, "nickName")
        .map(String::from)
        .or_else(|| s(c, "name").map(String::from))
        .or_else(|| Some(joined).filter(|x| !x.is_empty()))
        .or_else(|| profile_name.filter(|x| !x.is_empty()))
        .or_else(|| s(c, "username").map(String::from))
        .or_else(|| s(c, "number").map(String::from))
        .unwrap_or_default();
    Some(Contact { aci, name, number: s(c, "number").map(String::from) })
}

/// Parse `https://signal.art/addstickers/#pack_id=…&pack_key=…`.
pub fn pack_from_url(url: &str) -> Option<PackRef> {
    let frag = url.split_once('#')?.1;
    let mut id = None;
    let mut key = None;
    for kv in frag.split('&') {
        match kv.split_once('=') {
            Some(("pack_id", v)) => id = Some(v.to_string()),
            Some(("pack_key", v)) => key = Some(v.to_string()),
            _ => {}
        }
    }
    Some(PackRef { pack_id: id?, pack_key: key? })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const G: &str = "Pmpi+EfPWmsxiomLe9Nx2XF9HOE483p6iKiFj65iMwI=";

    #[test]
    fn group_message_with_quote_sticker_and_attachment() {
        let env = json!({
            "sourceNumber": "+33123456789", "sourceUuid": "aaaa", "sourceName": "A", "sourceDevice": 1,
            "timestamp": 1000,
            "dataMessage": {
                "timestamp": 1000, "message": "hi :party_parrot:",
                "groupInfo": {"groupId": G, "groupName": "x", "revision": 3, "type": "DELIVER"},
                "quote": {"id": 900, "authorNumber": "+1", "authorUuid": "bbbb", "text": "earlier", "attachments": []},
                "attachments": [{"contentType": "image/png", "filename": "a.png", "id": "att1", "size": 10, "width": 2, "height": 3, "isVoiceNote": false},
                    {"contentType": "audio/aac", "filename": null, "id": "att2", "size": 10, "isVoiceNote": true}],
                "sticker": {"packId": "abcd", "stickerId": 2}
            }
        });
        let m = envelope(&env, &Aci("me".into()));
        assert_eq!(m.events.len(), 1);
        let BackendEvent::Message { group, author, sent_at, body, quote, sticker, attachments, edit_of, .. } = &m.events[0] else { panic!() };
        assert_eq!(group.to_base64(), G);
        assert_eq!(author.0, "aaaa");
        assert_eq!(*sent_at, 1000);
        assert_eq!(body, "hi :party_parrot:");
        assert_eq!(quote.as_ref().unwrap().sent_at, 900);
        assert_eq!(sticker.as_ref().unwrap().sticker_id, 2);
        assert_eq!(attachments[0].id, "att1");
        assert_eq!(attachments.iter().map(|a| a.voice).collect::<Vec<_>>(), [false, true]);
        assert!(edit_of.is_none());
    }

    #[test]
    fn reaction_delete_edit_typing_sync_and_group_update() {
        let me = Aci("me".into());
        let r = envelope(&json!({"sourceUuid": "a", "timestamp": 5, "dataMessage": {"timestamp": 5,
            "groupInfo": {"groupId": G, "type": "DELIVER"},
            "reaction": {"emoji": "👍", "targetAuthorUuid": "b", "targetSentTimestamp": 3, "isRemove": false}}}), &me);
        assert!(matches!(&r.events[0], BackendEvent::Reaction { emoji, target, .. } if emoji == "👍" && target.sent_at == 3));

        let d = envelope(&json!({"sourceUuid": "a", "timestamp": 6, "dataMessage": {"timestamp": 6,
            "groupInfo": {"groupId": G}, "remoteDelete": {"timestamp": 3}}}), &me);
        assert!(matches!(&d.events[0], BackendEvent::Delete { target_sent_at: 3, .. }));

        let e = envelope(&json!({"sourceUuid": "a", "timestamp": 7, "editMessage": {"targetSentTimestamp": 3,
            "dataMessage": {"timestamp": 7, "message": "fixed", "groupInfo": {"groupId": G}}}}), &me);
        assert!(matches!(&e.events[0], BackendEvent::Message { edit_of: Some(3), body, .. } if body == "fixed"));

        let t = envelope(&json!({"sourceUuid": "a", "timestamp": 8, "typingMessage": {"action": "STARTED", "timestamp": 8, "groupId": G}}), &me);
        assert!(matches!(&t.events[0], BackendEvent::Typing { started: true, .. }));

        let f = envelope(&json!({"sourceUuid": "a", "timestamp": 3, "dataMessage": {"timestamp": 3, "message": "hi \u{FFFC} **",
            "groupInfo": {"groupId": G},
            "mentions": [{"uuid": "b", "start": 3, "length": 1}],
            "textStyles": [{"style": "BOLD", "start": 0, "length": 2}, {"style": "WAVY", "start": 0, "length": 1}]}}), &me);
        let BackendEvent::Message { meta, .. } = &f.events[0] else { panic!() };
        assert_eq!(meta.ranges, vec![
            rich::BodyRange { start: 3, length: 1, kind: rich::RangeKind::Mention { aci: Aci("b".into()) } },
            rich::BodyRange { start: 0, length: 2, kind: rich::RangeKind::Bold },
        ]);
        assert_eq!(range_args(&meta.ranges), (vec!["3:1:b".to_string()], vec!["0:2:BOLD".to_string()]));
        let r = envelope(&json!({"sourceUuid": "me", "timestamp": 9, "syncMessage": {"readMessages": [
            {"senderUuid": "a1", "timestamp": 5}, {"sender": "a2", "timestamp": 6}, {"timestamp": 7}
        ]}}), &me);
        assert_eq!(r.events, vec![BackendEvent::ReadSync { reads: vec![(Aci("a1".into()), 5), (Aci("a2".into()), 6)] }]);
        let s = envelope(&json!({"sourceUuid": "me", "timestamp": 9, "syncMessage": {"sentMessage": {
            "destination": null, "timestamp": 9, "message": "from my phone", "groupInfo": {"groupId": G, "type": "DELIVER"}}}}), &me);
        assert!(matches!(&s.events[0], BackendEvent::Message { author, body, .. } if author == &me && body == "from my phone"));

        let u = envelope(&json!({"sourceUuid": "a", "timestamp": 10, "dataMessage": {"timestamp": 10,
            "groupInfo": {"groupId": G, "type": "UPDATE", "revision": 4}}}), &me);
        assert!(u.events.is_empty());
        assert_eq!(u.group_changed.len(), 1);
    }

    /// An admin's delete, a poll, and words so long that they came as a file,
    /// which `message` has too.
    #[test]
    fn admin_deletes_polls_and_long_texts() {
        let me = Aci("me".into());
        let of = |mut d: Value| {
            d["timestamp"] = json!(7);
            d["groupInfo"] = json!({"groupId": G, "groupName": "x", "revision": 3, "type": "DELIVER"});
            envelope(&json!({"sourceUuid": "a", "timestamp": 7, "dataMessage": d}), &me).events
        };
        let d = of(json!({"message": null, "adminDelete": {"targetAuthor": "+1", "targetAuthorNumber": "+1", "targetAuthorUuid": "b", "targetTimestamp": 3, "targetSentTimestamp": 3}}));
        assert!(matches!(&d[..], [BackendEvent::AdminDelete { author, target, .. }] if author.0 == "a" && target.author.0 == "b" && target.sent_at == 3), "{d:?}");
        let d = of(json!({"message": null, "remoteDelete": {"targetTimestamp": 3}}));
        assert!(matches!(&d[..], [BackendEvent::Delete { target_sent_at: 3, .. }]), "{d:?}");
        let p = of(json!({"message": null, "pollCreate": {"question": "Owls?", "allowMultiple": true, "options": ["yes", "no"]}}));
        let [BackendEvent::Message { meta, .. }] = &p[..] else { panic!("{p:?}") };
        assert_eq!(meta.poll, Some(PollSpec { question: "Owls?".into(), options: vec!["yes".into(), "no".into()], allow_multiple: true }));
        let file = |kind: &str| json!({"contentType": kind, "filename": null, "id": kind, "size": 9, "width": null, "height": null, "caption": null, "uploadTimestamp": null, "isVoiceNote": false});
        let l = of(json!({"message": "all of it", "attachments": [file("text/x-signal-plain"), file("text/plain")]}));
        let [BackendEvent::Message { attachments, .. }] = &l[..] else { panic!("{l:?}") };
        assert_eq!(attachments.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["text/plain"]);
    }

    #[test]
    fn direct_messages_are_apart() {
        let (me, ann) = (Aci("00000000-0000-4000-8000-000000000001".into()), Aci("00000000-0000-4000-8000-00000000000a".into()));
        // As signal-cli 0.14.11 gives a 1:1 message: no groupInfo.
        let env = |who: &Aci, d: Value| json!({"source": "+1", "sourceNumber": "+1", "sourceUuid": who.0, "sourceName": "Ann", "sourceDevice": 1,
            "timestamp": 7, "serverReceivedTimestamp": 8, "serverDeliveredTimestamp": 9, "dataMessage": d});
        let m = envelope(&env(&ann, json!({"timestamp": 7, "message": "ABCD-EFGH", "expiresInSeconds": 60, "isExpirationUpdate": false, "viewOnce": false})), &me);
        assert!(m.events.is_empty(), "never among the rest");
        let [BackendEvent::Message { group, author, sent_at, body, meta, .. }] = &m.direct[..] else { panic!("{:?}", m.direct) };
        assert_eq!((dm_peer(group), author, *sent_at, body.as_str(), meta.expire_timer), (Some(ann.clone()), &ann, 7, "ABCD-EFGH", Some(60)));
        // A group's message isn't one, nor what has no words, nor our own.
        assert!(envelope(&env(&ann, json!({"timestamp": 7, "message": "hi", "groupInfo": {"groupId": G, "type": "DELIVER"}})), &me).direct.is_empty());
        assert!(envelope(&env(&ann, json!({"timestamp": 7, "message": null, "reaction": {"emoji": "x"}})), &me).direct.is_empty());
        assert!(envelope(&env(&me, json!({"timestamp": 7, "message": "note"})), &me).direct.is_empty());
    }

    #[test]
    fn list_groups_entry() {
        let g = group(&json!({"id": G, "name": "Night Owls · #general", "description": "d", "isMember": true,
            "members": [{"number": "+1", "uuid": "a", "isAdmin": true}, {"number": null, "uuid": "b", "isAdmin": false, "label": "Mod"}],
            "pendingMembers": [{"number": null, "uuid": "c"}], "requestingMembers": [], "admins": [{"number": "+1", "uuid": "a"}],
            "banned": [], "permissionAddMember": "ONLY_ADMINS", "permissionEditDetails": "ONLY_ADMINS",
            "permissionSendMessage": "ONLY_ADMINS", "groupInviteLink": null})).unwrap();
        assert_eq!(g.members.len(), 2);
        assert!(g.admins.contains(&Aci("a".into())));
        assert!(!g.admins.contains(&Aci("b".into())));
        assert!(g.pending.contains(&Aci("c".into())));
        assert!(g.announcement_only);
        // An older signal-cli doesn't say whether a group has ended.
        assert!(!g.ended);
        assert!(group(&json!({"id": G, "name": "x", "members": [], "isTerminated": true})).unwrap().ended);
        assert!(g.requesting.is_empty() && g.invite_link.is_none());
        let g = group(&json!({"id": G, "name": "x", "members": [], "requestingMembers": [{"number": null, "uuid": "d"}],
            "groupInviteLink": "https://signal.group/#CjQK"})).unwrap();
        assert!(g.requesting.contains(&Aci("d".into())));
        assert_eq!(g.invite_link.unwrap().url, "https://signal.group/#CjQK");
    }

    #[test]
    fn contacts_and_pack_urls() {
        let c = contact(&json!({"number": "+1", "uuid": "a", "name": "", "givenName": null, "profile": {"givenName": "Ada", "familyName": "L"}})).unwrap();
        assert_eq!(c.name, "Ada L");
        let p = pack_from_url("https://signal.art/addstickers/#pack_id=00ff&pack_key=11ee").unwrap();
        assert_eq!((p.pack_id.as_str(), p.pack_key.as_str()), ("00ff", "11ee"));
    }
}
