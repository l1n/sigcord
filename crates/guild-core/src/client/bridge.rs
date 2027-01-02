//! Bridges to Discord, on the sigcord side: what a bridge's own account
//! (guild-admind `--bridge`) does in the servers it mirrors. See
//! `crate::bridge` for the posts' format and DESIGN.md "Bridges".
//!
//! Not translated: for whoever runs the bridge.

use super::*;
use crate::control::ReactionEmoji;
use crate::history::HistoryItem;

/// A file as the bridge uploads it ([`Client::bridge_file`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BridgeFile {
    pub bytes: Vec<u8>,
    pub content_type: String,
    /// None for a photo or video, as the apps' go.
    pub file_name: Option<String>,
    /// A picture's width and height.
    pub dimensions: Option<(u32, u32)>,
}

/// A Discord post's files as they go ([`Client::bridge_files`]). The copies
/// made for that are there as long as this is.
#[derive(Default)]
pub struct BridgeFiles {
    ready: Vec<super::clean_files::Ready>,
    /// Which of them can't.
    pub left_out: Vec<usize>,
    /// It's a voice message.
    pub voice: bool,
}

/// A category to mirror: an existing one (`id`) or a new one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LayoutCategory {
    pub id: Option<CategoryId>,
    pub name: String,
    pub position: i32,
    /// An existing category new channels go in, left as it is: in a server
    /// the bridge was let into rather than made, its categories are its
    /// admins' (name and position are then ignored).
    pub keep: bool,
}

/// A channel to mirror: an existing one (`id`) or a new one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LayoutChannel {
    pub id: Option<ChannelId>,
    pub name: String,
    pub topic: String,
    /// Index into the categories given with it.
    pub category: Option<usize>,
    pub position: i32,
    pub kind: ChannelKind,
    pub forum: bool,
    /// Who sees it. A Discord channel @everyone can't read is for no role,
    /// or a role only the bridge's account has: the server's administrators
    /// see it, and the bridge.
    pub visibility: Visibility,
    pub age_restricted: bool,
}

/// A thread to start on a bridged post, dated as on Discord so replies
/// from before now (copied history) count as in it.
#[derive(Clone, Debug, PartialEq)]
pub struct LayoutThread {
    pub root: MessageRef,
    pub name: String,
    pub created_at: u64,
}

impl Client {
    /// Our bridge in this server (made if need be, which needs
    /// manage_webhooks): its id.
    pub async fn ensure_bridge(&self, server: &ServerId, name: &str) -> CResult<String> {
        let me = self.me();
        if let Some(b) = self.manifest(server).ok_or(ClientError::NoServer)?.bridges.iter().find(|b| b.host == me) {
            return Ok(b.id.clone());
        }
        let id = ChannelId::random().0;
        let b = Bridge { id: id.clone(), name: name.trim().chars().take(crate::webhook::MAX_NAME).collect(), host: me.clone(), created_by: me, channels: None, guests: Default::default() };
        self.edit(server, move |m| {
            m.bridges.push(b);
            Ok(())
        })
        .await?;
        Ok(id)
    }

    /// Say which channels our bridge carries, for its mark on them in our
    /// apps (`Bridge::channels`): one edit, or none when it says so
    /// already. Whether it took one.
    pub async fn bridge_channels(&self, server: &ServerId, channels: BTreeSet<ChannelId>) -> CResult<bool> {
        let me = self.me();
        let m = self.manifest(server).ok_or(ClientError::NoServer)?;
        let b = m.bridges.iter().find(|b| b.host == me).ok_or_else(|| ClientError::Invalid("no bridge of ours in this server".into()))?;
        // One deleted since isn't the server's any more.
        let channels: BTreeSet<ChannelId> = channels.into_iter().filter(|c| m.channel(c).is_some()).collect();
        if b.channels.as_ref() == Some(&channels) {
            return Ok(false);
        }
        let id = b.id.clone();
        self.edit(server, move |m| {
            if let Some(b) = m.bridges.iter_mut().find(|b| b.id == id) {
                b.channels = Some(channels);
            }
            Ok(())
        })
        .await?;
        Ok(true)
    }

