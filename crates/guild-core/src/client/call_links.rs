//! The call links we made (docs/design/calls.md, Call links): kept beside
//! their passkeys in messages.redb, changed only as the call server
//! confirms, and told to our other devices as Signal's apps tell theirs.
//!
//! A change goes in three steps, so the desktop's RingRTC and the phones'
//! are used alike: [`Client::link_start`] says whether it may happen and
//! what to ask, the call engine asks, and [`Client::link_done`] takes the
//! answer. [`Client::change_call_link`] is all three where the engine is
//! Rust; the phones go through [`LinkAsk`].

use super::*;
use crate::backend::SyncedLink;
use crate::calls::links::*;
use crate::calls::{CallControl, CallLinkInfo};
use serde::Deserialize;
use serde_json::{json, Value};

/// Whether links made and changed here are told to our other devices
/// (Signal's `callLinkUpdate` sync). They then list the link too, and the
/// phone writes it to Signal's storage, where only deleting the link takes
/// it out again.
const TELL_OTHER_DEVICES: bool = true;

/// What to ask the call server for.
#[derive(Clone, PartialEq, Eq)]
pub struct LinkJob {
    pub link: String,
    pub passkey: Vec<u8>,
    /// As asked for, the name tidied.
    pub change: LinkChange,
}

/// The phones' door to all this: JSON in, JSON out, with the call server
/// asked by their own RingRTC in between.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "ask", rename_all = "snake_case")]
pub enum LinkAsk {
    /// → `[LinkView]`
    List,
    /// → the links to look up now
    ToRead,
    /// A link was looked up. → its `LinkView`; the error in words
    Read {
        link: String,
        answer: LinkAnswer,
    },
    /// We made one, to be named `asked`. → `{link: LinkView, note?}`
    Made {
        info: InfoIn,
        #[serde(default)]
        asked: String,
    },
    /// → `{link, admin, change}`, or null when there's nothing to change
    Start { room: GroupId, change: LinkChange },
    /// → null; the error in words
    Done {
        room: GroupId,
        change: LinkChange,
        answer: LinkAnswer,
    },
    /// → null
    Remove { room: GroupId },
}

/// What the call server said.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkAnswer {
    Info(InfoIn),
    Deleted(bool),
    Fail(LinkFail),
}

/// A link's details from a phone's engine: the room is ours to work out.
#[derive(Clone, Debug, Deserialize)]
pub struct InfoIn {
    pub link: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub approval: bool,
    #[serde(default)]
    pub revoked: bool,
    #[serde(default)]
    pub expires_at: u64,
}

impl InfoIn {
    fn info(self) -> Result<CallLinkInfo, String> {
        let key = LinkKey::parse(&self.link).ok_or(NOT_A_LINK.text())?;
        Ok(CallLinkInfo { room: key.room(), link: key.link(), name: self.name, approval: self.approval, revoked: self.revoked, expires_at: self.expires_at })
    }
}

impl LinkAnswer {
    fn change(self) -> Result<Option<CallLinkInfo>, LinkFail> {
        match self {
            LinkAnswer::Info(i) => i.info().map(Some).map_err(LinkFail::Other),
            LinkAnswer::Deleted(_) => Ok(None),
            LinkAnswer::Fail(LinkFail::Status(s)) => Err(LinkFail::of_status(s)),
            LinkAnswer::Fail(f) => Err(f),
        }
    }

    fn read(self) -> Result<CallLinkInfo, LinkFail> {
        self.change()?.ok_or(LinkFail::Status(404))
    }
}

/// What a link's window says when something here failed.
fn words(e: ClientError) -> String {
    e.user_text(now_ms())
}

impl Client {
    /// The links we made, newest first.
    pub fn call_links(&self) -> CResult<Vec<LinkView>> {
        let now = now_ms();
        let mut kept: Vec<(GroupId, KeptLink)> = self.kept_links()?.into_iter().filter(|(_, l)| l.deleted_at.is_none()).collect();
        kept.sort_by(|(ra, a), (rb, b)| b.added_at.cmp(&a.added_at).then(ra.0.cmp(&rb.0)));
        kept.into_iter().map(|(room, l)| Ok(LinkView::ours(room, &l, self.link_passkey(&room)?.is_some(), now))).collect()
    }

