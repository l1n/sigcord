//! Signal's organisation of plain chats (chat folders, pinned chats, the
//! archive, mutes, "mark as unread"), read from the phone's storage service.
//!
//! The account record also holds the account's quick reactions
//! (`preferredReactionEmoji`): read here too, in the same reading (see
//! DESIGN.md, Recent emoji and quick reactions).
//!
//! So are our own username and its link (docs/design/own-profile.md, Our
//! username), which are never logged.
//!
//! And the call links our devices made (call_link_sync.rs), and Signal's
//! notification profiles (notify_profiles.rs).
//!
//! Read only: nothing here writes a storage record, and nothing may. presage's
//! own sync reads the same records for contacts, groups and settings but
//! keeps none of this, so we read them again. A read costs Signal's
//! storage credentials and the manifest; the records themselves only when
//! the manifest's version moved since our last read.

use crate::{admin, call_link_sync, mapping, notify_profiles, other, own_key, stories, Mgr};
use base64::Engine as _;
use guild_core::backend::{BResult, BackendEvent};
use guild_core::chats::{ChatFolder, ChatMarks, ChatOrganisation};
use guild_core::ids::{dm_group, Aci, GroupId};
use guild_core::own_username::OwnUsername;
use presage::libsignal_service::content::ContentBody;
use presage::libsignal_service::master_key::StorageServiceKey;
use presage::libsignal_service::StorageService;
use presage::proto::account_record::{pinned_conversation, PinnedConversation};
use presage::proto::chat_folder_record::FolderType;
use presage::proto::manifest_record::identifier::Type;
use presage::proto::storage_record::Record;
use presage::proto::sync_message::{fetch_latest, Content as SyncContent};
use presage::proto::{recipient, AccountRecord, ChatFolderRecord, ManifestRecord, Recipient, StorageRecord, SyncMessage};
use presage::store::StateStore;
use tokio::sync::mpsc::UnboundedSender;

/// Records per read request (as presage reads them).
const READ_CHUNK: usize = 100;

/// The last reading and the manifest version it came from. The lock also
/// keeps two reads from running at once.
#[derive(Default)]
pub(crate) struct Cache(tokio::sync::Mutex<Option<(u64, ChatOrganisation)>>);

/// Read Signal's chat organisation, from the last reading if the storage
/// manifest hasn't changed since.
pub(crate) async fn read(m: &Mgr, cache: &Cache, ev: &UnboundedSender<BackendEvent>) -> BResult<ChatOrganisation> {
    let mut last = cache.0.lock().await;
    let master_key = m
        .store()
        .fetch_master_key()
        .await
        .map_err(other)?
        // Not translated: for the log.
        .ok_or_else(|| other("no storage key yet (the phone sends it after linking)"))?;
    let storage = StorageService::new(admin::identified_push(m)?, StorageServiceKey::from_master_key(&master_key)).await.map_err(other)?;
    let manifest = match last.as_ref() {
        Some((version, org)) => match storage.manifest_if_changed(*version).await.map_err(other)? {
            None => return Ok(org.clone()),
            Some(manifest) => manifest,
        },
        None => storage.manifest().await.map_err(other)?,
    };
    let ids = wanted(&manifest);
    let mut records = Vec::with_capacity(ids.len());
    // One failed chunk fails the read: half a reading would unpin and
    // unarchive chats until the next one.
    for chunk in ids.chunks(READ_CHUNK) {
        records.extend(storage.read_items(chunk.to_vec(), Some(&manifest.record_ikm)).await.map_err(other)?);
    }
    let kept = own_key::follow(m, ev, &records).await;
    let mut org = organise(&crate::me_of(m), records);
    org.profiles.version = manifest.version;
    tracing::info!(
        folders = org.folders.len(),
        pinned = org.pinned.len(),
        pinned_dms = org.pinned.iter().filter(|g| guild_core::ids::dm_peer(g).is_some()).count(),
        accepted = org.accepted.len(),
        marked = org.chats.len(),
        "read Signal's chat organisation"
    );
    // Without our new key kept, the next reading is a whole one again.
    *last = kept.then(|| (manifest.version, org.clone()));
    Ok(org)
}

