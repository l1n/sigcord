//! Which Signal account is which Discord person's, in one guild, so that
//! the roles they have there follow them here (see DESIGN.md, Linking two
//! accounts).
//!
//! A person shows that both are theirs: `!sigcord-link` has Fletcher DM them
//! a code (`link`), and they send it to the bridge's account on Signal, 1:1.
//! Who has which role is for Fletcher to say (`roles`); this keeps who is
//! who, and no name.

use super::attach::{new_code, squash, ALPHABET, CODE_FOR_MS};
use super::proto::{self, id_str};
use super::store::{GuildLinks, GuildState, Links};
use super::{e2s, now_ms, Bridge};
use guild_core::client::BridgeRoles;
use guild_core::engine::Change;
use guild_core::ids::*;
use guild_core::manifest::Manifest;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use tokio::sync::broadcast::error::RecvError;

/// Linked people in a server and which of the bridge's roles they have.
pub(super) type Held = BTreeMap<Aci, BTreeSet<RoleId>>;

/// A message with a code in it is that code, or little more: in a long one
/// hundreds could be tried at once.
const MOST_TEXT: usize = 64;
/// Wrong codes from one account before it's not listened to for as long as
/// a code lasts.
const MOST_TRIES: u32 = 20;

/// Somebody on Discord whose code is to come from Signal. No `Debug`: whose
/// it is stays out of the log.
#[derive(Clone, PartialEq)]
pub(super) struct Waiting {
    pub guild: u64,
    pub guild_name: String,
    pub user: u64,
    pub user_name: String,
    expires: u64,
}

/// The codes out, in memory: one for a person in a guild, used once.
#[derive(Default)]
pub(super) struct LinkCodes {
    out: HashMap<String, Waiting>,
    /// Who sent codes there aren't: how many, since when.
    tries: HashMap<Aci, (u32, u64)>,
}

/// What a 1:1 message is to the codes.
#[derive(PartialEq)]
pub(super) enum Found {
    Nothing,
    /// A code, but not one that's out.
    Unknown,
    RanOut,
    TooMany,
    Of(Waiting),
}

impl LinkCodes {
    /// A new one each time; the one before is void.
    pub fn issue(&mut self, guild: u64, guild_name: &str, user: u64, user_name: &str, now: u64) -> (String, u64) {
        // Run-out ones are kept as long again, to say so if they're sent.
        self.out.retain(|_, w| now < w.expires + CODE_FOR_MS && (w.guild, w.user) != (guild, user));
        let (code, expires) = (new_code(), now + CODE_FOR_MS);
        self.out.insert(code.clone(), Waiting { guild, guild_name: guild_name.into(), user, user_name: user_name.into(), expires });
        (code, expires)
    }

    /// What `who` sent, and the code in it used up.
    pub fn take(&mut self, who: &Aci, body: &str, now: u64) -> Found {
        let words = like_codes(body);
        if words.is_empty() {
            return Found::Nothing;
        }
        let Some(code) = self.out.keys().find(|c| words.contains(&squash(c))).cloned() else {
            return match self.wrong(who, now) {
                // Somebody's 8-letter word in a sentence isn't answered.
                n if n < MOST_TRIES && words.contains(&squash(body)) => Found::Unknown,
                n if n == MOST_TRIES => Found::TooMany,
                _ => Found::Nothing,
            };
        };
        if self.tries.get(who).is_some_and(|(n, since)| *n >= MOST_TRIES && now < *since + CODE_FOR_MS) {
            return Found::Nothing;
        }
        match self.out.remove(&code) {
            Some(w) if now < w.expires => Found::Of(w),
            _ => Found::RanOut,
        }
    }

    /// Something from `who` that led nowhere; how many that makes. Answering
    /// without end would cost the account its say on Signal, too.
    pub fn wrong(&mut self, who: &Aci, now: u64) -> u32 {
        self.tries.retain(|_, (_, since)| now < *since + CODE_FOR_MS);
        let n = &mut self.tries.entry(who.clone()).or_insert((0, now)).0;
        *n += 1;
        *n
    }

