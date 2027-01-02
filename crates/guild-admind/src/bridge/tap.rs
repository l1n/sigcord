//! A backend that passes everything through and copies each event it
//! hands the client to the bridge, so the bridge sees sigcord's messages,
//! edits, deletes and reactions as they arrive. What people write to its
//! account 1:1 goes to the bridge alone, which looks for a code in it
//! (attach.rs) and forgets it: the client would keep it on the server.

use async_trait::async_trait;
use guild_core::backend::*;
use guild_core::files_again::Seal;
use guild_core::ids::*;
use std::sync::Arc;
use tokio::sync::mpsc::UnboundedSender;

pub struct Tap {
    inner: Arc<dyn Backend>,
    tx: UnboundedSender<BackendEvent>,
}

impl Tap {
    pub fn new(inner: Arc<dyn Backend>, tx: UnboundedSender<BackendEvent>) -> Tap {
        Tap { inner, tx }
    }
}

#[async_trait]
impl Backend for Tap {
    fn me(&self) -> Aci {
        self.inner.me()
    }
    fn capabilities(&self) -> Capabilities {
        self.inner.capabilities()
    }
    async fn own_pni(&self) -> Option<Aci> {
        self.inner.own_pni().await
    }
    fn keeps_sent_at(&self) -> bool {
        self.inner.keeps_sent_at()
    }
    async fn next_event(&self) -> Option<BackendEvent> {
        loop {
            let ev = self.inner.next_event().await?;
            if matches!(ev, BackendEvent::Message { .. } | BackendEvent::Delete { .. } | BackendEvent::AdminDelete { .. } | BackendEvent::Reaction { .. }) {
                let _ = self.tx.send(ev.clone());
            }
            if !matches!(&ev, BackendEvent::Message { group, .. } if dm_peer(group).is_some()) {
                return Some(ev);
            }
        }
    }
    async fn groups(&self) -> BResult<Vec<GroupInfo>> {
        self.inner.groups().await
    }
    async fn contacts(&self) -> BResult<Vec<Contact>> {
        self.inner.contacts().await
    }
    async fn send(&self, group: &GroupId, msg: OutgoingMessage) -> BResult<u64> {
        self.inner.send(group, msg).await
    }
    async fn send_full(&self, group: &GroupId, msg: OutgoingMessage) -> BResult<Sent> {
        self.inner.send_full(group, msg).await
    }
    async fn react(&self, group: &GroupId, target: &MessageRef, emoji: &str, remove: bool) -> BResult<u64> {
        self.inner.react(group, target, emoji, remove).await
    }
    async fn delete(&self, group: &GroupId, target_sent_at: u64) -> BResult<()> {
        self.inner.delete(group, target_sent_at).await
    }
    async fn typing(&self, group: &GroupId, started: bool) -> BResult<()> {
        self.inner.typing(group, started).await
    }
    async fn create_group(&self, title: &str, description: &str, members: &[Aci]) -> BResult<GroupRef> {
        self.inner.create_group(title, description, members).await
    }
    async fn update_group(&self, group: &GroupId, change: GroupChange) -> BResult<()> {
        self.inner.update_group(group, change).await
    }
    async fn leave_group(&self, group: &GroupId) -> BResult<()> {
        self.inner.leave_group(group).await
    }
    async fn upload_sticker_pack(&self, upload: StickerUpload) -> BResult<PackRef> {
        self.inner.upload_sticker_pack(upload).await
    }
    async fn sticker_pack(&self, pack: &PackRef) -> BResult<StickerPackInfo> {
        self.inner.sticker_pack(pack).await
    }
    async fn sticker_image(&self, pack: &PackRef, sticker_id: u32) -> BResult<Vec<u8>> {
        self.inner.sticker_image(pack, sticker_id).await
    }
    async fn installed_sticker_packs(&self) -> BResult<Vec<(PackRef, String)>> {
        self.inner.installed_sticker_packs().await
    }
    async fn install_sticker_pack(&self, pack: &PackRef, install: bool) -> BResult<()> {
        self.inner.install_sticker_pack(pack, install).await
    }
    async fn attachment(&self, id: &str) -> BResult<Vec<u8>> {
        self.inner.attachment(id).await
    }
    fn file_mark(&self, id: &str) -> Option<[u8; 32]> {
        self.inner.file_mark(id)
    }
    fn file_uploaded_at(&self, id: &str) -> Option<u64> {
        self.inner.file_uploaded_at(id)
    }
    fn file_place(&self, id: &str) -> Option<String> {
        self.inner.file_place(id)
    }
    fn file_at(&self, id: &str, place: &str) -> Option<String> {
        self.inner.file_at(id, place)
    }
    async fn attachment_sealed(&self, id: &str) -> BResult<(Vec<u8>, Option<Seal>)> {
        self.inner.attachment_sealed(id).await
    }
    async fn find_seal(&self, id: &str, bytes: Vec<u8>) -> BResult<Option<Seal>> {
        self.inner.find_seal(id, bytes).await
    }
    async fn put_again(&self, id: &str, bytes: Vec<u8>, seal: Seal) -> BResult<String> {
        self.inner.put_again(id, bytes, seal).await
    }
    async fn ask_phone(&self, message: &MessageRef) -> BResult<()> {
        self.inner.ask_phone(message).await
    }
    async fn set_member_label(&self, group: &GroupId, emoji: Option<&str>, text: &str) -> BResult<()> {
        self.inner.set_member_label(group, emoji, text).await
    }
    async fn mark_read(&self, group: &GroupId, read: &[MessageRef], receipts: bool) -> BResult<()> {
        self.inner.mark_read(group, read, receipts).await
    }
    async fn profile(&self, who: &Aci) -> BResult<Profile> {
        self.inner.profile(who).await
    }
    async fn lookup_username(&self, username: &str) -> BResult<Option<Aci>> {
        self.inner.lookup_username(username).await
    }
    async fn lookup_username_link(&self, link: &str) -> BResult<Option<Aci>> {
        self.inner.lookup_username_link(link).await
    }
    async fn send_call_signal(&self, peer: &Aci, to_device: Option<u32>, signal: CallSignal) -> BResult<()> {
        self.inner.send_call_signal(peer, to_device, signal).await
    }
    async fn call_keys(&self, peer: &Aci) -> BResult<CallKeys> {
        self.inner.call_keys(peer).await
    }
    async fn group_call_auth(&self, group: &GroupId) -> BResult<GroupCallAuth> {
        self.inner.group_call_auth(group).await
    }
    async fn call_link_auth(&self, root_key: &[u8]) -> BResult<CallLinkAuth> {
        self.inner.call_link_auth(root_key).await
    }
    async fn call_link_create_auth(&self, root_key: &[u8], room_id: &[u8]) -> BResult<CallLinkCreateAuth> {
        self.inner.call_link_create_auth(root_key, room_id).await
    }
    async fn call_relays(&self) -> BResult<Vec<CallRelay>> {
        self.inner.call_relays().await
    }
    async fn http_get(&self, url: &str, max: usize) -> BResult<Vec<u8>> {
        self.inner.http_get(url, max).await
    }
    async fn http_file(&self, url: &str, max: usize) -> BResult<Option<Vec<u8>>> {
        self.inner.http_file(url, max).await
    }
    async fn avatar(&self, who: &Aci) -> BResult<Option<Vec<u8>>> {
        self.inner.avatar(who).await
    }
    async fn invite_preview(&self, url: &str) -> BResult<InvitePreview> {
        self.inner.invite_preview(url).await
    }
    async fn join_by_link(&self, url: &str) -> BResult<InvitePreview> {
        self.inner.join_by_link(url).await
    }
    async fn safety_number(&self, peer: &Aci) -> BResult<String> {
        self.inner.safety_number(peer).await
    }
    async fn blocked(&self) -> BResult<Vec<Aci>> {
        self.inner.blocked().await
    }
    async fn set_blocked(&self, who: &Aci, blocked: bool) -> BResult<()> {
        self.inner.set_blocked(who, blocked).await
    }
    async fn answer_request(&self, peer: &Aci, answer: RequestAnswer) -> BResult<()> {
        self.inner.answer_request(peer, answer).await
    }
    async fn vote(&self, group: &GroupId, poll: &MessageRef, options: &[u32], count: u32) -> BResult<()> {
        self.inner.vote(group, poll, options, count).await
    }
    async fn end_poll(&self, group: &GroupId, sent_at: u64) -> BResult<()> {
        self.inner.end_poll(group, sent_at).await
    }
    async fn pin(&self, group: &GroupId, target: &MessageRef, pinned: bool, duration: Option<u32>) -> BResult<()> {
        self.inner.pin(group, target, pinned, duration).await
    }
    async fn set_dm_timer(&self, group: &GroupId, timer: Option<u32>) -> BResult<()> {
        self.inner.set_dm_timer(group, timer).await
    }
    async fn admin_delete(&self, group: &GroupId, target: &MessageRef) -> BResult<()> {
        self.inner.admin_delete(group, target).await
    }
    async fn chat_organisation(&self) -> BResult<Option<guild_core::chats::ChatOrganisation>> {
        self.inner.chat_organisation().await
    }
}