    /// Which of them to look up now (the list is on screen), marked as
    /// asked for: an open list asks for each about once a minute.
    pub fn links_to_read(&self) -> CResult<Vec<String>> {
        let now = now_ms();
        let mut out = vec![];
        for (room, l) in self.kept_links()? {
            // A clock put back asks again rather than never.
            let lately = l.asked_at <= now && now - l.asked_at < READ_EVERY_MS;
            if l.deleted_at.is_some() || l.gone || lately {
                continue;
            }
            self.change_kept(&room, |l, _| {
                if let Some(l) = l {
                    l.asked_at = now;
                }
            })?;
            out.push(l.link);
        }
        Ok(out)
    }

    /// The call server answered about `link` (one of ours, or anyone's),
    /// or didn't. A link we made and have only the passkey of (made by a
    /// build that kept no list) joins the list.
    pub fn link_read(&self, link: &str, answer: Result<CallLinkInfo, LinkFail>) -> Result<LinkView, String> {
        let now = now_ms();
        let room = LinkKey::parse(link).ok_or(NOT_A_LINK.text())?.room();
        let view = self
            .change_kept(&room, |l, key| {
                match &answer {
                    Ok(info) => {
                        if l.is_none() && key.is_some() {
                            *l = Some(KeptLink { added_at: now, ..Default::default() });
                        }
                        if let Some(l) = l.as_mut().filter(|l| l.deleted_at.is_none()) {
                            l.take(info, now);
                        }
                    }
                    Err(LinkFail::Status(404)) => {
                        // Deleted from another device, which said so: it goes
                        // quietly. Otherwise it stays, saying it's deleted.
                        if let Some(k) = l.as_mut().filter(|l| l.deleted_at.is_none()) {
                            k.gone = true;
                            if k.said_deleted {
                                k.deleted_at = Some(now);
                                *key = None;
                            }
                        }
                    }
                    Err(_) => {
                        if let Some(l) = l.as_mut() {
                            (l.asked_at, l.unchecked) = (now, true);
                        }
                    }
                }
                l.as_ref().filter(|l| l.deleted_at.is_none()).map(|l| LinkView::ours(room, l, key.is_some(), now))
            })
            .map_err(words)?;
        if view.is_some() {
            self.emit(vec![Change::CallLinks]);
        }
        match (view, answer) {
            (Some(v), _) => Ok(v),
            (None, Ok(info)) => Ok(LinkView::theirs(&info, now)),
            (None, Err(f)) => Err(f.words()),
        }
    }

    /// We made a link: into the list, and our other devices hear of it.
    /// Its passkey is kept already (`keep_link_passkey`).
    pub fn link_made(&self, info: &CallLinkInfo) -> CResult<LinkView> {
        let now = now_ms();
        let view = self.change_kept(&info.room, |l, key| {
            let mut k = KeptLink { added_at: now, untold: true, ..Default::default() };
            k.take(info, now);
            let v = LinkView::ours(info.room, &k, key.is_some(), now);
            *l = Some(k);
            v
        })?;
        self.emit(vec![Change::CallLinks]);
        self.tell_links();
        Ok(view)
    }

    /// A link in the list from the start (the demo's).
    pub(crate) fn link_seeded(&self, info: &CallLinkInfo, added_at: u64) -> CResult<()> {
        self.change_kept(&info.room, |l, _| {
            let mut k = KeptLink { added_at, ..Default::default() };
            k.take(info, added_at);
            *l = Some(k);
        })
    }

    /// Whether `change` may be made to the link whose room this is, and
    /// what to ask the call server (none: it's that way already).
    pub fn link_start(&self, room: &GroupId, change: &LinkChange) -> Result<Option<LinkJob>, String> {
        let kept = self.kept_links().map_err(words)?.into_iter().find(|(r, l)| r == room && l.deleted_at.is_none());
        let passkey = self.link_passkey(room).map_err(words)?;
        let (Some((_, l)), Some(passkey)) = (kept, passkey) else { return Err(NOT_NOW.text().into()) };
        let v = LinkView::ours(*room, &l, true, now_ms());
        let (may, change) = match change {
            LinkChange::Rename { name } => (v.can_change, LinkChange::Rename { name: clean_name(name) }),
            LinkChange::Approval { on } => (v.can_change, LinkChange::Approval { on: *on }),
            LinkChange::Delete => (v.can_delete, LinkChange::Delete),
        };
        if !may {
            return Err(NOT_NOW.text().into());
        }
        let same = match &change {
            LinkChange::Rename { name } => *name == l.name,
            LinkChange::Approval { on } => *on == l.approval,
            LinkChange::Delete => false,
        };
        // Not looked up yet: what we show may not be how it is.
        let known = v.state != LinkState::Unread;
        Ok((!(same && known)).then_some(LinkJob { link: l.link, passkey, change }))
    }