    /// Say which sticker packs of ours hold emoji of other Discord servers
    /// (`Bridge::guests`), if it isn't said. Whether it took an edit.
    pub async fn bridge_guests(&self, server: &ServerId, packs: BTreeSet<String>) -> CResult<bool> {
        let me = self.me();
        let m = self.manifest(server).ok_or(ClientError::NoServer)?;
        if m.bridges.iter().find(|b| b.host == me).is_none_or(|b| b.guests == packs) {
            return Ok(false);
        }
        self.edit(server, move |m| {
            if let Some(b) = m.bridges.iter_mut().find(|b| b.host == me) {
                b.guests = packs;
            }
            Ok(())
        })
        .await?;
        Ok(true)
    }

    /// Mirror categories and channels in one edit: existing ones take the
    /// given names, topics and places; new ones get Signal groups. Others
    /// are left alone. Returns the categories' and channels' ids, in the
    /// order given.
    pub async fn bridge_layout(&self, server: &ServerId, cats: Vec<LayoutCategory>, chans: Vec<LayoutChannel>) -> CResult<(Vec<CategoryId>, Vec<ChannelId>)> {
        self.require_admin_backend("mirroring channels needs a backend that can create Signal groups")?;
        let m = self.manifest(server).ok_or(ClientError::NoServer)?;
        if !m.permissions_of(&self.me()).contains(Permissions::MANAGE_CHANNELS) {
            return Err(Rejection::MissingPermission("manage_channels").into());
        }
        if let Some(c) = cats.iter().find(|c| c.keep && !c.id.as_ref().is_some_and(|id| m.categories.iter().any(|x| &x.id == id))) {
            return Err(ClientError::Invalid(format!("no category {:?} to keep", c.name).into()));
        }
        let cat_ids: Vec<CategoryId> = cats.iter().map(|c| c.id.clone().unwrap_or_else(CategoryId::random)).collect();
        let mut built = vec![];
        for spec in &chans {
            let kind = spec.kind;
            let name = channel_name(&spec.name, kind);
            if name.is_empty() {
                return Err(ClientError::Invalid(refusals::CHANNEL_NAME.into()));
            }
            let mut ch = match spec.id.as_ref().and_then(|id| m.channel(id)) {
                Some(c) => c.clone(),
                None => Channel {
                    id: ChannelId::random(),
                    group: GroupRef { id: GroupId([0; 32]), master_key: None },
                    name: String::new(),
                    topic: String::new(),
                    category: None,
                    position: 0,
                    kind,
                    visibility: Visibility::Everyone,
                    opt_in: false,
                    slowmode: 0,
                    forum: false,
                    media: false,
                    age_restricted: false,
                    tags: vec![],
                    overrides: vec![],
                },
            };
            ch.name = name;
            ch.topic = spec.topic.chars().take(1024).collect();
            ch.category = spec.category.and_then(|i| cat_ids.get(i).cloned());
            ch.position = spec.position;
            ch.kind = kind;
            ch.forum = spec.forum;
            ch.age_restricted = spec.age_restricted;
            ch.visibility = spec.visibility.clone();
            if ch.group.id == GroupId([0; 32]) {
                ch.group = self.inner.backend.create_group(&planner::channel_title(&m, &ch), &planner::channel_description(&m, &ch), &[]).await?;
                self.refresh_group(&ch.group.id).await;
            }
            built.push(ch);
        }
        let chan_ids: Vec<ChannelId> = built.iter().map(|c| c.id.clone()).collect();
        let new_cats: Vec<Category> =
            cats.iter().zip(&cat_ids).filter(|(c, _)| !c.keep).map(|(c, id)| Category { id: id.clone(), name: c.name.trim().chars().take(100).collect(), position: c.position }).collect();
        self.edit(server, move |m| {
            for c in new_cats {
                match m.categories.iter_mut().find(|x| x.id == c.id) {
                    Some(x) => *x = c,
                    None => m.categories.push(c),
                }
            }
            for ch in built {
                match m.channels.iter().position(|x| x.id == ch.id) {
                    Some(i) => {
                        m.channels.set(i, ch);
                    }
                    None => m.channels.push_back(ch),
                }
            }
            Ok(())
        })
        .await?;
        Ok((cat_ids, chan_ids))
    }

