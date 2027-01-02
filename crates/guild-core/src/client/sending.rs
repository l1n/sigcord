//! Our messages on their way out (see DESIGN.md, Sending files). Each
//! shows at once, marked as sending, and goes in a task of its own, so it
//! carries on whatever happens to whoever asked. The `start_*` calls
//! return once it's queued (the apps use them); the older `send_*` ones
//! wait for the end, as bots, tests and the bridges want, and a text sent
//! with `send_text` never enters the outbox: a failure is its caller's,
//! with no one to retry or delete a row left behind. With a data folder,
//! the store keeps a copy of each until it's sent or deleted, and its
//! files are copied into the folder's `outbox` by its attempt, before they
//! upload, off the caller's thread. A new forum post (text or media)
//! goes the same way, its thread made once it has gone; if that fails, it
//! stays, posted, to make the thread again or delete the message.

use super::*;
use crate::clean_media::Trouble;
use crate::engine::StoredMessage;
use crate::photo_quality::Quality;
use crate::outbox::{image_size, files_size, remove_files, Halt, NewPost, Pending, Report, Saved, SendProgress, SendStage, SendingView, Was, FILE_GONE, no_thread, no_thread_nor_deleted};
use std::time::Instant;

/// Progress goes to the apps at most this often (stages at once).
const PROGRESS_EVERY: Duration = Duration::from_millis(150);

impl Client {
    /// Send a text from the composer: [`Client::send_text`]'s checks
    /// (slowmode, permissions, AutoMod) refuse it at once; past them it
    /// shows at once, faded, and this returns its timestamp. It goes after
    /// the one before it in this chat; if it fails it stays, marked, to
    /// retry (under the same timestamp) or delete. An installed app's
    /// command still goes as `send_text` sends it.
    pub async fn start_text(&self, group: &GroupId, text: &str, reply_to: Option<&MessageRef>) -> CResult<u64> {
        if let Some(app) = self.text_route(group, text, reply_to)? {
            return self.use_app(group, &app, text).await;
        }
        let msg = self.text_message(group, text, reply_to)?;
        self.slowmode_queued(group)?;
        self.note_text(group, &msg.body);
        Ok(self.queue_send(group, msg, vec![]).0)
    }

    /// [`Client::start_text`] from a thread's composer: a reply to one of
    /// its messages, or (by default) its root. A failure stays in the
    /// thread to retry or delete.
    pub async fn start_in_thread(&self, server: &ServerId, id: &str, text: &str, reply_to: Option<&MessageRef>) -> CResult<u64> {
        let (g, target) = self.thread_target(server, id, reply_to)?;
        self.start_text(&g, text, Some(&target)).await
    }

    /// Post in a forum from the New Post form: what [`Client::create_post`]
    /// checks refuses it at once; past that the post shows at once, with
    /// its thread, and this returns the thread's id. The thread is made
    /// once the post's message has gone, as it names that message; if it
    /// fails, the post stays, marked, to retry (under the same timestamp)
    /// or delete, thread and all. A backend that stamps messages itself
    /// (signal-cli) couldn't retry it as the same message, so there this
    /// waits for the end, as `create_post` does.
    pub async fn start_post(&self, group: &GroupId, title: &str, body: &str, tags: &[String]) -> CResult<String> {
        if !self.inner.backend.keeps_sent_at() {
            return self.create_post(group, title, body, tags).await;
        }
        let (title, text) = self.post_text(group, title, body)?;
        self.post_tags_ok(group, tags)?;
        let msg = self.text_message(group, &text, None)?;
        self.queue_post(group, msg, title, tags)
    }

    /// [`Client::start_post`] for a picture or video (in a media channel,
    /// or a forum): what [`Client::create_media_post`] checks refuses it
    /// at once; past that it shows at once, its file preparing and then
    /// uploading in its tile and in its open thread, and this returns the
    /// thread's id. A failure stays, to retry or delete, as a text post's
    /// does. signal-cli waits for the end here too.
    pub async fn start_media_post(&self, group: &GroupId, title: &str, body: &str, tags: &[String], path: &str) -> CResult<String> {
        if !self.inner.backend.keeps_sent_at() {
            return self.create_media_post(group, title, body, tags, path).await;
        }
        let (title, text) = self.media_post_text(group, title, body, path)?;
        self.post_tags_ok(group, tags)?;
        let msg = self.file_message(group, path, &text, OutgoingMessage { photos: Some(self.photo_quality()), ..Default::default() })?;
        self.queue_post(group, msg, title, tags)
    }

    /// What making a post's thread would refuse about its tags, refused
    /// before anything is queued.
    fn post_tags_ok(&self, group: &GroupId, tags: &[String]) -> CResult<()> {
        let e = self.inner.engine.lock().unwrap();
        let (_, ch) = e.locate(group).ok_or(ClientError::NoServer)?;
        // Not translated: a caller's mistake.
        let ch = ch.ok_or_else(|| ClientError::Invalid("threads are for server channels".into()))?;
        if !tags.iter().all(|t| ch.tags.contains(t)) {
            return Err(ClientError::Invalid(word!("A post's tags come from its forum.").into()));
        }
        Ok(())
    }

    /// Queue a new post's message, its thread to come under a new id.
    fn queue_post(&self, group: &GroupId, msg: OutgoingMessage, title: String, tags: &[String]) -> CResult<String> {
        self.slowmode_queued(group)?;
        let id = ChannelId::random().0;
        let post = NewPost { id: id.clone(), title, tags: tags.to_vec(), posted: false };
        drop(self.queue_with(group, msg, vec![], Some(post), false));
        Ok(id)
    }

    /// Wait for a message a `start_*` call queued to be done: Ok once it's
    /// sent (or no longer there: deleted, cancelled), else why it failed.
    /// It stays in the chat, failed, either way. For a reply typed in a
    /// notification, which has no row on screen to watch.
    pub async fn send_outcome(&self, group: &GroupId, sent_at: u64) -> CResult<()> {
        let mut changes = self.subscribe();
        loop {
            let now = self.inner.outbox.lock().unwrap().get(group, sent_at).map(|p| p.view.clone());
            match now {
                None => return Ok(()),
                Some(v) if v.failed() => {
                    let why = v.error.filter(|e| !e.is_empty()).unwrap_or_else(|| tr!("It couldn't be sent.").into());
                    return Err(BackendError::Other(why).into());
                }
                Some(_) => {}
            }
            // Any change may be its end; look again.
            if let Err(broadcast::error::RecvError::Closed) = changes.recv().await {
                // Not translated: said as the app closes.
                return Err(ClientError::Invalid("the client has stopped".into()));
            }
        }
    }

    /// Send a file in the background: the message shows at once, as
    /// sending, and this returns its timestamp once it's queued. How the
    /// upload goes shows in its row; a failure stays there, to retry or
    /// delete.
    pub async fn start_attachment(&self, group: &GroupId, path: &str, caption: &str) -> CResult<u64> {
        self.start_attachment_reply(group, path, caption, None).await
    }

    /// [`Client::start_attachment`] in reply to a message: the file carries
    /// the quote, as a picture sent in reply from Signal's apps does.
    pub async fn start_attachment_reply(&self, group: &GroupId, path: &str, caption: &str, reply_to: Option<&MessageRef>) -> CResult<u64> {
        self.may_post_files(group, reply_to.is_some())?;
        let quote = reply_to.map(|r| self.quote_of(group, r)).transpose()?;
        let msg = self.file_message(group, path, caption, OutgoingMessage { quote, photos: Some(self.photo_quality()), ..Default::default() })?;
        Ok(self.queue_send(group, msg, vec![]).0)
    }

