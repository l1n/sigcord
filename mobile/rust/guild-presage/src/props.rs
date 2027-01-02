//! Property tests (proptest). Host-only, run by `cargo test -p guild-presage`.
//!
//! * Event mapping: arbitrary group/sync/edit/typing protobufs (and raw bytes
//!   decoded as protobufs) never panic, and map to the events a small
//!   reference model predicts, consistently across the DataMessage, edit and
//!   sent-transcript wrappings.
//! * Group admin: random groups and requested changes build `Actions` that
//!   decrypt back through libsignal-service-rs's `decrypt_group_change` and,
//!   applied to the group, give the requested state; new groups round-trip
//!   through `decrypt_group`. Verified offline only, against a locally
//!   generated zkgroup server (fewer cases: the zero-knowledge crypto is slow
//!   in debug builds).
//!
//! Not translated: a test.

use crate::admin::{build_actions, build_label_action, build_new_group, guild_access_control};
use crate::mapping::{self, aci_of, attachment_id, group_id_of, map_content, pointer_from_id};
use guild_core::backend::{BackendEvent, GroupChange, MessageMeta};
use guild_core::ids::{Aci, GroupId, MessageRef};
use presage::libsignal_service::content::ContentBody;
use presage::libsignal_service::groups_v2::{
    decrypt_group, Group, GroupChange as Gc, GroupMemberCandidate, GroupOperations, Member, PendingMember, Role,
};
use presage::libsignal_service::prelude::{GroupMasterKey, GroupSecretParams, ProfileKey, ProtobufMessage, Uuid};
use presage::libsignal_service::protocol::Aci as LAci;
use presage::libsignal_service::zkgroup::profiles::ExpiringProfileKeyCredential;
use presage::libsignal_service::zkgroup::{ServerSecretParams, Timestamp};
use presage::proto::{
    self, data_message, sync_message, AttachmentPointer, DataMessage, EditMessage, GroupContextV2, SyncMessage,
    TypingMessage,
};
use proptest::collection::{btree_set, vec};
use proptest::option;
use proptest::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

// ----------------------------------------------------------- strategies

fn text() -> BoxedStrategy<String> {
    prop_oneof![Just(String::new()), "(?s).{0,40}", "(?s).{200,400}"]
    .boxed()
}

fn uuid() -> BoxedStrategy<Uuid> {
    any::<[u8; 16]>().prop_map(Uuid::from_bytes)
    .boxed()
}

/// The string and binary ACI fields protobufs carry: well-formed, prefixed,
/// garbage, or absent.
fn aci_fields() -> BoxedStrategy<(Option<String>, Option<Vec<u8>>)> {
    let string = option::of(prop_oneof![
        uuid().prop_map(|u| u.to_string()),
        uuid().prop_map(|u| format!("ACI:{u}")),
        uuid().prop_map(|u| format!("PNI:{u}")),
        ".{0,40}",
    ]);
    let binary =
        option::of(prop_oneof![uuid().prop_map(|u| u.as_bytes().to_vec()), vec(any::<u8>(), 0..20)]);
    (string, binary)
    .boxed()
}

fn group_ctx() -> BoxedStrategy<Option<GroupContextV2>> {
    let key = prop_oneof![4 => vec(any::<u8>(), 32..=32), 1 => vec(any::<u8>(), 0..40)];
    option::weighted(
        0.85,
        (option::weighted(0.95, key), option::of(any::<u32>()), option::of(vec(any::<u8>(), 0..8))).prop_map(
            |(master_key, revision, group_change)| GroupContextV2 { master_key, revision, group_change },
        ),
    )
    .boxed()
}

fn pointer() -> BoxedStrategy<AttachmentPointer> {
    (
        option::of(".{0,20}"),
        option::of(".{0,20}"),
        option::of(any::<u32>()),
        option::of(any::<u32>()),
        option::of(any::<u32>()),
        option::of(vec(any::<u8>(), 0..64)),
        option::of(vec(any::<u8>(), 0..32)),
        option::of(".{0,20}"),
    )
        .prop_map(|(content_type, file_name, size, width, height, key, digest, cdn_key)| AttachmentPointer {
            content_type,
            file_name,
            size,
            width,
            height,
            key,
            digest,
            attachment_identifier: cdn_key.map(proto::attachment_pointer::AttachmentIdentifier::CdnKey),
            ..Default::default()
        })
    .boxed()
}

