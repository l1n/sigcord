//! Sending a contact card ([`crate::share_contact`],
//! docs/design/contact-cards.md): whom we could share, a card begun from
//! one of them, and the card's way out, an ordinary message by the outbox.

use super::*;
use crate::clean_media;
use crate::forward::{Picture, MAX_PICTURE};
use crate::new_message::NewMessagePerson;
use crate::share_contact::Draft;

const NAME_WAIT: Duration = Duration::from_secs(4);
const PHOTO_WAIT: Duration = Duration::from_secs(4);

impl Client {
    /// Whom the list offers: our Signal contacts but those we've blocked,
    /// that `query` finds.
    pub async fn shareable_people(&self, query: &str) -> Vec<NewMessagePerson> {
        let people = self.new_message_people().await;
        let e = self.inner.engine.lock().unwrap();
        crate::new_message::matching(&people, query).into_iter().filter(|p| !p.me && !e.is_blocked(&Aci(p.aci.clone()))).collect()
    }

    /// A card begun from `who`, nothing ticked. The name is the one they go
    /// by on their own profile: what we call them (a nickname, our address
    /// book's name) isn't theirs to be known by, so without it the box
    /// starts empty.
    pub async fn contact_draft(&self, who: &Aci) -> Draft {
        let c = self.contacts().await.into_iter().find(|c| &c.aci == who);
        let named = async { tokio::time::timeout(NAME_WAIT, self.inner.backend.profile(who)).await.ok()?.ok()?.name };
        let (name, photo) = tokio::join!(named, self.their_photo(who));
        Draft::of_person(who, name.as_deref().unwrap_or(""), c.as_ref().and_then(|c| c.number.as_deref()), photo.is_some())
    }

    /// Send `draft`'s card to `group`, in reply to a message if the
    /// composer says one (what Signal's apps make of that is in
    /// contact-cards.md): queued as any message is. Its timestamp.
    pub async fn share_contact(&self, group: &GroupId, draft: &Draft, reply_to: Option<&MessageRef>) -> CResult<u64> {
        let mut card = draft.card().map_err(|e| ClientError::Invalid(e.into()))?;
        let may = || -> CResult<Option<Quote>> {
            self.may_post_files(group, reply_to.is_some())?;
            self.slowmode_queued(group)?;
            reply_to.map(|r| self.quote_of(group, r)).transpose()
        };
        may()?;
        let mut pictures = vec![];
        if let Some(who) = draft.photo() {
            // Said, not dropped: they ticked it.
            let p = self.contact_photo(&who).await.ok_or_else(|| ClientError::Invalid(word!("Their photo couldn't be read. Try again, or send the contact without it.").into()))?;
            card.avatar = Some(Attachment { id: p.id.clone(), content_type: p.content_type.clone(), size: p.bytes.len() as u64, width: p.width, height: p.height, ..Default::default() });
            pictures.push(p);
        }
        // That may have taken a while.
        let quote = may()?;
        let msg = self.with_timer(group, OutgoingMessage { contacts: vec![card], pictures, quote, ..Default::default() });
        Ok(self.queue_send(group, msg, vec![]).0)
    }

    /// [`Client::share_contact`] in a thread, as its files go there: in
    /// reply to one of its messages, or (by default) its root.
    pub async fn share_contact_in_thread(&self, server: &ServerId, id: &str, draft: &Draft, reply_to: Option<&MessageRef>) -> CResult<u64> {
        let (g, target) = self.thread_target(server, id, reply_to)?;
        self.share_contact(&g, draft, Some(&target)).await
    }

    /// Their profile photo, if it comes soon: the form doesn't wait for
    /// file servers that don't answer.
    async fn their_photo(&self, who: &Aci) -> Option<Arc<Vec<u8>>> {
        let b = tokio::time::timeout(PHOTO_WAIT, self.avatar(who)).await.ok().flatten()?;
        (!b.is_empty() && b.len() as u64 <= MAX_PICTURE).then_some(b)
    }

    /// `who`'s profile photo as a new picture.
    async fn contact_photo(&self, who: &Aci) -> Option<Picture> {
        let bytes = self.their_photo(who).await?;
        let bytes = clean_media::clean(bytes.to_vec()).ok()?;
        let format = image::guess_format(&bytes).ok()?;
        let (width, height) = image::ImageReader::with_format(std::io::Cursor::new(&bytes), format).into_dimensions().ok()?;
        Some(Picture { id: format!("picture:{}", uuid::Uuid::new_v4().simple()), content_type: format.to_mime_type().into(), bytes, width, height })
    }
}