    pub fn forget(&mut self, guild: u64, user: u64) {
        self.out.retain(|_, w| (w.guild, w.user) != (guild, user));
    }
}

/// The words of a short message that could be a code: in any case, with its
/// dash, a space or nothing in the middle.
fn like_codes(body: &str) -> Vec<String> {
    if body.trim().len() > MOST_TEXT {
        return vec![];
    }
    let words: Vec<String> = body.split_whitespace().map(squash).collect();
    let pairs = words.windows(2).filter(|w| w[0].len() == 4).map(|w| w.concat());
    words.iter().cloned().chain(pairs).filter(|w| w.len() == 8 && w.bytes().all(|b| ALPHABET.contains(&b))).collect()
}

impl GuildLinks {
    /// These two are one person: what either was linked with before is over.
    /// The account and the Discord person that lost their link by it.
    pub fn link(&mut self, user: u64, aci: &Aci) -> (Option<Aci>, Option<u64>) {
        let other = self.users.iter().find(|(u, a)| **u != user && *a == aci).map(|(u, _)| *u);
        if let Some(u) = other {
            // What it had from them goes before it has anything from `user`.
            self.unlink(u);
        }
        let old = self.users.insert(user, aci.clone()).filter(|a| a != aci);
        self.over.extend(old.clone());
        (old, other)
    }

    /// The account it was linked with, whose roles are to go.
    pub fn unlink(&mut self, user: u64) -> Option<Aci> {
        let aci = self.users.remove(&user)?;
        self.over.insert(aci.clone());
        Some(aci)
    }
}

impl Bridge {
    /// Who's linked in a guild, for the server it's bridged into.
    pub(super) fn guild_links(&self, guild: u64, server: &ServerId) -> GuildLinks {
        self.links.lock().unwrap().get(&guild).filter(|g| g.server.as_ref() == Some(server)).cloned().unwrap_or_default()
    }

    /// Change who's linked, and keep it.
    pub(super) fn with_links<T>(&self, change: impl FnOnce(&mut Links) -> T) -> Result<T, String> {
        let mut all = self.links.lock().unwrap();
        let mut next = all.clone();
        let out = change(&mut next);
        next.retain(|_, g| !g.users.is_empty() || !g.over.is_empty());
        if next != *all {
            self.store.save_links(&next)?;
            *all = next;
        }
        Ok(out)
    }

    /// `link`: a code for somebody on Discord, for Fletcher to DM them.
    pub(super) fn link(&self, l: proto::Link) -> Result<Value, String> {
        let st = self.state();
        let gs = st.guilds.get(&l.guild).ok_or("that guild isn't bridged")?;
        let m = self.client.manifest(&gs.server).ok_or("that server is missing")?;
        let (code, expires) = self.link_codes.lock().unwrap().issue(l.guild, l.guild_name.trim(), l.user, l.user_name.trim(), now_ms());
        let bridge = Some(self.client.name_in(&m.control_group.id, &self.client.me())).filter(|n| n != "You");
        Ok(json!({"code": code, "expires": expires, "name": m.name, "bridge": bridge, "linked": self.guild_links(l.guild, &gs.server).users.contains_key(&l.user)}))
    }

    /// `unlink`: asked on Discord. A code they have out is void too.
    pub(super) async fn unlink(&self, l: proto::Unlink) -> Result<Value, String> {
        let _turn = self.links_turn.lock().await;
        self.link_codes.lock().unwrap().forget(l.guild, l.user);
        let was = self.with_links(|all| all.get_mut(&l.guild).and_then(|g| g.unlink(l.user)))?;
        self.take_back(l.guild).await;
        if let Some(aci) = &was {
            self.write_to(aci, &format!("Your Signal account isn't linked with a Discord account for {} any more: that was ended on Discord. The roles it had from there are taken away.", self.bridged_into(l.guild))).await;
        }
        Ok(json!({"linked": was.is_some()}))
    }

