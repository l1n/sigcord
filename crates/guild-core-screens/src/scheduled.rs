//! Messages to go later (see DESIGN.md, Scheduled messages): what is kept
//! of one, the times on offer, what happens when its time comes or has
//! passed, and every word the apps show about it. No state of its own:
//! `client/scheduled.rs` keeps the list and sends from it.
//!
//! The times and most words are Signal for Android's (its
//! `ScheduleMessageContextMenu`, `ScheduledMessagesBottomSheet` and
//! strings). What happens to one that's late is ours: see [`GRACE_MS`].

use crate::confirm::Confirm;
use crate::ids::{GroupId, MessageRef, ServerId};
use crate::lang::{self, Word};
use crate::notify_fold::Shown;
use crate::when::{self, Local};
use crate::{tr, tr_n, word};
use serde::{Deserialize, Serialize};

/// How late one still goes by itself. The one place that says so: the
/// words about it ([`grace_words`]) come from here too. Signal's app sends however late, as
/// soon as the phone is on again; but a phone is nearly always on. Our
/// computer may sleep a weekend and an iPhone's app stay closed for days,
/// and "leaving in ten minutes" two days on can't be taken back. After
/// this it waits, and the person is told and chooses.
pub const GRACE_MS: u64 = 60 * 60_000;

/// The furthest ahead one may go: a slip in the year, else.
pub const AHEAD_MS: u64 = 366 * 24 * 60 * 60_000;

/// Signal's times of day.
const HOURS: [i64; 4] = [8, 12, 18, 21];

/// How many of them it offers.
const OFFERED: usize = 3;

/// From this hour it's "Tonight".
const NIGHT: i64 = 18;

/// What was written, as the composer has it: checked now, and again (with
/// the permissions, the disappearing timer and AutoMod's list in force
/// then) when it goes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Draft {
    /// As typed, picked mentions as `<@aci>`; the first file's caption.
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<MessageRef>,
    /// Written in this thread's composer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub view_once: bool,
    /// How big its photos go, chosen above the composer; None: the
    /// setting's when it goes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub photos: Option<crate::photo_quality::Quality>,
}

/// One waiting for its time, as the store keeps it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scheduled {
    pub id: u64,
    pub group: GroupId,
    /// Its channel's server: a group that isn't that server's channel any
    /// more is not where it was meant to go.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<ServerId>,
    /// Its files are our own copies, in the outbox's folder.
    pub draft: Draft,
    /// When it goes (ms since 1970, UTC): the moment, whatever the clock
    /// on the wall says by then.
    pub due: u64,
    /// When the person last scheduled or changed it, by our clock: a 1:1
    /// chat deleted since isn't sent to.
    #[serde(default)]
    pub asked: u64,
    /// Its time came and it couldn't go: why, in words. It waits for the
    /// person now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missed: Option<String>,
    /// Open to be changed: it doesn't go as it was meanwhile. Kept, so one
    /// that was open when the app died doesn't go as it was after either.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub open: bool,
    /// Its files are still being copied. If the app dies then, the next
    /// start has what was typed, and says so ([`CUT_COPYING`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub making: bool,
    /// "#general · Night Owls", for when the chat isn't here any more.
    #[serde(default)]
    pub title: String,
    /// Its server by name, for when that's gone too. Empty for a chat that
    /// has none, and in one kept before this was ([`Scheduled::server_name`]).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub server_name: String,
    /// Its chat by name, for the demo's next world
    /// ([`crate::outbox::Saved::place`]).
    #[serde(default)]
    pub place: String,
}

impl Scheduled {
    /// What its server was called. One kept before that had a place of its
    /// own has it in the title, which was made in English then.
    pub fn server_name(&self) -> &str {
        match self.server_name.as_str() {
            "" => self.title.rsplit_once(" · ").map_or("", |(_, name)| name),
            name => name,
        }
    }

    /// Why it isn't going by itself, if it isn't: it couldn't, or its time
    /// came while it was open to be changed.
    pub fn stopped(&self, now: u64) -> Option<&str> {
        self.missed.as_deref().or_else(|| (self.open && self.due <= now).then(|| WHILE_OPEN.text()))
    }
}

/// What to do about one now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Look again in this long at the latest (ms).
    Wait(u64),
    Go,
    /// Too late to go by itself.
    Late,
}

/// `ready`: connected, as far as we can tell.
pub fn step(due: u64, now: u64, ready: bool) -> Step {
    if now < due {
        return Step::Wait(due - now);
    }
    let end = due.saturating_add(GRACE_MS);
    if now >= end {
        Step::Late
    } else if ready {
        Step::Go
    } else {
        Step::Wait(end - now)
    }
}

/// Whether what holds us till `until` (slowmode, a timeout) is over while
/// it may still go by itself: then it waits for that.
pub fn waits_out(due: u64, until: u64) -> bool {
    until < due.saturating_add(GRACE_MS)
}

/// A reminder of one that's due already comes this long after the app is
/// left: it had that long to go.
const AGAIN_MS: u64 = 60_000;

/// When a phone reminds of one (see [`Reminder::remind_at`]).
pub fn remind_at(due: u64, now: u64) -> u64 {
    if due > now {
        due
    } else {
        now.saturating_add(AGAIN_MS)
    }
}

/// When `e` stops holding us by itself.
pub fn ends_at(e: &crate::client_error::ClientError, now: u64) -> Option<u64> {
    use crate::client_error::ClientError as E;
    match e {
        E::Slowmode { wait } => Some(now.saturating_add(u64::from(*wait) * 1000)),
        E::TimedOut { until } => Some(*until),
        _ => None,
    }
}

