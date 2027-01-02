//! Making a plain Signal group: New Group, and Introduce, which is the
//! same with a message posted in it (see `crate::new_group`).
//!
//! One form makes one group. Its key leads to an [`Attempt`], which holds
//! the new group's master key from the first try on: a second click waits
//! for the first and gets its answer, and a retry after an answer that got
//! lost finds the group already made rather than making another. The
//! message goes through the outbox, so from there it's kept, retried and
//! shown as any other.

use super::*;
use crate::backend::NewPlainGroup;
use crate::new_group::{self, ExistingGroup, FoundPerson, IntroduceForm, NewGroupAsk, NewGroupMade};
use crate::new_message::NewMessagePerson;

#[derive(Default)]
pub(super) struct Attempts(Mutex<HashMap<String, Arc<tokio::sync::Mutex<Attempt>>>>);

struct Attempt {
    seed: MasterKey,
    group: Option<GroupId>,
    /// All of it, the message too.
    done: Option<NewGroupMade>,
}

impl Client {
    /// Whom New Group and Introduce offer: our contacts A to Z matching
    /// `query` by name or number, without us, anyone blocked, or
    /// `leave_out`. Numbers are searched, never shown.
    pub async fn group_people(&self, query: &str, leave_out: &[Aci]) -> Vec<NewMessagePerson> {
        let contacts = self.contacts().await;
        let me = self.me();
        let e = self.inner.engine.lock().unwrap();
        crate::new_message::matching(&crate::new_message::people(contacts, &me, |a| e.display_name(a, None)), query)
            .into_iter()
            .filter(|p| !p.me)
            .filter(|p| {
                let a = Aci(p.aci.clone());
                !e.is_blocked(&a) && !leave_out.contains(&a)
            })
            .map(|p| {
                // Someone known only by number: core's name for them.
                let name = if p.number.as_ref() == Some(&p.name) { e.display_name(&Aci(p.aci.clone()), None) } else { p.name };
                NewMessagePerson { name, number: None, ..p }
            })
            .collect()
    }

    /// New Group's and Introduce's username search: New Message's, less
    /// those they don't offer.
    pub async fn find_group_person(&self, query: &str, leave_out: &[Aci]) -> FoundPerson {
        let found = self.find_person(query).await;
        let Some(aci) = found.aci.map(Aci) else { return FoundPerson { person: None, notice: found.notice } };
        let no = |s: &str| FoundPerson { person: None, notice: Some(s.into()) };
        if aci == self.me() {
            return no(tr!("That's you.", in "the answer to looking somebody up by their username"));
        }
        if self.inner.engine.lock().unwrap().is_blocked(&aci) {
            return no(tr!("You've blocked them. Unblock them first."));
        }
        if leave_out.contains(&aci) {
            return no(tr!("They're already here.", in "somebody you wanted to add to a group you're making"));
        }
        let profile = self.profile_name(&aci).await;
        let name = new_group::name_to_others(&self.contact_name(&aci), &profile).unwrap_or_else(|| {
            // As typed, unless that was a link.
            if query.contains('/') { self.name_of(&aci) } else { query.trim().trim_start_matches('@').into() }
        });
        FoundPerson { person: Some(NewMessagePerson { aci: aci.0, name, number: None, me: false }), notice: None }
    }

    /// Their Signal name, as the backend has it ("" if it can't say soon).
    /// Not [`Client::profile`], which waits for their photo too.
    pub(super) async fn profile_name(&self, who: &Aci) -> String {
        let kept = self.inner.profiles.lock().unwrap().get(who).map(|(p, _, _)| p.name.clone().unwrap_or_default());
        if let Some(name) = kept.filter(|n| !n.is_empty()) {
            return name;
        }
        let p = tokio::time::timeout(Duration::from_secs(5), self.inner.backend.profile(who)).await;
        p.ok().and_then(Result::ok).and_then(|p| p.name).unwrap_or_default()
    }

    pub(super) fn contact_name(&self, who: &Aci) -> String {
        self.inner.engine.lock().unwrap().contact_list().find(|c| &c.aci == who).map(|c| c.name.clone()).unwrap_or_default()
    }

    /// Whether Introduce is offered for `who`: not ourselves, nor someone
    /// blocked.
    pub fn can_introduce(&self, who: &Aci) -> bool {
        self.inner.engine.lock().unwrap().can_introduce(who)
    }

    /// The plain group we can write in with exactly `who` and us, no one
    /// invited or still to come: the one last used.
    fn group_with_exactly(&self, who: &[Aci]) -> Option<(GroupId, String)> {
        let mut all: BTreeSet<Aci> = who.iter().cloned().collect();
        all.insert(self.me());
        if all.len() < 2 {
            return None;
        }
        // What we just posted counts before it's gone (or if it couldn't),
        // or a group made a moment ago loses to an older one.
        let mut posting: HashMap<GroupId, u64> = HashMap::new();
        for p in &self.inner.outbox.lock().unwrap().items {
            let at = posting.entry(p.group).or_default();
            *at = (*at).max(p.sent_at);
        }
        self.inner.engine.lock().unwrap().plain_group_of(&all, &posting).map(|g| (g.group.id, g.title.clone()))
    }

    /// New Group: the group we already have with just these people, if any.
    pub fn existing_group(&self, who: &[Aci]) -> Option<ExistingGroup> {
        let (g, title) = self.group_with_exactly(who)?;
        let label = tr!("You already have a group with just these people: “{title}”.");
        Some(ExistingGroup { group: g.to_base64(), title, label })
    }

