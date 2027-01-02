//! Reports to a server's moderators (Discord's "Report message" and
//! "Report member"; see DESIGN.md, Reporting). Discord's go to Discord's
//! Trust & Safety team. There is no company behind a sigcord server, so ours
//! go to the people who run it: members who can kick, ban or time out.
//!
//! A report is one of our apps' payloads ([`crate::backend::Backend::
//! send_app_payload`]): it rides in a 1:1 NullMessage's padding to each
//! moderator's devices, end to end encrypted by Signal. Signal's apps drop
//! NullMessages unseen, so official Signal shows nothing, and no one else
//! gets a copy: not the channel, not the control group, not Signal (which
//! sees only an encrypted 1:1 message), not sigcord's developers.
//!
//! ```text
//! "sgrpt1" | length (u16, big-endian) | JSON | zero bytes up to a bucket
//! ```
//!
//! The receiving app checks every report against its own copy of the
//! manifest: it keeps one only while it is a moderator there itself, only
//! from a member, and only about a channel it may read.

use crate::ids::*;
use crate::manifest::{Channel, Manifest, Permissions};
use crate::lang::Word;
use crate::{lang, tr, tr_n, word};
use serde::{Deserialize, Serialize};

/// The most GUIDs one report names: Signal's server takes three (Signal
/// Desktop's `getMessageServerGuidsForSpam`, Android's `ReportSpamJob`).
pub const MAX_GUIDS: usize = 3;

pub const MAGIC: &[u8; 6] = b"sgrpt1";
/// Payload sizes: a report is padded to one, so its size says little
/// about its note.
const BUCKETS: [usize; 3] = [1024, 4096, 16384];
/// The longest note a reporter can add (characters).
pub const MAX_NOTE: usize = 500;
/// The most of the message's text a report quotes (characters).
pub const MAX_QUOTE: usize = 1000;
/// Reports a moderator's app keeps (resolved ones go first).
pub const KEEP: usize = 500;
/// Open reports one person may have with one moderator in one server: a
/// flood stops there.
pub const MAX_OPEN_FROM_ONE: usize = 20;
/// Reports one person may send a minute (each goes to every moderator).
pub const MAX_PER_MINUTE: usize = 5;

/// Why something is reported: Discord's choices, in plain words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    Spam,
    Harassment,
    Hate,
    /// Sexual content involving a minor: the reporter is also pointed to
    /// the authorities ([`MINOR_SAFETY`]).
    MinorSafety,
    SelfHarm,
    Violence,
    Other,
}

impl Reason {
    pub const ALL: [Reason; 7] =
        [Reason::Spam, Reason::Harassment, Reason::Hate, Reason::MinorSafety, Reason::SelfHarm, Reason::Violence, Reason::Other];

    pub fn id(self) -> &'static str {
        match self {
            Reason::Spam => "spam",
            Reason::Harassment => "harassment",
            Reason::Hate => "hate",
            Reason::MinorSafety => "minor_safety",
            Reason::SelfHarm => "self_harm",
            Reason::Violence => "violence",
            Reason::Other => "other",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Reason::Spam => tr!("Spam or scam", in "a reason to report something to a server's moderators"),
            Reason::Harassment => tr!("Harassment or bullying", in "a reason to report something to a server's moderators"),
            Reason::Hate => tr!("Hate speech", in "a reason to report something to a server's moderators"),
            Reason::MinorSafety => tr!("Sexual content involving a minor", in "a reason to report something to a server's moderators"),
            Reason::SelfHarm => tr!("Self-harm or suicide", in "a reason to report something to a server's moderators"),
            Reason::Violence => tr!("Violence or threats", in "a reason to report something to a server's moderators"),
            Reason::Other => tr!("Something else", in "a reason to report something to a server's moderators"),
        }
    }

    pub fn parse(s: &str) -> Option<Reason> {
        Reason::ALL.into_iter().find(|r| r.id() == s)
    }
}