fn data_message() -> BoxedStrategy<DataMessage> {
    let reaction = option::of((option::of(text()), option::of(any::<bool>()), aci_fields(), option::of(any::<u64>())))
        .prop_map(|r| {
            r.map(|(emoji, remove, (target_author_aci, target_author_aci_binary), target_sent_timestamp)| {
                data_message::Reaction { emoji, remove, target_author_aci, target_author_aci_binary, target_sent_timestamp }
            })
        });
    let delete = option::of(option::of(any::<u64>()))
        .prop_map(|d| d.map(|target_sent_timestamp| data_message::Delete { target_sent_timestamp }));
    let quote = option::of((option::of(any::<u64>()), aci_fields(), option::of(text()))).prop_map(|q| {
        q.map(|(id, (author_aci, author_aci_binary), text)| data_message::Quote {
            id,
            author_aci,
            author_aci_binary,
            text,
            ..Default::default()
        })
    });
    let sticker = option::of((
        option::of(vec(any::<u8>(), 0..32)),
        option::of(vec(any::<u8>(), 0..32)),
        option::of(any::<u32>()),
        option::of(text()),
    ))
    .prop_map(|s| {
        s.map(|(pack_id, pack_key, sticker_id, emoji)| data_message::Sticker {
            pack_id,
            pack_key,
            sticker_id,
            emoji,
            data: None,
        })
    });
    (
        option::of(text()),
        group_ctx(),
        option::of(any::<u64>()),
        prop_oneof![3 => Just(None), 1 => reaction],
        prop_oneof![3 => Just(None), 1 => delete],
        quote,
        sticker,
        vec(pointer(), 0..3),
    )
        .prop_map(|(body, group_v2, timestamp, reaction, delete, quote, sticker, attachments)| DataMessage {
            body,
            group_v2,
            timestamp,
            reaction,
            delete,
            quote,
            sticker,
            attachments,
            ..Default::default()
        })
    .boxed()
}

// ----------------------------------------------------------- reference model

fn model_aci(s: Option<&String>, b: Option<&Vec<u8>>) -> Option<Aci> {
    match b.filter(|b| b.len() == 16) {
        Some(b) => Some(aci_of(Uuid::from_slice(b).unwrap())),
        None => {
            let s = s?;
            let s = s.strip_prefix("ACI:").unwrap_or(s);
            Uuid::parse_str(s).ok().map(aci_of)
        }
    }
}

/// The same events naming chat `to` instead of `from`, everywhere.
fn regroup(evs: Vec<BackendEvent>, from: &GroupId, to: &GroupId) -> Vec<BackendEvent> {
    let (from, to) = (from.to_base64(), to.to_base64());
    let json = serde_json::to_string(&evs).unwrap().replace(&format!("\"{from}\""), &format!("\"{to}\""));
    serde_json::from_str(&json).unwrap()
}

