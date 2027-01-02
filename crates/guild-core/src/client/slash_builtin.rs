//! Built-in slash commands (`crate::slash_builtin`), offered and run here.
//! The apps call [`Client::run_command`] for a draft that starts with "/":
//! a built-in one runs here, with the same permission checks and questions
//! as the menus; anything else (a bot's or an app's command, or text that
//! only starts with a slash) is sent as typed, as before. What's left for
//! the app is in [`SlashOutcome`]: a notice, a question to ask first, or
//! something to open.

use super::{CResult, ChannelEdit, Client, ClientError};
use crate::admin_view::{Can, Confirm};
use crate::backend::OutgoingMessage;
use crate::ids::{dm_peer, Aci, GroupId, MessageRef, ServerId};
use crate::manifest::ChannelKind;
use crate::rich::{BodyRange, RangeKind};
use crate::slash_builtin::{self as sb, Builtin, Here, Place};
use crate::views::{CommandHint, CommandView};
use serde::{Deserialize, Serialize};
use crate::{tr, word};

/// What became of a draft given to [`Client::run_command`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SlashOutcome {
    /// A message went (or is going) here: a bot's or an app's command,
    /// text that only starts with "/", or a built-in that posts (/me,
    /// /shrug, …). It shows at once, as a composer's send does.
    Sent { sent_at: u64 },
    /// A typed shortcut did its work (typed_shortcut.rs): it shows in the
    /// chat, so there's nothing to say.
    Acted,
    /// Done; the notice says what happened.
    Done { notice: String },
    /// Ask this first (core's words, as the menus ask); on yes, run the
    /// same draft again with `confirmed`.
    Confirm { confirm: Confirm },
    /// The app opens something.
    Open { open: SlashOpen },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "what", rename_all = "snake_case")]
pub enum SlashOpen {
    /// The chat's invite: a plain group's Add People, or the server's
    /// Invite People.
    Invite,
    /// A chat to go to (a 1:1's id).
    Chat { group: String },
    /// A thread just started.
    Thread { server: String, id: String },
    /// The GIF picker, searching for this.
    Gifs { query: String },
}

/// People an option may name: (id, name).
type People = Vec<(String, String)>;

impl Client {
    /// Where `group` is, for built-in commands, and what we may do there.
    /// None where none are offered (a server's control group, a group we
    /// don't know).
    fn here(&self, group: &GroupId) -> Option<Here> {
        let me = self.me();
        let e = self.inner.engine.lock().unwrap();
        let post = e.posting_hold(group).is_none();
        if dm_peer(group).is_some() {
            return Some(Here { place: Place::Dm, post, ..Default::default() });
        }
        match e.locate(group) {
            Some((s, Some(ch))) => {
                let m = &s.manifest;
                let c = Can::of(m, &me);
                let text = matches!(ch.kind, ChannelKind::Text | ChannelKind::Announcement) && !(ch.forum || ch.media);
                Some(Here {
                    place: Place::Server,
                    post,
                    invite: c.invite,
                    kick: c.kick,
                    ban: c.ban,
                    timeout: c.timeout,
                    threads: text,
                    topic: c.manage_channels,
                    leave: m.owner != me && m.is_member(&me),
                    nick: m.is_member(&me),
                    in_thread: false,
                })
            }
            Some((_, None)) => None,
            None if e.app_group(group) => None,
            None => {
                let info = e.group(group)?;
                let p = crate::plain_group::powers(info, &me);
                info.members.contains(&me).then_some(Here { place: Place::Group, post, invite: p.add, kick: p.admin, topic: p.edit_details, leave: true, ..Default::default() })
            }
        }
    }