    /// Start threads on bridged posts in one edit; returns their ids in
    /// order. A root that already has one keeps it (its id is returned).
    pub async fn bridge_threads(&self, server: &ServerId, threads: Vec<LayoutThread>) -> CResult<Vec<String>> {
        let me = self.me();
        let m = self.manifest(server).ok_or(ClientError::NoServer)?;
        let mut ids = vec![];
        let mut new = vec![];
        for t in threads {
            let channel = m.channel_by_group(&t.root.group).ok_or_else(|| ClientError::Invalid("not one of this server's channels".into()))?.id.clone();
            let old = m.threads.values().find(|x| x.channel == channel && x.root_author == t.root.author && x.root_sent_at == t.root.sent_at);
            if let Some(x) = old {
                ids.push(x.id.clone());
                continue;
            }
            let name: String = t.name.trim().chars().take(100).collect();
            let th = Thread {
                id: ChannelId::random().0,
                channel,
                root_author: t.root.author,
                root_sent_at: t.root.sent_at,
                name: if name.is_empty() { "thread".into() } else { name },
                created_by: me.clone(),
                created_at: t.created_at,
                archived: false,
                tags: BTreeSet::new(),
            };
            ids.push(th.id.clone());
            new.push(th);
        }
        if !new.is_empty() {
            self.edit(server, move |m| {
                for t in new {
                    m.threads.insert(t.id.clone(), t);
                }
                Ok(())
            })
            .await?;
        }
        Ok(ids)
    }

    /// [`Client::bridge_post_card`] with no card.
    pub async fn bridge_post(&self, group: &GroupId, name: &str, text: &str, attachments: Vec<String>, reply_to: Option<&MessageRef>) -> CResult<u64> {
        let files = self.bridge_files(attachments).await;
        self.bridge_post_card(group, name, text, &files, reply_to, None).await
    }

    /// A Discord post's files (local paths) for [`Client::bridge_post_card`],
    /// cleaned. One that can't be (it's damaged, say) mustn't lose the post:
    /// it's left out, and the post's words are to say so.
    pub async fn bridge_files(&self, paths: Vec<String>) -> BridgeFiles {
        let mut out = BridgeFiles::default();
        for (i, path) in paths.into_iter().enumerate() {
            match self.ready_files(&[path], None, &crate::outbox::SendProgress::none()).await {
                Ok(r) => out.ready.push(r),
                Err(e) => {
                    tracing::warn!("a bridged post goes without a file: {e}");
                    out.left_out.push(i);
                }
            }
        }
        out
    }

    /// Post as `name` (a Discord author): `🪝 name` and the text, which is in
    /// Discord's markdown, with files, a reply and a link's card. Needs our
    /// bridge in the server.
    pub async fn bridge_post_card(&self, group: &GroupId, name: &str, text: &str, files: &BridgeFiles, reply_to: Option<&MessageRef>, card: Option<&BridgeCard>) -> CResult<u64> {
        self.bridged_here(group)?;
        let body = crate::bridge::body(name, text);
        let quote = reply_to.map(|r| self.bridge_quote(r));
        let attachments = files.ready.iter().flat_map(|r| r.paths.clone()).collect();
        let msg = self.with_timer(group, OutgoingMessage { body, quote, attachments, voice: files.voice, ..Default::default() });
        let msg = self.with_card(card, msg).await;
        self.bridge_say(group, msg).await
    }

    /// One of a server's stickers as `name`'s, called `called` on Discord.
    pub async fn bridge_post_sticker(&self, group: &GroupId, name: &str, called: &str, sticker: Sticker, reply_to: Option<&MessageRef>) -> CResult<u64> {
        self.bridged_here(group)?;
        let body = crate::bridge::body(name, &crate::bridge::sticker_words(called));
        let msg = OutgoingMessage { body, quote: reply_to.map(|r| self.bridge_quote(r)), sticker: Some(sticker), ..Default::default() };
        self.bridge_say(group, self.with_timer(group, msg)).await
    }

    /// A picture of ours takes the place of the real emoji that stood for it on
    /// a message, or joins it there (`old`: None).
    pub async fn bridge_swap_reaction(&self, target: &MessageRef, new: Option<ReactionEmoji>, old: Option<ReactionEmoji>) -> CResult<()> {
        self.bridged_here(&target.group)?;
        let (ch, cmds) = self.inner.engine.lock().unwrap().swap_reaction(target, new, old).map_err(|e| ClientError::Invalid(e.into()))?;
        self.emit(ch);
        for cmd in cmds {
            self.run_one(cmd).await?;
        }
        Ok(())
    }