/// Why it can't go at `due`, if it can't.
pub fn time_refusal(now: u64, due: u64) -> Option<&'static str> {
    if due <= now {
        Some(tr!("That time has passed. Pick a later one."))
    } else if due - now > AHEAD_MS {
        Some(tr!("Pick a time within a year from now."))
    } else {
        None
    }
}

// ------------------------------------------------------------------ times

/// A time on offer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub at: u64,
    /// "Tonight at 9:00 PM".
    pub label: String,
    /// For its icon: a moon, else a sun.
    pub night: bool,
}

/// The local day and hour of each time on offer: the next three of
/// Signal's, and on a Friday or Saturday Monday morning.
fn offered(now: Local) -> Vec<(i64, i64)> {
    let secs = (now.ms / 1000) as i64 + i64::from(now.offset);
    let (today, hour) = (secs.div_euclid(86_400), secs.rem_euclid(86_400) / 3600);
    let mut out: Vec<(i64, i64)> = (today..=today + 1).flat_map(|d| HOURS.map(|h| (d, h))).filter(|(d, h)| *d > today || *h > hour).take(OFFERED).collect();
    // 0 is a Sunday.
    let weekday = (today + 4).rem_euclid(7);
    if weekday == 5 || weekday == 6 {
        out.push((today + 8 - weekday, HOURS[0]));
    }
    out
}

/// That local time, by this offset.
fn moment((day, hour): (i64, i64), offset: i32) -> u64 {
    ((day * 86_400 + hour * 3600 - i64::from(offset)).max(0) as u64) * 1000
}

/// The moments whose offsets [`offers`] needs, by today's: the app asks
/// its system for each and hands them back (as `when::midnight_probes`).
pub fn probes(now: Local) -> Vec<u64> {
    offered(now).into_iter().map(|t| moment(t, now.offset)).collect()
}

/// The times on offer, soonest first. Eight in the morning is eight by the
/// clock there then, on the other side of a daylight-saving change too.
pub fn offers(now: Local, probes: &[Local], clock24: bool) -> Vec<Offer> {
    offered(now)
        .into_iter()
        .map(|t| {
            let guess = moment(t, now.offset);
            let offset = probes.iter().find(|p| p.ms == guess).map_or(now.offset, |p| p.offset);
            let at = moment(t, offset);
            Offer { at, label: label(Local::new(at, offset), now, clock24), night: t.1 >= NIGHT }
        })
        .collect()
}

/// "Tonight at 9:00 PM", "Tomorrow at 8:00 AM", "Mon, Dec 28 at 8:00 AM".
pub fn label(at: Local, now: Local, clock24: bool) -> String {
    let secs = (at.ms / 1000) as i64 + i64::from(at.offset);
    if at.day() == now.day() && secs.rem_euclid(86_400) / 3600 >= NIGHT {
        tr!("Tonight at {time}", time = when::time_of_day(at, clock24))
    } else {
        when::when_label(at, now, clock24)
    }
}

/// Where the date and time picker opens: the next whole five minutes, at
/// least one away (Signal's).
pub fn first_pick(now_ms: u64) -> u64 {
    const FIVE: u64 = 5 * 60_000;
    (now_ms / FIVE + 1) * FIVE
}

// ------------------------------------------------------------------ words

pub const SCHEDULE: Word = word!("Schedule message", in "a heading over times to choose from: when the message written is sent");
pub const PICK: Word = word!("Pick Date & Time");
pub const TITLE: Word = word!("Scheduled messages");
pub const SEE_ALL: Word = word!("See all", in "a button: the scheduled messages of this chat");
/// The picker's button.
pub const SCHEDULE_SEND: Word = word!("Schedule send", in "a button under the time picked: the message is sent then");
pub const EDITING: Word = word!("Edit scheduled message");
/// The picker for one that's waiting already.
pub const RESCHEDULE: Word = word!("Reschedule", in "a heading over a date and a time: when a scheduled message is sent instead");
pub const SAVE: Word = word!("Save", in "a button: keeps what was changed of a scheduled message");
/// The list with nothing in it, the last one sent while it was open.
pub const NONE: Word = word!("Nothing is scheduled here.");
/// Core refuses what it can't put off: these happen at once.
pub const NO_COMMANDS: Word = word!("Commands and typed shortcuts can't be scheduled, only messages.");
pub const NOTHING: Word = word!("Write something to schedule first.");
pub const JUST_WENT: Word = word!("That message has just been sent or deleted.");
pub const IN_A_POST: Word = word!("Messages go in a post here: open one to schedule a message in it.", in "a forum channel, where every conversation is a post");

// Why one wasn't sent: under it, after "Not sent:", and in a notification.
// A record keeps it as it was said then, in the language of that day.

/// Its time came while it was open to be changed: it waits for them.
pub const WHILE_OPEN: Word = word!("Its time came while you were changing it.", in "why a scheduled message wasn't sent");
/// It was open to be changed when the app closed: what they'd changed is
/// lost, and what it said before may be just what they didn't want sent.
pub const CUT_OFF: Word = word!("You were changing it when sigcord closed.", in "why a scheduled message wasn't sent");
/// The app closed before it had its own copies of the files picked: they
/// were the app's to lose.
pub const CUT_COPYING: Word = word!("sigcord closed while copying its files. Add them again.", in "why a scheduled message wasn't sent");
/// Its 1:1 chat was deleted after it was scheduled, on another device of
/// ours (here, it goes with the chat).
pub const CHAT_DELETED: Word = word!("You've deleted this chat since.", in "why a scheduled message wasn't sent");
/// It went, and the send failed: the chat has it, with Retry.
pub const FAILED: Word = word!("Open the chat to try again.", in "in place of why a scheduled message wasn't sent");
/// The app died as it went: like any send then, it isn't sent again by
/// itself (it may have gone).
pub const MAYBE: Word = word!("sigcord closed while sending it. Open the chat to try again.", in "why a scheduled message wasn't sent");
/// Why one that's too late didn't go.
pub const LATE: Word = word!("sigcord wasn't open and connected at the time.", in "why a scheduled message wasn't sent");
/// It was in a server or channel that isn't there for us any more.
pub const CHANNEL_GONE: Word = word!("The channel is gone, or you can't see it any more.", in "why a scheduled message wasn't sent");
pub const GROUP_GONE: Word = word!("You're no longer in this group.", in "why a scheduled message wasn't sent");
pub const THREAD_GONE: Word = word!("The thread is gone.", in "why a scheduled message wasn't sent");

