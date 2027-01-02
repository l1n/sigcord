//! Files that the mock's file servers have let go, uploaded again
//! (docs/design/files-again.md). A file's id says where it is after an "@",
//! if it isn't where it first went; its "encrypted file" is a made-up IV
//! and its bytes, and that's what its digest is of.

use super::*;
use crate::files_again::Seal;

#[derive(Default)]
pub(super) struct Again {
    /// Each file's digest, as its messages have it, and when it went up (at
    /// its first place and the later ones).
    marks: HashMap<String, [u8; 32]>,
    at: HashMap<String, u64>,
    /// Every upload of a file again, and every look at one's first bytes:
    /// (by whom, the file's first id).
    uploads: Vec<(Aci, String)>,
    looks: Vec<(Aci, String)>,
    /// Every download as it began, whatever came of it.
    begun: Vec<(Aci, String)>,
    /// Downloads say nothing of seals, as from before they were kept.
    unsealed: bool,
    /// What phones were asked for.
    phone: Vec<(Aci, MessageRef)>,
}

fn sha256(iv: &[u8], bytes: &[u8]) -> [u8; 32] {
    let hex = crate::control::sha256_hex(&[iv, bytes].concat());
    std::array::from_fn(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).expect("hex"))
}

/// The file's first id, whichever place `id` names.
fn first(id: &str) -> &str {
    id.split_once('@').map_or(id, |(f, _)| f)
}

fn seal_of(id: &str, len: usize) -> Seal {
    Seal { iv: sha256(&[], first(id).as_bytes())[..16].try_into().expect("16 bytes"), padded: len as u32 }
}

impl Net {
    /// A new file goes up.
    pub(super) fn put_file(&mut self, id: String, bytes: Vec<u8>) {
        self.again.marks.insert(id.clone(), sha256(&seal_of(&id, 0).iv, &bytes));
        self.again.at.insert(id.clone(), now_ms());
        self.attachments.insert(id, bytes);
    }
}

impl MockNetwork {
    /// A file of anyone's, at a place of its own: a cheat's, or a good copy
    /// (`id` with it is what whoever asked for the file then has).
    pub fn put_at(&self, id: &str, place: &str, bytes: Vec<u8>) {
        let mut n = self.net.lock().unwrap();
        let at = format!("{}@{place}", first(id));
        n.again.at.insert(at.clone(), now_ms());
        n.attachments.insert(at, bytes);
    }

    /// A message of `from`'s with a file that Signal has deleted since.
    pub fn post_deleted(&self, from: &Aci, group: &GroupId, sent_at: u64, body: &str, a: Attachment) {
        let mut n = self.net.lock().unwrap();
        n.attachments.remove(&a.id);
        let Some(to) = n.groups.get(group).map(|g| g.members.iter().cloned().collect::<BTreeSet<Aci>>()) else { return };
        let ev = BackendEvent::Message { group: *group, author: from.clone(), sent_at, body: body.into(), quote: None, sticker: None, attachments: vec![a], edit_of: None, meta: Default::default() };
        n.deliver(&to, None, &ev);
    }

    /// A file went up so long ago.
    pub fn age_attachment(&self, id: &str, days: u64) {
        self.net.lock().unwrap().again.at.insert(id.into(), now_ms() - days * crate::files_again::DAY);
    }

    /// From now on downloads say nothing of how a file was sealed.
    pub fn unsealed_downloads(&self, on: bool) {
        self.net.lock().unwrap().again.unsealed = on;
    }

    /// Who uploaded which file again, in order, and whose first bytes were
    /// looked at.
    pub fn uploads_again(&self) -> Vec<(Aci, String)> {
        self.net.lock().unwrap().again.uploads.clone()
    }

    /// Downloads begun, those that hang or fail among them.
    pub fn fetches_begun(&self) -> Vec<(Aci, String)> {
        self.net.lock().unwrap().again.begun.clone()
    }

    pub fn seal_looks(&self) -> Vec<(Aci, String)> {
        self.net.lock().unwrap().again.looks.clone()
    }

    /// The messages phones were asked for, and by whose devices.
    pub fn phone_asked(&self) -> Vec<(Aci, MessageRef)> {
        self.net.lock().unwrap().again.phone.clone()
    }

    /// `of`'s phone answers all their linked devices.
    pub fn phone_says(&self, of: &Aci, target: &MessageRef, answer: PhoneAnswer) {
        self.net.lock().unwrap().deliver(&[of.clone()].into(), None, &BackendEvent::PhoneFiles { target: target.clone(), answer });
    }
}

impl MockBackend {
    pub(super) fn again_begun(&self, id: &str) {
        self.net.net.lock().unwrap().again.begun.push((self.me.clone(), id.to_string()));
    }

    pub(super) fn again_attachment(&self, id: &str) -> BResult<(Vec<u8>, Option<Seal>)> {
        let mut n = self.net.net.lock().unwrap();
        n.fetch_log.push((self.me.clone(), id.to_string()));
        let bytes = n.attachments.get(id).cloned().ok_or_else(|| BackendError::NotFound("attachment".into()))?;
        let seal = seal_of(id, bytes.len());
        match n.again.marks.get(first(id)) {
            Some(mark) if *mark != sha256(&seal.iv, &bytes) => Err(BackendError::WrongFile),
            _ => Ok((bytes, Some(seal).filter(|_| !n.again.unsealed))),
        }
    }

    pub(super) fn again_mark(&self, id: &str) -> Option<[u8; 32]> {
        self.net.net.lock().unwrap().again.marks.get(first(id)).copied()
    }

    pub(super) fn again_at(&self, id: &str) -> Option<u64> {
        self.net.net.lock().unwrap().again.at.get(id).copied()
    }

    pub(super) fn again_place(&self, id: &str) -> Option<String> {
        id.split_once('@').map(|(_, place)| place.to_string())
    }

    pub(super) fn again_file_at(&self, id: &str, place: &str) -> Option<String> {
        (!place.contains('@')).then(|| format!("{}@{place}", first(id)))
    }

    pub(super) fn again_seal(&self, id: &str, bytes: &[u8]) -> BResult<Option<Seal>> {
        let mut n = self.net.net.lock().unwrap();
        n.again.looks.push((self.me.clone(), id.to_string()));
        if !n.attachments.contains_key(id) {
            return Err(BackendError::NotFound("attachment".into()));
        }
        let seal = seal_of(id, bytes.len());
        Ok(Some(seal).filter(|s| n.again.marks.get(first(id)) == Some(&sha256(&s.iv, bytes))))
    }

    pub(super) async fn again_put(&self, id: &str, bytes: Vec<u8>, seal: Seal) -> BResult<String> {
        let delay = self.net.net.lock().unwrap().upload_delay;
        if !delay.is_zero() {
            tokio::time::sleep(delay).await;
        }
        if self.again_mark(id) != Some(sha256(&seal.iv, &bytes)) {
            return Err(BackendError::WrongFile);
        }
        let at = format!("{}@{}", first(id), uuid::Uuid::new_v4().simple());
        let mut n = self.net.net.lock().unwrap();
        n.again.uploads.push((self.me.clone(), first(id).to_string()));
        n.again.at.insert(at.clone(), now_ms());
        n.attachments.insert(at.clone(), bytes);
        Ok(at)
    }

    pub(super) fn again_phone(&self, message: &MessageRef) {
        self.net.net.lock().unwrap().again.phone.push((self.me.clone(), message.clone()));
    }
}