    /// `links`: who's linked in a guild, for Fletcher to look them up.
    pub(super) fn linked(&self, l: proto::Links) -> Result<Value, String> {
        let st = self.state();
        let gs = st.guilds.get(&l.guild).ok_or("that guild isn't bridged")?;
        Ok(json!({"users": self.guild_links(l.guild, &gs.server).users.keys().map(|u| id_str(*u)).collect::<Vec<_>>()}))
    }

    /// What somebody wrote to the bridge's account 1:1, if it's about a
    /// link.
    pub(super) async fn about_a_link(&self, author: &Aci, body: &str) -> Result<(), String> {
        let _turn = self.links_turn.lock().await;
        if body.trim().eq_ignore_ascii_case("unlink") {
            return self.unlink_from_signal(author).await;
        }
        let found = self.link_codes.lock().unwrap().take(author, body, now_ms());
        let w = match found {
            Found::Nothing => return Ok(()),
            Found::Unknown => {
                self.write_to(author, "That's no code I'm waiting for: it may have been used, or there's a newer one. On Discord, `!sigcord-link` gives you another.").await;
                return Ok(());
            }
            Found::RanOut => {
                self.write_to(author, "That code has run out. On Discord, `!sigcord-link` gives you another.").await;
                return Ok(());
            }
            Found::TooMany => {
                self.write_to(author, "That's too many wrong codes. I'll take one from you again in half an hour.").await;
                return Ok(());
            }
            Found::Of(w) => w,
        };
        let server = self.state().guilds.get(&w.guild).map(|g| g.server.clone());
        let Some((server, m)) = server.and_then(|s| self.client.manifest(&s).map(|m| (s, m))) else {
            self.write_to(author, "That Discord server isn't bridged any more.").await;
            return Ok(());
        };
        let (old, other) = self.with_links(|all| {
            let g = all.entry(w.guild).or_default();
            if g.server.as_ref() != Some(&server) {
                *g = GuildLinks { server: Some(server), ..Default::default() };
            }
            g.link(w.user, author)
        })?;
        self.take_back(w.guild).await;
        // Both are told who the other is, so that if it isn't who they think
        // they can end it.
        let member = m.is_member(author);
        let soon = if member { "" } else { " once you're in it" };
        self.write_to(
            author,
            &format!(
                "Your Signal account is linked with the Discord account “{}” of “{}” now. On sigcord, in {}, you have that account's roles{soon}, and of those that come from Discord no others. If that account isn't yours, or somebody else gave you the code, answer: unlink",
                w.user_name, w.guild_name, m.name
            ),
        )
        .await;
        if let Some(old) = old {
            self.write_to(&old, &format!("Your Signal account isn't linked with a Discord account for {} any more: another Signal account took its place. The roles it had from there are taken away.", m.name)).await;
        }
        if let Some(u) = other {
            self.emit("unlinked", json!({"guild": id_str(w.guild), "user": id_str(u), "by": "other"}));
        }
        self.emit("linked", json!({"guild": id_str(w.guild), "user": id_str(w.user), "name": self.client.name_in(&m.control_group.id, author), "server": m.name, "member": member}));
        tracing::info!("bridge: two accounts linked");
        Ok(())
    }

    /// "unlink", 1:1: in every guild, as the message names none.
    async fn unlink_from_signal(&self, author: &Aci) -> Result<(), String> {
        let over: Vec<(u64, u64)> = self.with_links(|all| {
            let theirs: Vec<(u64, u64)> = all.iter().filter_map(|(guild, g)| g.users.iter().find(|(_, a)| *a == author).map(|(u, _)| (*guild, *u))).collect();
            for (guild, user) in &theirs {
                all.get_mut(guild).map(|g| g.unlink(*user));
            }
            theirs
        })?;
        if over.is_empty() {
            if self.link_codes.lock().unwrap().wrong(author, now_ms()) < MOST_TRIES {
                self.write_to(author, "Your Signal account isn't linked with a Discord account.").await;
            }
            return Ok(());
        }
        for (guild, user) in over {
            self.take_back(guild).await;
            self.emit("unlinked", json!({"guild": id_str(guild), "user": id_str(user), "by": "signal"}));
        }
        self.write_to(author, "Your Signal account isn't linked with a Discord account any more. The roles it had from there are taken away.").await;
        Ok(())
    }