/// What one data message should map to, written independently of `mapping`.
fn expected(author: &Aci, ts: u64, d: &DataMessage, edit_of: Option<u64>) -> Vec<BackendEvent> {
    // A group's message, or with no group context a 1:1 message with its
    // sender; a broken group context is neither.
    let group = match &d.group_v2 {
        None => match guild_core::ids::dm_group(author) {
            Some(g) => g,
            None => return vec![],
        },
        Some(ctx) => match ctx.master_key.as_ref().filter(|k| k.len() == 32) {
            Some(mk) => group_id_of(&mk.clone().try_into().unwrap()),
            None => return vec![],
        },
    };
    let at = d.timestamp.unwrap_or(ts);
    if d.group_v2.is_none() && d.flags.unwrap_or(0) & 2 != 0 {
        return vec![BackendEvent::DmTimer { group, author: author.clone(), timer: d.expire_timer.filter(|t| *t > 0) }];
    }
    if let Some(r) = &d.reaction {
        let target = model_aci(r.target_author_aci.as_ref(), r.target_author_aci_binary.as_ref());
        return match (target, r.target_sent_timestamp) {
            (Some(target_author), Some(sent_at)) => vec![BackendEvent::Reaction {
                group,
                author: author.clone(),
                target: MessageRef { group, author: target_author, sent_at },
                emoji: r.emoji.clone().unwrap_or_default(),
                remove: r.remove == Some(true),
                at,
            }],
            _ => vec![],
        };
    }
    if let Some(del) = &d.delete {
        return del
            .target_sent_timestamp
            .map(|t| BackendEvent::Delete { group, author: author.clone(), target_sent_at: t })
            .into_iter()
            .collect();
    }
    let sticker_ok = d.sticker.as_ref().is_some_and(|s| s.pack_id.is_some() && s.pack_key.is_some() && s.sticker_id.is_some());
    let body = d.body.clone().unwrap_or_default();
    if body.is_empty() && !sticker_ok && d.attachments.is_empty() {
        return vec![];
    }
    // Field-level details are checked in `check_message`.
    vec![BackendEvent::Message {
        group,
        author: author.clone(),
        sent_at: at,
        body,
        quote: None,
        sticker: None,
        attachments: vec![],
        edit_of,
        meta: MessageMeta {
            expire_timer: d.expire_timer,
            view_once: d.is_view_once.unwrap_or(false),
            ranges: mapping::ranges_of(&d.body_ranges),
            // Generated messages have no polls; polls are covered in
            // mapping's own tests.
            poll: None,
            previews: d.preview.iter().filter_map(mapping::preview_of).collect(),
            call: None,
            special: None,
            server_guid: None,
        },
    }]
}

/// Compare with the model, checking message details field by field.
fn check(got: &[BackendEvent], want: &[BackendEvent], d: &DataMessage) -> Result<(), TestCaseError> {
    prop_assert_eq!(got.len(), want.len(), "got {:?}", got);
    for (g, w) in got.iter().zip(want) {
        match (g, w) {
            (
                BackendEvent::Message { group, author, sent_at, body, quote, sticker, attachments, edit_of, meta },
                BackendEvent::Message { group: wg, author: wa, sent_at: ws, body: wb, edit_of: we, meta: wm, .. },
            ) => {
                prop_assert_eq!((group, author, sent_at, body, edit_of), (wg, wa, ws, wb, we));
                prop_assert_eq!(meta, wm);
                // Quote: present iff the protobuf quote names a parseable author and an id.
                let want_quote = d.quote.as_ref().and_then(|q| {
                    Some((model_aci(q.author_aci.as_ref(), q.author_aci_binary.as_ref())?, q.id?, q.text.clone().unwrap_or_default()))
                });
                prop_assert_eq!(quote.as_ref().map(|q| (q.author.clone(), q.sent_at, q.text.clone())), want_quote);
                // Sticker: hex of the pack id and key, verbatim id.
                let want_sticker = d.sticker.as_ref().and_then(|s| {
                    Some((hex::encode(s.pack_id.as_ref()?), hex::encode(s.pack_key.as_ref()?), s.sticker_id?))
                });
                prop_assert_eq!(
                    sticker.as_ref().map(|s| (s.pack.pack_id.clone(), s.pack.pack_key.clone(), s.sticker_id)),
                    want_sticker
                );
                // Attachments: one per pointer, ids decode back to the pointer.
                prop_assert_eq!(attachments.len(), d.attachments.len());
                for (a, p) in attachments.iter().zip(&d.attachments) {
                    prop_assert_eq!(&pointer_from_id(&a.id).unwrap(), p);
                    prop_assert_eq!(a.size, p.size.unwrap_or(0) as u64);
                    prop_assert_eq!(&a.file_name, &p.file_name);
                }
            }
            _ => prop_assert_eq!(g, w),
        }
    }
    Ok(())
}