    fn bridge_quote(&self, r: &MessageRef) -> Quote {
        let (text, ranges) = self.quoted(r).unwrap_or_default();
        Quote { author: r.author.clone(), sent_at: r.sent_at, text, ranges, group: None }
    }

    async fn bridge_say(&self, group: &GroupId, msg: OutgoingMessage) -> CResult<u64> {
        let sent = Self::cards_sent(self.inner.backend.send_full(group, msg.clone()).await?, &msg);
        let at = sent.sent_at;
        let ch = self.inner.engine.lock().unwrap().record_sent_with(*group, &msg, sent);
        self.emit(ch);
        Ok(at)
    }

    /// The Discord file at `path`, called `name` there, as it goes to Signal
    /// without a message (a copied message's, which is never sent): cleaned
    /// as a live post's is, and with what its pointer says of it.
    ///
    /// The same file is the same bytes every time, and has to be: one that
    /// Signal has deleted is fetched and made ready again, and only the very
    /// bytes that went up first match the digest in the message. So a change
    /// to what's done here costs every file uploaded before it (see
    /// docs/design/bridges.md, Copied history).
    pub async fn bridge_file(&self, path: &str, name: &str) -> CResult<BridgeFile> {
        let ready = self.ready_files(&[path.to_string()], None, &crate::outbox::SendProgress::none()).await.map_err(BackendError::from)?;
        let (path, name) = (ready.paths[0].clone(), name.to_string());
        let read = move || {
            let bytes = crate::at_rest::read(&path)?;
            let content_type = crate::file_types::sent_type(&name);
            let file_name = crate::file_types::sent_name(&name, &bytes, content_type);
            // By what it is, not by the name of the copy.
            let dimensions = crate::file_types::type_of_bytes(&bytes).filter(|t| t.starts_with("image/")).and_then(|_| crate::outbox::image_size(&path));
            Ok::<_, std::io::Error>(BridgeFile { bytes, content_type: content_type.into(), file_name, dimensions })
        };
        let file = tokio::task::spawn_blocking(read).await.map_err(|e| ClientError::Io(e.to_string()))?;
        file.map_err(|e| ClientError::Io(e.to_string()))
    }

    /// A message's files as its history has them, for a bridge that uploads
    /// them once more (see docs/design/bridges.md, Live posts' files). None:
    /// it's never history.
    pub fn bridged_files(&self, target: &MessageRef) -> Option<Vec<Attachment>> {
        self.inner.engine.lock().unwrap().bridged_files(target)
    }

    /// Its files are these now. On disk when it returns: what they replace
    /// may be deleted then.
    pub fn set_bridged_files(&self, target: &MessageRef, files: Vec<Attachment>) {
        let changes = self.inner.engine.lock().unwrap().set_bridged_files(target, files);
        self.emit(changes);
        self.save_now();
    }

    /// [`Client::bridge_edit_card`] with no card.
    pub async fn bridge_edit(&self, group: &GroupId, sent_at: u64, name: &str, text: &str) -> CResult<()> {
        self.bridge_edit_card(group, sent_at, name, text, None).await
    }

    /// A bridge's copy of a channel's past, kept here and shared as
    /// history, never sent through Signal (see `Engine::bridge_import`).
    /// How many were new.
    pub fn bridge_import(&self, group: &GroupId, items: Vec<HistoryItem>) -> CResult<usize> {
        self.bridged_here(group)?;
        let (n, ch) = self.inner.engine.lock().unwrap().bridge_import(*group, items);
        self.emit(ch);
        Ok(n)
    }

    /// Which bridged channels were there before the bridge: of them it can't
    /// say where they begin (engine/above.rs).
    pub fn set_there_before(&self, groups: BTreeSet<GroupId>) {
        self.inner.engine.lock().unwrap().set_there_before(groups);
    }

    /// Hold copied history from before `at` back from history answers
    /// while a copy is on its way, or (`None`) let it go.
    pub fn set_history_hold(&self, group: &GroupId, at: Option<u64>) {
        self.inner.engine.lock().unwrap().set_history_hold(*group, at);
    }