    /// [`Client::start_attachment`] from a thread's composer: the file goes
    /// in the thread, as a reply to one of its messages or (by default) its
    /// root, as [`Client::start_in_thread`]'s text does.
    pub async fn start_attachment_in_thread(&self, server: &ServerId, id: &str, path: &str, caption: &str, reply_to: Option<&MessageRef>) -> CResult<u64> {
        let (g, target) = self.thread_target(server, id, reply_to)?;
        self.start_attachment_reply(&g, path, caption, Some(&target)).await
    }

    /// A voice message the app has just recorded ([`crate::voice_note`]),
    /// in reply to a message if one is given, as a picture sent in reply
    /// does. Once it's queued the file is the message's own, as a fetched
    /// GIF is: moved into the outbox and removed once it's sent or
    /// deleted. If it's refused (a timeout, no permission) it's still the
    /// caller's, to offer again.
    pub async fn start_recorded_voice(&self, group: &GroupId, path: &str, reply_to: Option<&MessageRef>) -> CResult<u64> {
        self.may_post_files(group, reply_to.is_some())?;
        let quote = reply_to.map(|r| self.quote_of(group, r)).transpose()?;
        let msg = self.file_message(group, path, "", OutgoingMessage { voice: true, quote, ..Default::default() })?;
        Ok(self.queue_send(group, msg, vec![PathBuf::from(path)]).0)
    }

    /// [`Client::start_recorded_voice`] from a thread's composer: in the
    /// thread, as a reply to one of its messages or (by default) its root.
    pub async fn start_recorded_voice_in_thread(&self, server: &ServerId, id: &str, path: &str, reply_to: Option<&MessageRef>) -> CResult<u64> {
        let (g, target) = self.thread_target(server, id, reply_to)?;
        self.start_recorded_voice(&g, path, Some(&target)).await
    }

    /// [`Client::start_attachment`] for view-once media.
    pub async fn start_view_once(&self, group: &GroupId, path: &str) -> CResult<u64> {
        self.start_view_once_at(group, path, None).await
    }

    /// [`Client::start_view_once`], a photo at `photos` (None: the
    /// setting's).
    pub async fn start_view_once_at(&self, group: &GroupId, path: &str, photos: Option<Quality>) -> CResult<u64> {
        self.may_post_files(group, false)?;
        let msg = OutgoingMessage { photos: Some(photos.unwrap_or_else(|| self.photo_quality())), ..self.view_once_message(group, path)? };
        Ok(self.queue_send(group, msg, vec![]).0)
    }

    /// [`Client::start_attachment`] for a saved GIF.
    pub async fn start_gif(&self, group: &GroupId, id: &str) -> CResult<u64> {
        self.start_gif_reply(group, id, None).await
    }

    /// [`Client::start_gif`] in reply to a message, as a file is
    /// ([`Client::start_attachment_reply`]).
    pub async fn start_gif_reply(&self, group: &GroupId, id: &str, reply_to: Option<&MessageRef>) -> CResult<u64> {
        self.may_post_files(group, reply_to.is_some())?;
        let quote = reply_to.map(|r| self.quote_of(group, r)).transpose()?;
        let path = self.saved_gif_path(id)?;
        let msg = self.file_message(group, &path, "", OutgoingMessage { gif: true, quote, ..Default::default() })?;
        Ok(self.queue_send(group, msg, vec![]).0)
    }

    /// [`Client::start_attachment`] for a GIF found by search (fetched first).
    pub async fn start_found_gif(&self, group: &GroupId, gif: &crate::gifsearch::FoundGif) -> CResult<u64> {
        self.start_found_gif_reply(group, gif, None).await
    }

    /// [`Client::start_found_gif`] in reply to a message. One that can't be
    /// replied to is refused before the GIF is fetched.
    pub async fn start_found_gif_reply(&self, group: &GroupId, gif: &crate::gifsearch::FoundGif, reply_to: Option<&MessageRef>) -> CResult<u64> {
        self.may_post_files(group, reply_to.is_some())?;
        let quote = reply_to.map(|r| self.quote_of(group, r)).transpose()?;
        let (msg, path) = self.found_gif_message(group, gif).await?;
        Ok(self.queue_send(group, OutgoingMessage { quote, ..msg }, vec![path]).0)
    }

    /// Send a sticker from the picker: it shows at once, faded, and goes
    /// after the one before it in this chat, as a text does; a failure
    /// stays to retry or delete. It goes to the front of Recents.
    pub async fn start_sticker(&self, group: &GroupId, sticker: Sticker) -> CResult<u64> {
        self.start_sticker_reply(group, sticker, None).await
    }

    /// [`Client::start_sticker`] in reply to a message: it carries the
    /// quote, as Signal's apps send and show one (stickers.md).
    pub async fn start_sticker_reply(&self, group: &GroupId, sticker: Sticker, reply_to: Option<&MessageRef>) -> CResult<u64> {
        self.may_post(group)?;
        self.posts_only(group, false, reply_to.is_some())?;
        self.slowmode_queued(group)?;
        let quote = reply_to.map(|r| self.quote_of(group, r)).transpose()?;
        self.note_sticker_sent(&sticker);
        let msg = self.with_timer(group, OutgoingMessage { sticker: Some(sticker), quote, ..Default::default() });
        Ok(self.queue_send(group, msg, vec![]).0)
    }

    /// [`Client::start_gif`] from a thread's composer: in the thread, as a
    /// reply to one of its messages or (by default) its root.
    pub async fn start_gif_in_thread(&self, server: &ServerId, thread: &str, id: &str, reply_to: Option<&MessageRef>) -> CResult<u64> {
        let (g, target) = self.thread_target(server, thread, reply_to)?;
        self.start_gif_reply(&g, id, Some(&target)).await
    }

    /// The same of a GIF found by search.
    pub async fn start_found_gif_in_thread(&self, server: &ServerId, thread: &str, gif: &crate::gifsearch::FoundGif, reply_to: Option<&MessageRef>) -> CResult<u64> {
        let (g, target) = self.thread_target(server, thread, reply_to)?;
        self.start_found_gif_reply(&g, gif, Some(&target)).await
    }

    /// The same of a sticker.
    pub async fn start_sticker_in_thread(&self, server: &ServerId, thread: &str, sticker: Sticker, reply_to: Option<&MessageRef>) -> CResult<u64> {
        let (g, target) = self.thread_target(server, thread, reply_to)?;
        self.start_sticker_reply(&g, sticker, Some(&target)).await
    }

    /// Stop a message whose files are still uploading; it goes from the
    /// chat. Too late once they're up and the message is going out.
    pub fn cancel_send(&self, group: &GroupId, sent_at: u64) -> CResult<()> {
        let ob = self.inner.outbox.lock().unwrap();
        let p = ob.get(group, sent_at).ok_or_else(not_sending)?;
        match &p.progress {
            Some(pr) if pr.cancel() => Ok(()),
            Some(_) => Err(ClientError::Invalid(word!("It's already on its way, too late to cancel.").into())),
            None => Err(not_sending()),
        }
    }