/// Shown with "Sexual content involving a minor", to the reporter and to
/// the moderators: a server's moderators can remove it, but only the
/// authorities can help a child. Links are text, to copy.
// For translators: NCMEC's CyberTipline, report.cybertip.org, the number and
// inhope.org stay as they are. "Report spam" is a button in Signal's own app.
pub const MINOR_SAFETY: Word = word!("If a child is in danger right now, call your local emergency number. \
Report child sexual abuse material to NCMEC's CyberTipline (report.cybertip.org, or 1-800-843-5678 in the US) \
or, outside the US, to a hotline listed at inhope.org. \
Don't save, screenshot or forward the content. \
You can also report the account to Signal: Report spam in your 1:1 chat with them, or support.signal.org.");

/// Self-harm reports point the reporter to help too.
// For translators: if your country has such a line, findahelpline.com has it:
// 988 is the one in the US.
pub const SELF_HARM: Word = word!("If someone may be about to hurt themselves, call your local emergency number. \
In the US you can call or text 988; elsewhere, findahelpline.com lists free, confidential lines.");

/// What a message report is about.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportedMessage {
    pub group: GroupId,
    pub sent_at: u64,
    pub channel: ChannelId,
    /// Its text, as the reporter's app had it (cut to [`MAX_QUOTE`]).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub quote: String,
    /// How many files it carried. Files themselves never go.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub files: u32,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// A report, as sent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    /// 16 hex characters, the reporter's.
    pub id: String,
    pub server: ServerId,
    pub reason: Reason,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// Who is reported (a message report: its author).
    pub member: Aci,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<ReportedMessage>,
    pub at: u64,
    /// Every moderator it went to, so one's action reaches the rest.
    #[serde(default)]
    pub to: Vec<Aci>,
}

/// What a moderator did about a report.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Dismissed,
    Deleted,
    TimedOut,
    Kicked,
    Banned,
}

impl Action {
    pub const ALL: [Action; 5] = [Action::Deleted, Action::TimedOut, Action::Kicked, Action::Banned, Action::Dismissed];

    pub fn id(self) -> &'static str {
        match self {
            Action::Dismissed => "dismissed",
            Action::Deleted => "deleted",
            Action::TimedOut => "timed_out",
            Action::Kicked => "kicked",
            Action::Banned => "banned",
        }
    }

    pub fn parse(s: &str) -> Option<Action> {
        Action::ALL.into_iter().find(|a| a.id() == s)
    }

    /// The button.
    pub fn verb(self) -> &'static str {
        match self {
            Action::Dismissed => tr!("Dismiss", in "a button: nothing is done about a report"),
            Action::Deleted => tr!("Delete message", in "a button in a report: deletes the message it's about"),
            Action::TimedOut => tr!("Time out", in "a button in a report: they can't write for an hour"),
            Action::Kicked => tr!("Kick", in "a button: takes somebody out of a server; they can come back"),
            Action::Banned => tr!("Ban", in "a button: takes somebody out of a server; they can't come back"),
        }
    }

    /// What happened, and who did it.
    pub fn done_by(self, name: &str) -> String {
        match self {
            Action::Dismissed => tr!("Dismissed by {name}", in "a report"),
            Action::Deleted => tr!("Message deleted by {name}", in "what was done about a report"),
            Action::TimedOut => tr!("Timed out by {name}", in "what was done about somebody who was reported"),
            Action::Kicked => tr!("Kicked by {name}", in "what was done about somebody who was reported"),
            Action::Banned => tr!("Banned by {name}", in "what was done about somebody who was reported"),
        }
    }

    /// The button in a report that does it, as a screen reader says it: with
    /// whom it's about, as there's one in each report. The time out is the
    /// button's, an hour.
    pub fn spoken(self, name: &str) -> String {
        match self {
            Action::Dismissed => tr!("Dismiss, {name}", in "a button in a report about somebody, as a screen reader says it"),
            Action::Deleted => tr!("Delete message, {name}", in "a button in a report about somebody, as a screen reader says it"),
            Action::TimedOut => tr!("Time out 1 hour, {name}", in "a button in a report about somebody, as a screen reader says it: they can't write for an hour"),
            Action::Kicked => tr!("Kick, {name}", in "a button in a report about somebody, as a screen reader says it"),
            Action::Banned => tr!("Ban, {name}", in "a button in a report about somebody, as a screen reader says it"),
        }
    }
}