    /// Take the roles of links that are over, at once. If that fails, private
    /// channels wait (`gate`), and the next picture does it (`roles`).
    async fn take_back(&self, guild: u64) {
        let st = self.state();
        let Some(gs) = st.guilds.get(&guild).or_else(|| st.left.get(&guild)) else { return };
        let over = self.guild_links(guild, &gs.server).over;
        if over.is_empty() {
            return;
        }
        let none: BTreeMap<RoleId, bool> = gs.roles.given().map(|r| (r.id.clone(), false)).collect();
        let want = BridgeRoles { people: over.iter().map(|a| (a.clone(), none.clone())).collect(), ..Default::default() };
        let done = match self.client.bridge_roles(&gs.server, &want).await {
            Ok(_) => self.taken_back(guild, &over),
            Err(e) => Err(e2s(e)),
        };
        if let Err(e) = done {
            tracing::warn!("bridge: couldn't take roles back: {e}");
        }
    }

    /// Nobody of `over` has a role from their link any more, but who ranks
    /// above the bridge's account, whom it can't change.
    pub(super) fn taken_back(&self, guild: u64, over: &BTreeSet<Aci>) -> Result<(), String> {
        self.with_links(|all| {
            if let Some(g) = all.get_mut(&guild) {
                g.over.retain(|a| !over.contains(a));
            }
        })
    }

    /// Which of the bridge's roles each linked person in the server has.
    pub(super) fn held(&self, guild: u64, gs: &GuildState, m: &Manifest) -> Held {
        let given: BTreeSet<&RoleId> = gs.roles.given().map(|r| &r.id).collect();
        let links = self.guild_links(guild, &gs.server);
        links.users.values().filter_map(|a| m.members.get(a).map(|x| (a.clone(), x.roles.iter().filter(|r| given.contains(r)).cloned().collect()))).collect()
    }

    /// Ask for the picture again when somebody linked isn't as it left them:
    /// new in the server, or given or losing one of the bridge's roles there.
    pub async fn watch_linked(&self) {
        let mut changes = self.client.subscribe();
        loop {
            match changes.recv().await {
                Ok(Change::Servers | Change::Members { .. }) | Err(RecvError::Lagged(_)) => {}
                Ok(_) => continue,
                Err(RecvError::Closed) => return,
            }
            if self.links.lock().unwrap().is_empty() {
                continue;
            }
            // After a change that's being made, rather than amid it.
            let _turn = self.links_turn.lock().await;
            let st = self.state();
            for (guild, gs) in &st.guilds {
                let Some(m) = self.client.manifest(&gs.server) else { continue };
                let now = self.held(*guild, gs, &m);
                let was = self.settled.lock().unwrap().insert(*guild, now.clone());
                if was.is_some_and(|w| w != now) {
                    self.emit("compare", json!({"guild": id_str(*guild)}));
                }
            }
        }
    }

    fn bridged_into(&self, guild: u64) -> String {
        let st = self.state();
        let gs = st.guilds.get(&guild).or_else(|| st.left.get(&guild));
        gs.and_then(|g| self.client.manifest(&g.server)).map_or("a sigcord server".into(), |m| m.name)
    }

