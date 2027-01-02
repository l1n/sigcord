//! Stories (see `engine/stories.rs` and DESIGN.md, Stories): what the apps
//! call to list, view, answer, post and delete them, and the settings.

use super::*;
use crate::stories::*;

impl Client {
    /// The Stories tab now.
    pub fn stories(&self) -> StoriesView {
        self.inner.engine.lock().unwrap().stories_view(now_ms())
    }

    /// Where a story can go: My Story, then groups we're in.
    pub fn story_destinations(&self) -> Vec<Destination> {
        self.inner.engine.lock().unwrap().story_destinations()
    }

    /// We opened someone's story. The first time (here or on another of
    /// our devices), our other devices are told and, with our story view
    /// receipts on, its author; anything else is ignored, so the apps call
    /// this each time one shows.
    pub fn view_story(&self, r: &StoryRef) {
        let Some(receipts) = self.inner.engine.lock().unwrap().story_viewed_here(r) else { return };
        self.emit(vec![Change::Stories]);
        let (b, r) = (self.inner.backend.clone(), r.clone());
        self.inner.rt.spawn(async move {
            match b.story_viewed(&r.author, r.sent_at, receipts).await {
                Ok(()) | Err(BackendError::Unsupported(_)) => {}
                Err(e) => tracing::debug!("could not report a story as viewed: {e}"),
            }
        });
    }

    /// Where a reply to it goes: the group, for a group story; else its
    /// author's 1:1 chat. Refused unless the viewer offers replying.
    fn story_reply_chat(&self, r: &StoryRef) -> CResult<GroupId> {
        let e = self.inner.engine.lock().unwrap();
        let s = e.find_story(r).ok_or_else(|| ClientError::Invalid(word!("That story is gone.").into()))?;
        let v = e.stories_view(now_ms());
        let can = v.rows.iter().chain(v.hidden.iter()).flat_map(|row| row.stories.iter()).any(|x| x.author == r.author && x.sent_at == r.sent_at && x.can_reply);
        if !can {
            return Err(ClientError::Invalid(word!("This story takes no replies.").into()));
        }
        // Not translated: a caller's mistake.
        s.group.or_else(|| dm_group(&s.author)).ok_or_else(|| ClientError::Invalid("no chat for that story".into()))
    }

    /// Reply to someone's story: to their 1:1 chat, or for a group story
    /// to the group, naming the story (Signal's `StoryContext`).
    pub async fn reply_to_story(&self, r: &StoryRef, text: &str) -> CResult<u64> {
        let chat = self.story_reply_chat(r)?;
        let mut msg = self.text_message(&chat, text, None)?;
        msg.story = Some(StoryReplyTo { author: r.author.clone(), sent_at: r.sent_at, emoji: None });
        self.send_story_answer(chat, msg).await
    }

    /// React to someone's story with an emoji, where a reply would go.
    pub async fn react_to_story(&self, r: &StoryRef, emoji: &str) -> CResult<u64> {
        if !crate::emoji::is_signal_reaction_emoji(emoji) {
            return Err(ClientError::said(|| tr!("{emoji} is not an emoji")));
        }
        let chat = self.story_reply_chat(r)?;
        self.may_post(&chat)?;
        let msg = self.with_timer(&chat, OutgoingMessage { story: Some(StoryReplyTo { author: r.author.clone(), sent_at: r.sent_at, emoji: Some(emoji.into()) }), ..Default::default() });
        self.send_story_answer(chat, msg).await
    }

    async fn send_story_answer(&self, chat: GroupId, msg: OutgoingMessage) -> CResult<u64> {
        let seen = self.acting(&chat);
        self.writing_in(&chat);
        let sent = self.inner.backend.send_full(&chat, msg.clone()).await.map_err(|e| self.send_refusal(&chat, e))?;
        let at = sent.sent_at;
        let ch = self.inner.engine.lock().unwrap().record_sent_with(chat, &msg, sent);
        let mut ch = ch;
        // The story's reply count.
        ch.push(Change::Stories);
        self.emit(ch);
        self.acted(&chat, seen);
        Ok(at)
    }