fn with_edit_of(events: Vec<BackendEvent>, target: u64) -> Vec<BackendEvent> {
    events
        .into_iter()
        .map(|e| match e {
            BackendEvent::Message { group, author, sent_at, body, quote, sticker, attachments, meta, .. } => {
                BackendEvent::Message { group, author, sent_at, body, quote, sticker, attachments, edit_of: Some(target), meta }
            }
            e => e,
        })
        .collect()
}

fn me() -> Aci {
    aci_of(Uuid::from_u128(0x1111_2222_3333_4444_5555_6666_7777_8888))
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]

    #[test]
    fn data_messages_map_like_the_model(d in data_message(), sender in uuid(), ts in any::<u64>()) {
        let sender = aci_of(sender);
        let got = map_content(&me(), sender.clone(), ts, &ContentBody::DataMessage(d.clone()));
        check(&got, &expected(&sender, ts, &d, None), &d)?;
        // Every event is for the group the message's master key names, or
        // with no group context, the 1:1 chat with its sender.
        let chat = match &d.group_v2 {
            None => guild_core::ids::dm_group(&sender),
            Some(_) => mapping::master_key_of(&d).map(|k| group_id_of(&k)),
        };
        for e in &got {
            let g = match e {
                BackendEvent::Message { group, .. }
                | BackendEvent::Delete { group, .. }
                | BackendEvent::Reaction { group, .. }
                | BackendEvent::DmTimer { group, .. } => *group,
                other => return Err(TestCaseError::fail(format!("unexpected {other:?}"))),
            };
            prop_assert_eq!(Some(g), chat);
        }
        // Reactions always carry their target.
        if let Some(BackendEvent::Reaction { target, .. }) = got.first() {
            let r = d.reaction.as_ref().unwrap();
            prop_assert_eq!(Some(target.sent_at), r.target_sent_timestamp);
        }
    }

    #[test]
    fn edits_map_like_the_message_they_carry(d in data_message(), target in option::of(any::<u64>()), sender in uuid(), ts in any::<u64>()) {
        let sender = aci_of(sender);
        let edit = ContentBody::EditMessage(EditMessage { target_sent_timestamp: target, data_message: Some(d.clone()) });
        let got = map_content(&me(), sender.clone(), ts, &edit);
        prop_assert_eq!(mapping::data_message_of(&edit), Some(&d));
        match target {
            None => prop_assert!(got.is_empty()),
            Some(t) => {
                let plain = map_content(&me(), sender.clone(), ts, &ContentBody::DataMessage(d.clone()));
                prop_assert_eq!(&got, &with_edit_of(plain, t));
                check(&got, &expected(&sender, ts, &d, Some(t)), &d)?;
            }
        }
    }

    #[test]
    fn sent_transcripts_map_as_ours(
        d in data_message(),
        edit in option::of((option::of(any::<u64>()), data_message())),
        sent_ts in option::of(any::<u64>()),
        sender in uuid(),
        dest in option::of(uuid()),
        ts in any::<u64>(),
    ) {
        let sent = sync_message::Sent {
            destination_service_id: dest.map(|u| u.to_string()),
            timestamp: sent_ts,
            message: Some(d.clone()),
            edit_message: edit.clone().map(|(t, e)| EditMessage { target_sent_timestamp: t, data_message: Some(e) }),
            ..Default::default()
        };
        let body = ContentBody::SynchronizeMessage(SyncMessage { content: Some(sync_message::Content::Sent(sent)), ..Default::default() });
        // The envelope sender is one of our devices; the author is always us.
        let got = map_content(&me(), aci_of(sender), ts, &body);
        let at = sent_ts.unwrap_or(ts);
        // As if we'd sent it ourselves; a 1:1 message is in the chat with
        // its recipient (and with none named, nowhere).
        let ours = |dm: &DataMessage| {
            let evs = map_content(&me(), me(), at, &ContentBody::DataMessage(dm.clone()));
            match (&dm.group_v2, dest) {
                (Some(_), _) => evs,
                (None, None) => vec![],
                (None, Some(u)) => regroup(evs, &guild_core::ids::dm_group(&me()).unwrap(), &guild_core::ids::dm_group(&aci_of(u)).unwrap()),
            }
        };
        let mut want = ours(&d);
        if let Some((Some(t), e)) = &edit {
            want.extend(with_edit_of(ours(e), *t));
        }
        prop_assert_eq!(&got, &want);
        prop_assert_eq!(mapping::data_message_of(&body), Some(&d));
    }

    #[test]
    fn typing_is_in_its_group_or_the_senders_dm(
        group_id in option::of(prop_oneof![vec(any::<u8>(), 32..=32), vec(any::<u8>(), 0..40)]),
        action in option::of(prop_oneof![Just(0), Just(1), any::<i32>()]),
        sender in uuid(),
        ts in option::of(any::<u64>()),
    ) {
        let t = TypingMessage { timestamp: ts, action, group_id: group_id.clone() };
        let got = map_content(&me(), aci_of(sender), 0, &ContentBody::TypingMessage(t));
        // No group: typing in the 1:1 chat with the sender.
        let group = match group_id {
            None => guild_core::ids::dm_group(&aci_of(sender)),
            Some(g) => <[u8; 32]>::try_from(g).ok().map(GroupId),
        };
        match group {
            None => prop_assert!(got.is_empty()),
            Some(group) => prop_assert_eq!(got, vec![BackendEvent::Typing {
                group,
                author: aci_of(sender),
                // Unset or unknown actions read as prost's default, Started.
                started: action != Some(1),
            }]),
        }
    }

    #[test]
    fn arbitrary_bytes_never_panic(bytes in vec(any::<u8>(), 0..512), sender in uuid(), ts in any::<u64>()) {
        if let Ok(d) = DataMessage::decode(bytes.as_slice()) {
            let _ = map_content(&me(), aci_of(sender), ts, &ContentBody::DataMessage(d));
        }
        if let Ok(s) = SyncMessage::decode(bytes.as_slice()) {
            let _ = map_content(&me(), aci_of(sender), ts, &ContentBody::SynchronizeMessage(s));
        }
        if let Ok(e) = EditMessage::decode(bytes.as_slice()) {
            let _ = map_content(&me(), aci_of(sender), ts, &ContentBody::EditMessage(e));
        }
        if let Ok(t) = TypingMessage::decode(bytes.as_slice()) {
            let _ = map_content(&me(), aci_of(sender), ts, &ContentBody::TypingMessage(t));
        }
        // Attachment ids are opaque but must not panic on garbage either.
        let _ = pointer_from_id(&String::from_utf8_lossy(&bytes));
    }

    #[test]
    fn attachment_ids_round_trip(p in pointer()) {
        prop_assert_eq!(pointer_from_id(&attachment_id(&p)).unwrap(), p);
    }
}

