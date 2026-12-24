//! Writes starting corpora under fuzz/corpus/<target>/ (valid inputs the
//! fuzzers then mutate). Safe to rerun: files are named by content.
use guild_core::control::{encode, ControlEvent, ReactionEmoji};
use guild_core::ids::*;
use guild_core::manifest::*;
use std::collections::BTreeSet;
use std::path::Path;

fn write(target: &str, name: &str, bytes: &[u8]) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("corpus").join(target);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(format!("seed-{name}")), bytes).unwrap();
}

fn server() -> Manifest {
    let owner = Aci::new("owner");
    let mut m = Manifest::new("Night Owls", owner.clone(), GroupRef { id: GroupId([9; 32]), master_key: Some(MasterKey([7; 32])) });
    m.icon_emoji = Some("🦉".into());
    m.roles.push(Role { id: RoleId("mod".into()), name: "Moderator".into(), color: 0x2ecc71, emoji: Some("🛡️".into()), position: 10, permissions: Permissions(Permissions::KICK_MEMBERS.0 | Permissions::MANAGE_ROLES.0 | Permissions::MANAGE_CHANNELS.0), hoist: true, mentionable: false });
    m.roles.push(Role { id: RoleId("night".into()), name: "Night Shift".into(), color: 0x9b59b6, emoji: Some("🌙".into()), position: 1, permissions: Permissions::NONE, hoist: true, mentionable: false });
    m.members.insert(Aci::new("mod"), Member { roles: [RoleId("mod".into())].into(), ..Default::default() });
    m.members.insert(Aci::new("user"), Member { roles: [RoleId("night".into())].into(), ..Default::default() });
    m.members.insert(Aci::new("phone"), Member { sync: false, ..Default::default() });
    for (i, (name, vis, kind)) in [
        ("general", Visibility::Everyone, ChannelKind::Text),
        ("night-shift", Visibility::Roles([RoleId("night".into())].into()), ChannelKind::Text),
        ("announcements", Visibility::Everyone, ChannelKind::Announcement),
        ("mod-chat", Visibility::Roles(BTreeSet::from([RoleId("mod".into())])), ChannelKind::Text),
    ]
    .into_iter()
    .enumerate()
    {
        m.channels.push_back(Channel { id: ChannelId(format!("c{i}")), group: GroupRef { id: GroupId([i as u8; 32]), master_key: None }, name: name.into(), topic: "t".into(), category: None, position: i as i32, kind, visibility: vis, opt_in: false, slowmode: 0, forum: false, media: false, age_restricted: false, tags: vec![], overrides: vec![] });
    }
    m.emoji.push(CustomEmoji { name: "party_parrot".into(), pack: PackRef { pack_id: "00ff".into(), pack_key: "11ee".into() }, sticker_id: 0, fallback: "🦜".into(), animated: false });
    m
}

