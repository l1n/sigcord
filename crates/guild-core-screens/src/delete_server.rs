//! Deleting a server (Discord's Delete Server, the owner's alone), as far
//! as Signal allows: groups can't be destroyed, so the owner empties them
//! and leaves. See DESIGN.md, Deleting a server.
//!
//! This holds the parts with no state of their own: what a client keeps
//! of a deleted server (a [`DeletedServer`]), what is left to do to its
//! groups ([`plan`]), and the words. The engine (`engine/deleted.rs`) and
//! the client (`client/delete_server.rs`) do the rest.

use crate::backend::{GroupChange, GroupInfo};
use crate::ids::*;
use crate::manifest::Manifest;
use crate::{tr, tr_n};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};

/// What a client keeps of a server deleted while it was in it: enough to
/// say what it was, to hide its groups everywhere, to drop anything still
/// on its way from them, and to ignore whatever else is said about it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeletedServer {
    pub name: String,
    pub owner: Aci,
    /// When it was deleted (ms).
    pub at: u64,
    /// Its control group, then each channel's.
    pub groups: Vec<GroupId>,
    /// We deleted it, here, and its groups aren't all emptied and left
    /// yet: carried on at each start until they are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finishing: Option<Finishing>,
}

/// The owner's device that deleted a server, until it's done.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Finishing {
    /// The deletion as it goes to the control group: sent again (the
    /// same change, so nobody takes it twice) until it has gone out, and
    /// nobody is taken out of anything before it has.
    pub mark: crate::delta::ManifestDelta,
    #[serde(default)]
    pub sent: bool,
}

/// What deleting still needs done to a server's groups, as they are now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    /// Changes we can make: everyone else out (members, the invited and
    /// those asking to join) and the link off.
    pub ops: Vec<(GroupId, GroupChange)>,
    /// Groups we're in with nobody else and no link left: ours to leave.
    pub leave: Vec<GroupId>,
    /// Groups we're in that still hold others, where we aren't a Signal
    /// admin and so can't take them out. Left as they are, once nothing
    /// else is left to do.
    pub stuck: Vec<GroupId>,
}

impl Plan {
    /// Every group is emptied, or as empty as we can make it.
    pub fn settled(&self) -> bool {
        self.ops.is_empty()
    }
}

/// What's left of deleting a server whose groups are `groups`, given what
/// we know of them. Groups we aren't in (any more) need nothing from us.
pub fn plan(groups: &[GroupId], info: &HashMap<GroupId, GroupInfo>, me: &Aci) -> Plan {
    let mut out = Plan::default();
    let mut seen = BTreeSet::new();
    for g in groups {
        if !seen.insert(*g) {
            continue;
        }
        let Some(i) = info.get(g).filter(|i| i.members.contains(me)) else { continue };
        let others: BTreeSet<Aci> = i.members.iter().chain(&i.pending).chain(&i.requesting).filter(|a| *a != me).cloned().collect();
        let link = i.invite_link.is_some();
        if others.is_empty() && !link {
            out.leave.push(*g);
        } else if i.admins.contains(me) {
            let change = GroupChange { remove_members: others.into_iter().collect(), invite_link: link.then_some(false), ..Default::default() };
            out.ops.push((*g, change));
        } else {
            out.stuck.push(*g);
        }
    }
    out
}