/// What travels.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "t")]
pub enum Payload {
    /// A member's report, to a moderator.
    #[serde(rename = "r")]
    Report(Report),
    /// A moderator dealt with report `id`: to the other moderators it went
    /// to, and their own other devices.
    #[serde(rename = "x")]
    Resolved { server: ServerId, id: String, action: Action, at: u64 },
}

/// The bytes for one payload, padded to a bucket.
pub fn encode(p: &Payload) -> Vec<u8> {
    let json = serde_json::to_vec(p).expect("reports serialise");
    let len = json.len().min(u16::MAX as usize);
    let mut out = MAGIC.to_vec();
    out.extend_from_slice(&(len as u16).to_be_bytes());
    out.extend_from_slice(&json[..len]);
    let bucket = BUCKETS.iter().copied().find(|b| *b >= out.len()).unwrap_or(out.len());
    out.resize(bucket, 0);
    out
}

/// A payload, if these bytes are one.
pub fn decode(bytes: &[u8]) -> Option<Payload> {
    let rest = bytes.strip_prefix(MAGIC.as_slice())?;
    let len = u16::from_be_bytes([*rest.first()?, *rest.get(1)?]) as usize;
    serde_json::from_slice(rest.get(2..2 + len)?).ok()
}

pub fn is_report(bytes: &[u8]) -> bool {
    bytes.starts_with(MAGIC)
}

/// A new report id.
pub fn new_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..16].to_string()
}

/// Can `who` deal with reports in this server: kick, ban or time out?
pub fn is_moderator(m: &Manifest, who: &Aci) -> bool {
    if !m.is_member(who) && who != &m.owner {
        return false;
    }
    let p = m.permissions_of(who);
    [Permissions::KICK_MEMBERS, Permissions::BAN_MEMBERS, Permissions::MODERATE_MEMBERS].iter().any(|x| p.contains(*x))
}

/// Who a report goes to: moderators who use sigcord (official-Signal-only
/// members can't read our payloads) and may read `channel`, if it's about
/// a message there. Never the reporter or the reported.
pub fn moderators(m: &Manifest, channel: Option<&Channel>, reporter: &Aci, reported: &Aci) -> (Vec<Aci>, usize) {
    let mut ours = vec![];
    let mut official = 0;
    let mut everyone: Vec<&Aci> = m.members.keys().collect();
    if !m.members.contains_key(&m.owner) {
        everyone.push(&m.owner);
    }
    for a in everyone {
        if a == reporter || a == reported || !is_moderator(m, a) || channel.is_some_and(|c| !m.can_view(a, c) && a != &m.owner) {
            continue;
        }
        if m.members.get(a).map(|x| x.sync).unwrap_or(true) {
            ours.push(a.clone());
        } else {
            official += 1;
        }
    }
    ours.sort();
    (ours, official)
}

/// May `me` act on `member` with `perm`: holding it, and ranking above
/// them (as the manifest's rules require; the owner can't be acted on).
pub fn may_act(m: &Manifest, me: &Aci, member: &Aci, perm: Permissions) -> bool {
    member != &m.owner && member != me && m.permissions_of(me).contains(perm) && m.top_position(me) > m.top_position(member)
}

/// Who a report will reach, said plainly before it's sent.
pub fn audience_text(names: &[String], server: &str, official: usize, about_message: bool) -> String {
    // English writes a name that ends in "s" its own way.
    let s = server.ends_with('s');
    let mut says = vec![];
    if names.is_empty() {
        says.push(if s {
            tr!("None of {server}' moderators uses sigcord, so a report would reach no one.")
        } else {
            tr!("None of {server}'s moderators uses sigcord, so a report would reach no one.")
        });
        if official > 0 {
            says.push(tr!("Its moderators use Signal's own app, which can't receive reports.").into());
        }
        says.push(tr!("You can still block them, or leave the server.").into());
        return crate::lang::sentences(says);
    }
    let names = crate::lang::list(names);
    says.push(if s { tr!("Goes to {server}' moderators: {names}.") } else { tr!("Goes to {server}'s moderators: {names}.") });
    says.push(
        if about_message {
            tr!("They'll see the message, your reason and note, and that you sent it.")
        } else {
            tr!("They'll see who you reported, your reason and note, and that you sent it.")
        }
        .into(),
    );
    says.push(tr!("No one else gets it: not the channel, not Signal, not sigcord's developers.").into());
    if official > 0 {
        says.push(tr_n!(official, "({official} other moderator uses only Signal's app and won't get it.)", "({official} other moderators use only Signal's app and won't get it.)"));
    }
    crate::lang::sentences(says)
}