pub fn left_server(name: &str) -> String {
    if name.is_empty() {
        tr!("You're no longer in this server.", in "why a scheduled message wasn't sent").into()
    } else {
        tr!("You're no longer in {server}.", in "why a scheduled message wasn't sent", server = name)
    }
}

pub fn blocked(name: &str) -> String {
    tr!("You've blocked {name}.", in "why a scheduled message wasn't sent")
}

/// How the app can send while nobody's using it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Runs {
    /// A computer: while it's awake and the app is open.
    Computer,
    /// Android, staying connected while closed.
    Phone,
    /// Only while the app is open (an iPhone; Android with "Stay
    /// connected" off): the system gives a reminder then.
    Open,
    /// The same, with our notifications off: no reminder either.
    Unreminded,
}

/// [`GRACE_MS`] in words: "an hour", "2 hours", "30 minutes".
pub fn grace_words() -> String {
    ms_words(GRACE_MS)
}

fn ms_words(ms: u64) -> String {
    match (ms / 3_600_000, ms / 60_000) {
        // For translators: the sentences it goes in have it as {late}.
        (1, 60) => tr!("an hour", in "a length of time within a sentence, as in: More than an hour late, it waits here").into(),
        (h, m) if h > 0 && m % 60 == 0 => tr_n!(n = h, "1 hour", "{n} hours"),
        (_, m) => tr_n!(n = m, "1 minute", "{n} minutes"),
    }
}

/// Said where a time is picked: what has to be so for it to go.
pub fn device_note(runs: Runs) -> String {
    let late = grace_words();
    // For translators: {late} is a length of time: "an hour", "30 minutes".
    match runs {
        Runs::Computer => tr!("It's sent from this computer, which has to be awake then, with sigcord open and connected. More than {late} late, it waits here and asks you first."),
        Runs::Phone => tr!("It's sent from this phone, which has to be on and connected then. More than {late} late, it waits here and asks you first."),
        Runs::Open => tr!("sigcord can only send while it's open here, so you'll get a reminder at the time. Open it within {late} and the message goes."),
        Runs::Unreminded => tr!("sigcord can only send while it's open here, and with its notifications off nothing can remind you. Open it within {late} of the time and the message goes."),
    }
}

/// Said when changing one is over and its time came meanwhile.
pub const PASSED_MEANWHILE: Word = word!("Its time came while you were changing it, so it hasn't been sent. Send it now or pick another time.", in "a scheduled message");

/// What the person is about to do that scheduled messages don't come
/// along with, or can't go during.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Leaving {
    /// Making a backup: they aren't in it.
    Backup,
    /// Moving to the app's new package (docs/design/updates.md, The move):
    /// this copy stops, and the new one starts from a backup.
    Move,
    /// The new one has everything, and this copy is about to stop.
    Moved,
    /// Linking again: they stay, but nothing goes until it's done.
    Relink,
}

/// Asked before that, with `count` waiting. None with none (Link Again
/// always asks; this adds to its words).
pub fn leaving_confirm(leaving: Leaving, count: usize) -> Option<Confirm> {
    let one = count == 1;
    if leaving == Leaving::Relink {
        let mut c = crate::asks::link_again_confirm();
        if count > 0 {
            // For translators: {late} is a length of time: "an hour", "30 minutes".
            let too = tr_n!(
                count,
                "1 scheduled message stays too, but can't be sent until this is linked again; more than {late} late, it waits and you're asked first.",
                "{count} scheduled messages stay too, but can't be sent until this is linked again; more than {late} late, they wait and you're asked first.",
                late = grace_words()
            );
            c.body = lang::sentences([c.body, too]);
        }
        return Some(c);
    }
    if count == 0 || leaving == Leaving::Moved {
        return None;
    }
    // For translators: each has two forms, for one scheduled message and for several.
    Some(match leaving {
        Leaving::Backup => Confirm {
            title: tr_n!(count, "1 scheduled message isn't in the backup", "{count} scheduled messages aren't in the backup"),
            body: if one {
                tr!("It stays on this device and is still sent from here. Restoring the backup somewhere else doesn't bring it back.")
            } else {
                tr!("They stay on this device and are still sent from here. Restoring the backup somewhere else doesn't bring them back.")
            }
            .into(),
            action: tr!("Back Up", in "a button: makes the backup, without the scheduled messages").into(),
            danger: false,
            reason: None,
        },
        _ => Confirm {
            title: tr_n!(count, "1 scheduled message won't come along", "{count} scheduled messages won't come along", in "when sigcord's new copy takes over from this one"),
            body: if one {
                tr!("It is kept in this copy of sigcord, which stops once you've moved, so it won't be sent. Send it now or copy what it says first.")
            } else {
                tr!("They are kept in this copy of sigcord, which stops once you've moved, so they won't be sent. Send them now or copy what they say first.")
            }
            .into(),
            action: MOVE_ANYWAY.text().into(),
            danger: true,
            reason: None,
        },
    })
}

