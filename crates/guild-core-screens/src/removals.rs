//! People to be taken out of a server's Signal groups (kicked, banned,
//! gone, or without the role any more) until Signal says they're out: who
//! that is, in what order changes go, when to try again, and the words
//! moderators see meanwhile (see DESIGN.md, Reconciliation, "Until
//! they're out"). No state of its own: `engine/removals.rs` keeps the
//! list, `client/reconciling.rs` works through it.

use crate::backend::{BackendError, GroupChange, GroupInfo};
use crate::ids::*;
use crate::manifest::Manifest;
use crate::planner::{Index, Plan};
use crate::{lang, tr, tr_n};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::time::Duration;

/// Whom a server's groups may still hold though they must not: by group.
/// They stay on it until a change of ours to that group went through, as
/// our copy of a group can be older than Signal's.
pub type Owed = BTreeMap<GroupId, BTreeSet<Aci>>;

/// Whom going from `old` to `new` puts out of which groups. The control
/// group holds anyone who's gone, as they may be in it, invited to it or
/// asking, whatever we know; a channel holds those who were meant to be in
/// it, and a banned person who may be in an open one uninvited.
pub fn newly_out(old: &Manifest, new: &Manifest) -> Owed {
    let mut changed: BTreeSet<&Aci> = BTreeSet::new();
    for (a, was) in old.members.iter() {
        if new.members.get(a).is_none_or(|is| is.roles != was.roles || is.sync != was.sync || is.follows != was.follows) {
            changed.insert(a);
        }
    }
    changed.extend(new.bans.iter().filter(|a| !old.bans.contains(*a)));
    changed.extend(new.removed.iter().filter(|a| !old.removed.contains(*a)));
    let mut out = Owed::new();
    if changed.is_empty() {
        return out;
    }
    let (was, is) = (Index::new(old), Index::new(new));
    let channels: HashMap<GroupId, _> = old.channels.iter().map(|c| (c.group.id, c)).collect();
    for t in is.targets() {
        let before = channels.get(&t.group).map(|c| was.channel_members(c));
        let who: BTreeSet<Aci> = changed
            .iter()
            .filter(|a| is.must_go(&t, a))
            .filter(|a| t.group == new.control_group.id || before.as_ref().is_some_and(|b| b.contains(**a)) || (!t.strict && new.bans.contains(**a)))
            .map(|a| (*a).clone())
            .collect();
        if !who.is_empty() {
            out.insert(t.group, who);
        }
    }
    out
}

/// What of `owed` is still to do: not those let back in, nor in groups the
/// server no longer has. Where we aren't a Signal admin we can't make
/// sure, so there only those our copy shows.
pub fn still_owed(owed: &Owed, m: &Manifest, groups: &HashMap<GroupId, GroupInfo>, me: &Aci) -> Owed {
    let mut out = Owed::new();
    if owed.is_empty() {
        return out;
    }
    let ix = Index::new(m);
    for t in ix.targets() {
        let Some(who) = owed.get(&t.group) else { continue };
        let info = groups.get(&t.group);
        let admin = info.is_some_and(|i| i.admins.contains(me));
        let who: BTreeSet<Aci> = who.iter().filter(|a| *a != me && ix.must_go(&t, a) && (admin || info.is_some_and(|i| holds(i, a)))).cloned().collect();
        if !who.is_empty() {
            out.insert(t.group, who);
        }
    }
    out
}

/// In the group as we know it: a member, invited, or asking to join.
pub fn holds(i: &GroupInfo, who: &Aci) -> bool {
    i.members.contains(who) || i.pending.contains(who) || i.requesting.contains(who)
}

/// `plan` with every removal in `owed` in it where we're a Signal admin,
/// even of people our copy of the group doesn't show: the backend fetches
/// the group first and leaves out whoever isn't there.
pub fn with_owed(mut plan: Plan, owed: &Owed, groups: &HashMap<GroupId, GroupInfo>, me: &Aci) -> Plan {
    for (g, who) in owed {
        if !groups.get(g).is_some_and(|i| i.admins.contains(me)) {
            continue;
        }
        let at = plan.ops.iter().position(|(x, _)| x == g).unwrap_or_else(|| {
            plan.ops.push((*g, GroupChange::default()));
            plan.ops.len() - 1
        });
        let list = &mut plan.ops[at].1.remove_members;
        list.extend(who.iter().cloned());
        list.sort();
        list.dedup();
    }
    plan
}