/// Cut text to `max` characters.
pub fn cut(s: &str, max: usize) -> String {
    s.trim().chars().take(max).collect()
}

/// A report in a moderator's inbox.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub report: Report,
    pub from: Aci,
    pub received_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved: Option<Resolution>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resolution {
    pub by: Aci,
    pub action: Action,
    pub at: u64,
}

/// Why a report wasn't kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    WrongServer,
    NotModerator,
    NotForUs,
    NotMember,
    OwnReport,
    NoChannel,
    CantRead,
    Flood,
}

/// A moderator's reports, every server's, kept in reports.json.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inbox {
    #[serde(default)]
    pub entries: Vec<Entry>,
    /// When we sent our last reports (for [`MAX_PER_MINUTE`]); not kept.
    #[serde(skip)]
    pub sent: Vec<u64>,
}

impl Inbox {
    /// Keep a report `from` sent us, if it may be kept: true when it's new.
    pub fn take(&mut self, m: &Manifest, me: &Aci, from: &Aci, mut r: Report, now: u64) -> Result<bool, Refused> {
        if r.server != m.server_id {
            return Err(Refused::WrongServer);
        }
        if !is_moderator(m, me) {
            return Err(Refused::NotModerator);
        }
        if !r.to.contains(me) {
            return Err(Refused::NotForUs);
        }
        if !m.is_member(from) {
            return Err(Refused::NotMember);
        }
        if from == &r.member {
            return Err(Refused::OwnReport);
        }
        if let Some(msg) = &r.message {
            let ch = m.channel(&msg.channel).filter(|c| c.group.id == msg.group).ok_or(Refused::NoChannel)?;
            if !m.can_view(me, ch) && me != &m.owner {
                return Err(Refused::CantRead);
            }
        }
        if self.entries.iter().any(|e| &e.from == from && e.report.id == r.id && e.report.server == r.server) {
            return Ok(false);
        }
        let open = self.entries.iter().filter(|e| &e.from == from && e.report.server == r.server && e.resolved.is_none()).count();
        if open >= MAX_OPEN_FROM_ONE {
            return Err(Refused::Flood);
        }
        r.note = cut(&r.note, MAX_NOTE);
        if let Some(msg) = &mut r.message {
            msg.quote = cut(&msg.quote, MAX_QUOTE);
        }
        r.to.truncate(200);
        self.entries.push(Entry { report: r, from: from.clone(), received_at: now, resolved: None });
        self.trim();
        Ok(true)
    }

    /// A moderator dealt with a report: true if that changed it. The first
    /// word stands (two moderators acting at once both act, and the first
    /// one heard is shown).
    pub fn resolve(&mut self, m: &Manifest, by: &Aci, id: &str, action: Action, at: u64) -> bool {
        if !is_moderator(m, by) {
            return false;
        }
        match self.entries.iter_mut().find(|e| e.report.server == m.server_id && e.report.id == id) {
            Some(e) if e.resolved.is_none() => {
                e.resolved = Some(Resolution { by: by.clone(), action, at });
                true
            }
            _ => false,
        }
    }