    async fn write_to(&self, who: &Aci, text: &str) {
        let Some(dm) = dm_group(who) else { return };
        if let Err(e) = self.client.send_text(&dm, text, None).await {
            tracing::warn!("bridge: couldn't answer somebody 1:1: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANN: u64 = 7;
    const BEA: u64 = 8;

    fn aci(s: &str) -> Aci {
        Aci::new(s)
    }

    fn whose(f: Found) -> Option<u64> {
        match f {
            Found::Of(w) => Some(w.user),
            _ => None,
        }
    }

    #[test]
    fn a_code_is_one_persons_once_for_half_an_hour() {
        let mut c = LinkCodes::default();
        let (ann, until) = c.issue(1, "Guild", ANN, "ann", 1000);
        let (bea, _) = c.issue(1, "Guild", BEA, "bea", 1000);
        assert!(ann != bea && until == 1000 + CODE_FOR_MS);
        let (me, typed) = (aci("me"), ann.to_lowercase().replace('-', " "));
        assert!(c.take(&me, "hello there", 2000) == Found::Nothing);
        assert_eq!(whose(c.take(&me, &format!("my code: {typed}"), 2000)), Some(ANN), "however it's typed");
        assert!(c.take(&me, &ann, 2000) == Found::Unknown, "once");
        let (again, _) = c.issue(1, "Guild", BEA, "bea", 2000);
        assert!(c.take(&me, &bea, 2000) == Found::Unknown, "asked again, the first is void");
        assert!(c.take(&me, &again, 2000 + CODE_FOR_MS) == Found::RanOut);
        let (code, _) = c.issue(1, "Guild", BEA, "bea", 2000);
        c.forget(1, BEA);
        assert!(c.take(&me, &code, 2000) == Found::Unknown);
    }

    #[test]
    fn codes_arent_found_by_trying() {
        let mut c = LinkCodes::default();
        let (code, _) = c.issue(1, "Guild", ANN, "ann", 1000);
        let eve = aci("eve");
        // Many in one message, or run together: not looked at.
        let many = format!("{} {code}", "AAAA-AAAA ".repeat(40));
        assert!(like_codes(&many).is_empty() && c.take(&eve, &many, 2000) == Found::Nothing);
        assert!(like_codes(&format!("AAAA{}", squash(&code))).is_empty());
        for n in 1..MOST_TRIES {
            assert!(c.take(&eve, "AAAA-AAAA", 2000) == Found::Unknown, "{n}");
        }
        assert!(c.take(&eve, "AAAA-AAAA", 2000) == Found::TooMany, "said once");
        assert!(c.take(&eve, "AAAA-AAAA", 2000) == Found::Nothing, "then she's not answered");
        assert!(c.take(&eve, &code, 2000) == Found::Nothing, "nor is the right one taken from her");
        assert_eq!(whose(c.take(&aci("ann"), &code, 2000)), Some(ANN), "which still works");
        let (code, _) = c.issue(1, "Guild", ANN, "ann", 2000 + CODE_FOR_MS);
        assert_eq!(whose(c.take(&eve, &code, 2000 + CODE_FOR_MS)), Some(ANN), "after as long as a code lasts she's heard again");
        // Talking isn't trying.
        for _ in 0..100 {
            assert!(c.take(&aci("bob"), "what's the bridge for, then?", 3000) == Found::Nothing);
        }
        let (code, _) = c.issue(1, "Guild", BEA, "bea", 3000);
        assert_eq!(whose(c.take(&aci("bob"), &code, 3000)), Some(BEA));
    }

    /// One account for one person, both ways; who loses it loses the roles.
    #[test]
    fn a_link_is_one_to_one() {
        let (one, two) = (aci("one"), aci("two"));
        let mut g = GuildLinks::default();
        assert_eq!(g.link(ANN, &one), (None, None));
        assert_eq!(g.link(ANN, &one), (None, None), "the same again");
        assert!(g.over.is_empty());
        assert_eq!(g.link(ANN, &two), (Some(one.clone()), None), "Ann's other account");
        assert_eq!((g.users.clone(), g.over.clone()), ([(ANN, two.clone())].into(), [one.clone()].into()));
        assert_eq!(g.link(BEA, &two), (None, Some(ANN)), "Ann's account was Bea's, after all");
        assert_eq!(g.users, [(BEA, two.clone())].into());
        assert_eq!(g.over, [one.clone(), two.clone()].into(), "and what it had from Ann goes first");
        assert_eq!((g.unlink(BEA), g.unlink(BEA)), (Some(two.clone()), None));
        assert!(g.users.is_empty());
    }
}