    /// Try a message that couldn't send again, under the same timestamp,
    /// so anyone who got it the first time doesn't get it twice. A post
    /// that went without its thread makes the thread alone.
    pub fn retry_send(&self, group: &GroupId, sent_at: u64) -> CResult<()> {
        let posted = self.inner.outbox.lock().unwrap().get(group, sent_at).ok_or_else(not_sending)?.view.posted;
        // Posted already, nothing is sent (slowmode would count the post
        // itself); making the thread checks what it needs.
        if !posted {
            let video = self.inner.outbox.lock().unwrap().get(group, sent_at).is_some_and(|p| p.video.is_some());
            if video { self.may_post_video(group)? } else { self.may_post(group)? }
            let quote = self.inner.outbox.lock().unwrap().get(group, sent_at).and_then(|p| p.msg.quote.clone());
            if let Some(q) = quote {
                self.reply_open(&MessageRef { group: *group, author: q.author, sent_at: q.sent_at })?;
            }
        }
        // Pressing Retry is acting in the chat too (before the outbox's
        // lock: the engine's comes first).
        let seen = self.acting(group);
        let view = {
            let mut ob = self.inner.outbox.lock().unwrap();
            let p = ob.get(group, sent_at).ok_or_else(not_sending)?;
            if p.progress.is_some() {
                return Err(ClientError::Invalid(word!("It's still sending.", in "a message of yours, asked to be sent again").into()));
            }
            if p.view.file_gone {
                // Gone, or damaged: what it said.
                return Err(ClientError::Invalid(p.view.error.clone().map_or_else(|| FILE_GONE.into(), Into::into)));
            }
            // A text goes to the end of its chat's line.
            let text = !posted && p.msg.attachments.is_empty() && p.video.is_none();
            let turn = text.then(|| ob.take_turn(*group, sent_at));
            let p = ob.get_mut(group, sent_at).ok_or_else(not_sending)?;
            p.turn = turn;
            p.seen = p.seen.max(seen);
            if let Some(v) = p.video.as_mut() {
                v.again = true;
            }
            // Theirs from here, scheduled or not.
            if let Some(w) = p.scheduled.as_mut() {
                w.alone = false;
            }
            p.progress = Some(if posted {
                // Nothing to upload or cancel: past the point of no return.
                let pr = SendProgress::none();
                let _ = pr.commit();
                pr
            } else {
                self.progress_for(*group, sent_at)
            });
            p.view = if posted {
                SendingView { stage: SendStage::Sending, total: p.view.total, done: p.view.total, posted, ..Default::default() }
            } else {
                SendingView { stage: SendStage::Preparing, total: p.view.total, can_cancel: true, video: p.video.is_some(), ..Default::default() }
            };
            p.last_emit = Instant::now();
            p.view.clone()
        };
        // Going again: a restart now finds it was still on its way.
        self.save_send(group, sent_at);
        self.emit(vec![Change::Upload { group: *group, sent_at, sending: view }, Change::Messages { group: *group }]);
        drop(self.spawn_attempt(*group, sent_at));
        Ok(())
    }

    /// Drop a message that couldn't send (or cancel one still uploading).
    /// A post that went without its thread is deleted for everyone.
    pub fn discard_send(&self, group: &GroupId, sent_at: u64) -> CResult<()> {
        if self.inner.outbox.lock().unwrap().get(group, sent_at).is_none() {
            // One that went after its group ended (engine/ended.rs).
            let ch = self.inner.engine.lock().unwrap().drop_unheard(group, sent_at).ok_or_else(not_sending)?;
            self.emit(ch);
            return Ok(());
        }
        let gone = {
            let mut ob = self.inner.outbox.lock().unwrap();
            let under_way = ob.get(group, sent_at).ok_or_else(not_sending)?.progress.clone();
            if let Some(pr) = under_way {
                drop(ob);
                // Its attempt takes it out when it stops.
                return if pr.cancel() { Ok(()) } else { Err(ClientError::Invalid(word!("It's already on its way: delete it once it's sent.").into())) };
            }
            ob.remove(group, sent_at)
        };
        if let Some(p) = gone {
            if p.view.posted {
                self.emit(vec![Change::Messages { group: *group }]);
                drop(self.spawn_unpost(p));
                return Ok(());
            }
            remove_files(&p.temp);
        }
        self.save_send(group, sent_at);
        self.emit(vec![Change::Messages { group: *group }]);
        Ok(())
    }

    /// Delete a post that went without its thread, for everyone. It's
    /// gone from the list at once; the store keeps it until the delete has
    /// gone, so a restart meanwhile brings it back to delete again, and a
    /// delete that fails puts it back.
    fn spawn_unpost(&self, mut p: Pending) -> tokio::task::JoinHandle<()> {
        let c = self.clone();
        self.inner.rt.spawn(async move {
            let (g, at) = (p.group, p.sent_at);
            match c.delete_message(&g, at).await {
                Ok(()) => remove_files(&p.temp),
                Err(e) => {
                    tracing::warn!("deleting a post without its thread failed: {e}");
                    p.view.error = Some(no_thread_nor_deleted(&e.user_text(crate::now_ms())));
                    let sending = p.view.clone();
                    c.inner.outbox.lock().unwrap().items.push(p);
                    c.emit(vec![Change::Upload { group: g, sent_at: at, sending }]);
                }
            }
            c.save_send(&g, at);
            c.emit(vec![Change::Messages { group: g }]);
        })
    }

    /// Our messages on their way out here, as (timestamp, state).
    pub fn sending(&self, group: &GroupId) -> Vec<(u64, SendingView)> {
        self.inner.outbox.lock().unwrap().items.iter().filter(|p| &p.group == group).map(|p| (p.sent_at, p.view.clone())).collect()
    }

    /// How many of our messages are still on their way, in any chat (not
    /// counting failed ones). A restart now would turn them into "Couldn't
    /// send", so the Mac's automatic update waits for none.
    pub fn sends_going(&self) -> usize {
        self.inner.outbox.lock().unwrap().items.iter().filter(|p| !p.view.failed()).count()
    }

    // ------------------------------------------------------------ internals

    /// Refuse an edit, reaction or reply to one of our messages that
    /// hasn't gone: nobody else has it to act on.
    pub(super) fn not_yet_sent(&self, r: &MessageRef) -> CResult<()> {
        // A post that went without its thread: everyone has it.
        if r.author == self.me() && self.inner.outbox.lock().unwrap().get(&r.group, r.sent_at).is_some_and(|p| !p.view.posted) {
            return Err(ClientError::Invalid(word!("That message hasn't been sent yet.").into()));
        }
        Ok(())
    }

    /// The quote a reply to `r` in `to` carries: its author, time and text
    /// as we have them. Refused if it's ours and hasn't gone yet, if the
    /// reply would land in an archived thread, or if `r` is from another
    /// chat and `to` isn't the one with its author (a private reply).
    pub(super) fn quote_of(&self, to: &GroupId, r: &MessageRef) -> CResult<Quote> {
        let group = (r.group != *to).then_some(r.group);
        if group.is_none() {
            self.not_yet_sent(r)?;
            self.reply_open(r)?;
        } else if !self.inner.engine.lock().unwrap().may_quote_privately(to, r) {
            return Err(ClientError::Invalid(word!("That message can't be answered here.").into()));
        }
        let (text, ranges) = self.quoted(r).unwrap_or_default();
        Ok(Quote { author: r.author.clone(), sent_at: r.sent_at, text, ranges, group })
    }

    /// Slowmode, counting ours still going here as posted, so a quick
    /// second message is refused at once rather than slipping in before
    /// the first is recorded.
    pub(super) fn slowmode_queued(&self, group: &GroupId) -> CResult<()> {
        // The outbox's lock, then the engine's: never both at once.
        let Some(at) = self.inner.outbox.lock().unwrap().newest_going(group) else { return Ok(()) };
        match self.inner.engine.lock().unwrap().slowmode_after(group, at) {
            0 => Ok(()),
            wait => Err(ClientError::Slowmode { wait }),
        }
    }