/// The changes of `plan` in the order they go: every removal first, the
/// control group's before the channels', each a change of its own, so
/// that neither an addition Signal won't take nor a title holds one up.
pub fn in_order(plan: &Plan, control: &GroupId) -> Vec<(GroupId, GroupChange)> {
    let mut out: Vec<(GroupId, GroupChange)> = vec![];
    let removals = plan.ops.iter().filter(|(_, c)| !c.remove_members.is_empty());
    out.extend(removals.map(|(g, c)| (*g, GroupChange { remove_members: c.remove_members.clone(), ..Default::default() })));
    out.sort_by_key(|(g, _)| g != control);
    let rest = plan.ops.iter().map(|(g, c)| (*g, GroupChange { remove_members: vec![], ..c.clone() }));
    out.extend(rest.filter(|(_, c)| !c.is_empty()));
    out
}

/// Why a group's change didn't go, as far as trying again goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// The network, or Signal had a problem: another try may do.
    Later,
    /// Signal wants fewer requests, for this long if it said.
    Limited(Option<Duration>),
    /// Signal wants a spam check answered first (its words).
    Check(&'static str),
    /// Signal said no: trying the same again changes nothing.
    Refused,
}

impl Trouble {
    pub fn of(e: &BackendError) -> Trouble {
        match e {
            BackendError::RateLimited { retry_after } => Trouble::Limited(*retry_after),
            BackendError::Challenge(c) => Trouble::Check(c.text()),
            BackendError::Forbidden(_) | BackendError::NotFound(_) | BackendError::Unsupported(_) => Trouble::Refused,
            BackendError::Conflict | BackendError::Unreachable | BackendError::Cancelled | BackendError::WrongFile | BackendError::Full | BackendError::Other(_) => Trouble::Later,
        }
    }

    /// Nothing more may go to Signal until the wait is over.
    pub fn holds_all(&self) -> bool {
        matches!(self, Trouble::Limited(_) | Trouble::Check(_))
    }
}

/// The longest wait between tries at a removal, and at anything else.
pub const MOST_REMOVING: Duration = Duration::from_secs(5 * 60);
pub const MOST: Duration = Duration::from_secs(60 * 60);
/// The longest we take Signal's word for how long to wait.
const MOST_LIMITED: Duration = Duration::from_secs(24 * 60 * 60);

/// How long until the next try by itself, after `fails` failing ones in a
/// row (1 for the first): `first`, doubling, up to a fifth more at
/// `random`, so several admins' clients don't go in step. None when Signal
/// refused everything that failed: then a change to the group or the
/// server, or the person, starts it again.
pub fn next_try(troubles: &[Trouble], removing: bool, fails: u32, first: Duration, random: u64) -> Option<Duration> {
    if troubles.iter().all(|t| *t == Trouble::Refused) {
        return None;
    }
    let most = if removing { MOST_REMOVING } else { MOST };
    let wait = first.saturating_mul(1u32 << fails.saturating_sub(1).min(16)).min(most);
    let wait = wait + wait.mul_f64((random % 1000) as f64 / 5000.0);
    let asked = troubles.iter().filter_map(|t| match t {
        Trouble::Limited(d) => Some(d.unwrap_or(Duration::from_secs(60)).min(MOST_LIMITED)),
        // Answering it tries again at once; else it may lapse.
        Trouble::Check(_) => Some(MOST),
        _ => None,
    });
    Some(asked.max().map_or(wait, |a| a.max(wait)))
}

// ------------------------------------------------------------ the display

/// On top of the member list, for those who may take people out, while
/// Signal's groups may still hold someone.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemovingView {
    pub title: String,
    pub people: Vec<RemovingPerson>,
    /// "and 3 more", when there are too many to list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub more: Option<String>,
    /// How it's going, and who can do what we can't.
    pub note: String,
    /// The button's label (`Client::retry_removals`), when trying again
    /// now could help.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemovingPerson {
    pub aci: String,
    pub name: String,
    /// Where they still are: "Still in #staff".
    pub text: String,
}