// ----------------------------------------------------------- group admin

fn day() -> Timestamp {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    Timestamp::from_epoch_seconds(now / 86400 * 86400)
}

/// Plays Signal's server: issues an expiring profile key credential.
fn issue(server: &ServerSecretParams, aci: LAci, key: ProfileKey) -> ExpiringProfileKeyCredential {
    let spp = server.get_public_params();
    let ctx = spp.create_profile_key_credential_request_context(rand::random(), aci, key);
    let resp = server
        .issue_expiring_profile_key_credential(rand::random(), &ctx.get_request(), aci, key.get_commitment(aci), day().add_seconds(5 * 86400))
        .unwrap();
    spp.receive_expiring_profile_key_credential(&ctx, &resp, day()).unwrap()
}

fn ops(mk: &[u8; 32]) -> GroupOperations {
    GroupOperations::new(GroupSecretParams::derive_from_master_key(GroupMasterKey::new(*mk)))
}

/// What the group server adds before signing: the group id and the editor.
fn as_server_would_sign(mk: &[u8; 32], editor: LAci, mut actions: proto::group_change::Actions) -> proto::GroupChange {
    let secret = GroupSecretParams::derive_from_master_key(GroupMasterKey::new(*mk));
    actions.group_id = secret.get_group_identifier().to_vec();
    actions.source_user_id = ops(mk).build_remove_member_action(editor).unwrap().deleted_user_id;
    proto::GroupChange { actions: actions.encode_to_vec(), server_signature: vec![], change_epoch: 0 }
}