    /// A message with one file, after the checks a send makes first. Its
    /// caption is made as a text is ([`Client::prepare_text`]).
    pub(super) fn file_message(&self, group: &GroupId, path: &str, caption: &str, kind: OutgoingMessage) -> CResult<OutgoingMessage> {
        self.may_post(group)?;
        let (body, ranges) = self.prepare_text(group, caption, true)?;
        Ok(self.with_timer(group, OutgoingMessage { body, ranges, attachments: vec![path.into()], ..kind }))
    }

    /// A photo or video the recipients' phones show once. Signal's apps
    /// take no caption with it, and our own copy keeps nothing to reopen.
    pub(super) fn view_once_message(&self, group: &GroupId, path: &str) -> CResult<OutgoingMessage> {
        // The path's own extension: what the backend sends it as.
        if crate::outbox::view_once_ext(path, "", "").is_none() {
            return Err(ClientError::Invalid(refusals::ONCE_KINDS.into()));
        }
        self.may_post(group)?;
        Ok(self.with_timer(group, OutgoingMessage { attachments: vec![path.into()], view_once: true, ..Default::default() }))
    }

    pub(super) fn saved_gif_path(&self, id: &str) -> CResult<String> {
        self.with_gifs(|l| l.iter().find(|g| g.id == id).map(|g| g.path.clone())).ok_or_else(|| ClientError::Invalid(refusals::NO_GIF.into()))
    }

    /// A searched GIF fetched into a file of its own (removed once it's
    /// sent or dropped), and its message.
    pub(super) async fn found_gif_message(&self, group: &GroupId, gif: &crate::gifsearch::FoundGif) -> CResult<(OutgoingMessage, PathBuf)> {
        self.may_post(group)?;
        let bytes = self.gif_bytes(&gif.url).await?;
        let dir = self.inner.opts.data_dir.clone().unwrap_or_else(std::env::temp_dir).join("outgoing");
        std::fs::create_dir_all(&dir).map_err(|e| ClientError::Io(e.to_string()))?;
        let name: String = gif.id.chars().filter(|c| c.is_ascii_alphanumeric()).take(40).collect();
        // (Not by the time: with no data folder, clients share this one.)
        // Not translated: a file's name.
        let path = dir.join(format!("giphy-{}-{}.gif", if name.is_empty() { "gif" } else { &name }, uuid::Uuid::new_v4().simple()));
        self.vault().write(&path, &bytes).map_err(|e| ClientError::Io(e.to_string()))?;
        match self.file_message(group, &path.to_string_lossy(), "", OutgoingMessage { gif: true, ..Default::default() }) {
            Ok(msg) => Ok((msg, path)),
            Err(e) => {
                let _ = std::fs::remove_file(&path);
                Err(e)
            }
        }
    }

    /// Send and wait for the end (the row shows meanwhile all the same).
    pub(super) async fn send_queued(&self, group: &GroupId, msg: OutgoingMessage, temp: Vec<PathBuf>) -> CResult<u64> {
        let (_, task) = self.queue_send(group, msg, temp);
        task.await.map_err(|e| ClientError::Io(e.to_string()))?
    }

    /// Show the message as sending, keep it in the store, and start it
    /// going.
    pub(super) fn queue_send(&self, group: &GroupId, msg: OutgoingMessage, temp: Vec<PathBuf>) -> (u64, tokio::task::JoinHandle<CResult<u64>>) {
        self.queue_with(group, msg, temp, None, false)
    }

    /// [`Client::queue_send`] for a message with a text to follow: that
    /// waits for this one's files, which a text otherwise doesn't.
    pub(super) fn queue_send_before(&self, group: &GroupId, msg: OutgoingMessage, temp: Vec<PathBuf>) -> u64 {
        self.queue_with(group, msg, temp, None, true).0
    }

    /// [`Client::queue_send`], for a new forum post too, or `in_line` with
    /// the texts whatever it carries.
    fn queue_with(&self, group: &GroupId, msg: OutgoingMessage, temp: Vec<PathBuf>, post: Option<NewPost>, in_line: bool) -> (u64, tokio::task::JoinHandle<CResult<u64>>) {
        // Before the upload: what comes in during it stays unread.
        let seen = self.acting(group);
        let p = Pending { post, ..self.pending(group, msg, temp, in_line, seen, None) };
        let sent_at = p.sent_at;
        self.inner.outbox.lock().unwrap().items.push(p);
        self.save_send(group, sent_at);
        self.writing_in(group);
        self.emit(vec![Change::Messages { group: *group }]);
        (sent_at, self.spawn_attempt(*group, sent_at))
    }

    /// A message of ours is about to go to `group`: whoever that's with is
    /// accepted from here on, whatever becomes of it.
    pub(super) fn writing_in(&self, group: &GroupId) {
        let ch = self.inner.engine.lock().unwrap().accept_by_writing(group);
        if !ch.is_empty() {
            self.emit(ch);
        }
    }

    /// Scheduled message `was.id`, on its way out now as `msgs`: its row
    /// becomes theirs in one write (`Store::hand_over`) before anything is
    /// sent. An error leaves it scheduled, with nothing under way.
    pub(super) fn send_scheduled(&self, group: &GroupId, msgs: Vec<OutgoingMessage>, seen: u64, was: Was) -> Result<Vec<u64>, crate::store::StoreError> {
        let going: Vec<Pending> = msgs
            .into_iter()
            .map(|m| {
                let ours = m.attachments.iter().map(PathBuf::from).collect();
                // Already in the outbox's folder, and cleaned.
                Pending { copying: false, ..self.pending(group, m, ours, false, seen, Some(was)) }
            })
            .collect();
        let store = self.inner.store.lock().unwrap().clone();
        if let Some(store) = store {
            let saving = self.inner.outbox.lock().unwrap().saving.clone();
            let _one = saving.lock().unwrap_or_else(|e| e.into_inner());
            store.hand_over(was.id, &going.iter().map(Pending::saved).collect::<Vec<_>>())?;
        }
        let at: Vec<u64> = going.iter().map(|p| p.sent_at).collect();
        self.inner.outbox.lock().unwrap().items.extend(going);
        self.writing_in(group);
        self.emit(vec![Change::Messages { group: *group }]);
        for a in &at {
            drop(self.spawn_attempt(*group, *a));
        }
        Ok(at)
    }

    /// A message about to be on its way out: its timestamp, its place in
    /// line. Not in the outbox yet, nor kept.
    fn pending(&self, group: &GroupId, mut msg: OutgoingMessage, temp: Vec<PathBuf>, in_line: bool, seen: u64, scheduled: Option<Was>) -> Pending {
        // Our newest message here: a new one goes after it.
        let floor = {
            let mut e = self.inner.engine.lock().unwrap();
            e.prepare_view(group, 20, None);
            e.newest_of_ours(group)
        };
        let total = files_size(&msg.attachments);
        let now = crate::now_ms();
        let place = self.place_of(group);
        // The app's copies of picked files are this message's now.
        let mut temp = temp;
        for p in self.handed_over(&msg.attachments) {
            if !temp.contains(&p) {
                temp.push(p);
            }
        }
        let (sent_at, turn) = {
            let mut ob = self.inner.outbox.lock().unwrap();
            let sent_at = ob.fresh_ts(now, floor);
            // A text goes after the one before it here (`Turn`): its place
            // is taken with its timestamp, so two quick ones keep their order.
            (sent_at, (in_line || msg.attachments.is_empty()).then(|| ob.take_turn(*group, sent_at)))
        };
        msg.sent_at = Some(sent_at);
        // Kept for a restart: its files too, as a picked file's path may
        // not outlive the app. Copied by its attempt, not here: where the
        // copy can't clone (Android), a big video would hold up Send.
        let copying = !msg.attachments.is_empty() && self.outbox_dir().is_some();
        Pending {
            group: *group,
            sent_at,
            msg,
            queued_at: now,
            seen,
            temp,
            view: SendingView { stage: SendStage::Preparing, total, can_cancel: true, ..Default::default() },
            progress: Some(self.progress_for(*group, sent_at)),
            turn,
            last_emit: Instant::now(),
            place,
            copying,
            moving: None,
            post: None,
            scheduled,
            video: None,
        }
    }