const MOVE_ANYWAY: Word = word!("Move Anyway", in "a button: sigcord's new copy takes over from this one, though some messages don't come along");

/// Asked before the move ([`Leaving::Move`]) with messages that haven't gone
/// (on their way, or failed: outbox.rs): this copy keeps them, and stops.
/// `ask`: about the scheduled ones, if there are any.
pub fn leaving_unsent(ask: Option<Confirm>, unsent: usize) -> Option<Confirm> {
    let one = unsent == 1;
    match ask {
        _ if unsent == 0 => ask,
        Some(mut c) => {
            c.body = lang::sentences([c.body, tr_n!(unsent, "A message that hasn't been sent stays here too.", "{unsent} messages that haven't been sent stay here too.", in "in this copy of sigcord, when its new one takes over")]);
            Some(c)
        }
        None => Some(Confirm {
            title: tr_n!(unsent, "1 message hasn't been sent", "{unsent} messages haven't been sent"),
            body: if one {
                tr!("It's still on its way or couldn't go. It is kept in this copy of sigcord, which stops once you've moved. Wait until it's sent, or send it again first.")
            } else {
                tr!("They're still on their way or couldn't go. They are kept in this copy of sigcord, which stops once you've moved. Wait until they're sent, or send them again first.")
            }
            .into(),
            action: MOVE_ANYWAY.text().into(),
            danger: true,
            reason: None,
        }),
    }
}

/// Asked before the move's copy is made when this one couldn't catch up with
/// Signal (`Client::catch_up`).
pub fn leaving_behind() -> Confirm {
    Confirm {
        title: tr!("Signal can't be reached").into(),
        body: tr!("Messages may be waiting there for this copy of sigcord. The new one gets what comes from the moment it was linked, not those, so they wouldn't come along. Get online and try again, or go on without them.").into(),
        action: tr!("Go On Anyway", in "a button: sigcord's new copy takes over from this one, without messages that may be waiting").into(),
        danger: true,
        reason: None,
    }
}

/// Asked when all the move has left to do is stop this copy ([`Leaving::Moved`]),
/// with `going` messages still on their way: it stops by itself once they're
/// gone, or at once when asked to.
pub fn leaving_last(going: usize) -> Option<Confirm> {
    let one = going == 1;
    (going > 0).then(|| Confirm {
        title: tr_n!(going, "1 message is still going out", "{going} messages are still going out"),
        body: if one { tr!("This copy stops once it's sent. Stop now, and it may never be sent.") } else { tr!("This copy stops once they're sent. Stop now, and they may never be sent.") }.into(),
        action: tr!("Stop Anyway", in "a button: this copy of sigcord stops, though messages are on their way").into(),
        danger: true,
        reason: None,
    })
}

/// Deleting a 1:1 chat takes the `count` scheduled in it along: `ask`, the
/// question before that, says so.
pub fn deleted_with_chat(mut ask: Confirm, count: usize) -> Confirm {
    if count > 0 {
        let too = tr_n!(n = count, "The message scheduled in it goes too, without being sent.", "The {n} messages scheduled in it go too, without being sent.", in "a chat that's about to be deleted");
        ask.body = lang::sentences([ask.body, too]);
    }
    ask
}

/// Asked before one is deleted.
pub fn delete_confirm() -> Confirm {
    Confirm {
        title: tr!("Delete scheduled message?").into(),
        body: tr!("It won't be sent, and what you wrote is deleted from this device.").into(),
        action: crate::asks::DELETE.text().into(),
        danger: true,
        reason: None,
    }
}

/// The line over the composer (`missed` of the `count` couldn't go).
pub fn bar(count: usize, missed: usize) -> String {
    match missed {
        0 => tr_n!(count, "1 message scheduled", "{count} messages scheduled"),
        n => tr_n!(n, "1 scheduled message wasn't sent", "{n} scheduled messages weren't sent"),
    }
}

/// Under one that couldn't go.
pub fn missed_line(why: &str) -> String {
    tr!("Not sent: {why}", why = lang::after_colon(why))
}

/// What can be done about one, in the order Signal's menu has them from
/// where it's pressed, Edit (ours) among them and Delete last.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Act {
    Reschedule,
    SendNow,
    Edit,
    Copy,
    Delete,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Action {
    pub act: Act,
    pub label: String,
    pub danger: bool,
}

/// `gone`: its chat isn't there to send to; `text`: it has some.
pub fn actions(gone: bool, text: bool) -> Vec<Action> {
    [
        (Act::Reschedule, tr!("Reschedule", in "an action on a scheduled message: another time for it"), !gone),
        (Act::SendNow, tr!("Send now", in "an action on a scheduled message"), !gone),
        (Act::Edit, tr!("Edit", in "an action on a scheduled message"), !gone),
        (Act::Copy, tr!("Copy", in "an action on a scheduled message: its text"), text),
        (Act::Delete, tr!("Delete", in "an action on a scheduled message"), true),
    ]
    .into_iter()
    .filter(|(_, _, shown)| *shown)
    .map(|(act, label, _)| Action { act, label: label.into(), danger: act == Act::Delete })
    .collect()
}

/// The static words, for the phone in one go.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Words {
    pub schedule: Word,
    pub pick: Word,
    pub title: Word,
    pub see_all: Word,
    pub schedule_send: Word,
    pub editing: Word,
    pub reschedule: Word,
    pub save: Word,
    pub none: Word,
    /// Asked before one is deleted, as Signal does.
    pub delete: Confirm,
    pub note: String,
}