    /// The call server's answer to `change`: only what it confirmed is
    /// taken in. A refusal comes back in words, and the link stays as it
    /// was. A deleted link's passkey goes here, and nowhere sooner.
    pub fn link_done(&self, room: &GroupId, change: &LinkChange, answer: Result<Option<CallLinkInfo>, LinkFail>) -> Result<(), String> {
        let now = now_ms();
        let out = self
            .change_kept(room, |l, key| {
                let Some(k) = l.as_mut().filter(|l| l.deleted_at.is_none()) else { return Ok(false) };
                match (&answer, change) {
                    // Deleted, whoever did it.
                    (a, LinkChange::Delete) if a.as_ref().map_or_else(LinkFail::deleted, |_| true) => {
                        k.deleted_at = Some(now);
                        *key = None;
                        Ok(false)
                    }
                    (Ok(Some(info)), _) => {
                        k.take(info, now);
                        k.untold = true;
                        Ok(true)
                    }
                    (Ok(None), _) => Err(LinkFail::Other(NOT_NOW.text().into()).change_words(change)),
                    (Err(f), _) => {
                        k.gone |= *f == LinkFail::Status(404);
                        Err(f.change_words(change))
                    }
                }
            })
            .map_err(words)?;
        self.emit(vec![Change::CallLinks]);
        if out? {
            self.tell_links();
        }
        Ok(())
    }

    /// Take a link out of the list that's deleted already, or that we've
    /// lost the passkey of. The second comes back if another of our devices
    /// sends its passkey.
    pub fn link_remove(&self, room: &GroupId) -> Result<(), String> {
        let now = now_ms();
        self.change_kept(room, |l, key| {
            let Some(k) = l.as_mut() else { return Ok(()) };
            if k.gone {
                k.deleted_at = Some(now);
                *key = None;
            } else if key.is_none() {
                *l = None;
            } else {
                return Err(NOT_NOW.to_string());
            }
            Ok(())
        })
        .map_err(words)??;
        self.emit(vec![Change::CallLinks]);
        Ok(())
    }

    /// Change one of our links through `calls`: the error is in words.
    pub async fn change_call_link(&self, calls: &dyn CallControl, room: &GroupId, change: &LinkChange) -> Result<(), String> {
        let Some(job) = self.link_start(room, change)? else { return Ok(()) };
        let answer = calls.change_call_link(&job.link, &job.passkey, &job.change).await;
        self.link_done(room, &job.change, answer)
    }

    /// Look up those of our links that are due.
    pub async fn read_call_links(&self, calls: &dyn CallControl) {
        for link in self.links_to_read().unwrap_or_default() {
            let _ = self.link_read(&link, calls.read_call_link(&link).await);
        }
    }

    /// Another of our devices told us of a link. One it has the passkey of
    /// is ours, and joins the list. One it says is deleted is looked up
    /// again before anything goes: Signal Desktop says so before the call
    /// server has agreed.
    pub(super) fn link_synced(&self, s: &SyncedLink) {
        let Some(key) = LinkKey::from_bytes(&s.root_key) else {
            tracing::warn!("a call link from another device has a key we can't read");
            return;
        };
        let now = now_ms();
        let changed = self.change_kept(&key.room(), |l, passkey| {
            if s.deleted_at != 0 {
                return match l.as_mut().filter(|l| l.deleted_at.is_none() && !l.said_deleted) {
                    Some(l) => {
                        (l.said_deleted, l.asked_at) = (true, 0);
                        true
                    }
                    None => false,
                };
            }
            if s.passkey.is_empty() || l.as_ref().is_some_and(|l| l.deleted_at.is_some()) {
                return false;
            }
            let regained = passkey.is_none();
            passkey.get_or_insert_with(|| s.passkey.clone());
            match l {
                // Told again: it may have been changed there.
                Some(l) => {
                    l.asked_at = 0;
                    regained
                }
                None => {
                    *l = Some(KeptLink { link: key.link(), added_at: now, ..Default::default() });
                    true
                }
            }
        });
        match changed {
            Ok(true) => self.emit(vec![Change::CallLinks]),
            Ok(false) => {}
            Err(e) => tracing::warn!("a call link from another device wasn't kept: {e}"),
        }
    }