    /// Where a send's backend reports. It holds the client weakly, so an
    /// upload under way doesn't keep a stopped client alive.
    pub(super) fn progress_for(&self, group: GroupId, sent_at: u64) -> SendProgress {
        let weak = Arc::downgrade(&self.inner);
        SendProgress::new(move |r| {
            if let Some(inner) = weak.upgrade() {
                Client { inner }.on_report(&group, sent_at, r);
            }
        })
    }

    pub(super) fn spawn_attempt(&self, group: GroupId, sent_at: u64) -> tokio::task::JoinHandle<CResult<u64>> {
        let c = self.clone();
        self.inner.rt.spawn(async move { c.attempt(&group, sent_at).await })
    }

    async fn attempt(&self, group: &GroupId, sent_at: u64) -> CResult<u64> {
        let found = {
            let mut ob = self.inner.outbox.lock().unwrap();
            ob.get_mut(group, sent_at).and_then(|p| Some((p.progress.clone()?, p.seen, p.turn.take(), p.copying, p.post.clone(), p.scheduled.is_some_and(|w| w.alone), p.video.clone())))
        };
        let Some((progress, seen, turn, copying, post, alone, video)) = found else { return Err(not_sending()) };
        if let Some(post) = post.as_ref().filter(|p| p.posted) {
            // Its message went before: only its thread is left to make.
            return self.finish_post(group, sent_at, sent_at, post).await;
        }
        // Its files into the data folder first, the row showing meanwhile.
        if copying {
            match self.copy_files(group, sent_at, &progress).await {
                Ok(()) => {}
                Err(Halt::Cancelled) => return self.dropped(group, sent_at),
                Err(Halt::Gone) => return self.failed(group, sent_at, BackendError::Other(FILE_GONE.text().into()), true),
                // Left for the next start, which finds it in the store.
                // Not translated: said as the app closes.
                Err(Halt::Stopped) => return Err(ClientError::Invalid("the client has stopped".into())),
            }
        }
        let Some(mut msg) = self.inner.outbox.lock().unwrap().get(group, sent_at).map(|p| p.msg.clone()) else { return Err(not_sending()) };
        // A card's video: its file from the post's site first.
        if let Some(v) = video.as_ref().filter(|_| msg.attachments.is_empty()) {
            match self.fetch_video(group, sent_at, v, &progress).await {
                Ok(()) => {}
                Err(BackendError::Cancelled) => return self.dropped(group, sent_at),
                Err(e) => return self.failed(group, sent_at, e, false),
            }
            match self.inner.outbox.lock().unwrap().get(group, sent_at) {
                Some(p) => msg = p.msg.clone(),
                None => return Err(not_sending()),
            }
        }
        // Without where and with what they were taken, however old the
        // message is (see client/clean_files.rs).
        let ready = match self.ready_files(&msg.attachments, msg.photos, &progress).await {
            Ok(r) => r,
            Err(Trouble::Stopped) => return self.dropped(group, sent_at),
            Err(Trouble::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => return self.failed(group, sent_at, BackendError::Other(FILE_GONE.text().into()), true),
            // Only deleting is left to do about one that never can.
            Err(e) => return self.failed(group, sent_at, BackendError::Other(e.to_string()), matches!(e, Trouble::Damaged | Trouble::Raw)),
        };
        msg.attachments = ready.paths.clone();
        // Files can't go while Signal's file servers are failing (see
        // DESIGN.md, Slow networks): it stays here, failed, to retry.
        let files = !msg.attachments.is_empty();
        let paused = files && self.inner.cdn.paused();
        // A text waits for the one before it in this chat.
        let (held, res) = match turn {
            Some(t) => match t.wait(&progress).await {
                Ok(done) if paused => (Some(done), Err(BackendError::Unreachable)),
                Ok(done) => (Some(done), self.to_backend(group, msg.clone(), progress).await),
                Err(e) => (None, Err(e)),
            },
            None if paused => (None, Err(BackendError::Unreachable)),
            None => (None, self.to_backend(group, msg.clone(), progress).await),
        };
        if files && !paused {
            self.inner.cdn.record_upload(&res);
        }
        if let Some(done) = held {
            // Done, either way: the next in line may go.
            drop(done);
            self.inner.outbox.lock().unwrap().end_turn(group, sent_at);
        }
        match res {
            Ok(mut sent) => {
                // Our copy: its pictures' sizes (presage leaves them out),
                // and the bytes, so it shows without downloading it back.
                if sent.attachments.len() == msg.attachments.len() {
                    for (a, path) in sent.attachments.iter_mut().zip(&msg.attachments) {
                        if a.width == 0 || a.height == 0 {
                            if let Some((w, h)) = image_size(path) {
                                (a.width, a.height) = (w, h);
                            }
                        }
                        if let Ok(bytes) = self.vault().read(path) {
                            self.keep_blob(&format!("a:{}", a.id), &bytes);
                        }
                    }
                }
                let (at, cards) = (sent.sent_at, sent.previews.clone());
                let mut ch = self.inner.engine.lock().unwrap().record_sent_with(*group, &msg, sent);
                if let Some(post) = &post {
                    // Gone: only its thread is left. Marked so, in the store
                    // too, so neither Retry nor a restart sends it again.
                    if let Some(p) = self.inner.outbox.lock().unwrap().get_mut(group, sent_at) {
                        if let Some(np) = p.post.as_mut() {
                            np.posted = true;
                        }
                        p.view.posted = true;
                    }
                    self.save_send(group, sent_at);
                    self.follow_with_video(group, at, &msg, &cards);
                    ch.push(Change::Messages { group: *group });
                    self.emit(ch);
                    self.acted(group, seen);
                    let post = NewPost { posted: true, ..post.clone() };
                    return self.finish_post(group, sent_at, at, &post).await;
                }
                let was = self.inner.outbox.lock().unwrap().remove(group, sent_at);
                let its_video = was.and_then(|p| {
                    remove_files(&p.temp);
                    p.video
                });
                self.save_send(group, sent_at);
                if !msg.attachments.is_empty() {
                    self.look_for_seals();
                }
                self.follow_with_video(group, at, &msg, &cards);
                // A backend that stamps it itself (signal-cli) moved it.
                ch.push(Change::Messages { group: *group });
                self.emit(ch);
                // Sent: read up to where it was pressed (not on failure or
                // cancel, when nothing was said; nor by a scheduled one
                // that went by itself, with nobody here; nor by a card's
                // video).
                if !alone && video.is_none() {
                    self.acted(group, seen);
                }
                // Its card went while it was going: so does it.
                if its_video.is_some_and(|v| self.video_orphaned(group, at, &v)) {
                    let _ = self.delete_one(&MessageRef { group: *group, author: self.me(), sent_at: at }).await;
                }
                self.run_deferred().await;
                Ok(at)
            }
            Err(BackendError::Cancelled) => self.dropped(group, sent_at),
            // Nothing shows it any more: no one could retry it, nor let it go.
            Err(_) if self.unsent_orphan(group, sent_at) => self.dropped(group, sent_at),
            Err(e) => self.failed(group, sent_at, e, false),
        }
    }

    /// To the backend, unless its group ended while it waited here:
    /// Signal would take it, and nobody would get it.
    async fn to_backend(&self, group: &GroupId, msg: OutgoingMessage, progress: SendProgress) -> BResult<crate::backend::Sent> {
        if self.inner.engine.lock().unwrap().has_ended(group) {
            // Not translated: `failed` says it in core's words.
            return Err(BackendError::Forbidden("the group has ended".into()));
        }
        self.inner.backend.send_tracked(group, msg, progress).await
    }

    /// A post whose message has gone (`at`): make its thread, and it's
    /// done; if that fails, it stays, failed, saying so, for Retry to make
    /// the thread alone or Delete to delete the message.
    async fn finish_post(&self, group: &GroupId, sent_at: u64, at: u64, post: &NewPost) -> CResult<u64> {
        if let Err(e) = self.post_thread(group, at, post).await {
            tracing::warn!("a post went, but its thread couldn't be made: {e}");
            let why = no_thread(&e.user_text(crate::now_ms()));
            let view = self.inner.outbox.lock().unwrap().get_mut(group, sent_at).map(|p| {
                p.progress = None;
                p.view = SendingView { stage: SendStage::Failed, total: p.view.total, done: p.view.total, error: Some(why.clone()), posted: true, ..Default::default() };
                p.view.clone()
            });
            self.save_send(group, sent_at);
            if let Some(sending) = view {
                self.emit(vec![Change::Upload { group: *group, sent_at, sending }, Change::Messages { group: *group }]);
            }
            return Err(ClientError::Invalid(why.into()));
        }
        if let Some(p) = self.inner.outbox.lock().unwrap().remove(group, sent_at) {
            remove_files(&p.temp);
        }
        self.save_send(group, sent_at);
        self.emit(vec![Change::Messages { group: *group }]);
        self.run_deferred().await;
        Ok(at)
    }

    /// Cancelled: it goes, with the files that were ours.
    fn dropped(&self, group: &GroupId, sent_at: u64) -> CResult<u64> {
        if let Some(p) = self.inner.outbox.lock().unwrap().remove(group, sent_at) {
            remove_files(&p.temp);
        }
        self.save_send(group, sent_at);
        self.emit(vec![Change::Messages { group: *group }]);
        Err(BackendError::Cancelled.into())
    }

    /// It didn't go: it stays, marked, to retry or delete (or, its file
    /// gone, only to delete).
    /// Its reason is core's words when Signal refused it
    /// ([`Client::send_refusal`]), as its row, a notification's "Couldn't
    /// send your reply" and Retry's refusal then say.
    fn failed(&self, group: &GroupId, sent_at: u64, e: BackendError, file_gone: bool) -> CResult<u64> {
        tracing::warn!("sending a message failed: {e}");
        // Before the outbox's lock: this takes the engine's. Anything but
        // a refusal (a spam check too) stays as the backend gave it.
        let err = self.send_refusal(group, e);
        let why = err.user_text(crate::now_ms());
        let mut alone = false;
        let view = {
            let mut ob = self.inner.outbox.lock().unwrap();
            let verify = matches!(&err, ClientError::Backend(e) if super::challenge::held_up(&mut ob, e));
            ob.get_mut(group, sent_at).map(|p| {
                // Told now, so not again after a restart.
                alone = p.scheduled.as_mut().is_some_and(|w| std::mem::take(&mut w.alone));
                p.progress = None;
                p.view = SendingView { stage: SendStage::Failed, total: p.view.total, error: Some(why), verify, file_gone, video: p.video.is_some(), ..Default::default() };
                p.view.clone()
            })
        };
        self.save_send(group, sent_at);
        if let Some(sending) = view {
            self.emit(vec![Change::Upload { group: *group, sent_at, sending }, Change::Messages { group: *group }]);
        }
        if alone {
            self.tell_not_sent(group, crate::scheduled::FAILED.text());
        }
        Err(err)
    }

    /// Copy a queued message's files into the data folder
    /// ([`crate::outbox::take_files`]) on a thread of their own: its row
    /// shows meanwhile, preparing, and ✕ stops it at once.
    async fn copy_files(&self, group: &GroupId, sent_at: u64, progress: &SendProgress) -> Result<(), Halt> {
        // No store: the client has stopped.
        let dir = self.outbox_dir().ok_or(Halt::Stopped)?;
        let (paths, ours) = {
            let mut ob = self.inner.outbox.lock().unwrap();
            let p = ob.get_mut(group, sent_at).ok_or(Halt::Cancelled)?;
            p.moving = Some(dir.clone());
            (p.msg.attachments.clone(), p.temp.clone())
        };
        let halt = {
            let (progress, c) = (progress.clone(), self.clone());
            move || {
                if progress.is_cancelled() {
                    Some(Halt::Cancelled)
                } else {
                    c.stopped().then_some(Halt::Stopped)
                }
            }
        };
        let vault = self.vault().clone();
        let mut job = tokio::task::spawn_blocking(move || crate::outbox::take_files(&dir, sent_at, &paths, &ours, &halt, &vault));
        let done = tokio::select! {
            biased;
            _ = progress.cancelled() => None,
            r = &mut job => Some(r),
        };
        let (sent, owned) = match done {
            None => {
                // The copy stops at its next step and removes what it made;
                // had it just finished, that's for here.
                tokio::spawn(async move {
                    if let Ok(Ok((_, owned))) = job.await {
                        remove_files(&owned);
                    }
                });
                return Err(Halt::Cancelled);
            }
            Some(Ok(r)) => r?,
            Some(Err(e)) => {
                // As for a file that can't be copied: sent from where it is.
                tracing::warn!("copying files to send failed: {e}");
                self.inner.outbox.lock().unwrap().get(group, sent_at).map(|p| (p.msg.attachments.clone(), p.temp.clone())).ok_or(Halt::Cancelled)?
            }
        };
        if self.stopped() {
            return Err(Halt::Stopped);
        }
        {
            let mut ob = self.inner.outbox.lock().unwrap();
            let p = ob.get_mut(group, sent_at).ok_or(Halt::Cancelled)?;
            (p.msg.attachments, p.temp, p.copying, p.moving) = (sent, owned, false, None);
        }
        self.save_send(group, sent_at);
        Ok(())
    }

    /// A sent post's thread, under the id it had while on its way, naming
    /// its message. Already made (it went before a restart, then Retry):
    /// nothing to do. Tags its forum no longer has are left off.
    async fn post_thread(&self, group: &GroupId, sent_at: u64, post: &NewPost) -> CResult<()> {
        let tags = {
            let e = self.inner.engine.lock().unwrap();
            let (s, ch) = e.locate(group).ok_or(ClientError::NoServer)?;
            if s.manifest.threads.contains_key(&post.id) {
                return Ok(());
            }
            // Not translated: a caller's mistake.
            let ch = ch.ok_or_else(|| ClientError::Invalid("threads are for server channels".into()))?;
            post.tags.iter().filter(|t| ch.tags.contains(t)).cloned().collect()
        };
        let root = MessageRef { group: *group, author: self.me(), sent_at };
        self.create_thread_as(&root, post.id.clone(), &post.title, tags).await.map(|_| ())
    }

    fn on_report(&self, group: &GroupId, sent_at: u64, r: Report) {
        let view = {
            let mut ob = self.inner.outbox.lock().unwrap();
            let Some(p) = ob.get_mut(group, sent_at) else { return };
            let before = p.view.stage;
            match r {
                Report::Uploading { done, total, measured } => {
                    p.view.stage = SendStage::Uploading;
                    (p.view.done, p.view.total, p.view.measured) = (done, total, measured);
                }
                Report::Sending => {
                    p.view.stage = SendStage::Sending;
                    p.view.done = p.view.total;
                }
            }
            p.view.can_cancel = p.progress.as_ref().is_some_and(|x| x.can_cancel());
            let now = Instant::now();
            let last = p.view.done >= p.view.total;
            if p.view.stage == before && !last && now.duration_since(p.last_emit) < PROGRESS_EVERY {
                return;
            }
            p.last_emit = now;
            p.view.clone()
        };
        self.emit(vec![Change::Upload { group: *group, sent_at, sending: view }]);
    }

    /// Put our messages on their way out into a page of `group`'s, where
    /// their time puts them; replies in a thread go in the thread.
    pub(super) fn add_sending(&self, e: &crate::engine::Engine, group: &GroupId, limit: usize, before: Option<u64>, out: &mut Vec<MessageView>) {
        let ob = self.inner.outbox.lock().unwrap();
        if !ob.items.iter().any(|p| &p.group == group) {
            return;
        }
        // A full page stops at its oldest; older ones belong to the page before.
        let oldest = if out.len() >= limit { out.first().map(|m| m.sent_at).unwrap_or(0) } else { 0 };
        for p in ob.items.iter().filter(|p| &p.group == group && p.sent_at >= oldest && before.is_none_or(|b| p.sent_at < b)) {
            // Recorded as sent a moment ago: that copy wins.
            if out.iter().any(|m| m.is_me && m.sent_at == p.sent_at) {
                continue;
            }
            if p.video.is_some() {
                self.show_video_sending(e, p, out);
                continue;
            }
            let stored = unsent_message(e, p);
            if e.thread_of_unsent(group, &stored).is_some() {
                continue;
            }
            let mut v = e.unsent_view(group, &stored);
            v.sending = Some(p.view.clone());
            let at = out.partition_point(|m| m.sent_at <= p.sent_at);
            out.insert(at, v);
        }
    }

    /// Put our replies on their way out into thread `id`'s messages (its
    /// root, then the rest by time).
    pub(super) fn add_sending_in_thread(&self, e: &crate::engine::Engine, server: &ServerId, id: &str, out: &mut Vec<MessageView>) {
        let Some((g, _)) = e.thread_place(server, id) else { return };
        let ob = self.inner.outbox.lock().unwrap();
        for p in ob.items.iter().filter(|p| p.group == g) {
            if out.iter().any(|m| m.is_me && m.sent_at == p.sent_at) {
                continue;
            }
            if p.video.is_some() {
                self.show_video_sending(e, p, out);
                continue;
            }
            let stored = unsent_message(e, p);
            if e.thread_of_unsent(&g, &stored).as_deref() != Some(id) {
                continue;
            }
            let mut v = e.unsent_view(&g, &stored);
            v.sending = Some(p.view.clone());
            // After the root, which comes first whatever its time.
            let at = 1 + out.iter().skip(1).take_while(|m| m.sent_at <= p.sent_at).count();
            out.insert(at.min(out.len()), v);
        }
    }

    /// New posts of ours on their way to `group` (or failed), as the
    /// threads they'll be, among the rest (see [`Client::start_post`]).
    pub(super) fn add_sending_posts(&self, group: &GroupId, out: &mut Vec<ThreadView>) {
        let posts: Vec<(NewPost, u64, String, Option<Attachment>, SendingView)> = {
            let ob = self.inner.outbox.lock().unwrap();
            ob.items
                .iter()
                .filter(|p| &p.group == group)
                .filter_map(|p| {
                    let post = p.post.clone()?;
                    // Its thread made a moment ago: that one wins.
                    if out.iter().any(|t| t.id == post.id) {
                        return None;
                    }
                    let cover = p.attachments().into_iter().find(|a| a.content_type.starts_with("image/") || a.content_type.starts_with("video/"));
                    Some((post, p.sent_at, p.msg.body.clone(), cover, p.view.clone()))
                })
                .collect()
        };
        if posts.is_empty() {
            return;
        }
        let e = self.inner.engine.lock().unwrap();
        let me = e.me().clone();
        let mine = e.display_name(&me, e.locate(group).map(|(s, _)| &s.manifest));
        for (post, sent_at, body, cover, view) in posts {
            // As a sent post's: its message without the title heading it.
            let preview = match body.split_once('\n') {
                Some((first, rest)) if first.trim() == post.title.trim() => rest.chars().take(200).collect(),
                None if body.trim() == post.title.trim() => String::new(),
                _ => body.chars().take(200).collect(),
            };
            out.push(ThreadView {
                id: post.id,
                name: post.title,
                group: group.to_base64(),
                root_author: me.0.clone(),
                root_sent_at: sent_at,
                created_by_name: mine.clone(),
                count: 0,
                last_at: sent_at,
                archived: false,
                can_manage: false,
                tags: post.tags,
                cover,
                preview,
                sending: Some(view),
            });
        }
        out.sort_by_key(|t| (t.archived, std::cmp::Reverse(t.last_at)));
    }

    /// A new post still on its way (or failed), opened: its message alone.
    pub(super) fn add_sending_post(&self, e: &crate::engine::Engine, server: &ServerId, id: &str, out: &mut Vec<MessageView>) {
        let ob = self.inner.outbox.lock().unwrap();
        let Some(p) = ob.post(id) else { return };
        if e.locate(&p.group).is_none_or(|(s, _)| &s.manifest.server_id != server) {
            return;
        }
        // Posted without its thread: the message as everyone has it.
        let sent = p.view.posted.then(|| e.lookup(&MessageRef { group: p.group, author: e.me().clone(), sent_at: p.sent_at })).flatten();
        let mut v = e.unsent_view(&p.group, &sent.unwrap_or_else(|| unsent_message(e, p)));
        v.sending = Some(p.view.clone());
        out.push(v);
    }

    /// The thread's chat and the message a reply in it answers: `reply_to`
    /// if it's in the thread, else the root.
    pub(super) fn thread_target(&self, server: &ServerId, id: &str, reply_to: Option<&MessageRef>) -> CResult<(GroupId, MessageRef)> {
        let e = self.inner.engine.lock().unwrap();
        let (g, root) = e.thread_place(server, id).ok_or_else(|| {
            if self.inner.outbox.lock().unwrap().post(id).is_some() {
                ClientError::Invalid(word!("The post hasn't been sent yet: replies open once it has.").into())
            } else {
                ClientError::Invalid(refusals::NO_THREAD.into())
            }
        })?;
        let target = match reply_to {
            Some(r) if e.in_thread(server, id, r) => r.clone(),
            _ => root,
        };
        Ok((g, target))
    }

    /// Slowmode's wait in the channel list counts ours still going, as the
    /// refusal does (`slowmode_queued`): the countdown starts at send.
    pub(super) fn slowmode_with_queued(&self, tree: &mut ChannelTree) {
        // The outbox's lock, then the engine's: never both at once.
        let going = self.inner.outbox.lock().unwrap().newest_going_by_group();
        if going.is_empty() {
            return;
        }
        let e = self.inner.engine.lock().unwrap();
        for ch in tree.categories.iter_mut().flat_map(|c| c.channels.iter_mut()).filter(|c| c.slowmode > 0) {
            let Ok(g) = group_id(&ch.group) else { continue };
            if let Some(at) = going.get(&g) {
                ch.slowmode_wait = ch.slowmode_wait.max(e.slowmode_after(&g, *at));
            }
        }
    }

    // ------------------------------------------------- kept across restarts

    /// Where queued messages' files are copied: only with a store to keep
    /// the messages in.
    pub(super) fn outbox_dir(&self) -> Option<PathBuf> {
        self.inner.store.lock().unwrap().as_ref()?;
        Some(self.inner.opts.data_dir.as_ref()?.join("outbox"))
    }

    /// Bring the store's copy of a message on its way out up to date: as
    /// it is now, or gone once it's sent or deleted.
    pub(super) fn save_send(&self, group: &GroupId, sent_at: u64) {
        let Some(store) = self.inner.store.lock().unwrap().clone() else { return };
        let saving = self.inner.outbox.lock().unwrap().saving.clone();
        let _one = saving.lock().unwrap_or_else(|e| e.into_inner());
        let now = self.inner.outbox.lock().unwrap().saved(group, sent_at);
        let r = match now {
            Some(s) => store.put_send(&s),
            None => store.remove_send(group, sent_at),
        };
        if let Err(e) = r {
            tracing::warn!("{e}");
        }
    }

    /// At start: what was on its way out when the app last closed is back,
    /// as failed, with Retry and Delete. Never sent again by itself.
    pub(super) fn restore_sends(&self) {
        let Some(store) = self.inner.store.lock().unwrap().clone() else { return };
        let mut saved = store.sends();
        if let Some(dir) = self.outbox_dir() {
            for s in saved.iter_mut() {
                crate::outbox::follow_the_folder(&dir, s);
                crate::outbox::settle(&dir, s);
            }
        }
        if !saved.is_empty() {
            tracing::info!("{} unsent message(s) kept from before", saved.len());
            // Scheduled ones the app closed on as they went: nobody saw.
            let mut alone = vec![];
            for s in saved.iter_mut() {
                if s.scheduled.as_mut().is_some_and(|w| std::mem::take(&mut w.alone)) {
                    alone.push((s.group, s.sent_at));
                }
            }
            // A card's video whose card has gone: nothing shows it any more.
            let (orphans, saved): (Vec<_>, Vec<_>) = saved.into_iter().partition(|s| s.video.as_ref().is_some_and(|v| self.video_orphaned(&s.group, s.sent_at, v)));
            self.inner.outbox.lock().unwrap().restore(saved);
            for s in orphans {
                remove_files(&s.temp);
                self.save_send(&s.group, s.sent_at);
            }
            for (g, at) in alone {
                self.save_send(&g, at);
                self.tell_not_sent(&g, crate::scheduled::MAYBE.text());
            }
        }
    }

    /// Take in messages kept elsewhere (the demo's last world), as failed,
    /// in the chats their `place` names here; their files are moved into
    /// our data folder. Ones whose chat isn't here are dropped. Nobody here
    /// got them before, and the chats are newer than they are, so each
    /// goes at the end, under a new timestamp.
    pub(crate) fn adopt_sends(&self, mut saved: Vec<Saved>) -> usize {
        saved.sort_by_key(|s| s.sent_at);
        let mut taken = vec![];
        for mut s in saved {
            let Some(g) = self.find_place(&s.place) else {
                remove_files(&s.temp);
                continue;
            };
            s.group = g;
            // That world's spam check went with it: plain Retry here.
            s.challenge = None;
            // Nor was a post of it posted here: Retry sends it.
            if let Some(p) = s.post.as_mut().filter(|p| p.posted) {
                p.posted = false;
                s.error = None;
            }
            let now = crate::now_ms();
            let newest = self.messages(&g, 1, None).last().map(|m| m.sent_at).unwrap_or(0);
            s.sent_at = self.inner.outbox.lock().unwrap().fresh_ts(now, newest);
            s.msg.sent_at = Some(s.sent_at);
            s.queued_at = now;
            // Small, and the demo's own: copied here and now. One whose file
            // is gone stays as it is, to delete.
            if let Some(dir) = self.outbox_dir() {
                if let Ok(taken) = crate::outbox::take_files(&dir, s.sent_at, &s.msg.attachments, &s.temp, &|| None, self.vault()) {
                    (s.msg.attachments, s.temp) = taken;
                    s.copying = false;
                }
            }
            taken.push((g, s.sent_at));
            self.inner.outbox.lock().unwrap().restore(vec![s]);
        }
        for (g, at) in &taken {
            self.save_send(g, *at);
            self.emit(vec![Change::Messages { group: *g }]);
        }
        taken.len()
    }

    /// A chat by name, as [`Saved::place`] keeps it.
    pub(crate) fn place_of(&self, group: &GroupId) -> String {
        let e = self.inner.engine.lock().unwrap();
        if let Some((s, ch)) = e.locate(group) {
            return format!("{}/{}", s.manifest.name, ch.map(|c| c.name.as_str()).unwrap_or(""));
        }
        if let Some(peer) = crate::ids::dm_peer(group) {
            return format!("1:1/{}", e.display_name(&peer, None));
        }
        e.groups().get(group).map(|g| format!("group/{}", g.title)).unwrap_or_default()
    }

    /// Every chat here, by name (the demo keeps them: `demo::chats`).
    pub(crate) fn places(&self) -> Vec<(GroupId, String)> {
        let groups: Vec<GroupId> = {
            let e = self.inner.engine.lock().unwrap();
            e.groups().keys().copied().collect()
        };
        groups.into_iter().map(|g| (g, self.place_of(&g))).filter(|(_, p)| !p.is_empty()).collect()
    }

    /// The chat a [`Client::place_of`] name names, if there's one here.
    pub(crate) fn find_place(&self, place: &str) -> Option<GroupId> {
        if place.is_empty() {
            return None;
        }
        let groups: Vec<GroupId> = {
            let e = self.inner.engine.lock().unwrap();
            e.groups().keys().copied().collect()
        };
        groups.into_iter().find(|g| self.place_of(g) == place)
    }

    /// The bytes behind a sending message's local file id.
    pub(super) fn sending_file(&self, id: &str) -> Option<CResult<Vec<u8>>> {
        let places = {
            let ob = self.inner.outbox.lock().unwrap();
            // A contact's photo being passed on (crate::forward).
            if let Some(p) = ob.items.iter().flat_map(|p| &p.msg.pictures).find(|p| p.id == id) {
                return Some(Ok(p.bytes.clone()));
            }
            ob.local_places(id)?
        };
        let (first, moved) = places.split_first()?;
        let read = self.vault().read(first).or_else(|e| moved.iter().find_map(|p| self.vault().read(p).ok()).ok_or(e));
        Some(read.map_err(|e| ClientError::Io(e.to_string())))
    }
}

fn not_sending() -> ClientError {
    ClientError::Invalid(word!("That message isn't sending.").into())
}

/// A message on its way out as the engine stores ours.
pub(super) fn unsent_message(e: &crate::engine::Engine, p: &Pending) -> StoredMessage {
    StoredMessage {
        author: e.me().clone(),
        sent_at: p.sent_at,
        received_at: p.queued_at,
        body: p.msg.body.clone(),
        quote: p.msg.quote.clone(),
        sticker: p.msg.sticker.clone(),
        // As our sent copy: nothing to reopen.
        attachments: if p.msg.view_once { vec![] } else { p.attachments() },
        edited: false,
        deleted: false,
        expires_in: None,
        expire_start: None,
        view_once: p.msg.view_once,
        once: p.msg.view_once.then(|| crate::engine::view_once::Once { video: p.msg.attachments.first().is_some_and(|f| crate::outbox::content_type_of(f).starts_with("video/")), media: None }),
        ranges: p.msg.ranges.clone(),
        poll: None,
        previews: vec![],
        imported: None,
        call: None,
        special: p.msg.special(),
        viewed_by: vec![],
        server_guid: None,
        was_in_card: false,
    }
}