pub fn words(runs: Runs) -> Words {
    Words { schedule: SCHEDULE, pick: PICK, title: TITLE, see_all: SEE_ALL, schedule_send: SCHEDULE_SEND, editing: EDITING, reschedule: RESCHEDULE, save: SAVE, none: NONE, delete: delete_confirm(), note: device_note(runs) }
}

// ---------------------------------------------------------- notifications

/// A scheduled message's notifications' tag starts so: the chat's group
/// follows.
pub const TAG: &str = "scheduled:";

/// One (or `count`) for this chat didn't go. Never what it says: a lock
/// screen shows this. `why` is ours, but AutoMod's names the word it
/// found, so that one only says who stopped it ([`safe_reason`]).
pub fn not_sent(group: &str, server: Option<String>, title: &str, count: usize, why: &str) -> Shown {
    let tag = format!("{TAG}{group}");
    Shown {
        stack: Some(tag.clone()),
        tag,
        title: tr_n!(count, "Scheduled message not sent", "{count} scheduled messages not sent"),
        body: why_in(title, why),
        group: Some(group.into()),
        server,
        ..Default::default()
    }
}

/// `why`, with the chat it's of first, if that's known.
fn why_in(chat: &str, why: &str) -> String {
    if chat.is_empty() {
        return why.into();
    }
    tr!("{chat}: {why}", in "the chat, and why its message wasn't sent", why = lang::after_colon(why))
}

/// What's known of one that can't be read back: its record is damaged, or
/// a later version wrote it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Unreadable {
    pub id: u64,
    pub group: Option<String>,
    pub server: Option<String>,
    /// [`Scheduled::title`], or empty.
    pub title: String,
}

impl Unreadable {
    /// What can still be made out of its record.
    pub fn of(id: u64, record: &[u8]) -> Self {
        let v: serde_json::Value = serde_json::from_slice(record).unwrap_or_default();
        let word = |k: &str| v.get(k).and_then(|x| x.as_str()).filter(|s| !s.is_empty()).map(str::to_owned);
        Unreadable { id, group: word("group").filter(|g| GroupId::from_base64(g).is_ok()), server: word("server"), title: word("title").unwrap_or_default() }
    }
}

/// `count` in one chat (or of which that isn't known) can't be read back.
/// Under a tag of its own: another that isn't sent there doesn't take the
/// place of this one, which is said only once.
pub fn unreadable(one: &Unreadable, count: usize) -> Shown {
    let group = one.group.clone().unwrap_or_default();
    // For translators: under "Scheduled message not sent" or "3 scheduled messages not sent".
    let why = if count == 1 { tr!("It couldn't be read, so it won't be sent.") } else { tr!("They couldn't be read, so they won't be sent.") };
    Shown { tag: format!("{TAG}{UNREAD}{group}"), group: one.group.clone(), ..not_sent(&group, one.server.clone(), &one.title, count, why) }
}

/// The same, in the list Home's line opens.
pub fn unreadable_line(one: &Unreadable, count: usize) -> String {
    why_in(&one.title, &tr_n!(count, "A scheduled message couldn't be read, so it won't be sent.", "{count} scheduled messages couldn't be read, so they won't be sent."))
}

/// How many of these there are in each chat, by the first of its.
pub fn by_chat(all: &[Unreadable]) -> Vec<(&Unreadable, usize)> {
    let mut chats: Vec<(&Unreadable, usize)> = vec![];
    for u in all {
        match chats.iter_mut().find(|(c, _)| c.group == u.group) {
            Some((_, n)) => *n += 1,
            None => chats.push((u, 1)),
        }
    }
    chats
}

const UNREAD: &str = "unread:";

/// The chat a tag that starts with [`TAG`] is of, by what follows that:
/// none if it isn't known ([`unreadable`]).
pub fn tag_chat(rest: &str) -> Option<&str> {
    Some(rest.strip_prefix(UNREAD).unwrap_or(rest)).filter(|g| !g.is_empty())
}

/// What a reminder is called.
pub const REMINDER: Word = word!("Scheduled message", in "the heading of a notification: a message you wrote is to be sent now");

/// A reminder that can't say which chat: after a restart, Android's alarms
/// have only the times (Later.kt).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PlainReminder {
    pub title: Word,
    pub body: Word,
}

pub fn plain_reminder() -> PlainReminder {
    PlainReminder { title: REMINDER, body: word!("Open sigcord to send it.", in "a message you wrote, whose time has come") }
}

/// At its time, where only the person opening the app can send it.
pub fn reminder(group: &str, server: Option<String>, title: &str) -> Shown {
    let tag = format!("{TAG}{group}");
    Shown {
        stack: Some(tag.clone()),
        tag,
        title: REMINDER.text().into(),
        body: tr!("Open sigcord to send it to {chat}.", in "a message you wrote, whose time has come", chat = title),
        group: Some(group.into()),
        server,
        ..Default::default()
    }
}

/// For the system to show, where the app itself may not run then (all in
/// ms).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reminder {
    pub id: u64,
    /// When it's due.
    pub at: u64,
    /// When to remind of it. One that's due and hasn't gone (no connection,
    /// slowmode) has another to come, should they leave the app now: the
    /// one at its time wasn't shown over an app in front.
    pub remind_at: u64,
    pub shown: Shown,
}

/// Why it didn't go, without a word of the message.
pub fn safe_reason(e: &crate::client_error::ClientError, now: u64) -> String {
    use crate::client_error::ClientError as E;
    match e {
        E::AutoMod { .. } => tr!("AutoMod blocked it.", in "why a scheduled message wasn't sent").into(),
        // A backend's own words may name a file.
        E::Backend(_) | E::Io(_) => tr!("It couldn't be sent.", in "a scheduled message").into(),
        e => e.user_text(now),
    }
}

