//! [`Client`]'s side of the map's livelier half: bursts, asks, stories,
//! shaking and "How Ada sees you" (the shapes are `friend_map::shape`'s).

use super::*;
use crate::friend_map::shape::{Answer, Answered, AskKind, Burst, BurstArt, SeenAs, Shaken, StoryView};
use crate::word;

impl Client {
    /// Add `taps` to our burst for a friend, starting one if there's none
    /// going (or it was of something else). Answers at once with the count
    /// to show; what's sent, and when, follows by itself.
    pub async fn map_burst(&self, friend: &Aci, art: BurstArt, taps: u32) -> CResult<Burst> {
        let packs = match &art {
            BurstArt::Sticker(s) => {
                let known = self.inner.map.map.lock().unwrap().packs.clone().filter(|p| p.contains(&s.pack));
                match known {
                    Some(p) => p,
                    None => self.installed_sticker_packs().await.into_iter().map(|p| p.pack).collect(),
                }
            }
            _ => BTreeSet::new(),
        };
        let (burst, outs) = self.inner.map.map.lock().unwrap().burst(friend, art, taps, &packs, now_ms()).map_err(|e| ClientError::Invalid(e.into()))?;
        self.map_run_behind(outs);
        Ok(burst)
    }

    /// Let go: the last count goes out now rather than in a moment.
    pub async fn map_burst_end(&self, friend: &Aci) {
        let outs = self.inner.map.map.lock().unwrap().burst_end(friend, now_ms());
        self.map_run_behind(outs);
    }

    /// Nobody waits for these to go.
    pub(super) fn map_run_behind(&self, outs: Vec<Out>) {
        if !outs.is_empty() {
            let c = self.clone();
            // A place saved from an app comes from outside the runtime.
            self.inner.rt.spawn(async move { c.map_run(outs).await });
        }
    }

    /// Keep a friend's buzzes, bursts and asks quiet here. They aren't told.
    pub fn map_mute(&self, friend: &Aci, on: bool) {
        let outs = self.inner.map.map.lock().unwrap().mute(friend, on);
        self.map_events_only(outs);
        self.map_save_soon();
    }

    /// Send what someone's waiting to hear went.
    async fn map_send_all(&self, outs: Vec<Out>) -> Result<(), BackendError> {
        for o in outs {
            match o {
                Out::Send { to, payload, carry } => {
                    let sent = self.map_send(&to, &payload, carry).await;
                    match &sent {
                        Ok(()) => tracing::info!("friend map: {} was sent", what(&payload)),
                        Err(e) => tracing::info!("friend map: {} wasn't sent: {}", what(&payload), crate::cdn::kind(e)),
                    }
                    sent?;
                }
                o => self.map_events_only(vec![o]),
            }
        }
        Ok(())
    }

    /// Ask a friend for their location, or to hang out. What to say, once
    /// it's gone. Their location only of someone we've a 1:1 chat with.
    pub async fn map_ask(&self, friend: &Aci, kind: AskKind) -> CResult<String> {
        let blocked = self.inner.engine.lock().unwrap().is_blocked(friend);
        if blocked || (kind == AskKind::Location && !self.map_talks_to(friend)) {
            return Err(ClientError::Invalid(word!("Only someone you have a chat with can be asked.").into()));
        }
        let (name, at) = (self.display_name(friend), now_ms());
        let outs = self.inner.map.map.lock().unwrap().ask(friend, kind, at).map_err(|e| ClientError::Invalid(e.into()))?;
        let sent = self.map_send_all(outs).await;
        self.map_save_soon();
        if let Err(e) = sent {
            self.inner.map.map.lock().unwrap().ask_failed(friend, kind, at);
            return Err(ClientError::said(|| fm::words::not_sent(crate::tr!("Couldn't ask {name}"), &e)));
        }
        Ok(fm::ask::asked(kind, &name))
    }

    /// Answer a friend's ask.
    pub async fn map_answer(&self, friend: &Aci, kind: AskKind, answer: Answer) -> CResult<Answered> {
        let name = self.display_name(friend);
        let (done, outs) = self.inner.map.map.lock().unwrap().answer(friend, kind, answer, &name, now_ms()).map_err(|e| ClientError::Invalid(e.into()))?;
        let sent = self.map_send_all(outs).await;
        self.map_save_soon();
        if let Err(e) = sent {
            self.inner.map.map.lock().unwrap().answer_failed(friend, kind);
            return Err(ClientError::said(|| fm::words::not_sent(crate::tr!("Couldn't answer {name}"), &e)));
        }
        Ok(done)
    }