    pub fn get(&self, server: &ServerId, id: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| &e.report.server == server && e.report.id == id)
    }

    /// A server's reports: open ones first, each newest first.
    pub fn for_server(&self, server: &ServerId) -> Vec<&Entry> {
        let mut v: Vec<&Entry> = self.entries.iter().filter(|e| &e.report.server == server).collect();
        v.sort_by(|a, b| a.resolved.is_some().cmp(&b.resolved.is_some()).then(b.received_at.cmp(&a.received_at)));
        v
    }

    pub fn open(&self, server: &ServerId) -> usize {
        self.entries.iter().filter(|e| &e.report.server == server && e.resolved.is_none()).count()
    }

    /// Room for another report of ours just now?
    pub fn may_send(&mut self, now: u64) -> bool {
        self.sent.retain(|t| now.saturating_sub(*t) < 60_000);
        self.sent.len() < MAX_PER_MINUTE
    }

    fn trim(&mut self) {
        while self.entries.len() > KEEP {
            let i = self.entries.iter().position(|e| e.resolved.is_some()).unwrap_or(0);
            self.entries.remove(i);
        }
    }
}

/// A reason, for the report form.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReasonView {
    pub id: String,
    pub label: String,
}

pub fn reasons() -> Vec<ReasonView> {
    Reason::ALL.iter().map(|r| ReasonView { id: r.id().into(), label: r.label().into() }).collect()
}

/// Who a report would reach, for the form.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportAudience {
    /// Their names, as this server shows them.
    pub moderators: Vec<String>,
    /// Moderators on Signal's own app, who can't get it.
    pub official_only: usize,
    /// Who will see it, in words.
    pub text: String,
    /// False when it would reach no one.
    pub can_send: bool,
    pub reasons: Vec<ReasonView>,
    /// For "Sexual content involving a minor" ([`MINOR_SAFETY`]).
    pub minor_safety: String,
    /// For "Self-harm or suicide" ([`SELF_HARM`]).
    pub self_harm: String,
    /// Who's reported, and the message's text if it's a message.
    pub member_name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub quote: String,
    /// The form's title: "Report Message", or "Report Ada" about a member
    /// (`report_words::title`).
    #[serde(default)]
    pub title: String,
}

/// What sending did.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportSent {
    pub moderators: usize,
    pub text: String,
}

/// A report as a moderator sees it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportView {
    pub id: String,
    pub server: String,
    pub reason: String,
    pub reason_label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    pub reporter: String,
    pub reporter_name: String,
    pub member: String,
    pub member_name: String,
    /// "#general", for a message report.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
    /// Where to jump: the channel's group (base64) and the message's time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sent_at: Option<u64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub quote: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub files: u32,
    /// We hold the message and it's still there (jump and delete work).
    pub message_here: bool,
    pub at: u64,
    /// "Dismissed by Ada", once dealt with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    /// What we may do about it now (none once dealt with), in order.
    pub actions: Vec<ReportAction>,
    /// The help text for its reason, if it has one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub help: String,
}

/// Something a moderator may do about a report: its button, and the
/// question before it, the same on every app.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportAction {
    /// An [`Action`]'s id, for `act_on_report`.
    pub id: String,
    pub label: String,
    /// How a screen reader says the button: "Kick, Linus".
    #[serde(default)]
    pub spoken: String,
    /// Asked first; None does it at once (Dismiss). Kick's and Ban's are
    /// the member menu's, and with Time Out's they carry the Reason field
    /// the change takes to the audit log (`ManifestDelta::reason`).
    /// Deleting a message has none: nothing carries one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm: Option<crate::confirm::Confirm>,
}

/// Who Signal's "Report spam" would report in a chat (see DESIGN.md,
/// Reporting): the other person in a 1:1, whoever added us in a group.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpamTarget {
    pub who: String,
    pub name: String,
    /// How many of their messages the report would name (at most 3).
    pub messages: usize,
    pub group: bool,
    /// What Signal gets, in words.
    pub text: String,
}

/// What "Report spam" did.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpamReported {
    pub reported: usize,
    pub blocked: bool,
    pub text: String,
}