// ------------------------------------------------------------------ views

/// One of [`List`]'s.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct View {
    pub id: u64,
    pub group: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
    /// "#general · Night Owls": said where several chats' are listed.
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<String>,
    /// "In late night": the thread it goes in, in its channel's list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_line: Option<String>,
    /// As it would look sent: its text and formatting, files, quote.
    pub message: crate::views::MessageView,
    /// What Edit opens on.
    pub source: String,
    pub due: u64,
    /// "Not sent: …"
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missed: Option<String>,
    /// Its photos and videos go view-once.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub view_once: bool,
    pub actions: Vec<Action>,
}

/// What's scheduled in a chat or thread, or (for Home) what couldn't go
/// anywhere: soonest first.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct List {
    pub items: Vec<View>,
    /// The line over the composer (or on Home); empty with none.
    pub bar: String,
    /// Some couldn't go: the line stands out.
    pub alert: bool,
    /// Everywhere's alone: what couldn't be read back, said until the
    /// person has seen it ([`crate::Client::unreadable_seen`], as the list
    /// is closed).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unreadable: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::when::days_from_civil;

    const HOUR: u64 = 3_600_000;

    fn at(y: i64, m: u32, d: u32, h: u64, min: u64) -> u64 {
        days_from_civil(y, m, d) as u64 * 24 * HOUR + h * HOUR + min * 60_000
    }

    fn said(now: Local, zone: impl Fn(u64) -> Local) -> Vec<String> {
        let p: Vec<Local> = probes(now).into_iter().map(zone).collect();
        offers(now, &p, false).into_iter().map(|o| o.label).collect()
    }

    #[test]
    fn signals_times() {
        let utc = |ms| Local::new(ms, 0);
        // A Wednesday.
        assert_eq!(said(utc(at(2026, 12, 23, 7, 59)), utc), ["Today at 8:00 AM", "Today at 12:00 PM", "Tonight at 6:00 PM"]);
        assert_eq!(said(utc(at(2026, 12, 23, 8, 0)), utc), ["Today at 12:00 PM", "Tonight at 6:00 PM", "Tonight at 9:00 PM"]);
        assert_eq!(said(utc(at(2026, 12, 23, 18, 5)), utc), ["Tonight at 9:00 PM", "Tomorrow at 8:00 AM", "Tomorrow at 12:00 PM"]);
        assert_eq!(said(utc(at(2026, 12, 23, 23, 0)), utc), ["Tomorrow at 8:00 AM", "Tomorrow at 12:00 PM", "Tomorrow at 6:00 PM"]);
        // A Friday and a Saturday: Monday morning too. Not a Sunday.
        assert_eq!(said(utc(at(2026, 12, 25, 10, 0)), utc)[3], "Mon, Dec 28 at 8:00 AM");
        assert_eq!(said(utc(at(2026, 12, 26, 22, 0)), utc)[3], "Mon, Dec 28 at 8:00 AM");
        assert_eq!(said(utc(at(2026, 12, 27, 10, 0)), utc).len(), 3);
        let o = offers(utc(at(2026, 12, 23, 13, 0)), &[], true);
        assert_eq!((o[0].label.as_str(), o[0].night, o[2].label.as_str(), o[2].night), ("Tonight at 18:00", true, "Tomorrow at 08:00", false));
    }

    /// Eight in the morning is eight by the clock there then, though the
    /// clocks change in the night between.
    #[test]
    fn eight_is_eight_after_the_clocks_change() {
        // Berlin goes to summer time at 01:00 UTC on 2026-03-29, a Sunday.
        let change = at(2026, 3, 29, 1, 0);
        let berlin = |ms| Local::new(ms, if ms < change { 3600 } else { 7200 });
        let now = berlin(at(2026, 3, 28, 21, 0));
        let p: Vec<Local> = probes(now).into_iter().map(berlin).collect();
        let got = offers(now, &p, false);
        assert_eq!(got[0].at, at(2026, 3, 29, 6, 0), "8:00 at +2");
        assert_eq!(got[0].label, "Tomorrow at 8:00 AM");
        assert_eq!(got[3].at, at(2026, 3, 30, 6, 0), "and Monday's");
        // Back in autumn, on 2026-10-25.
        let change = at(2026, 10, 25, 1, 0);
        let berlin = |ms| Local::new(ms, if ms < change { 7200 } else { 3600 });
        let now = berlin(at(2026, 10, 24, 20, 0));
        let p: Vec<Local> = probes(now).into_iter().map(berlin).collect();
        assert_eq!(offers(now, &p, false)[0].at, at(2026, 10, 25, 7, 0), "8:00 at +1");
    }

    #[test]
    fn what_happens_when_its_time_comes() {
        let due = 1_000 * HOUR;
        assert_eq!(step(due, due - 5, true), Step::Wait(5));
        assert_eq!(step(due, due, true), Step::Go);
        assert_eq!(step(due, due + GRACE_MS - 1, true), Step::Go);
        assert_eq!(step(due, due + GRACE_MS, true), Step::Late);
        // Not connected: it waits, for as long as it may still go.
        assert_eq!(step(due, due + 1, false), Step::Wait(GRACE_MS - 1));
        assert_eq!(step(due, due + GRACE_MS, false), Step::Late);
        // Slowmode and a timeout end by themselves: it waits for that if
        // it may still go then, and nothing else does.
        use crate::client_error::ClientError as E;
        let ends = |e: E| ends_at(&e, due).map(|t| waits_out(due, t));
        assert_eq!(ends(E::Slowmode { wait: 3_599 }), Some(true));
        assert_eq!(ends(E::Slowmode { wait: 3_600 }), Some(false));
        assert_eq!(ends(E::TimedOut { until: due + GRACE_MS - 1 }), Some(true));
        assert_eq!(ends(E::TimedOut { until: due + GRACE_MS }), Some(false));
        assert_eq!(ends(E::NoSend), None);
    }

    /// A moment picked in one place is the same moment in another: it's
    /// only told by the clock there.
    #[test]
    fn a_time_zone_changes_the_words_alone() {
        let berlin = |ms| Local::new(ms, 3600);
        let now = at(2026, 12, 23, 13, 0);
        let p: Vec<Local> = probes(berlin(now)).into_iter().map(berlin).collect();
        let o = offers(berlin(now), &p, false).remove(0);
        assert_eq!((o.label.as_str(), o.at), ("Tonight at 6:00 PM", at(2026, 12, 23, 17, 0)));
        let tokyo = |ms| Local::new(ms, 9 * 3600);
        assert_eq!(label(tokyo(o.at), tokyo(now), false), "Tomorrow at 2:00 AM");
        assert_eq!(step(o.at, o.at - 1, true), Step::Wait(1), "and goes when it would have");
        assert_eq!(step(o.at, o.at, true), Step::Go);
    }

    #[test]
    fn reminded_at_its_time_and_again_when_left() {
        assert_eq!(remind_at(100, 99), 100);
        assert_eq!(remind_at(100, 100), 100 + AGAIN_MS);
        assert_eq!(remind_at(100, 500), 500 + AGAIN_MS);
    }

    #[test]
    fn a_chat_says_what_goes_with_it() {
        let q = || crate::asks::delete_chat_confirm("Ada");
        assert_eq!(deleted_with_chat(q(), 0), q());
        assert!(deleted_with_chat(q(), 1).body.ends_with("again any time. The message scheduled in it goes too, without being sent."));
        assert!(deleted_with_chat(q(), 3).body.ends_with(" The 3 messages scheduled in it go too, without being sent."));
    }

    #[test]
    fn times_that_wont_do() {
        assert_eq!(time_refusal(10, 11), None);
        assert!(time_refusal(10, 10).is_some() && time_refusal(10, 5).is_some());
        assert_eq!(time_refusal(0, AHEAD_MS), None);
        assert!(time_refusal(0, AHEAD_MS + 1).is_some());
        assert_eq!(first_pick(at(2026, 12, 23, 9, 58)), at(2026, 12, 23, 10, 0));
        assert_eq!(first_pick(at(2026, 12, 23, 10, 0)), at(2026, 12, 23, 10, 5));
    }

    #[test]
    fn words_say_how_many() {
        assert_eq!(bar(1, 0), "1 message scheduled");
        assert_eq!(bar(3, 0), "3 messages scheduled");
        assert_eq!(bar(3, 1), "1 scheduled message wasn't sent");
        assert_eq!(bar(3, 2), "2 scheduled messages weren't sent");
        assert_eq!(missed_line("You've blocked Ada."), "Not sent: you've blocked Ada.");
        assert_eq!(missed_line("Signal said no."), "Not sent: Signal said no.");
    }

    #[test]
    fn what_can_be_done() {
        let labels = |a: Vec<Action>| a.into_iter().map(|a| a.label).collect::<Vec<_>>();
        assert_eq!(labels(actions(false, true)), ["Reschedule", "Send now", "Edit", "Copy", "Delete"]);
        assert_eq!(labels(actions(true, true)), ["Copy", "Delete"], "nowhere to send it");
        assert_eq!(labels(actions(true, false)), ["Delete"]);
        assert!(actions(false, true).iter().all(|a| a.danger == (a.act == Act::Delete)));
    }

    /// Changing how late one may go changes what's said of it.
    #[test]
    fn the_words_follow_the_hour() {
        assert_eq!((ms_words(HOUR), ms_words(2 * HOUR), ms_words(HOUR / 2), ms_words(HOUR * 3 / 2)), ("an hour".into(), "2 hours".into(), "30 minutes".into(), "90 minutes".into()));
        for r in [Runs::Computer, Runs::Phone, Runs::Open, Runs::Unreminded] {
            assert!(device_note(r).contains(&grace_words()), "{r:?}");
        }
        assert!(leaving_confirm(Leaving::Relink, 1).unwrap().body.contains(&grace_words()));
    }

    #[test]
    fn what_doesnt_come_along_is_said_first() {
        assert_eq!(leaving_confirm(Leaving::Backup, 0), None);
        assert_eq!(leaving_confirm(Leaving::Move, 0), None);
        let c = leaving_confirm(Leaving::Backup, 1).unwrap();
        assert_eq!((c.title.as_str(), c.danger), ("1 scheduled message isn't in the backup", false));
        assert_eq!(c.body, "It stays on this device and is still sent from here. Restoring the backup somewhere else doesn't bring it back.");
        let c = leaving_confirm(Leaving::Backup, 2).unwrap();
        assert_eq!(c.title, "2 scheduled messages aren't in the backup");
        assert_eq!(c.body, "They stay on this device and are still sent from here. Restoring the backup somewhere else doesn't bring them back.");
        let c = leaving_confirm(Leaving::Move, 1).unwrap();
        assert_eq!((c.title.as_str(), c.danger), ("1 scheduled message won't come along", true));
        assert_eq!(c.body, "It is kept in this copy of sigcord, which stops once you've moved, so it won't be sent. Send it now or copy what it says first.");
        assert_eq!(leaving_confirm(Leaving::Move, 3).unwrap().body, "They are kept in this copy of sigcord, which stops once you've moved, so they won't be sent. Send them now or copy what they say first.");
        // Nor does what hasn't gone yet.
        assert_eq!(leaving_unsent(None, 0), None);
        let c = leaving_unsent(None, 1).unwrap();
        assert_eq!((c.title.as_str(), c.action.as_str(), c.danger), ("1 message hasn't been sent", "Move Anyway", true));
        assert_eq!(leaving_unsent(None, 2).unwrap().title, "2 messages haven't been sent");
        let both = leaving_unsent(leaving_confirm(Leaving::Move, 1), 2).unwrap();
        assert_eq!(both.title, "1 scheduled message won't come along");
        assert!(both.body.ends_with("copy what it says first. 2 messages that haven't been sent stay here too."), "{}", both.body);
        // At the end only what's still on its way matters.
        assert_eq!((leaving_confirm(Leaving::Moved, 3), leaving_last(0)), (None, None));
        assert_eq!(leaving_last(1).unwrap().title, "1 message is still going out");
        assert_eq!(leaving_last(2).unwrap().body, "This copy stops once they're sent. Stop now, and they may never be sent.");
        // Link Again asks as it did, and says more with some waiting.
        assert_eq!(leaving_confirm(Leaving::Relink, 0), Some(crate::asks::link_again_confirm()));
        let c = leaving_confirm(Leaving::Relink, 2).unwrap();
        assert!(c.body.ends_with(" 2 scheduled messages stay too, but can't be sent until this is linked again; more than an hour late, they wait and you're asked first."), "{}", c.body);
    }

    /// Whatever can still be made out of a damaged one says where it was
    /// to go; what it said is never repeated.
    #[test]
    fn one_that_cant_be_read_says_what_it_can() {
        let g = GroupId([7; 32]).to_base64();
        let newer = format!(r##"{{"id":3,"group":"{g}","server":"owls","draft":{{"text":["secret"]}},"due":9,"title":"#general · Night Owls"}}"##);
        let u = Unreadable::of(3, newer.as_bytes());
        assert_eq!(u, Unreadable { id: 3, group: Some(g.clone()), server: Some("owls".into()), title: "#general · Night Owls".into() });
        let n = unreadable(&u, 1);
        assert_eq!((n.title.as_str(), n.body.as_str()), ("Scheduled message not sent", "#general · Night Owls: it couldn't be read, so it won't be sent."));
        assert_eq!((n.group.as_deref(), n.server.as_deref()), (Some(&g[..]), Some("owls")));
        assert_eq!(crate::notify_fold::tag_chat(&n.tag), Some(&g[..]), "a tap opens the chat");
        assert_ne!(n.tag, not_sent(&g, None, "", 1, LATE.text()).tag, "another's there doesn't replace it");
        assert_eq!(unreadable(&u, 2).body, "#general · Night Owls: they couldn't be read, so they won't be sent.");
        let none = Unreadable::default();
        let lines: Vec<_> = by_chat(&[u.clone(), none.clone(), Unreadable { id: 4, ..u.clone() }]).into_iter().map(|(u, n)| unreadable_line(u, n)).collect();
        assert_eq!(lines, ["#general · Night Owls: 2 scheduled messages couldn't be read, so they won't be sent.", "A scheduled message couldn't be read, so it won't be sent."]);
        // Cut short, or no JSON at all: that there was one.
        for junk in [&newer.as_bytes()[..newer.len() / 2], b"\xff\0", b"", b"[1]", br#"{"group":"not one"}"#] {
            let u = Unreadable::of(3, junk);
            assert_eq!(u, Unreadable { id: 3, ..Default::default() });
            let n = unreadable(&u, 1);
            assert_eq!((n.title.as_str(), n.body.as_str(), n.group), ("Scheduled message not sent", "It couldn't be read, so it won't be sent.", None));
            assert_eq!(crate::notify_fold::tag_chat(&n.tag), None);
        }
    }

    /// Open to be changed, it isn't going; its time passing then shows.
    #[test]
    fn one_open_to_be_changed_waits() {
        let mut s = Scheduled { id: 1, group: GroupId([1; 32]), server: None, draft: Draft::default(), due: 100, asked: 1, missed: None, open: true, making: false, title: String::new(), server_name: String::new(), place: String::new() };
        assert_eq!(s.stopped(99), None);
        assert_eq!(s.stopped(100), Some(WHILE_OPEN.text()));
        s.open = false;
        assert_eq!(s.stopped(100), None);
        s.missed = Some(LATE.to_string());
        assert_eq!(s.stopped(0), Some(LATE.text()));
    }

    /// A lock screen shows these.
    #[test]
    fn notifications_never_say_what_it_says() {
        use crate::automod::Reason;
        use crate::client_error::ClientError;
        let why = safe_reason(&ClientError::AutoMod { reason: Reason::Word { word: "eggplant".into() } }, 0);
        let n = not_sent("g1", Some("s".into()), "#general · Night Owls", 1, &why);
        assert_eq!((n.title.as_str(), n.body.as_str()), ("Scheduled message not sent", "#general · Night Owls: AutoMod blocked it."));
        assert!(!safe_reason(&ClientError::Io("/tmp/holiday.jpg".into()), 0).contains("holiday"));
        assert_eq!(crate::notify_fold::tag_chat(&n.tag), Some("g1"), "a tap opens the chat");
        assert_eq!(not_sent("g1", None, "Ada", 2, LATE.text()).title, "2 scheduled messages not sent");
        let r = reminder("g1", None, "Ada");
        assert_eq!((r.title.as_str(), r.body.as_str()), ("Scheduled message", "Open sigcord to send it to Ada."));
    }
}