    /// The built-in commands offered here that start with `prefix` and
    /// whose names no bot or app here has taken.
    pub(super) fn builtin_views(&self, group: &GroupId, in_thread: bool, prefix: &str, taken: &[String]) -> Vec<CommandView> {
        let Some(h) = self.here(group).map(|h| Here { in_thread, ..h }) else { return vec![] };
        Builtin::ALL
            .into_iter()
            .filter(|b| sb::offered(*b, &h) && b.name().starts_with(prefix) && !taken.iter().any(|t| t == b.name()))
            .map(|b| {
                let (description, options) = sb::spec(b, &h);
                CommandView {
                    name: b.name().into(),
                    description,
                    usage: crate::options::usage(&options),
                    bot_name: "Built-in".into(),
                    kind: "chat".into(),
                    options,
                    access: "Built-in".into(),
                    builtin: true,
                    ..Default::default()
                }
            })
            .collect()
    }

    /// The built-in command `name` here, if it's offered and no bot or app
    /// here answers that name.
    fn builtin_here(&self, group: &GroupId, in_thread: bool, name: &str) -> Option<(Builtin, Here)> {
        let b = Builtin::by_name(name)?;
        let h = Here { in_thread, ..self.here(group)? };
        if !sb::offered(b, &h) || self.commands_at(group, in_thread, name).iter().any(|c| c.name == name && !c.builtin) {
            return None;
        }
        Some((b, h))
    }

    /// Who `b`'s person option may name here, with the names we show.
    fn people_for(&self, b: Builtin, h: &Here, group: &GroupId) -> People {
        let me = self.me();
        let e = self.inner.engine.lock().unwrap();
        let server = e.locate(group).map(|(s, _)| s.manifest.clone());
        let info = e.group(group).cloned();
        let contact = |c: &crate::backend::Contact| (c.aci.0.clone(), crate::admin_view::contact_label(c));
        let mut out: People = match (b, h.place) {
            (Builtin::Invite, Place::Group) => {
                let Some(i) = info else { return vec![] };
                e.contact_list().filter(|c| !i.members.contains(&c.aci) && !i.pending.contains(&c.aci) && !i.requesting.contains(&c.aci)).map(contact).collect()
            }
            (Builtin::Invite, _) => {
                let Some(m) = server else { return vec![] };
                e.contact_list().filter(|c| !m.members.contains_key(&c.aci) && !m.bans.contains(&c.aci)).map(contact).collect()
            }
            (Builtin::Msg, _) => {
                let mut v: People = e.contact_list().map(contact).collect();
                let members: Vec<Aci> = match (&server, &info) {
                    (Some(m), _) => m.members.keys().cloned().collect(),
                    (None, Some(i)) => i.members.iter().cloned().collect(),
                    _ => vec![],
                };
                for a in members {
                    if !v.iter().any(|(x, _)| x == &a.0) {
                        v.push((a.0.clone(), e.display_name(&a, server.as_ref())));
                    }
                }
                v
            }
            (Builtin::Kick, Place::Group) => info.map(|i| i.members.iter().map(|a| (a.0.clone(), e.display_name(a, None))).collect()).unwrap_or_default(),
            (Builtin::Kick | Builtin::Ban | Builtin::Timeout, _) => server.as_ref().map(|m| m.members.keys().map(|a| (a.0.clone(), e.display_name(a, Some(m)))).collect()).unwrap_or_default(),
            _ => vec![],
        };
        out.retain(|(a, _)| a != &me.0);
        out.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
        out
    }