/// What the planner might ask for about one person.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Op {
    Nothing,
    Add,
    AddAsAdmin,
    Remove,
    MakeAdmin,
    RevokeAdmin,
}

/// Where a person starts out.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Start {
    Stranger,
    Member,
    Admin,
    Invited,
}

fn person() -> BoxedStrategy<(Start, Op)> {
    let start = prop_oneof![Just(Start::Stranger), Just(Start::Member), Just(Start::Admin), Just(Start::Invited)];
    let op = prop_oneof![
        2 => Just(Op::Nothing),
        1 => Just(Op::Add),
        1 => Just(Op::AddAsAdmin),
        1 => Just(Op::Remove),
        1 => Just(Op::MakeAdmin),
        1 => Just(Op::RevokeAdmin),
    ];
    (start, op)
    .boxed()
}

#[derive(Debug, Default, PartialEq)]
struct Model {
    roles: BTreeMap<Uuid, Role>,
    invited: BTreeSet<Uuid>,
    title: String,
    description: String,
    announce: bool,
    /// (emoji, text); empty strings when unset.
    labels: BTreeMap<Uuid, (String, String)>,
}

impl Model {
    fn of(g: &Group) -> Model {
        Model {
            roles: g.members.iter().map(|m| (m.aci.into(), m.role)).collect(),
            invited: g.members_pending_profile_key.iter().map(|p| p.address.raw_uuid()).collect(),
            title: g.title.clone(),
            description: g.description_text.clone().unwrap_or_default(),
            announce: g.announcements_only,
            labels: g
                .members
                .iter()
                .map(|m| (m.aci.into(), (m.label_emoji.clone().unwrap_or_default(), m.label.clone().unwrap_or_default())))
                .collect(),
        }
    }