pub fn spam_text(name: &str, messages: usize, group: bool) -> String {
    let who = if group {
        tr!("Signal will be told that {name}, who added you to this group, may be sending spam.")
    } else {
        tr!("Signal will be told that {name} may be sending spam.")
    };
    let what = match messages {
        0 => tr!("Signal gets their account (this device kept no message IDs to name), never what was said: Signal can't read your chats.").into(),
        1 => tr!("Signal gets their account and the ID Signal gave their last message, never what was said: Signal can't read your chats.").into(),
        n => tr_n!(n, "Signal gets their account and the IDs Signal gave their last {n} messages, never what was said: Signal can't read your chats."),
    };
    lang::sentences([who, what])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::{Member, Role, Visibility};

    fn report(id: &str, member: &Aci, to: &[&Aci]) -> Report {
        Report {
            id: id.into(),
            server: ServerId("s".into()),
            reason: Reason::Spam,
            note: String::new(),
            member: member.clone(),
            message: None,
            at: 1,
            to: to.iter().map(|a| (*a).clone()).collect(),
        }
    }

    /// Owner Oz; Mo a moderator (kick); Al and Bo members; Of an
    /// official-app moderator. #mods is Moderator-only.
    fn server() -> (Manifest, [Aci; 5]) {
        let [oz, mo, al, bo, of] = ["oz", "mo", "al", "bo", "of"].map(Aci::new);
        let mut m = Manifest::new("Owls", oz.clone(), GroupRef { id: GroupId([1; 32]), master_key: None });
        m.server_id = ServerId("s".into());
        let modr = crate::ids::RoleId("mod".into());
        m.roles.push(Role { id: modr.clone(), name: "Moderator".into(), color: 0, emoji: None, position: 5, permissions: Permissions::KICK_MEMBERS, hoist: false, mentionable: false });
        for a in [&oz, &al, &bo] {
            m.members.insert(a.clone(), Member { sync: true, ..Default::default() });
        }
        m.members.insert(mo.clone(), Member { sync: true, roles: [modr.clone()].into(), ..Default::default() });
        m.members.insert(of.clone(), Member { sync: false, roles: [modr.clone()].into(), ..Default::default() });
        m.channels.push_back(Channel {
            id: ChannelId("mods".into()),
            group: GroupRef { id: GroupId([9; 32]), master_key: None },
            name: "mods".into(),
            topic: String::new(),
            category: None,
            position: 0,
            kind: crate::manifest::ChannelKind::Text,
            visibility: Visibility::Roles([crate::ids::RoleId("nobody".into())].into()),
            opt_in: false,
            slowmode: 0,
            forum: false,
            media: false,
            age_restricted: false,
            tags: vec![],
            overrides: vec![],
        });
        (m, [oz, mo, al, bo, of])
    }

    #[test]
    fn bytes_round_trip_and_hide_their_size() {
        let p = Payload::Report(Report { note: "x".repeat(300), ..report("0123456789abcdef", &Aci::new("bo"), &[&Aci::new("mo")]) });
        let b = encode(&p);
        assert!(crate::backend::is_app_payload(&b));
        assert_eq!(b.len(), 1024);
        assert_eq!(decode(&b), Some(p));
        let r = Payload::Resolved { server: ServerId("s".into()), id: "x".into(), action: Action::Banned, at: 3 };
        assert_eq!(decode(&encode(&r)), Some(r));
        assert_eq!(decode(b"sgrpt1\x00\x05{bad}"), None);
        assert_eq!(decode(b"sgloc1"), None);
    }

    #[test]
    fn moderators_who_use_sigcord_and_can_read_the_channel() {
        let (m, [oz, mo, al, bo, _of]) = server();
        assert!(is_moderator(&m, &oz) && is_moderator(&m, &mo) && !is_moderator(&m, &al));
        // Al reports Bo: the owner and Mo; Of is on Signal's app.
        assert_eq!(moderators(&m, None, &al, &bo), (vec![mo.clone(), oz.clone()], 1));
        // Mo reports Bo: not to Mo themselves.
        assert_eq!(moderators(&m, None, &mo, &bo).0, vec![oz.clone()]);
        // Al reports Mo: never to the reported.
        assert_eq!(moderators(&m, None, &al, &mo).0, vec![oz.clone()]);
        // A channel only the owner can read.
        let mods = m.channel(&ChannelId("mods".into())).unwrap().clone();
        assert_eq!(moderators(&m, Some(&mods), &al, &bo).0, vec![oz.clone()]);
    }

    #[test]
    fn only_a_moderator_keeps_a_report_and_only_from_a_member() {
        let (m, [oz, mo, al, bo, _]) = server();
        let mut inbox = Inbox::default();
        let r = report("r1", &bo, &[&mo, &oz]);
        assert_eq!(inbox.take(&m, &al, &al, r.clone(), 5), Err(Refused::NotModerator), "Al isn't a moderator");
        assert_eq!(inbox.take(&m, &mo, &Aci::new("stranger"), r.clone(), 5), Err(Refused::NotMember));
        assert_eq!(inbox.take(&m, &mo, &bo, r.clone(), 5), Err(Refused::OwnReport));
        assert_eq!(inbox.take(&m, &mo, &al, report("r2", &bo, &[&oz]), 5), Err(Refused::NotForUs));
        assert_eq!(inbox.take(&m, &mo, &al, r.clone(), 5), Ok(true));
        assert_eq!(inbox.take(&m, &mo, &al, r.clone(), 6), Ok(false), "once");
        assert_eq!(inbox.open(&ServerId("s".into())), 1);
        // About a channel Mo can't read: not kept.
        let mut hidden = report("r3", &bo, &[&mo]);
        hidden.message = Some(ReportedMessage { group: GroupId([9; 32]), sent_at: 1, channel: ChannelId("mods".into()), quote: "hi".into(), files: 0 });
        assert_eq!(inbox.take(&m, &mo, &al, hidden, 5), Err(Refused::CantRead));
        // Only a moderator resolves it; the first word stands.
        assert!(!inbox.resolve(&m, &al, "r1", Action::Dismissed, 7));
        assert!(inbox.resolve(&m, &oz, "r1", Action::Kicked, 7));
        assert!(!inbox.resolve(&m, &mo, "r1", Action::Dismissed, 8));
        assert_eq!(inbox.get(&ServerId("s".into()), "r1").unwrap().resolved.as_ref().unwrap().action, Action::Kicked);
        assert_eq!(inbox.open(&ServerId("s".into())), 0);
    }

    #[test]
    fn a_flood_stops_and_long_text_is_cut() {
        let (m, [oz, mo, al, bo, _]) = server();
        let mut inbox = Inbox::default();
        for i in 0..MAX_OPEN_FROM_ONE {
            let mut r = report(&format!("r{i}"), &bo, &[&mo, &oz]);
            r.note = "n".repeat(MAX_NOTE * 2);
            assert_eq!(inbox.take(&m, &mo, &al, r, i as u64), Ok(true));
        }
        assert_eq!(inbox.take(&m, &mo, &al, report("more", &bo, &[&mo]), 99), Err(Refused::Flood));
        assert!(inbox.entries.iter().all(|e| e.report.note.chars().count() == MAX_NOTE));
        assert!((0..MAX_PER_MINUTE).all(|i| {
            let ok = inbox.may_send(1000 + i as u64);
            inbox.sent.push(1000 + i as u64);
            ok
        }));
        assert!(!inbox.may_send(2000));
        assert!(inbox.may_send(70_000), "a minute later");
    }

    #[test]
    fn words() {
        let n = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            audience_text(&n(&["Ada", "Bo", "Cy"]), "Owls", 1, true),
            "Goes to Owls' moderators: Ada, Bo and Cy. They'll see the message, your reason and note, and that you sent it. No one else gets it: not the channel, not Signal, not sigcord's developers. (1 other moderator uses only Signal's app and won't get it.)"
        );
        let t = audience_text(&n(&["Ada"]), "Den", 2, false);
        assert!(t.starts_with("Goes to Den's moderators: Ada. They'll see who you reported, your") && t.ends_with(" (2 other moderators use only Signal's app and won't get it.)"), "{t}");
        assert_eq!(
            audience_text(&[], "Owls", 2, false),
            "None of Owls' moderators uses sigcord, so a report would reach no one. Its moderators use Signal's own app, which can't receive reports. You can still block them, or leave the server."
        );
        assert!(spam_text("Bo", 3, false).contains("last 3 messages"));
        assert!(spam_text("Bo", 1, true).contains("who added you to this group"));
        assert_eq!(Reason::parse("minor_safety"), Some(Reason::MinorSafety));
        assert!(MINOR_SAFETY.text().contains("report.cybertip.org") && MINOR_SAFETY.text().contains("inhope.org"));
    }
}