    /// Introduce `who` to `other`: what to confirm. Sends nothing.
    pub async fn introduce_form(&self, who: &Aci, other: &Aci) -> CResult<IntroduceForm> {
        self.new_members(&[who.clone(), other.clone()], true)?;
        let (a, b) = tokio::join!(self.profile_name(who), self.profile_name(other));
        let said = |profile: &str, who: &Aci| new_group::name_to_others(profile, &self.contact_name(who));
        let (name, message) = new_group::introduction(said(&a, who).as_deref(), said(&b, other).as_deref());
        let existing = self.group_with_exactly(&[who.clone(), other.clone()]).map(|(g, title)| ExistingGroup {
            group: g.to_base64(),
            label: tr!("Post it in “{title}”, the group you three already have", in "a choice: where a message that introduces two people to each other goes"),
            title,
        });
        Ok(IntroduceForm {
            key: new_group::new_key(),
            title: new_group::introduce_title(&self.name_of(who), Some(&self.name_of(other))),
            name,
            message,
            note: new_group::introduce_note().into(),
            existing,
        })
    }

    /// Whom to add, each once and without us, or why not.
    fn new_members(&self, asked: &[Aci], introducing: bool) -> CResult<Vec<Aci>> {
        let me = self.me();
        let mut who: Vec<Aci> = vec![];
        for a in asked {
            if a != &me && !who.contains(a) {
                who.push(a.clone());
            }
        }
        if introducing && who.len() != 2 {
            return Err(ClientError::Invalid(word!("Pick two different people to introduce.").into()));
        }
        if who.is_empty() {
            return Err(ClientError::Invalid(word!("Pick someone for the group.").into()));
        }
        let e = self.inner.engine.lock().unwrap();
        if let Some(b) = who.iter().find(|a| e.is_blocked(a)) {
            return Err(ClientError::said(|| tr!("You've blocked {name}. Unblock them first.", name = e.display_name(b, None))));
        }
        Ok(who)
    }

    /// Make the group a form asks for, on its confirm: New Group's, or
    /// Introduce's with its message posted. Asked again with the same key
    /// it carries on where it stopped, never making a second group.
    pub async fn create_plain_group(&self, ask: &NewGroupAsk) -> CResult<NewGroupMade> {
        let asked: Vec<Aci> = ask.members.iter().map(|a| Aci(a.clone())).collect();
        let who = self.new_members(&asked, ask.message.is_some())?;
        let message = ask.message.as_deref().map(str::trim);
        if message == Some("") {
            return Err(ClientError::Invalid(word!("Write a message to introduce them.").into()));
        }
        let attempt = {
            let mut seed = [0; 32];
            getrandom::fill(&mut seed).map_err(|e| ClientError::Io(e.to_string()))?;
            let mut all = self.inner.new_groups.0.lock().unwrap();
            let fresh = || Attempt { seed: MasterKey(seed), group: None, done: None };
            all.entry(ask.key.clone()).or_insert_with(|| Arc::new(tokio::sync::Mutex::new(fresh()))).clone()
        };
        let mut a = attempt.lock().await;
        if let Some(done) = &a.done {
            return Ok(done.clone());
        }
        let gid = match (a.group, &ask.existing) {
            (Some(g), _) => g,
            (None, Some(g)) => {
                let g = super::group_id(g).map_err(|e| ClientError::Invalid(e.to_string().into()))?;
                // Still just us: someone may have joined since the form opened.
                if self.group_with_exactly(&who).is_none_or(|(now, _)| now != g) {
                    return Err(ClientError::Invalid(word!("That group has changed. Make a new one instead.").into()));
                }
                g
            }
            (None, None) => {
                let title = crate::plain_group::title_ok(&ask.title).map_err(|e| ClientError::Invalid(e.into()))?;
                let photo = ask.photo.as_deref().map(super::plain_group::read_photo).transpose()?;
                // As Signal's apps: new chats start with the account's timer.
                let timer = self.chat_organisation().default_timer.filter(|t| *t > 0);
                let new = NewPlainGroup { key: a.seed, title, members: who.clone(), photo, timer };
                self.inner.backend.create_plain_group(new).await.map_err(|e| self.group_failed(|| crate::tr!("Couldn't make the group"), e))?.id
            }
        };
        a.group = Some(gid);
        // Known here before the message goes, and to say who's in.
        self.refresh_group(&gid).await;
        if let Some(text) = message {
            self.start_text(&gid, text, None).await.map_err(|e| ClientError::said(|| tr!("The group is there, but your message didn't go: {why}", why = crate::lang::after_colon(&e.user_text(now_ms())))))?;
        }
        let done = NewGroupMade { group: gid.to_base64(), notice: self.who_isnt_in(&gid, &who, message.is_some()) };
        a.done = Some(done.clone());
        Ok(done)
    }

    /// Those of `who` not in the group just made, in words.
    fn who_isnt_in(&self, group: &GroupId, who: &[Aci], posted: bool) -> Option<String> {
        let e = self.inner.engine.lock().unwrap();
        let g = e.group(group)?;
        let out: Vec<&Aci> = who.iter().filter(|a| !g.members.contains(a)).collect();
        let (invited, left_out): (Vec<&Aci>, Vec<&Aci>) = out.into_iter().partition(|a| g.pending.contains(a));
        let names = |v: Vec<&Aci>| v.into_iter().map(|a| e.display_name(a, None)).collect::<Vec<_>>();
        new_group::made_notice(&names(invited), &names(left_out), posted)
    }
}