/// Why a server made under our PNI can't be deleted, or `None` when it
/// can (see DESIGN.md, Deleting a server, Made under our PNI). Nobody
/// can be told it's deleted, so only one nobody but us could have used:
/// owned by that PNI and naming no other member, with us in each of its
/// groups (`info`, as we know them) and nobody else there, invited or
/// asking to join included. Our PNI there counts too: it would be taken
/// out as anyone else is, which we can't count on for a PNI, and then
/// the deletion couldn't finish.
pub fn pni_refusal(m: &Manifest, info: &HashMap<GroupId, GroupInfo>, me: &Aci, pni: &Aci) -> Option<String> {
    let name = &m.name;
    if &m.owner != pni || pni == me {
        return Some(tr!("{name} wasn't made under our PNI."));
    }
    let n = m.members.keys().filter(|a| *a != pni).count();
    if n > 0 {
        return Some(tr_n!(n, "{name} has 1 other member: nobody could be told it's deleted.", "{name} has {n} other members: nobody could be told it's deleted."));
    }
    let groups = std::iter::once((None, m.control_group.id)).chain(m.channels.iter().map(|c| (Some(c.name.as_str()), c.group.id)));
    for (channel, g) in groups {
        let Some(i) = info.get(&g).filter(|i| i.members.contains(me)) else {
            return Some(match channel {
                None => tr!("{name}: we aren't in the Signal group of its control group, so can't see who is."),
                Some(channel) => tr!("{name}: we aren't in the Signal group of #{channel}, so can't see who is."),
            });
        };
        let n = i.members.iter().chain(&i.pending).chain(&i.requesting).filter(|a| *a != me).collect::<BTreeSet<_>>().len();
        if n > 0 {
            return Some(match channel {
                None => tr_n!(
                    n,
                    "{name}: the Signal group of its control group has 1 other in it (members, invited or asking to join).",
                    "{name}: the Signal group of its control group has {n} others in it (members, invited or asking to join)."
                ),
                Some(channel) => tr_n!(
                    n,
                    "{name}: the Signal group of #{channel} has 1 other in it (members, invited or asking to join).",
                    "{name}: the Signal group of #{channel} has {n} others in it (members, invited or asking to join)."
                ),
            });
        }
    }
    None
}

/// The notice when a server we're in is deleted: `by` is its owner's name
/// (none on the owner's other devices: it was you).
pub fn notice(by: Option<&str>, server: &str) -> String {
    match (by, server.trim()) {
        (None, "") => tr!("You deleted a server.").into(),
        (None, server) => tr!("You deleted {server}.", in "a server"),
        (Some(name), "") => tr!("{name} deleted a server."),
        (Some(name), server) => tr!("{name} deleted {server}.", in "a server"),
    }
}

/// The notice on the owner's device when deleting couldn't finish yet:
/// it carries on by itself.
pub fn unfinished_notice(server: &str) -> String {
    tr!("{server} is deleted, but some of its Signal groups couldn't be emptied yet. sigcord will keep trying.")
}

/// What failed, for `group_change_words`: taking people out of the groups,
/// or leaving them.
pub fn couldnt_empty(server: &str) -> String {
    tr!("Couldn't take everyone out of the Signal groups of {server}")
}