/// The most people listed.
const LISTED: usize = 5;

/// What the display needs to know besides the groups.
pub struct Going<'a> {
    pub owed: &'a Owed,
    pub trouble: &'a BTreeMap<GroupId, Trouble>,
    /// A pass is under way.
    pub busy: bool,
}

pub fn view(m: &Manifest, groups: &HashMap<GroupId, GroupInfo>, me: &Aci, name: &dyn Fn(&Aci) -> String, going: &Going) -> Option<RemovingView> {
    let owed = still_owed(going.owed, m, groups, me);
    if owed.is_empty() {
        return None;
    }
    // In the server's order, the control group first.
    let order: Vec<(GroupId, String)> =
        std::iter::once((m.control_group.id, tr!("the settings sync group", in "a Signal group of a server's own, in a list of its channels").to_string())).chain(m.channels.iter().map(|c| (c.group.id, format!("#{}", c.name)))).filter(|(g, _)| owed.contains_key(g)).collect();
    let everyone: BTreeSet<&Aci> = owed.values().flatten().collect();
    let mut people: Vec<RemovingPerson> = everyone
        .iter()
        .map(|a| {
            let places = |f: &dyn Fn(&GroupInfo) -> bool| -> Vec<String> { order.iter().filter(|(g, _)| owed[g].contains(*a) && groups.get(g).is_some_and(f)).map(|(_, n)| n.clone()).collect() };
            let (inside, asked) = (places(&|i| i.members.contains(*a)), places(&|i| i.pending.contains(*a) || i.requesting.contains(*a)));
            let text = if !inside.is_empty() {
                tr!("Still in {groups}", in "someone who is being taken out of a server's Signal groups", groups = some(&inside))
            } else if !asked.is_empty() {
                tr!("Still invited to {groups}, or asking to join", in "someone who is being taken out of a server's Signal groups", groups = some(&asked))
            } else {
                tr!("Making sure they're out", in "someone who is being taken out of a server's Signal groups").into()
            };
            RemovingPerson { aci: a.0.clone(), name: name(a), text }
        })
        .collect();
    people.sort_by_key(|p| p.name.to_lowercase());
    let more = (people.len() > LISTED).then(|| tr_n!(n = people.len() - LISTED, "and 1 more", "and {n} more", in "under a list of people: how many it leaves out"));
    people.truncate(LISTED);

    let names_of = |pick: &dyn Fn(&GroupId) -> bool| -> (Vec<String>, Vec<String>) {
        let gs: Vec<&(GroupId, String)> = order.iter().filter(|(g, _)| pick(g)).collect();
        // Who could do it in every one of them; members, not a stranger.
        let mut who: Option<HashSet<&Aci>> = None;
        for (g, _) in &gs {
            let admins: HashSet<&Aci> = groups.get(g).map(|i| i.admins.iter().filter(|a| *a != me && m.is_member(a)).collect()).unwrap_or_default();
            who = Some(match who {
                None => admins,
                Some(w) => w.intersection(&admins).copied().collect(),
            });
        }
        let mut who: Vec<String> = who.unwrap_or_default().into_iter().map(name).collect();
        who.sort_by_key(|n| n.to_lowercase());
        (gs.into_iter().map(|(_, n)| n.clone()).collect(), who)
    };
    let admin = |g: &GroupId| groups.get(g).is_some_and(|i| i.admins.contains(me));
    let not_ours = names_of(&|g| !admin(g));
    let refused = names_of(&|g| admin(g) && going.trouble.get(g) == Some(&Trouble::Refused));
    let troubles: Vec<Trouble> = order.iter().filter(|(g, _)| admin(g)).filter_map(|(g, _)| going.trouble.get(g).copied()).collect();
    // A limit or a check holds up everything, whichever group met it.
    let held = going.trouble.values().copied().find(Trouble::holds_all);
    let mut note: Vec<String> = vec![];
    let ours = order.len() - not_ours.0.len();
    if ours > 0 && going.busy {
        note.push(tr!("Taking them out now.").into());
    } else if let Some(t) = held.filter(|_| ours > 0) {
        note.push(match t {
            Trouble::Check(why) => lang::sentences([lang::ended(why), tr!("sigcord tries again after that.").into()]),
            _ => tr!("Signal is limiting how fast this device sends. sigcord will try again by itself.").into(),
        });
    } else if troubles.contains(&Trouble::Later) {
        note.push(tr!("Signal didn't take the change yet. sigcord keeps trying by itself.").into());
    } else if refused.0.is_empty() && ours > 0 {
        note.push(tr!("Taking them out now.").into());
    }
    if !refused.0.is_empty() && !going.busy {
        note.push(tr!("Signal didn't let this device change {groups}.", groups = some(&refused.0)));
        note.push(who_can(&refused.1));
    }
    if !not_ours.0.is_empty() {
        note.push(tr!("You aren't a Signal admin of {groups}.", groups = some(&not_ours.0)));
        note.push(who_can(&not_ours.1));
    }
    let retry = (!going.busy && held.is_none() && !troubles.is_empty()).then(|| tr!("Try Again", in "a button").to_string());
    Some(RemovingView { title: tr!("Still Being Removed", in "a heading: people who are being taken out of a server's Signal groups").into(), people, more, note: lang::sentences(note), retry })
}

