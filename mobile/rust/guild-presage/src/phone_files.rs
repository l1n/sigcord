//! Having our own phone upload a message's files again
//! (docs/design/files-again.md), by Signal's own sync messages: we ask as
//! Signal Desktop does (ts/jobs/helpers/attachmentBackfill.preload.ts at
//! 2ad75a9d), and the phone answers as Signal-Android (AttachmentBackfill.kt)
//! and Signal-iOS (AttachmentBackfillManager.swift) do.

use crate::mapping::{aci_from, attachment_id, uuid_of};
use crate::{other, Mgr};
use guild_core::backend::{BResult, BackendEvent, PhoneAnswer, PhoneFile};
use guild_core::ids::{dm_group, dm_peer, now_ms, GroupId, MessageRef};
use presage::libsignal_service::protocol::ServiceId;
use presage::proto::addressable_message::Author;
use presage::proto::conversation_identifier::Identifier;
use presage::proto::sync_message::attachment_backfill_response::{attachment_data, AttachmentData, Data};
use presage::proto::sync_message::{AttachmentBackfillRequest, AttachmentBackfillResponse, Content as SyncContent};
use presage::proto::{AddressableMessage, ConversationIdentifier, SyncMessage};

/// Both forms of an id are read everywhere; the strings are what Desktop
/// falls back to, and every app still takes them.
fn request_for(m: &MessageRef) -> Option<AttachmentBackfillRequest> {
    let thread = match dm_peer(&m.group) {
        Some(peer) => Identifier::ThreadServiceId(uuid_of(&peer)?.to_string()),
        None => Identifier::ThreadGroupId(m.group.0.to_vec()),
    };
    Some(AttachmentBackfillRequest {
        target_message: Some(AddressableMessage { author: Some(Author::AuthorServiceId(uuid_of(&m.author)?.to_string())), sent_timestamp: Some(m.sent_at) }),
        target_conversation: Some(ConversationIdentifier { identifier: Some(thread) }),
    })
}

pub(crate) async fn ask(mut m: Mgr, message: MessageRef) -> BResult<()> {
    // Not translated: for the log.
    let request = request_for(&message).ok_or_else(|| other("bad ACI"))?;
    let sync = SyncMessage { content: Some(SyncContent::AttachmentBackfillRequest(request)), ..SyncMessage::with_padding(&mut rand::rng()) };
    let me = m.registration_data().service_ids.aci;
    crate::session_lock::send(&mut m, ServiceId::Aci(me.into()), sync, now_ms()).await.map_err(other)?;
    Ok(())
}

/// What the phone answers. It sends the files in the order the message
/// has them, and the rest of a long text beside them, which we keep whole.
pub(crate) fn answer(r: &AttachmentBackfillResponse) -> Option<BackendEvent> {
    let of = r.target_message.as_ref()?;
    let author = match of.author.as_ref()? {
        Author::AuthorServiceId(s) => aci_from(Some(s), None)?,
        Author::AuthorServiceIdBinary(b) => aci_from(None, Some(b))?,
        Author::AuthorE164(_) => return None,
    };
    let group = match r.target_conversation.as_ref()?.identifier.as_ref()? {
        Identifier::ThreadGroupId(g) => GroupId(g.as_slice().try_into().ok()?),
        Identifier::ThreadServiceId(s) => dm_group(&aci_from(Some(s), None)?)?,
        Identifier::ThreadServiceIdBinary(b) => dm_group(&aci_from(None, Some(b))?)?,
        Identifier::ThreadE164(_) => return None,
    };
    let answer = match r.data.as_ref()? {
        Data::Error(_) => PhoneAnswer::NoMessage,
        Data::Attachments(list) => PhoneAnswer::Files(list.attachments.iter().map(file).collect()),
    };
    Some(BackendEvent::PhoneFiles { target: MessageRef { group, author, sent_at: of.sent_timestamp? }, answer })
}

fn file(d: &AttachmentData) -> PhoneFile {
    use attachment_data::{Data, Status};
    match &d.data {
        // Without these it can't be opened.
        Some(Data::Attachment(p)) if p.key().len() == 64 && p.digest().len() == 32 && p.attachment_identifier.is_some() => PhoneFile::At(attachment_id(p)),
        Some(Data::Status(s)) if *s == Status::Pending as i32 => PhoneFile::Coming,
        _ => PhoneFile::Gone,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use guild_core::ids::Aci;
    use presage::libsignal_service::prelude::AttachmentIdentifier;
    use presage::proto::sync_message::attachment_backfill_response::{AttachmentDataList, Error};
    use presage::proto::AttachmentPointer;

    const ADA: &str = "3f6e0e2c-0000-4000-8000-00000000000a";

    fn message(group: GroupId) -> MessageRef {
        MessageRef { group, author: Aci(ADA.into()), sent_at: 1_767_225_600_000 }
    }

    /// What we ask, as Desktop's request has it, comes back as the same
    /// message in the phone's answer.
    #[test]
    fn a_request_names_the_message_the_answer_is_for() {
        for group in [GroupId([7; 32]), dm_group(&Aci(ADA.into())).unwrap()] {
            let m = message(group);
            let r = request_for(&m).unwrap();
            let data = |d| AttachmentData { data: Some(d) };
            let good = AttachmentPointer { key: Some(vec![1; 64]), digest: Some(vec![2; 32]), attachment_identifier: Some(AttachmentIdentifier::CdnKey("a".into())), ..Default::default() };
            let list = AttachmentDataList {
                attachments: vec![
                    data(attachment_data::Data::Attachment(good.clone())),
                    data(attachment_data::Data::Status(0)),
                    data(attachment_data::Data::Status(1)),
                    data(attachment_data::Data::Attachment(AttachmentPointer { key: None, ..good.clone() })),
                    AttachmentData { data: None },
                ],
                long_text: None,
            };
            let mut a = AttachmentBackfillResponse { target_message: r.target_message, target_conversation: r.target_conversation, data: Some(Data::Attachments(list)) };
            let files = vec![PhoneFile::At(attachment_id(&good)), PhoneFile::Coming, PhoneFile::Gone, PhoneFile::Gone, PhoneFile::Gone];
            assert_eq!(answer(&a), Some(BackendEvent::PhoneFiles { target: m.clone(), answer: PhoneAnswer::Files(files) }));
            a.data = Some(Data::Error(Error::MessageNotFound as i32));
            assert_eq!(answer(&a), Some(BackendEvent::PhoneFiles { target: m, answer: PhoneAnswer::NoMessage }));
        }
    }

    /// Newer apps send ids in binary.
    #[test]
    fn binary_ids_are_read_too() {
        let u = uuid_of(&Aci(ADA.into())).unwrap().as_bytes().to_vec();
        let a = AttachmentBackfillResponse {
            target_message: Some(AddressableMessage { author: Some(Author::AuthorServiceIdBinary(u.clone())), sent_timestamp: Some(5) }),
            target_conversation: Some(ConversationIdentifier { identifier: Some(Identifier::ThreadServiceIdBinary(u)) }),
            data: Some(Data::Error(0)),
        };
        let target = MessageRef { sent_at: 5, ..message(dm_group(&Aci(ADA.into())).unwrap()) };
        assert_eq!(answer(&a), Some(BackendEvent::PhoneFiles { target, answer: PhoneAnswer::NoMessage }));
        assert_eq!(answer(&AttachmentBackfillResponse::default()), None);
    }
}