    /// What a built-in command being typed takes, for the hint above the
    /// box (as a bot's command's): its person option offers the people it
    /// may name.
    pub(super) fn builtin_hint(&self, group: &GroupId, in_thread: bool, draft: &str) -> Option<CommandHint> {
        let rest = draft.strip_prefix('/')?;
        let (name, args) = rest.split_once(char::is_whitespace)?;
        let (b, h) = self.builtin_here(group, in_thread, &name.to_lowercase())?;
        let (description, mut opts) = sb::spec(b, &h);
        if opts.is_empty() {
            return None;
        }
        let people = self.people_for(b, &h, group);
        for o in opts.iter_mut().filter(|o| o.kind == crate::options::OptionKind::User) {
            o.suggestions = people.iter().map(|(_, n)| n.clone()).filter(|n| !n.is_empty()).take(crate::options::MAX_SUGGESTIONS).collect();
        }
        let user = |t: &str| sb::find_person(t, &people).map(|(a, n)| (a.to_string(), n.to_string()));
        let look = crate::options::Lookup { user: &user, channel: &|_| None, role: &|_| None };
        let mut hint = crate::options::hint(&opts, args, &look);
        // A name with spaces at the start: read it as one person. Past it,
        // the next option is the one being typed; while it's still being
        // typed, its suggestions stay, and only whether it can go changes.
        if let Some(fixed) = sb::with_leading_person(args, &people) {
            let f = crate::options::hint(&opts, &fixed, &look);
            if fixed.ends_with(char::is_whitespace) || !fixed.ends_with('>') {
                hint = f;
            } else {
                hint.problem = f.problem;
                hint.options = f.options;
            }
        }
        Some(CommandHint { name: b.name().into(), description, app: String::new(), builtin: true, hint })
    }

    /// Send what's typed: a built-in command runs here (the first time, a
    /// hard-to-undo one asks first: run it again with `confirmed`); any
    /// other text goes as [`Client::start_text`] sends it.
    pub async fn run_command(&self, group: &GroupId, text: &str, reply_to: Option<&MessageRef>, confirmed: bool) -> CResult<SlashOutcome> {
        self.run_command_at(group, false, text, reply_to, confirmed).await
    }