pub fn couldnt_leave(server: &str) -> String {
    tr!("Couldn't leave the Signal groups of {server}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::GroupLink;

    fn aci(n: u8) -> Aci {
        Aci(format!("00000000-0000-4000-8000-0000000000{n:02x}"))
    }

    fn group(n: u8, members: &[u8], admins: &[u8]) -> GroupInfo {
        GroupInfo {
            group: GroupRef { id: GroupId([n; 32]), master_key: None },
            title: String::new(),
            description: String::new(),
            members: members.iter().map(|m| aci(*m)).collect(),
            admins: admins.iter().map(|m| aci(*m)).collect(),
            announcement_only: false,
            pending: Default::default(),
            requesting: Default::default(),
            invite_link: None,
            disappearing_timer: None,
            access: Default::default(),
            avatar: String::new(),
            ended: false,
        }
    }

    #[test]
    fn everyone_else_out_and_the_link_off_then_leave() {
        let me = aci(1);
        let mut control = group(1, &[1, 2], &[1, 2]);
        control.invite_link = Some(GroupLink { url: "https://signal.group/#x".into(), approval: true });
        control.requesting.insert(aci(4));
        let mut general = group(2, &[1, 3], &[1]);
        general.pending.insert(aci(5));
        let empty = group(3, &[1], &[1]);
        let theirs = group(4, &[1, 6], &[6]);
        let gone = group(5, &[6], &[6]);
        let info: HashMap<GroupId, GroupInfo> = [&control, &general, &empty, &theirs, &gone].iter().map(|g| (g.group.id, (*g).clone())).collect();
        let ids: Vec<GroupId> = [1u8, 2, 3, 4, 5, 2].iter().map(|n| GroupId([*n; 32])).collect();
        let p = plan(&ids, &info, &me);
        assert_eq!(
            p.ops,
            vec![
                (GroupId([1; 32]), GroupChange { remove_members: vec![aci(2), aci(4)], invite_link: Some(false), ..Default::default() }),
                (GroupId([2; 32]), GroupChange { remove_members: vec![aci(3), aci(5)], ..Default::default() }),
            ],
            "the other admin, whoever asked, whoever was invited; each group once"
        );
        assert_eq!(p.leave, vec![GroupId([3; 32])]);
        assert_eq!(p.stuck, vec![GroupId([4; 32])], "not ours to empty");
        assert!(!p.settled());
        // A group with only us but its link still on isn't done.
        let mut lone = group(7, &[1], &[1]);
        lone.invite_link = Some(GroupLink { url: "u".into(), approval: false });
        let p = plan(&[lone.group.id], &[(lone.group.id, lone.clone())].into(), &me);
        assert_eq!(p.ops, vec![(lone.group.id, GroupChange { invite_link: Some(false), ..Default::default() })]);
    }

    /// A server made under `pni` with #general, both groups holding only us.
    fn made_under(pni: &Aci, me: &Aci) -> (Manifest, HashMap<GroupId, GroupInfo>) {
        let mut m = Manifest::new("The Spire", pni.clone(), GroupRef { id: GroupId([1; 32]), master_key: None });
        let general = serde_json::json!({"id": "general", "group": GroupRef { id: GroupId([2; 32]), master_key: None }, "name": "general", "position": 0});
        m.channels.push_back(serde_json::from_value(general).unwrap());
        let ours = |n: u8| {
            let mut g = group(n, &[], &[]);
            g.members = [me.clone()].into();
            g.admins = [me.clone()].into();
            (g.group.id, g)
        };
        (m, [ours(1), ours(2)].into())
    }

    #[test]
    fn a_server_made_under_our_pni_only_while_nobody_else_could_use_it() {
        let (me, pni) = (aci(1), aci(0xf1));
        let (m, info) = made_under(&pni, &me);
        assert_eq!(pni_refusal(&m, &info, &me, &pni), None);
        let why = |m: &Manifest, info: &HashMap<GroupId, GroupInfo>| pni_refusal(m, info, &me, &pni).unwrap();

        // Not ours, or not under our PNI.
        assert_eq!(pni_refusal(&m, &info, &me, &aci(9)).unwrap(), "The Spire wasn't made under our PNI.");
        assert!(pni_refusal(&m, &info, &pni, &pni).unwrap().contains("wasn't made under our PNI"), "a PNI that's our ACI isn't one");
        // Anyone else named in it.
        let mut named = m.clone();
        named.members.insert(aci(3), Default::default());
        assert_eq!(why(&named, &info), "The Spire has 1 other member: nobody could be told it's deleted.");
        // Anyone else in a group, however they're there, our PNI too.
        for (k, who) in [(0, aci(3)), (1, aci(4)), (2, aci(5)), (1, pni.clone())] {
            let mut info = info.clone();
            let g = info.get_mut(&GroupId([2; 32])).unwrap();
            [&mut g.members, &mut g.pending, &mut g.requesting][k].insert(who);
            assert_eq!(why(&m, &info), "The Spire: the Signal group of #general has 1 other in it (members, invited or asking to join).");
        }
        // A group we aren't in, or don't know: we can't tell.
        let mut left = info.clone();
        left.get_mut(&GroupId([1; 32])).unwrap().members.clear();
        assert_eq!(why(&m, &left), "The Spire: we aren't in the Signal group of its control group, so can't see who is.");
        left.remove(&GroupId([1; 32]));
        assert!(why(&m, &left).contains("we aren't in"));
    }

    #[test]
    fn words() {
        assert_eq!(notice(Some("Ada"), "Night Owls"), "Ada deleted Night Owls.");
        assert_eq!(notice(None, " "), "You deleted a server.");
        assert!(unfinished_notice("Night Owls").starts_with("Night Owls is deleted"));
        assert_eq!(couldnt_empty("Night Owls"), "Couldn't take everyone out of the Signal groups of Night Owls");
    }
}