    /// Tell our other devices of the links they haven't heard of. One that
    /// can't be sent is tried again when we're next connected.
    pub(super) fn tell_links(&self) {
        if !TELL_OTHER_DEVICES {
            return;
        }
        let Ok(rt) = tokio::runtime::Handle::try_current() else { return };
        let c = self.clone();
        rt.spawn(async move {
            for (room, l) in c.kept_links().unwrap_or_default() {
                if !l.untold || l.deleted_at.is_some() || l.gone {
                    continue;
                }
                let (Some(key), Ok(Some(passkey))) = (LinkKey::parse(&l.link), c.link_passkey(&room)) else { continue };
                // Marked told first, so a change meanwhile is told as well.
                let told = |yes: bool| {
                    let _ = c.change_kept(&room, |l, _| {
                        if let Some(l) = l {
                            l.untold = !yes;
                        }
                    });
                };
                told(true);
                match c.inner.backend.call_link_updated(key.bytes(), &passkey).await {
                    Ok(()) | Err(BackendError::Unsupported(_)) => {}
                    Err(e) => {
                        tracing::warn!("couldn't tell our other devices of a call link: {e}");
                        told(false);
                    }
                }
            }
        });
    }

    /// Answer a phone's ask.
    pub fn link_ask(&self, ask: LinkAsk) -> Result<Value, String> {
        Ok(match ask {
            LinkAsk::List => json!(self.call_links().map_err(words)?),
            LinkAsk::ToRead => json!(self.links_to_read().map_err(words)?),
            LinkAsk::Read { link, answer } => json!(self.link_read(&link, answer.read())?),
            LinkAsk::Made { info, asked } => {
                let info = info.info()?;
                json!({"link": self.link_made(&info).map_err(words)?, "note": made_note(&asked, &info)})
            }
            LinkAsk::Start { room, change } => match self.link_start(&room, &change)? {
                Some(j) => json!({"link": j.link, "admin": base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &j.passkey), "change": j.change}),
                None => Value::Null,
            },
            LinkAsk::Done { room, change, answer } => {
                self.link_done(&room, &change, answer.change())?;
                Value::Null
            }
            LinkAsk::Remove { room } => {
                self.link_remove(&room)?;
                Value::Null
            }
        })
    }

    fn kept_links(&self) -> CResult<Vec<(GroupId, KeptLink)>> {
        let store = self.inner.store.lock().unwrap().clone();
        match store {
            Some(s) => s.call_links().map_err(|e| ClientError::Io(e.to_string())),
            None => Ok(self.inner.call_links.lock().unwrap().iter().map(|(r, l)| (*r, l.clone())).collect()),
        }
    }

    /// Change what's kept of one link and its passkey, both or neither.
    fn change_kept<R>(&self, room: &GroupId, f: impl FnOnce(&mut Option<KeptLink>, &mut Option<Vec<u8>>) -> R) -> CResult<R> {
        let store = self.inner.store.lock().unwrap().clone();
        if let Some(s) = store {
            return s.change_call_link(room, f).map_err(|e| ClientError::Io(e.to_string()));
        }
        if self.inner.opts.data_dir.is_some() {
            return Err(ClientError::Io(tr!("the message store isn't open", in "the file messages are kept in on this device").into()));
        }
        let (mut links, mut keys) = (self.inner.call_links.lock().unwrap(), self.inner.link_passkeys.lock().unwrap());
        let (mut link, mut key) = (links.remove(room), keys.remove(room));
        let out = f(&mut link, &mut key);
        links.extend(link.map(|l| (*room, l)));
        keys.extend(key.map(|k| (*room, k)));
        Ok(out)
    }
}