    /// [`Client::run_command`], from a thread's composer if `in_thread`:
    /// `reply_to` is then a message in the thread, which puts what's
    /// posted there.
    pub(super) async fn run_command_at(&self, group: &GroupId, in_thread: bool, text: &str, reply_to: Option<&MessageRef>, confirmed: bool) -> CResult<SlashOutcome> {
        let typed = text.trim_start().strip_prefix('/').map(|rest| match rest.split_once(char::is_whitespace) {
            Some((n, a)) => (n.to_lowercase(), a.to_string()),
            None => (rest.to_lowercase(), String::new()),
        });
        let Some(((b, h), args)) = typed.and_then(|(n, a)| Some((self.builtin_here(group, in_thread, &n)?, a))) else {
            return Ok(SlashOutcome::Sent { sent_at: self.start_text(group, text, reply_to).await? });
        };
        let (_, opts) = sb::spec(b, &h);
        let people = self.people_for(b, &h, group);
        let args = sb::with_leading_person(&args, &people).unwrap_or(args);
        // The lookup isn't Send: gone before anything is awaited.
        let parsed = {
            let user = |t: &str| sb::find_person(t, &people).map(|(a, n)| (a.to_string(), n.to_string()));
            let look = crate::options::Lookup { user: &user, channel: &|_| None, role: &|_| None };
            crate::options::parse(&opts, &args, &look).map_err(|e| ClientError::said(|| crate::lang::because(&format!("/{}", b.name()), &e)))?
        };
        let value = |k: &str| parsed.values.get(k).cloned().unwrap_or_default();
        let label = |k: &str| parsed.labels.get(k).cloned().unwrap_or_default();
        let who = || Aci(value("who"));
        let done = |notice: String| Ok(SlashOutcome::Done { notice });
        let server = self.server_of_group(group);
        let sid = || server.clone().ok_or(ClientError::NoServer);
        match b {
            Builtin::Me | Builtin::Spoiler | Builtin::Shrug | Builtin::Tableflip | Builtin::Unflip => {
                Ok(SlashOutcome::Sent { sent_at: self.post_builtin(group, b, &value("message"), reply_to).await? })
            }
            Builtin::Giphy => {
                if !self.gif_search_on() {
                    return Err(ClientError::Invalid(word!("GIF search is off. Turn it on with a GIPHY key in Settings.").into()));
                }
                Ok(SlashOutcome::Open { open: SlashOpen::Gifs { query: value("search") } })
            }
            Builtin::Msg => {
                let dm = self.open_dm(&who())?;
                let message = value("message");
                if !message.trim().is_empty() {
                    self.start_text(&dm, &message, None).await?;
                }
                Ok(SlashOutcome::Open { open: SlashOpen::Chat { group: dm.to_base64() } })
            }
            Builtin::Invite if value("who").is_empty() => Ok(SlashOutcome::Open { open: SlashOpen::Invite }),
            Builtin::Invite if h.place == Place::Group => done(self.add_to_group(group, &[who()]).await?),
            Builtin::Invite => {
                let sid = sid()?;
                self.invite(&sid, &who(), true).await?;
                done(tr!("Invited {name} to {server}.", name = label("who"), server = self.server_name(&sid)))
            }
            Builtin::Nick => {
                let nick = value("nickname");
                self.set_nickname(&sid()?, Some(nick.clone()).filter(|n| !n.trim().is_empty())).await?;
                done(if nick.trim().is_empty() { tr!("Your nickname here is cleared.").into() } else { tr!("Your nickname here is now {nickname}.", nickname = nick.trim()) })
            }
            Builtin::Leave if h.place == Place::Group => {
                let v = self.plain_group(group)?;
                if !v.leave_first.is_empty() {
                    return Err(ClientError::Invalid(v.leave_first.into()));
                }
                if !confirmed {
                    return Ok(SlashOutcome::Confirm { confirm: v.leave });
                }
                self.leave_plain_group(group).await?;
                done(if v.title.is_empty() { tr!("You left the group.").into() } else { tr!("You left {name}.", in "a server or a group", name = v.title) })
            }
            Builtin::Leave => {
                let sid = sid()?;
                let name = self.server_name(&sid);
                if !confirmed {
                    return Ok(SlashOutcome::Confirm { confirm: crate::asks::leave_server_confirm(&name) });
                }
                self.leave_server(&sid).await?;
                done(tr!("You left {name}.", in "a server or a group"))
            }
            Builtin::Kick if h.place == Place::Group => {
                let name = label("who");
                let group_name = self.plain_group(group)?.title;
                if !confirmed {
                    return Ok(SlashOutcome::Confirm { confirm: crate::asks::remove_from_group_confirm(&name, &group_name) });
                }
                self.remove_from_group(group, &who()).await?;
                done(tr!("Removed {name} from {group}.", group = group_name))
            }
            Builtin::Kick | Builtin::Ban => {
                let sid = sid()?;
                let (who, name) = (who(), label("who"));
                let may = self.member_actions(&sid, &who);
                let ask = if b == Builtin::Kick { may.kick_confirm } else { may.ban_confirm };
                let Some(ask) = ask else {
                    return Err(ClientError::said(|| {
                        if b == Builtin::Kick {
                            tr!("You can't kick {name}: they rank at or above you, or it's you.")
                        } else {
                            tr!("You can't ban {name}: they rank at or above you, or it's you.")
                        }
                    }));
                };
                if !confirmed {
                    // The reason was typed with the command.
                    return Ok(SlashOutcome::Confirm { confirm: Confirm { reason: None, ..ask } });
                }
                let reason = value("reason");
                if b == Builtin::Kick {
                    self.kick_with_reason(&sid, &who, &reason).await?;
                    done(tr!("Kicked {name}."))
                } else {
                    self.ban_with_reason(&sid, &who, &reason).await?;
                    done(tr!("Banned {name}."))
                }
            }
            Builtin::Timeout => {
                let sid = sid()?;
                let (who, name) = (who(), label("who"));
                if !self.member_actions(&sid, &who).timeout {
                    return Err(ClientError::said(|| tr!("You can't time out {name}: they rank at or above you, or it's you.")));
                }
                let (_, secs, words) = sb::TIMEOUTS.iter().find(|t| t.0 == value("duration")).copied().unwrap_or(sb::TIMEOUTS[0]);
                self.timeout_with_reason(&sid, &who, Some(crate::ids::now_ms() + secs * 1000), &value("reason")).await?;
                done(tr!("Timed out {name} for {time}.", time = words))
            }
            Builtin::Thread => {
                let sid = sid()?;
                let name = value("name").trim().to_string();
                let sent_at = self.start_text(group, &format!("**{name}**"), None).await?;
                let root = MessageRef { group: *group, author: self.me(), sent_at };
                let id = self.create_thread(&root, &name).await?;
                Ok(SlashOutcome::Open { open: SlashOpen::Thread { server: sid.0, id } })
            }
            Builtin::Topic if h.place == Place::Group => {
                let text = value("text");
                self.edit_group_details(group, None, Some(&text)).await?;
                let title = self.plain_group(group).map(|v| v.title).unwrap_or_default();
                done(if text.trim().is_empty() { tr!("Cleared {group}'s description.", group = title) } else { tr!("Changed {group}'s description.", group = title) })
            }
            Builtin::Topic => {
                let sid = sid()?;
                let (channel, name) = {
                    let e = self.inner.engine.lock().unwrap();
                    let (_, ch) = e.locate(group).ok_or(ClientError::NoServer)?;
                    let ch = ch.ok_or(ClientError::NoServer)?;
                    (ch.id.clone(), ch.name.clone())
                };
                let text = value("text").trim().to_string();
                let cleared = text.is_empty();
                self.edit_channel(&sid, &channel, ChannelEdit { topic: Some(text), ..Default::default() }).await?;
                done(if cleared { tr!("Cleared #{channel}'s topic.", channel = name) } else { tr!("Changed #{channel}'s topic.", channel = name) })
            }
        }
    }