fn main() {
    // The player's test videos: H.264 with AAC, in fragments, and HEVC.
    for name in ["colours", "colours-frag", "colours-hevc"] {
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../crates/guild-core/assets/test").join(format!("{name}.mp4"));
        write("video_play", name, &std::fs::read(file).unwrap());
    }
    let base = server();
    let owner = base.owner.clone();
    let md = Aci::new("mod");
    let user = Aci::new("user");

    // manifest_update: [base, next, author]
    let mut seeds: Vec<(&str, Manifest, Aci)> = vec![];
    let mut n = base.next_version(&owner);
    n.name = "Night Owls 2".into();
    seeds.push(("rename", n, owner.clone()));
    let mut n = base.next_version(&md);
    n.members.remove(&user);
    n.removed.insert(user.clone());
    seeds.push(("kick", n, md.clone()));
    let mut n = base.next_version(&md);
    n.members.get_mut(&user).unwrap().roles.insert(RoleId("mod".into()));
    seeds.push(("grant", n, md.clone()));
    let mut n = base.next_version(&user);
    n.members.get_mut(&user).unwrap().roles.insert(RoleId("mod".into()));
    seeds.push(("escalate", n, user.clone()));
    let mut n = base.next_version(&owner);
    n.owner = md.clone();
    seeds.push(("transfer", n, owner.clone()));
    let mut n = base.next_version(&md);
    n.everyone_permissions = Permissions::ADMINISTRATOR;
    seeds.push(("everyone", n, md.clone()));
    for (name, next, author) in &seeds {
        write("manifest_update", name, &serde_json::to_vec(&(&base, next, author)).unwrap());
    }

    // control_decode: newline-separated message bodies.
    let mut big = base.clone();
    big.description = "x".repeat(6000); // forces several chunks
    let events = [
        ControlEvent::Manifest { manifest: base.clone() },
        ControlEvent::Manifest { manifest: big },
        ControlEvent::SyncRequest { server_id: base.server_id.clone(), have_version: 3 },
        ControlEvent::Reaction { target: MessageRef { group: GroupId([0; 32]), author: user.clone(), sent_at: 5 }, emoji: ReactionEmoji::Custom("party_parrot".into()), add: true },
        ControlEvent::Hello { server_id: base.server_id.clone(), client: "signal-guilds/0.1".into() },
    ];
    for (i, ev) in events.iter().enumerate() {
        let mut bodies = encode(ev);
        write("control_decode", &format!("ev{i}"), bodies.join("\n").as_bytes());
        bodies.reverse();
        write("control_decode", &format!("ev{i}-rev"), bodies.join("\n").as_bytes());
    }

    // segment
    for (i, s) in ["hi :party_parrot: 👋🏽 there ❤️", ":owl::a1: 10:30 👨‍👩‍👧 🏳️‍🌈 1️⃣ ©", ":thumbsup: a:b:c :+1:", "plain text"].iter().enumerate() {
        write("segment", &i.to_string(), s.as_bytes());
    }

    // signalcli_parse
    let g = "Pmpi+EfPWmsxiomLe9Nx2XF9HOE483p6iKiFj65iMwI=";
    let envs = [
        serde_json::json!({"sourceUuid": "a", "timestamp": 1000, "dataMessage": {"timestamp": 1000, "message": "hi", "groupInfo": {"groupId": g, "type": "DELIVER"},
            "quote": {"id": 900, "authorUuid": "b", "text": "earlier"}, "attachments": [{"contentType": "image/png", "filename": "a.png", "id": "att1", "size": 10}],
            "sticker": {"packId": "abcd", "stickerId": 2}}}),
        serde_json::json!({"sourceUuid": "a", "timestamp": 5, "dataMessage": {"timestamp": 5, "groupInfo": {"groupId": g}, "reaction": {"emoji": "👍", "targetAuthorUuid": "b", "targetSentTimestamp": 3, "isRemove": false}}}),
        serde_json::json!({"sourceUuid": "a", "timestamp": 7, "editMessage": {"targetSentTimestamp": 3, "dataMessage": {"timestamp": 7, "message": "fixed", "groupInfo": {"groupId": g}}}}),
        serde_json::json!({"sourceUuid": "me", "timestamp": 9, "syncMessage": {"sentMessage": {"timestamp": 9, "message": "from my phone", "groupInfo": {"groupId": g}}}}),
        serde_json::json!({"sourceUuid": "a", "timestamp": 8, "typingMessage": {"action": "STARTED", "timestamp": 8, "groupId": g}}),
        serde_json::json!({"id": g, "name": "Night Owls · #general", "isMember": true, "members": [{"uuid": "a", "isAdmin": true}], "pendingMembers": [], "admins": [{"uuid": "a"}], "permissionSendMessage": "ONLY_ADMINS"}),
        serde_json::json!({"number": "+1", "uuid": "a", "profile": {"givenName": "Ada", "familyName": "L"}}),
        serde_json::json!("https://signal.art/addstickers/#pack_id=00ff&pack_key=11ee"),
    ];
    for (i, e) in envs.iter().enumerate() {
        write("signalcli_parse", &i.to_string(), &serde_json::to_vec(e).unwrap());
    }
    println!("seeds written to {}/corpus", env!("CARGO_MANIFEST_DIR"));
}