    /// Someone refused for good may ask for our location again.
    pub fn map_allow_asks(&self, friend: &Aci) {
        let outs = self.inner.map.map.lock().unwrap().allow_asks(friend);
        self.map_events_only(outs);
        self.map_save_soon();
    }

    /// A 1:1 chat, not a message request, nor blocked.
    fn map_talks_to(&self, who: &Aci) -> bool {
        let e = self.inner.engine.lock().unwrap();
        who != e.me() && !e.is_blocked(who) && !asks_to_talk(&e, who) && e.channels_view(crate::HOME).categories.iter().flat_map(|c| &c.channels).any(|c| {
            c.kind == "dm" && !c.blocked && crate::client::group_id(&c.group).ok().and_then(|g| crate::ids::dm_peer(&g)).as_ref() == Some(who)
        })
    }

    /// Whom we may ask for their location now, for `query`, as Share with
    /// someone… lists people.
    pub fn map_ask_pick(&self, query: &str) -> Vec<fm::person::Pick> {
        let mut v = self.map_pick(query);
        v.retain(|p| self.map_talks_to(&p.aci));
        let m = self.inner.map.map.lock().unwrap();
        v.retain(|p| m.may_ask(&p.aci, AskKind::Location, now_ms()).is_ok());
        v
    }

    /// For the demo: we last heard from them then.
    pub(crate) fn map_heard_at(&self, who: &Aci, at: u64) {
        if let Some(h) = self.inner.map.map.lock().unwrap().state.heard.get_mut(who) {
            h.received = at;
        }
    }

    /// The last 24 hours of a friend (None: ours).
    pub fn map_story(&self, who: Option<&Aci>) -> StoryView {
        let e = self.inner.engine.lock().unwrap();
        self.inner.map.map.lock().unwrap().story(who, now_ms(), &|a| e.display_name(a, None))
    }

    /// We've opened a friend's story, up to this moment of it (None: all).
    pub fn map_story_seen(&self, who: &Aci, item: Option<&str>) {
        let outs = self.inner.map.map.lock().unwrap().story_seen(who, item, now_ms());
        self.map_events_only(outs);
    }

    /// This phone was shaken.
    pub async fn map_shake(&self) -> CResult<Shaken> {
        let shaken = {
            let e = self.inner.engine.lock().unwrap();
            self.inner.map.map.lock().unwrap().shake(now_ms(), &|a| e.display_name(a, None))
        };
        let (shaken, outs) = shaken.map_err(|e| ClientError::Invalid(e.into()))?;
        self.map_run(outs).await;
        self.map_save_soon();
        Ok(shaken)
    }

    /// Our own pin, status and story, exactly as `friend` gets them; with
    /// `share`, as they would if we chose that. Nothing is kept or sent.
    pub fn map_seen_as(&self, friend: &Aci, share: Option<(&Share, Option<fm::gates::PersonRules>)>) -> SeenAs {
        let (name, me) = (self.display_name(friend), self.me());
        let my_name = self.display_name(&me);
        self.inner.map.map.lock().unwrap().seen_as(friend, name, (me, my_name), share, now_ms())
    }

    /// What the burst wheel offers, on this device: an emoji each, or
    /// stickers of packs installed in our Signal. None: back to ours.
    pub async fn map_burst_quick(&self, art: Vec<fm::stickers::Art>) -> CResult<()> {
        let packs = self.installed_sticker_packs().await.into_iter().map(|p| p.pack).collect();
        let outs = self.inner.map.map.lock().unwrap().set_burst_quick(art, packs).map_err(|e| ClientError::Invalid(e.into()))?;
        self.map_events_only(outs);
        self.map_save_soon();
        Ok(())
    }

    /// Learn which packs are installed, for a wheel with stickers in it.
    pub(super) async fn map_packs(&self) {
        let any = self.inner.map.map.lock().unwrap().state.burst_quick.iter().any(|a| matches!(a, fm::stickers::Art::Sticker(_)));
        // No answer says nothing about which are gone.
        if let (true, Ok(p)) = (any, self.inner.backend.installed_sticker_packs().await) {
            self.inner.map.map.lock().unwrap().packs = Some(p.into_iter().map(|(p, _)| p).collect());
        }
    }
}