    /// /me, /spoiler and the kaomoji ones: what was typed, formatted as
    /// any message is (mentions, **bold**, :emoji:), then styled whole or
    /// with Discord's ¯\_(ツ)_/¯ after it, which isn't read as formatting.
    /// Queued as a composer's send is, to retry if it fails.
    async fn post_builtin(&self, group: &GroupId, b: Builtin, typed: &str, reply_to: Option<&MessageRef>) -> CResult<u64> {
        self.may_post(group)?;
        self.posts_only(group, false, reply_to.is_some())?;
        let (mut body, mut ranges) = self.prepare_text(group, typed, true)?;
        match b.kaomoji() {
            Some(k) => {
                if !body.is_empty() {
                    body.push(' ');
                }
                body.push_str(k);
            }
            None => {
                if body.trim().is_empty() {
                    return Err(ClientError::said(|| tr!("/{command}: message is needed", in "what a command that posts still wants; message is the name of its option", command = b.name())));
                }
                let kind = if b == Builtin::Me { RangeKind::Italic } else { RangeKind::Spoiler };
                ranges.push(BodyRange { start: 0, length: body.encode_utf16().count() as u32, kind });
                ranges.sort_by_key(|r| (r.start, r.length));
            }
        }
        let quote = reply_to.map(|r| self.quote_of(group, r)).transpose()?;
        let msg = self.with_timer(group, OutgoingMessage { body, ranges, quote, ..Default::default() });
        self.slowmode_queued(group)?;
        self.note_text(group, &msg.body);
        Ok(self.queue_send(group, msg, vec![]).0)
    }

    fn server_name(&self, sid: &ServerId) -> String {
        self.manifest(sid).map(|m| m.name).unwrap_or_else(|| tr!("the server", in "one we don't have, in the middle of a sentence").into())
    }
}

#[cfg(test)]
mod tests {
    /// The desktop runs it on another thread.
    #[allow(dead_code)]
    fn runs_on_any_thread(c: &super::Client, g: &super::GroupId) {
        fn send<T: Send>(_: T) {}
        send(c.run_command(g, "/kick x", None, false));
    }
}
