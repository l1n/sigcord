//! Shared contacts in a message we send: one we made
//! (docs/design/contact-cards.md) or passed on (docs/design/forwarding.md).
//! The reverse of `mapping/special.rs`'s `card`, from the few lines our
//! apps show, so a field we don't show (a nickname beside a full name)
//! isn't passed on.

use crate::{cdn, mapping, Mgr};
use guild_core::backend::OutgoingMessage;
use guild_core::forward::Picture;
use guild_core::special::{ContactCard, ContactField};
use presage::libsignal_service::sender::AttachmentSpec;
use presage::proto::data_message::{contact, Contact};
use presage::proto::AttachmentPointer;
use std::future::Future;

pub(crate) async fn out(m: &Mgr, msg: &OutgoingMessage) -> Vec<Contact> {
    make(msg, |spec, bytes| async move { crate::upload::put(m, spec, bytes).await.ok() }).await
}

/// Each with its photo, sent as a new file; one that won't go in time
/// costs the photo, as a link card's does.
async fn make<F: Future<Output = Option<AttachmentPointer>>>(msg: &OutgoingMessage, upload: impl Fn(AttachmentSpec, Vec<u8>) -> F) -> Vec<Contact> {
    let mut out = vec![];
    for c in &msg.contacts {
        let photo = c.avatar.as_ref().and_then(|a| msg.picture(a));
        let avatar = match photo {
            Some(p) => tokio::time::timeout(cdn::PREVIEW, upload(spec(p), p.bytes.clone())).await.ok().flatten(),
            None => None,
        };
        out.push(Contact { avatar: avatar.map(|a| contact::Avatar { avatar: Some(a), is_profile: Some(false) }), ..contact_of(c) });
    }
    out
}

/// How a picture inside a message goes up.
pub(crate) fn spec(p: &Picture) -> AttachmentSpec {
    let side = |n: u32| (n > 0).then_some(n);
    AttachmentSpec {
        content_type: p.content_type.clone(),
        length: p.bytes.len(),
        file_name: None,
        preview: None,
        voice_note: None,
        borderless: None,
        width: side(p.width),
        height: side(p.height),
        caption: None,
        blur_hash: None,
    }
}