    /// Post a story to each destination (`story_destinations` ids: My
    /// Story, or a group). Each goes as its own story. Returns their times.
    pub async fn post_story(&self, draft: Draft, to: &[String]) -> CResult<Vec<u64>> {
        if !self.inner.engine.lock().unwrap().stories_on() {
            return Err(ClientError::Invalid(word!("Stories are turned off.").into()));
        }
        if to.is_empty() {
            return Err(ClientError::Invalid(word!("Choose who sees it.").into()));
        }
        let body = match &draft {
            Draft::Text(t) => {
                if t.text.trim().is_empty() && t.preview.is_none() {
                    return Err(ClientError::Invalid(word!("Add text or a link.").into()));
                }
                OutgoingBody::Text(TextStory { text: t.text.trim_end().to_string(), ..t.clone() })
            }
            Draft::File { path, caption } => {
                let content_type = crate::outbox::content_type_of(path).to_string();
                if !content_type.starts_with("image/") && !content_type.starts_with("video/") {
                    return Err(ClientError::Invalid(word!("A story is a photo, a video or text.").into()));
                }
                if !crate::files::is_file(path) {
                    return Err(ClientError::Invalid(word!("That file isn't there.").into()));
                }
                // Signal Desktop sends videos without a caption.
                let caption = if content_type.starts_with("video/") { String::new() } else { caption.trim().to_string() };
                OutgoingBody::File { path: path.clone(), caption, content_type }
            }
        };
        let picked = match &body {
            OutgoingBody::File { path, .. } => vec![path.clone()],
            OutgoingBody::Text(_) => vec![],
        };
        let ready = self.ready_files(&picked, Some(self.photo_quality()), &crate::outbox::SendProgress::none()).await.map_err(BackendError::from)?;
        let going = match (&body, ready.paths.first()) {
            // A photo made smaller may be of another kind now.
            (OutgoingBody::File { caption, .. }, Some(path)) => OutgoingBody::File { path: path.clone(), caption: caption.clone(), content_type: crate::outbox::content_type_of(path).into() },
            _ => body.clone(),
        };
        let mut out = vec![];
        let mut up = true;
        for id in to {
            // Each its own time, never one already handed out (Signal
            // finds a story by its author and time).
            let sent_at = self.inner.outbox.lock().unwrap().fresh_ts(now_ms(), 0);
            let (audience, allows_replies, recipients) = {
                let e = self.inner.engine.lock().unwrap();
                match GroupId::from_base64(id) {
                    Ok(g) if id.len() > 36 => {
                        if !e.group(&g).is_some_and(|i| i.members.contains(&e.me().clone())) {
                            return Err(ClientError::Invalid(word!("You're not in that group.").into()));
                        }
                        // Group stories always take replies.
                        (Audience::Group { group: g }, true, vec![])
                    }
                    _ => {
                        let people = e.list_recipients(id);
                        let replies = e.list_allows_replies(id);
                        let recipients = people.iter().map(|a| StoryRecipient { aci: a.clone(), lists: vec![id.clone()], can_reply: replies }).collect();
                        (Audience::List { id: id.clone(), recipients: people }, replies, recipients)
                    }
                }
            };
            let group = match &audience {
                Audience::Group { group } => Some(*group),
                Audience::List { .. } => None,
            };
            let story = OutgoingStory { sent_at, audience, allows_replies, body: going.clone() };
            let file = self.inner.backend.send_story(&story).await?;
            // Not uploaded, ours shows the file itself, so it's kept. Every
            // backend gives a file back for a file today, and none only for
            // a text: one that didn't would need the picked file kept past
            // a start too (client/picked.rs clears it).
            up &= file.is_some();
            let shown = match &body {
                OutgoingBody::Text(t) => StoryBody::Text(t.clone()),
                OutgoingBody::File { path, caption, content_type } => StoryBody::File {
                    attachment: file.unwrap_or_else(|| Attachment { id: path.clone(), content_type: content_type.clone(), ..Default::default() }),
                    caption: caption.clone(),
                    ranges: vec![],
                },
            };
            let ch = self.inner.engine.lock().unwrap().story_sent(sent_at, group, StoryContent { body: shown, allows_replies }, recipients);
            self.emit(ch);
            out.push(sent_at);
        }
        // The app's copy of what was picked has gone everywhere it's to go
        // (client/picked.rs); after a failure it's still there, to try again.
        if up {
            crate::outbox::remove_files(&self.handed_over(&picked));
        }
        Ok(out)
    }

    /// Delete one of ours for everyone who has it (Signal's "Delete for
    /// everyone" on a story). It goes from here at once.
    pub async fn delete_story(&self, sent_at: u64) -> CResult<()> {
        let s = self.inner.engine.lock().unwrap().take_own_story(sent_at).ok_or_else(|| ClientError::Invalid(word!("You have no such story.").into()))?;
        self.emit(vec![Change::Stories]);
        self.tell_story_deleted(&s).await
    }

    async fn tell_story_deleted(&self, s: &crate::engine::stories::Story) -> CResult<()> {
        let to: Vec<Aci> = match &s.group {
            Some(g) => self.inner.engine.lock().unwrap().group(g).map(|i| i.members.iter().filter(|a| **a != s.author).cloned().collect()).unwrap_or_default(),
            None => s.recipients.iter().map(|r| r.aci.clone()).collect(),
        };
        self.inner.backend.delete_story(s.sent_at, s.group.as_ref(), &to).await?;
        Ok(())
    }

    /// Signal's "Turn off stories" (or on again), on this device: off,
    /// the tab goes, the stories held go, ours are deleted for everyone
    /// (as Signal's apps do), and nothing more is sent or taken.
    pub fn set_stories_on(&self, on: bool) {
        let (ch, ours) = {
            let mut e = self.inner.engine.lock().unwrap();
            let me = e.me().clone();
            let ours: Vec<u64> = if on { vec![] } else { e.stories_view(now_ms()).mine.iter().filter(|v| v.author == me).map(|v| v.sent_at).collect() };
            let ours: Vec<_> = ours.into_iter().filter_map(|t| e.take_own_story(t)).collect();
            (e.set_stories_on(on), ours)
        };
        self.emit(ch);
        if !ours.is_empty() {
            let c = self.clone();
            self.inner.rt.spawn(async move {
                for s in ours {
                    if let Err(e) = c.tell_story_deleted(&s).await {
                        tracing::debug!("could not delete a story for everyone: {e}");
                    }
                }
            });
        }
    }

    /// Hide (or show again) a person's stories (their 1:1 chat) or a
    /// group's.
    pub fn hide_stories(&self, chat: &GroupId, hidden: bool) {
        let ch = self.inner.engine.lock().unwrap().set_story_hidden(*chat, hidden);
        self.emit(ch);
    }
}