/// The records that say anything about chats, our call links and
/// notification profiles.
fn wanted(manifest: &ManifestRecord) -> Vec<Vec<u8>> {
    manifest
        .identifiers
        .iter()
        .filter(|id| matches!(id.r#type(), Type::Account | Type::Contact | Type::Groupv2 | Type::ChatFolder | Type::StoryDistributionList | Type::CallLink | Type::NotificationProfile))
        .map(|id| id.raw.clone())
        .collect()
}

/// Our phone says Signal's storage changed ("fetch the latest storage
/// manifest", sent to linked devices after it writes there).
pub(crate) fn storage_changed(body: &ContentBody) -> bool {
    matches!(
        body,
        ContentBody::SynchronizeMessage(SyncMessage { content: Some(SyncContent::FetchLatest(f)), .. })
            if f.r#type() == fetch_latest::Type::StorageManifest
    )
}

/// What the records say, as chat ids. `me` names Note to Self, which lives
/// on the account record.
pub(crate) fn organise(me: &Aci, records: impl IntoIterator<Item = StorageRecord>) -> ChatOrganisation {
    fn set(org: &mut ChatOrganisation, g: GroupId, marks: ChatMarks) {
        if !marks.is_default() {
            org.chats.insert(g, marks);
        }
    }
    let mut org = ChatOrganisation::default();
    for r in records {
        match r.record {
            Some(Record::Account(a)) => {
                org.pinned = a.pinned_conversations.iter().filter_map(pinned_chat).collect();
                org.preferred_reactions = a.preferred_reaction_emoji.clone();
                org.default_timer = Some(a.universal_expire_timer).filter(|t| *t > 0);
                org.username = Some(own_username(&a));
                if let Some(g) = dm_group(me) {
                    let marks = ChatMarks { archived: a.note_to_self_archived, marked_unread: a.note_to_self_marked_unread, ..Default::default() };
                    set(&mut org, g, marks);
                }
                // Stories' settings (see DESIGN.md, Stories).
                stories::account(&mut org, &a);
                notify_profiles::account(&mut org.profiles, &a);
            }
            Some(Record::Contact(c)) => {
                let Some(g) = mapping::aci_from(Some(&c.aci), Some(&c.aci_binary)).and_then(|a| dm_group(&a)) else { continue };
                // Shared our profile with (Signal's "accepted"), not blocked:
                // never a message request, as on the phone.
                if c.whitelisted && !c.blocked {
                    org.accepted.push(g);
                }
                if c.hide_story {
                    org.hidden_stories.push(g);
                }
                let marks = ChatMarks {
                    archived: c.archived,
                    muted_until: c.muted_until_timestamp,
                    marked_unread: c.marked_unread,
                    mentions_muted: false,
                };
                set(&mut org, g, marks);
            }
            Some(Record::GroupV2(gr)) => {
                let Some(g) = group_of(&gr.master_key) else { continue };
                if gr.hide_story {
                    org.hidden_stories.push(g);
                }
                let marks = ChatMarks {
                    archived: gr.archived,
                    muted_until: gr.muted_until_timestamp,
                    marked_unread: gr.marked_unread,
                    mentions_muted: gr.dont_notify_for_mentions_if_muted,
                };
                set(&mut org, g, marks);
            }
            Some(Record::ChatFolder(f)) if f.deleted_at_timestamp_ms == 0 && !f.identifier.is_empty() => org.folders.push(folder(&f)),
            Some(Record::CallLink(l)) => org.call_links.push(call_link_sync::of_record(l)),
            Some(Record::NotificationProfile(p)) => org.profiles.list.extend(notify_profiles::profile(&p)),
            Some(Record::StoryDistributionList(l)) => org.story_lists.extend(stories::list(&l)),
            _ => {}
        }
    }
    org
}

/// Our username and its link (see docs/design/own-profile.md, Our
/// username); an empty one if the account has none.
fn own_username(a: &AccountRecord) -> OwnUsername {
    let (entropy, server_id) = a.username_link.as_ref().map(|l| (&l.entropy[..], &l.server_id[..])).unwrap_or_default();
    OwnUsername::of_record(&a.username, entropy, server_id)
}

fn group_of(master_key: &[u8]) -> Option<GroupId> {
    <[u8; 32]>::try_from(master_key).ok().map(|mk| mapping::group_id_of(&mk))
}

/// A pinned chat: a person (by ACI) or a group. Legacy groups and Signal's
/// release notes aren't chats here.
fn pinned_chat(p: &PinnedConversation) -> Option<GroupId> {
    match p.identifier.as_ref()? {
        pinned_conversation::Identifier::Contact(c) => mapping::aci_from(Some(&c.service_id), Some(&c.service_id_binary)).and_then(|a| dm_group(&a)),
        pinned_conversation::Identifier::GroupMasterKey(mk) => group_of(mk),
        _ => None,
    }
}

pub(crate) fn recipient_chat(r: &Recipient) -> Option<GroupId> {
    match r.identifier.as_ref()? {
        recipient::Identifier::Contact(c) => mapping::aci_from(Some(&c.service_id), Some(&c.service_id_binary)).and_then(|a| dm_group(&a)),
        recipient::Identifier::GroupMasterKey(mk) => group_of(mk),
        recipient::Identifier::LegacyGroupId(_) => None,
    }
}

fn folder(f: &ChatFolderRecord) -> ChatFolder {
    ChatFolder {
        id: base64::engine::general_purpose::STANDARD.encode(&f.identifier),
        name: f.name.clone(),
        position: f.position,
        all: f.folder_type() == FolderType::All,
        only_unread: f.show_only_unread,
        show_muted: f.show_muted_chats,
        all_dms: f.include_all_individual_chats,
        all_groups: f.include_all_group_chats,
        include: f.included_recipients.iter().filter_map(recipient_chat).collect(),
        exclude: f.excluded_recipients.iter().filter_map(recipient_chat).collect(),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use presage::proto::{account_record, ContactRecord, GroupV2Record};
    use presage::proto::sync_message::FetchLatest;
    use prost::Message as _;

    const ME: &str = "a9a9a9a9-0000-4000-8000-00000000a9a9";
    const BO: &str = "b0b0b0b0-0000-4000-8000-00000000b0b0";
    const CY: &str = "5f1c2d3e-0a9b-4c8d-8e7f-6a5b4c3d2e1f";

    fn chat(aci: &str) -> GroupId {
        dm_group(&Aci(aci.into())).unwrap()
    }

    fn rec(r: Record) -> StorageRecord {
        StorageRecord { record: Some(r) }
    }

    // Protobuf by hand, so the test checks field numbers against Signal's
    // StorageService.proto rather than against our own reading of it.
    pub(crate) fn key(field: u32, wire: u8, out: &mut Vec<u8>) {
        varint(((field as u64) << 3) | wire as u64, out);
    }
    fn varint(mut v: u64, out: &mut Vec<u8>) {
        while v >= 0x80 {
            out.push((v as u8) | 0x80);
            v >>= 7;
        }
        out.push(v as u8);
    }
    pub(crate) fn num(field: u32, v: u64, out: &mut Vec<u8>) {
        key(field, 0, out);
        varint(v, out);
    }
    pub(crate) fn bytes(field: u32, b: &[u8], out: &mut Vec<u8>) {
        key(field, 2, out);
        varint(b.len() as u64, out);
        out.extend_from_slice(b);
    }

    #[test]
    fn records_say_which_chats() {
        let mk = [7u8; 32];
        let fam = mapping::group_id_of(&mk);
        let bo = uuid::Uuid::parse_str(BO).unwrap();
        let pinned = |i| PinnedConversation { identifier: Some(i) };
        let records = vec![
            rec(Record::Account(AccountRecord {
                pinned_conversations: vec![
                    pinned(pinned_conversation::Identifier::GroupMasterKey(mk.to_vec())),
                    pinned(pinned_conversation::Identifier::ReleaseNotes(account_record::pinned_conversation::ReleaseNotes {})),
                    pinned(pinned_conversation::Identifier::Contact(account_record::pinned_conversation::Contact {
                        service_id_binary: bo.as_bytes().to_vec(),
                        ..Default::default()
                    })),
                ],
                note_to_self_archived: true,
                preferred_reaction_emoji: ["🔥", "👍🏽", "❤️", "😂", "🙏", "🎉"].map(String::from).to_vec(),
                ..Default::default()
            })),
            rec(Record::Contact(ContactRecord { aci: BO.into(), muted_until_timestamp: 99, marked_unread: true, whitelisted: true, ..Default::default() })),
            // Accepted once, since blocked: not accepted.
            rec(Record::Contact(ContactRecord { aci: CY.into(), whitelisted: true, blocked: true, ..Default::default() })),
            // No ACI (a phone number only): not a chat we can name.
            rec(Record::Contact(ContactRecord { e164: "+15550100".into(), archived: true, ..Default::default() })),
            // Nothing set: not listed.
            rec(Record::Contact(ContactRecord { aci: ME.replace('9', "8"), ..Default::default() })),
            rec(Record::GroupV2(GroupV2Record { master_key: mk.to_vec(), archived: true, dont_notify_for_mentions_if_muted: true, ..Default::default() })),
            rec(Record::ChatFolder(ChatFolderRecord {
                identifier: vec![1; 16],
                name: "Family".into(),
                position: 2,
                folder_type: FolderType::Custom as i32,
                included_recipients: vec![Recipient { identifier: Some(recipient::Identifier::GroupMasterKey(mk.to_vec())) }],
                excluded_recipients: vec![Recipient {
                    identifier: Some(recipient::Identifier::Contact(recipient::Contact { service_id: BO.into(), ..Default::default() })),
                }],
                ..Default::default()
            })),
            rec(Record::ChatFolder(ChatFolderRecord { identifier: vec![2; 16], folder_type: FolderType::All as i32, ..Default::default() })),
            rec(Record::ChatFolder(ChatFolderRecord { identifier: vec![3; 16], name: "Gone".into(), deleted_at_timestamp_ms: 5, ..Default::default() })),
        ];
        let org = organise(&Aci(ME.into()), records);
        assert_eq!(org.pinned, [fam, chat(BO)], "release notes aren't a chat");
        assert_eq!(org.accepted, [chat(BO)], "Cy is blocked");
        assert_eq!(org.chats.len(), 3, "{:?}", org.chats);
        assert!(org.marks(&chat(ME)).archived, "Note to Self, from the account record");
        assert_eq!(org.marks(&chat(BO)), ChatMarks { muted_until: 99, marked_unread: true, ..Default::default() });
        assert_eq!(org.marks(&fam), ChatMarks { archived: true, mentions_muted: true, ..Default::default() });
        assert_eq!(org.folders.len(), 2, "the deleted folder is dropped");
        let f = &org.folders[0];
        assert_eq!((f.name.as_str(), f.position, f.all, f.include.as_slice(), f.exclude.as_slice()), ("Family", 2, false, &[fam][..], &[chat(BO)][..]));
        assert!(org.folders[1].all);
        assert_eq!(org.preferred_reactions, ["🔥", "👍🏽", "❤️", "😂", "🙏", "🎉"], "quick reactions, as the phone has them");
        // An account that never chose any: none (the core falls back to Signal's defaults).
        let plain = organise(&Aci(ME.into()), [rec(Record::Account(AccountRecord::default()))]);
        assert!(plain.preferred_reactions.is_empty() && plain.default_timer.is_none());
    }

    #[test]
    fn our_username_and_link_follow_the_account_record() {
        use guild_core::own_username::username_link;
        let read = |username: &str, link: Option<account_record::UsernameLink>| {
            organise(&Aci(ME.into()), [rec(Record::Account(AccountRecord { username: username.into(), username_link: link, ..Default::default() }))]).username.unwrap()
        };
        let link = |e: u8| Some(account_record::UsernameLink { entropy: vec![e; 32], server_id: vec![6; 16], color: account_record::username_link::Color::Olive as i32 });

        let first = read("moth.27", link(5));
        assert_eq!(first.name, "moth.27");
        let url = first.link.clone().unwrap();
        assert_eq!(username_link(&url), Some(url.clone()), "a link we'd look up ourselves");
        // The phone reset the link, then took another username without one,
        // then removed it.
        let reset = read("moth.27", link(7));
        assert!(reset.link.is_some_and(|l| l != url));
        assert_eq!(read("owl.31", None), OwnUsername { name: "owl.31".into(), link: None });
        assert_eq!(read("", None), OwnUsername::default(), "read, and there's none");
        // Halves that aren't Signal's sizes: no link rather than a wrong one.
        assert_eq!(read("owl.31", Some(account_record::UsernameLink { entropy: vec![5; 31], ..Default::default() })).link, None);
        // No account record read: not known.
        assert_eq!(organise(&Aci(ME.into()), []).username, None);
    }

    #[test]
    fn field_numbers_match_signals_proto() {
        let mk = [9u8; 32];
        // StorageRecord.chatFolder = 8: ChatFolderRecord { identifier 1,
        // name 2, position 3, showOnlyUnread 4, showMutedChats 5,
        // includeAllIndividualChats 6, includeAllGroupChats 7, folderType 8
        // (CUSTOM = 2), includedRecipients 9 (Recipient.groupMasterKey 3),
        // excludedRecipients 10 (Recipient.contact 1 { serviceId 1 }),
        // deletedAtTimestampMs 11 }.
        let mut contact = vec![];
        bytes(1, BO.as_bytes(), &mut contact);
        let mut excluded = vec![];
        bytes(1, &contact, &mut excluded);
        let mut included = vec![];
        bytes(3, &mk, &mut included);
        let mut f = vec![];
        bytes(1, &[4; 16], &mut f);
        bytes(2, b"Work", &mut f);
        num(3, 5, &mut f);
        num(4, 1, &mut f);
        num(5, 1, &mut f);
        num(6, 1, &mut f);
        num(7, 0, &mut f);
        num(8, 2, &mut f);
        bytes(9, &included, &mut f);
        bytes(10, &excluded, &mut f);
        num(11, 0, &mut f);
        let mut folder_rec = vec![];
        bytes(8, &f, &mut folder_rec);

        // ContactRecord (StorageRecord.contact = 1): aci 1, blocked 9,
        // whitelisted 10, archived 11, markedUnread 12, mutedUntilTimestamp 13.
        let mut c = vec![];
        bytes(1, BO.as_bytes(), &mut c);
        num(9, 0, &mut c);
        num(10, 1, &mut c);
        num(11, 1, &mut c);
        num(12, 1, &mut c);
        num(13, 1234, &mut c);
        let mut contact_rec = vec![];
        bytes(1, &c, &mut contact_rec);

        // GroupV2Record (StorageRecord.groupV2 = 3): masterKey 1, archived
        // 4, markedUnread 5, mutedUntilTimestamp 6,
        // dontNotifyForMentionsIfMuted 7.
        let mut g = vec![];
        bytes(1, &mk, &mut g);
        num(4, 1, &mut g);
        num(5, 1, &mut g);
        num(6, 77, &mut g);
        num(7, 1, &mut g);
        let mut group_rec = vec![];
        bytes(3, &g, &mut group_rec);

        // AccountRecord (StorageRecord.account = 4): noteToSelfArchived 5,
        // noteToSelfMarkedUnread 10, pinnedConversations 14
        // (PinnedConversation.groupMasterKey 4), preferredReactionEmoji 20
        // (repeated string), username 33, usernameLink 35 (entropy 1,
        // serverId 2, color 3).
        let mut pin = vec![];
        bytes(4, &mk, &mut pin);
        let mut a = vec![];
        num(5, 1, &mut a);
        num(10, 1, &mut a);
        bytes(14, &pin, &mut a);
        num(17, 2_419_200, &mut a);
        for e in ["😮", "👍", "❤️", "😂", "🙏", "😢"] {
            bytes(20, e.as_bytes(), &mut a);
        }
        bytes(33, b"moth.27", &mut a);
        let mut l = vec![];
        bytes(1, &[5; 32], &mut l);
        bytes(2, &[6; 16], &mut l);
        num(3, 4, &mut l);
        bytes(35, &l, &mut a);
        let mut account_rec = vec![];
        bytes(4, &a, &mut account_rec);

        let records = [folder_rec, contact_rec, group_rec, account_rec].map(|b| StorageRecord::decode(&b[..]).unwrap());
        let org = organise(&Aci(ME.into()), records);
        let grp = mapping::group_id_of(&mk);
        let f = &org.folders[0];
        assert_eq!(f.id, base64::engine::general_purpose::STANDARD.encode([4u8; 16]));
        assert_eq!((f.name.as_str(), f.position, f.all), ("Work", 5, false));
        assert!(f.only_unread && f.show_muted && f.all_dms && !f.all_groups);
        assert_eq!((f.include.as_slice(), f.exclude.as_slice()), (&[grp][..], &[chat(BO)][..]));
        assert_eq!(org.marks(&chat(BO)), ChatMarks { archived: true, marked_unread: true, muted_until: 1234, mentions_muted: false });
        assert_eq!(org.marks(&grp), ChatMarks { archived: true, marked_unread: true, muted_until: 77, mentions_muted: true });
        assert_eq!(org.marks(&chat(ME)), ChatMarks { archived: true, marked_unread: true, ..Default::default() });
        assert_eq!(org.pinned, [grp]);
        assert_eq!(org.accepted, [chat(BO)], "whitelisted, field 10");
        assert_eq!(org.preferred_reactions, ["😮", "👍", "❤️", "😂", "🙏", "😢"], "field 20, in order");
        assert_eq!(org.default_timer, Some(2_419_200), "field 17");
        assert_eq!(org.username, Some(OwnUsername::of_record("moth.27", &[5; 32], &[6; 16])), "fields 33 and 35");
    }

    #[test]
    fn only_the_storage_manifest_counts_as_a_change() {
        let sync = |t: fetch_latest::Type| {
            ContentBody::SynchronizeMessage(SyncMessage {
                content: Some(SyncContent::FetchLatest(FetchLatest { r#type: Some(t as i32) })),
                ..Default::default()
            })
        };
        assert!(storage_changed(&sync(fetch_latest::Type::StorageManifest)));
        assert!(!storage_changed(&sync(fetch_latest::Type::LocalProfile)));
        assert!(!storage_changed(&ContentBody::SynchronizeMessage(SyncMessage::default())));
    }

    #[test]
    fn only_the_records_we_use_are_read() {
        use presage::proto::manifest_record::Identifier;
        let id = |t: Type, n: u8| Identifier { raw: vec![n], r#type: t as i32 };
        let manifest = ManifestRecord {
            identifiers: vec![id(Type::Account, 1), id(Type::Contact, 2), id(Type::Groupv1, 3), id(Type::Groupv2, 4), id(Type::StoryDistributionList, 5), id(Type::ChatFolder, 6), id(Type::CallLink, 7), id(Type::NotificationProfile, 8)],
            ..Default::default()
        };
        assert_eq!(wanted(&manifest), [vec![1], vec![2], vec![4], vec![5], vec![6], vec![7], vec![8]]);
    }
}