// Not translated: a label our apps give is Signal's own kind of it.
fn contact_of(c: &ContactCard) -> Contact {
    let some = |s: &str| (!s.is_empty()).then(|| s.to_string());
    // A company's card is named by it.
    let name = if c.name == c.organization { "" } else { c.name.as_str() };
    // Signal's own kinds, else the label as it reads.
    let label = |f: &ContactField, known: &[&str]| (!f.label.is_empty() && !known.contains(&f.label.as_str())).then(|| f.label.clone());
    Contact {
        name: some(name).map(|n| contact::Name { given_name: Some(n), ..Default::default() }),
        organization: some(&c.organization),
        number: c
            .numbers
            .iter()
            .map(|f| {
                use contact::phone::Type;
                let kind = match f.label.as_str() {
                    "Home" => Type::Home,
                    "Mobile" => Type::Mobile,
                    "Work" => Type::Work,
                    _ => Type::Custom,
                };
                contact::Phone { value: Some(f.value.clone()), r#type: Some(kind as i32), label: label(f, &["Home", "Mobile", "Work"]) }
            })
            .collect(),
        email: c
            .emails
            .iter()
            .map(|f| {
                use contact::email::Type;
                let kind = match f.label.as_str() {
                    "Home" => Type::Home,
                    "Mobile" => Type::Mobile,
                    "Work" => Type::Work,
                    _ => Type::Custom,
                };
                contact::Email { value: Some(f.value.clone()), r#type: Some(kind as i32), label: label(f, &["Home", "Mobile", "Work"]) }
            })
            .collect(),
        address: c
            .addresses
            .iter()
            .map(|f| {
                use contact::postal_address::Type;
                let kind = match f.label.as_str() {
                    "Home" => Type::Home,
                    "Work" => Type::Work,
                    _ => Type::Custom,
                };
                contact::PostalAddress { street: Some(f.value.clone()), r#type: Some(kind as i32), label: label(f, &["Home", "Work"]), ..Default::default() }
            })
            .collect(),
        avatar: None,
        aci_binary: c.aci.as_ref().and_then(mapping::uuid_of).map(|u| u.as_bytes().to_vec()),
        // What we call and note about them ourselves: nobody else's to read.
        nickname: None,
        note: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use guild_core::backend::Attachment;
    use guild_core::ids::Aci;

    fn field(value: &str, label: &str) -> ContactField {
        ContactField { value: value.into(), label: label.into() }
    }

    fn ada() -> ContactCard {
        ContactCard {
            name: "Dr Ada B Lovelace".into(),
            organization: "Night Owls".into(),
            numbers: vec![field("555-0100", "Home"), field("555-0101", "Mobile"), field("555-0102", "Work"), field("555-0103", "Boat"), field("555-0104", "")],
            emails: vec![field("a@example.org", "Home"), field("b@example.org", "Mobile"), field("c@example.org", "Work"), field("d@example.org", "Other")],
            addresses: vec![field("1 Lane, Town", "Home"), field("2 Lane", "Work"), field("3 Lane", "Mobile")],
            aci: Some(Aci("00000000-0000-4000-8000-00000000000a".into())),
            avatar: None,
        }
    }

    /// What people get reads as what we were shown.
    #[test]
    fn a_card_reads_the_same_again() {
        let company = ContactCard { name: "Owl Post".into(), organization: "Owl Post".into(), ..Default::default() };
        for c in [ada(), company, ContactCard { name: "Bo".into(), ..Default::default() }] {
            assert_eq!(mapping::contact_card(&contact_of(&c)), c);
        }
        // As Signal's own apps send the two (a UUID's 16 bytes, and an
        // account's number as a custom one with no name).
        let wire = contact_of(&ada());
        assert_eq!(wire.aci_binary.map(|b| (b.len(), b[15])), Some((16, 10)));
        assert_eq!((wire.number[4].r#type, wire.number[4].label.as_ref()), (Some(contact::phone::Type::Custom as i32), None));
    }

    /// An account that isn't one is left out, and the rest of the card read.
    #[test]
    fn a_broken_account_costs_only_itself() {
        for bad in [vec![], vec![1; 15], vec![0; 16], vec![1; 17]] {
            let c = Contact { aci_binary: Some(bad), ..contact_of(&ada()) };
            assert_eq!(mapping::contact_card(&c), ContactCard { aci: None, ..ada() });
        }
    }

    /// Nobody's account goes with a card it isn't on.
    #[test]
    fn no_account_unless_its_on_the_card() {
        assert_eq!(contact_of(&ContactCard { aci: None, ..ada() }).aci_binary, None);
    }

    /// Nor what somebody calls and notes about them: a card that came with it
    /// goes on without.
    #[test]
    fn private_names_and_notes_stay_behind() {
        let nickname = contact::SignalNickname { given: Some("Addie".into()), family: None };
        let came = Contact { nickname: Some(nickname), note: Some("owes me a book".into()), ..contact_of(&ada()) };
        let goes = contact_of(&mapping::contact_card(&came));
        assert_eq!((goes.nickname, goes.note), (None, None));
    }

    /// Its photo goes up anew: never the file it came as.
    #[tokio::test]
    async fn its_photo_is_a_new_file() {
        let old = Attachment { id: "the old message's pointer".into(), ..Default::default() };
        let new = Attachment { id: "picture:1".into(), content_type: "image/png".into(), ..Default::default() };
        let picture = Picture { id: "picture:1".into(), content_type: "image/png".into(), bytes: vec![7; 9], width: 3, height: 0 };
        let with = |a: &Attachment| ContactCard { avatar: Some(a.clone()), ..ada() };
        let msg = OutgoingMessage { contacts: vec![with(&new), with(&old), ada()], pictures: vec![picture], ..Default::default() };
        let up = |spec: AttachmentSpec, bytes: Vec<u8>| async move {
            assert_eq!((spec.length, spec.width, spec.height, spec.file_name), (9, Some(3), None, None));
            Some(AttachmentPointer { content_type: Some(spec.content_type), size: Some(bytes.len() as u32), ..Default::default() })
        };
        let got = make(&msg, up).await;
        let sizes: Vec<_> = got.iter().map(|c| c.avatar.as_ref().and_then(|a| a.avatar.as_ref()).and_then(|p| p.size)).collect();
        assert_eq!(sizes, [Some(9), None, None]);
        let got = make(&msg, |_, _| async { None }).await;
        assert_eq!((got.len(), got[0].avatar.is_none()), (3, true), "it goes without");
    }
}