    fn apply(&mut self, c: Gc) {
        match c {
            Gc::NewMember(m) => {
                self.roles.insert(m.aci.into(), m.role);
            }
            Gc::DeleteMember(a) => {
                self.roles.remove(&a.into());
            }
            Gc::DeletePendingMember(s) => {
                self.invited.remove(&s.raw_uuid());
            }
            Gc::ModifyMemberRole { aci, role } => {
                *self.roles.get_mut(&aci.into()).expect("role change for a member") = role;
            }
            Gc::Title(t) => self.title = t,
            Gc::Description(d) => self.description = d.unwrap_or_default(),
            Gc::AnnouncementOnly(a) => self.announce = a,
            Gc::MemberLabel { user_id, label_emoji, label_string } => {
                self.labels.insert(user_id.raw_uuid(), (label_emoji.unwrap_or_default(), label_string.unwrap_or_default()));
            }
            other => panic!("unexpected change {other:?}"),
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 48, ..ProptestConfig::default() })]

    // Offline only: our own zkgroup server stands in for Signal's.
    #[test]
    fn group_changes_decrypt_to_the_requested_state(
        mk in any::<[u8; 32]>(),
        me in uuid(),
        people in vec((uuid(), person()), 0..6),
        version in 0u32..1_000_000,
        title in text(),
        description in text(),
        announce in any::<bool>(),
        new_title in option::of(text()),
        new_description in option::of(text()),
        new_announce in option::of(any::<bool>()),
    ) {
        let server = ServerSecretParams::generate(rand::random());
        let spp = server.get_public_params();
        let me_aci = LAci::from(me);
        let people: BTreeMap<Uuid, (Start, Op)> = people.into_iter().filter(|(u, _)| *u != me).collect();
        let member = |aci: LAci, role| Member { aci, role, profile_key: ProfileKey::create(rand::random()), joined_at_version: 0, label: None, label_emoji: None };

        let mut current = Group {
            title: title.clone(),
            avatar: String::new(),
            disappearing_messages_timer: None,
            access_control: Some(guild_access_control()),
            version,
            members: vec![member(me_aci, Role::Administrator)],
            members_pending_profile_key: vec![],
            members_pending_admin_approval: vec![],
            invite_link_password: vec![],
            description_text: Some(description.clone()).filter(|d| !d.is_empty()),
            announcements_only: announce,
            members_banned: vec![],
            terminated: false,
        };
        let mut change = GroupChange { title: new_title.clone(), description: new_description.clone(), announcement_only: new_announce, ..Default::default() };
        for (&u, &(start, op)) in &people {
            let a = LAci::from(u);
            match start {
                Start::Stranger => {}
                Start::Member => current.members.push(member(a, Role::Default)),
                Start::Admin => current.members.push(member(a, Role::Administrator)),
                Start::Invited => current.members_pending_profile_key.push(PendingMember { address: a.into(), role: Role::Default, added_by_aci: me_aci, timestamp: 0 }),
            }
            let g = aci_of(u);
            match op {
                Op::Nothing => {}
                Op::Add => change.add_members.push(g),
                Op::AddAsAdmin => { change.add_members.push(g.clone()); change.make_admin.push(g) }
                Op::Remove => change.remove_members.push(g),
                Op::MakeAdmin => change.make_admin.push(g),
                Op::RevokeAdmin => change.revoke_admin.push(g),
            }
        }

        // What update_group does for additions: credentials for strangers only.
        let adds = people.iter()
            .filter(|(_, (start, op))| *start == Start::Stranger && matches!(op, Op::Add | Op::AddAsAdmin))
            .map(|(u, _)| {
                let a = LAci::from(*u);
                ops(&mk).build_add_member_action_with_credential(&issue(&server, a, ProfileKey::create(rand::random())), Role::Default, &spp)
            })
            .collect();

        let before = Model::of(&current);
        let mut after = Model::of(&current);
        let built = build_actions(&mk, &current, &change, adds).unwrap();
        let nothing_built = built.is_none();
        match built {
            None => {}
            Some(actions) => {
                prop_assert_eq!(actions.version, version + 1);
                let decoded = ops(&mk).decrypt_group_change(as_server_would_sign(&mk, me_aci, actions)).unwrap();
                prop_assert_eq!(decoded.editor, me_aci);
                prop_assert_eq!(decoded.version, version + 1);
                for c in decoded.changes {
                    after.apply(c);
                }
            }
        }

        // The resulting state is what was asked for.
        let want_title = new_title.unwrap_or(title);
        prop_assert_eq!(&after.title, &want_title);
        prop_assert_eq!(&after.description, &new_description.unwrap_or(description));
        prop_assert_eq!(after.announce, new_announce.unwrap_or(announce));
        prop_assert_eq!(after.roles.get(&me), Some(&Role::Administrator));
        for (u, (start, op)) in &people {
            let role = after.roles.get(u).copied();
            let invited = after.invited.contains(u);
            let want = match (start, op) {
                // Invitations are left to the invitee to accept.
                (Start::Invited, Op::Add | Op::AddAsAdmin | Op::MakeAdmin | Op::RevokeAdmin | Op::Nothing) => (None, true),
                (_, Op::Remove) => (None, false),
                (Start::Stranger, Op::Add) => (Some(Role::Default), false),
                (Start::Stranger, Op::AddAsAdmin) => (Some(Role::Administrator), false),
                (Start::Stranger, _) => (None, false),
                (Start::Member | Start::Admin, Op::MakeAdmin | Op::AddAsAdmin) => (Some(Role::Administrator), false),
                (Start::Member | Start::Admin, Op::RevokeAdmin) => (Some(Role::Default), false),
                (Start::Member, _) => (Some(Role::Default), false),
                (Start::Admin, _) => (Some(Role::Administrator), false),
            };
            prop_assert_eq!((role, invited), want, "{:?} {:?}", start, op);
        }
        // A change is built exactly when there is something to change.
        prop_assert_eq!(before == after, nothing_built);
    }

    // Offline only, as above.
    #[test]
    fn new_groups_decrypt_to_what_was_asked(
        mk in any::<[u8; 32]>(),
        me in uuid(),
        others in btree_set(uuid(), 0..5),
        with_credential in vec(any::<bool>(), 5),
        title in text(),
        description in text(),
    ) {
        let server = ServerSecretParams::generate(rand::random());
        let spp = server.get_public_params();
        let me_aci = LAci::from(me);
        let my_key = ProfileKey::create(rand::random());
        let others: Vec<Uuid> = others.into_iter().filter(|u| *u != me).collect();
        let candidates: Vec<GroupMemberCandidate> = others.iter().zip(&with_credential).map(|(u, c)| {
            let a = LAci::from(*u);
            GroupMemberCandidate { service_id: a.into(), credential: c.then(|| issue(&server, a, ProfileKey::create(rand::random()))) }
        }).collect();
        let proto = build_new_group(&mk, &spp, &title, &description, &issue(&server, me_aci, my_key), &candidates).unwrap();

        // The server accepts every presentation.
        let gp = GroupSecretParams::derive_from_master_key(GroupMasterKey::new(mk)).get_public_params();
        for m in &proto.members {
            let p = presage::libsignal_service::zkgroup::profiles::AnyProfileKeyCredentialPresentation::new(&m.presentation).unwrap();
            prop_assert!(server.verify_profile_key_credential_presentation(gp, &p, day()).is_ok());
        }

        let g = decrypt_group(&mk, proto).unwrap();
        let m = Model::of(&g);
        prop_assert_eq!(&m.title, &title);
        prop_assert_eq!(&m.description, &description);
        prop_assert!(!m.announce);
        let mut roles = BTreeMap::from([(me, Role::Administrator)]);
        let mut invited = BTreeSet::new();
        for (u, c) in others.iter().zip(&with_credential) {
            if *c { roles.insert(*u, Role::Default); } else { invited.insert(*u); }
        }
        prop_assert_eq!(m.roles, roles);
        prop_assert_eq!(m.invited, invited);
        prop_assert_eq!(g.members.iter().find(|x| x.aci == me_aci).map(|x| x.profile_key.get_bytes()), Some(my_key.get_bytes()));
    }

    // Offline only, as above.
    #[test]
    fn member_labels_decrypt_to_what_was_set(
        mk in any::<[u8; 32]>(),
        me in uuid(),
        old in option::of((option::of(prop_oneof![Just("🛡️".to_string()), ".{0,4}"]), text())),
        emoji in option::of(prop_oneof![Just(String::new()), Just("🛡️".to_string()), Just("👩🏽‍🚀".to_string()), ".{1,4}"]),
        label in text(),
        version in 0u32..1_000_000,
    ) {
        let me_aci = LAci::from(me);
        let (old_emoji, old_text) = old.unwrap_or_default();
        let current = Group {
            title: String::new(),
            avatar: String::new(),
            disappearing_messages_timer: None,
            access_control: Some(guild_access_control()),
            version,
            members: vec![Member {
                aci: me_aci,
                role: Role::Default,
                profile_key: ProfileKey::create(rand::random()),
                joined_at_version: 0,
                label: Some(old_text.clone()).filter(|t| !t.is_empty()),
                label_emoji: old_emoji.clone().filter(|e| !e.is_empty()),
            }],
            members_pending_profile_key: vec![],
            members_pending_admin_approval: vec![],
            invite_link_password: vec![],
            description_text: None,
            announcements_only: false,
            members_banned: vec![],
            terminated: false,
        };
        let mut model = Model::of(&current);
        let unchanged = old_emoji.unwrap_or_default() == emoji.clone().unwrap_or_default() && old_text == label;
        match build_label_action(&mk, &current, me_aci, emoji.as_deref(), &label).unwrap() {
            None => prop_assert!(unchanged),
            Some(actions) => {
                prop_assert!(!unchanged);
                prop_assert_eq!(actions.version, version + 1);
                let decoded = ops(&mk).decrypt_group_change(as_server_would_sign(&mk, me_aci, actions)).unwrap();
                for c in decoded.changes {
                    model.apply(c);
                }
            }
        }
        prop_assert_eq!(model.labels.get(&me), Some(&(emoji.unwrap_or_default(), label)));
        // Not a member: refused before anything is sent.
        let stranger = Uuid::from_u128(if me == Uuid::from_u128(1) { 2 } else { 1 });
        prop_assert!(build_label_action(&mk, &current, LAci::from(stranger), None, "x").is_err());
    }
}