    pub fn history_hold(&self, group: &GroupId) -> Option<u64> {
        self.inner.engine.lock().unwrap().history_hold(group)
    }

    /// Tell members these channels' history grew (a copy finished), so
    /// they ask again.
    pub async fn announce_history(&self, server: &ServerId, groups: Vec<GroupId>) -> CResult<()> {
        let control = self.manifest(server).ok_or(ClientError::NoServer)?.control_group.id;
        for chunk in groups.chunks(200) {
            for body in control::encode(&ControlEvent::HistoryReady { groups: chunk.to_vec() }) {
                self.inner.backend.send(&control, OutgoingMessage { body, ..Default::default() }).await?;
            }
        }
        Ok(())
    }

    /// The picture for our posts as `name` (a PNG, JPEG, GIF or WebP file
    /// of at most 1 MB), for everyone in the server.
    pub async fn send_persona(&self, server: &ServerId, name: &str, path: &str) -> CResult<()> {
        let control = self.manifest(server).ok_or(ClientError::NoServer)?.control_group.id;
        let ready = self.ready_files(&[path.to_string()], None, &crate::outbox::SendProgress::none()).await.map_err(BackendError::from)?;
        // As it goes: the message says what it adds up to.
        let bytes = self.vault().read(&ready.paths[0]).map_err(|e| ClientError::Io(e.to_string()))?;
        if bytes.len() as u64 > crate::engine::bridge::MAX_PERSONA_BYTES {
            return Err(ClientError::Invalid("a persona's picture is at most 1 MB".into()));
        }
        let name = crate::webhook::display_name("Discord", Some(name));
        let ev = ControlEvent::Persona { server_id: server.clone(), name, sha256: control::sha256_hex(&bytes) };
        let body = one_message(&ev)?;
        self.inner.backend.send(&control, OutgoingMessage { body, attachments: ready.paths.clone(), turn: FilesTurn::Picture, ..Default::default() }).await?;
        Ok(())
    }

    /// The server's invite link (turned on, for whoever has it, when
    /// `open`), once reconciliation has made it.
    pub async fn bridge_invite(&self, server: &ServerId, open: bool) -> CResult<Option<String>> {
        let m = self.manifest(server).ok_or(ClientError::NoServer)?;
        if open && m.invites != InviteMode::Open {
            self.set_invites(server, InviteMode::Open).await?;
            let _ = self.reconcile(server).await;
        }
        Ok(self.group_info(&m.control_group.id).and_then(|i| i.invite_link).map(|l| l.url))
    }

    /// Channels whose history we couldn't give someone who asked, since this
    /// was last called. Their app won't ask again for a while, if at all,
    /// unless it's told that there's some (`announce_history`).
    pub fn history_lost(&self) -> Vec<GroupId> {
        std::mem::take(&mut *self.inner.history_lost.lock().unwrap()).into_iter().collect()
    }

    /// A message's text as kept, if we have it.
    pub fn message_text(&self, r: &MessageRef) -> Option<String> {
        self.inner.engine.lock().unwrap().find_message(r).map(|m| m.body.clone())
    }

    /// A message's text and styles to quote it, if we have it.
    pub fn quoted(&self, r: &MessageRef) -> Option<(String, Vec<crate::rich::BodyRange>)> {
        let e = self.inner.engine.lock().unwrap();
        e.find_message(r).map(|m| e.passed(&r.group, m))
    }

    /// Someone's name in the server a channel is in: their nickname there,
    /// else their profile's.
    pub fn name_in(&self, group: &GroupId, who: &Aci) -> String {
        let e = self.inner.engine.lock().unwrap();
        let m = e.locate(group).map(|(s, _)| s.manifest.clone());
        e.display_name(who, m.as_ref())
    }

    /// Our bridge may post here.
    pub(super) fn bridged_here(&self, group: &GroupId) -> CResult<()> {
        let me = self.me();
        let e = self.inner.engine.lock().unwrap();
        match e.locate(group) {
            Some((s, Some(_))) if s.manifest.bridges.iter().any(|b| b.host == me) => Ok(()),
            Some((_, Some(_))) => Err(ClientError::Invalid("no bridge of ours in this server".into())),
            _ => Err(ClientError::Invalid("not a server channel".into())),
        }
    }
}