/// Who can take them out instead: their client does, once it runs.
fn who_can(names: &[String]) -> String {
    match names {
        [] => tr!("Nobody else we know of can either.", in "after: Signal didn't let this device change #general.").into(),
        [one] => tr!("{name} can: it happens when they next open sigcord.", name = one),
        many => tr!("{names} can: it happens when one of them next opens sigcord.", names = lang::list(&many[..many.len().min(4)])),
    }
}

/// "#a, #b and #c"; past three, "#a, #b and 4 more".
fn some(places: &[String]) -> String {
    lang::list_some(places, 3, 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(s: &str) -> Aci {
        Aci(s.into())
    }

    #[test]
    fn removals_go_first_and_the_control_group_before_the_channels() {
        let (c, x, y) = (GroupId([1; 32]), GroupId([2; 32]), GroupId([3; 32]));
        let out = |who: &str| vec![a(who)];
        let plan = Plan {
            ops: vec![
                (x, GroupChange { add_members: out("new"), remove_members: out("zed"), title: Some("t".into()), ..Default::default() }),
                (y, GroupChange { title: Some("t".into()), ..Default::default() }),
                (c, GroupChange { remove_members: out("zed"), ..Default::default() }),
            ],
            ..Default::default()
        };
        let got = in_order(&plan, &c);
        assert_eq!(got.iter().map(|(g, _)| *g).collect::<Vec<_>>(), [c, x, x, y]);
        let removal = GroupChange { remove_members: out("zed"), ..Default::default() };
        assert_eq!((&got[0].1, &got[1].1), (&removal, &removal), "nothing else in a removal's change");
        assert_eq!(got[2].1, GroupChange { add_members: out("new"), title: Some("t".into()), ..Default::default() });
    }

    #[test]
    fn when_to_try_again() {
        let first = Duration::from_secs(10);
        let secs = |t: &[Trouble], removing, fails| next_try(t, removing, fails, first, 0).map(|d| d.as_secs());
        let later = [Trouble::Later];
        assert_eq!([1, 2, 3, 4, 5, 6, 60].map(|n| secs(&later, true, n).unwrap()), [10, 20, 40, 80, 160, 300, 300]);
        assert_eq!(secs(&later, false, 60), Some(3600), "nobody is waiting to be let out of it");
        assert_eq!(next_try(&later, true, 60, first, 999).unwrap().as_secs(), 359, "up to a fifth more");
        assert_eq!(secs(&[Trouble::Refused], true, 1), None);
        assert_eq!(secs(&[Trouble::Refused, Trouble::Later], true, 1), Some(10));
        assert_eq!(secs(&[Trouble::Limited(None)], true, 1), Some(60));
        assert_eq!(secs(&[Trouble::Limited(Some(Duration::from_secs(5)))], true, 3), Some(40), "never sooner than we would have");
        assert_eq!(secs(&[Trouble::Limited(Some(Duration::from_secs(9_999_999)))], true, 1), Some(86_400));
        assert_eq!(secs(&[Trouble::Check("")], true, 1), Some(3600));
    }

    /// Night Owls with Ada and Bo as admins of its groups, and Zed out of
    /// it but still in them.
    fn owls() -> (Manifest, HashMap<GroupId, GroupInfo>) {
        let (control, general) = (GroupId([1; 32]), GroupId([2; 32]));
        let group = |id| GroupRef { id, master_key: None };
        let mut m = Manifest::new("Night Owls", a("me"), group(control));
        for who in ["Ada", "Bo"] {
            m.members.insert(a(who), Default::default());
        }
        m.channels.push_back(crate::manifest::Channel {
            id: ChannelId("general".into()),
            group: group(general),
            name: "general".into(),
            topic: String::new(),
            category: None,
            position: 0,
            kind: Default::default(),
            visibility: Default::default(),
            opt_in: false,
            slowmode: 0,
            forum: false,
            media: false,
            age_restricted: false,
            tags: vec![],
            overrides: vec![],
        });
        m.removed.insert(a("Zed"));
        let info = |id| GroupInfo {
            group: group(id),
            title: String::new(),
            description: String::new(),
            members: ["me", "Ada", "Bo", "Zed"].map(a).into(),
            admins: ["me", "Ada", "Bo"].map(a).into(),
            announcement_only: false,
            pending: Default::default(),
            requesting: Default::default(),
            invite_link: None,
            disappearing_timer: None,
            access: Default::default(),
            avatar: String::new(),
            ended: false,
        };
        (m, [control, general].map(|g| (g, info(g))).into())
    }

    #[test]
    fn what_moderators_read() {
        let (m, mut groups) = owls();
        let (control, general) = (GroupId([1; 32]), GroupId([2; 32]));
        let owed: Owed = [control, general].map(|g| (g, [a("Zed")].into())).into();
        let show = |groups: &HashMap<GroupId, GroupInfo>, trouble: &[(GroupId, Trouble)], busy| {
            let trouble = trouble.iter().copied().collect();
            let v = view(&m, groups, &a("me"), &|x| x.0.clone(), &Going { owed: &owed, trouble: &trouble, busy }).unwrap();
            (v.people[0].text.clone(), v.note, v.retry.is_some())
        };
        let both = "Still in the settings sync group and #general".to_string();
        assert_eq!(show(&groups, &[], true), (both.clone(), "Taking them out now.".into(), false));
        assert_eq!(show(&groups, &[(general, Trouble::Later)], false).1, "Signal didn't take the change yet. sigcord keeps trying by itself.");
        assert_eq!(
            show(&groups, &[(general, Trouble::Refused)], false),
            (both, "Signal didn't let this device change #general. Ada and Bo can: it happens when one of them next opens sigcord.".into(), true)
        );
        let (_, note, retry) = show(&groups, &[(control, Trouble::Check("Signal wants to check you're human"))], false);
        assert_eq!((note.as_str(), retry), ("Signal wants to check you're human. sigcord tries again after that.", false));
        // Only invited to one, and nowhere to be seen in the other.
        groups.get_mut(&control).unwrap().members.remove(&a("Zed"));
        let g = groups.get_mut(&general).unwrap();
        g.members.remove(&a("Zed"));
        g.pending.insert(a("Zed"));
        assert_eq!(show(&groups, &[], false).0, "Still invited to #general, or asking to join");
        groups.get_mut(&general).unwrap().pending.clear();
        assert_eq!(show(&groups, &[], false).0, "Making sure they're out");
        // Not our admin: nothing shows once our copy says they're gone.
        groups.values_mut().for_each(|g| g.admins = [a("Ada")].into());
        assert!(still_owed(&owed, &m, &groups, &a("me")).is_empty());
    }

    #[test]
    fn who_can_and_where() {
        let l = |n: &[&str]| n.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(some(&l(&["#a", "#b", "#c", "#d"])), "#a, #b and 2 more");
        assert_eq!(who_can(&l(&["Ada", "Bo"])), "Ada and Bo can: it happens when one of them next opens sigcord.");
        assert_eq!(who_can(&[]), "Nobody else we know of can either.");
    }
}
