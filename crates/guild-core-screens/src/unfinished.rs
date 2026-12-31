//! What we changed in a server that Signal hasn't taken yet: edits not
//! sent, and Signal groups to leave after deleting a channel or leaving
//! the server (see DESIGN.md, Reconciliation, "Groups still to leave").
//! No state of its own: `engine/unsent.rs` and `engine/leaving.rs` keep
//! what's left, `client/unfinished.rs` works through it.

use crate::ids::*;
use crate::removals::{RemovingPerson, RemovingView, Trouble};
use serde::{Deserialize, Serialize};

/// The Signal groups of one server we're done with but may still be in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Leaving {
    /// The server's name, for when it's gone from our lists.
    pub server: String,
    pub groups: Vec<LeftGroup>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftGroup {
    pub group: GroupId,
    /// The channel deleted with it, whose group is emptied before we
    /// leave. None: we left the server, and only leave.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deleted: Option<String>,
}

/// One server's part of the card.
pub struct Row {
    pub server: ServerId,
    pub name: String,
    pub unsent: usize,
    pub groups: Vec<LeftGroup>,
    pub trouble: Trouble,
}

/// The card on Home while something is left that didn't go through the
/// first time. None when there's nothing.
pub fn view(rows: &[Row], busy: bool) -> Option<RemovingView> {
    let mut people = vec![];
    for r in rows {
        let mut row = |name: String, text: String| people.push(RemovingPerson { aci: String::new(), name, text });
        let left = r.groups.iter().filter(|g| g.deleted.is_none()).count();
        // Leaving is one of the edits not sent: said once.
        if left > 0 {
            let groups = if left == 1 { "one of its Signal groups".into() } else { format!("{left} of its Signal groups") };
            row(r.name.clone(), format!("You left, but you’re still in {groups}"));
        } else if r.unsent > 0 {
            let what = if r.unsent == 1 { "A change of yours hasn’t".into() } else { format!("{} changes of yours haven’t", r.unsent) };
            row(r.name.clone(), format!("{what} reached the others yet"));
        }
        for c in r.groups.iter().filter_map(|g| g.deleted.as_deref()) {
            row(format!("#{c}"), format!("Deleted from {}, but its Signal group isn’t emptied yet", r.name));
        }
    }
    if people.is_empty() {
        return None;
    }
    let held = rows.iter().map(|r| r.trouble).find(Trouble::holds_all);
    let note = if busy {
        "Trying now.".into()
    } else {
        match held {
            Some(Trouble::Check(why)) => format!("{why}. sigcord tries again after that."),
            Some(_) => "Signal is limiting how fast this device sends. sigcord will try again by itself.".into(),
            None if rows.iter().all(|r| r.trouble == Trouble::Refused) => "Signal didn’t let this device do it.".into(),
            None => "Signal didn’t take it yet. sigcord keeps trying by itself.".to_string(),
        }
    };
    let retry = (!busy && held.is_none()).then(|| "Try Again".to_string());
    Some(RemovingView { title: "Not Finished Yet".into(), people, more: None, note, retry })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(unsent: usize, groups: &[Option<&str>], trouble: Trouble) -> Row {
        let groups = groups.iter().enumerate().map(|(i, d)| LeftGroup { group: GroupId([i as u8; 32]), deleted: d.map(String::from) }).collect();
        Row { server: ServerId("s".into()), name: "Night Owls".into(), unsent, groups, trouble }
    }

    #[test]
    fn what_is_left_in_words() {
        let show = |r: Row| view(&[r], false).map(|v| v.people.into_iter().map(|p| (p.name, p.text)).collect::<Vec<_>>());
        let said = |n: &str, t: &str| (n.to_string(), t.to_string());
        assert_eq!(show(row(0, &[], Trouble::Later)), None);
        assert_eq!(show(row(1, &[], Trouble::Later)).unwrap(), [said("Night Owls", "A change of yours hasn’t reached the others yet")]);
        assert_eq!(
            show(row(2, &[Some("plans")], Trouble::Later)).unwrap(),
            [said("Night Owls", "2 changes of yours haven’t reached the others yet"), said("#plans", "Deleted from Night Owls, but its Signal group isn’t emptied yet")]
        );
        assert_eq!(show(row(1, &[None, None], Trouble::Later)).unwrap(), [said("Night Owls", "You left, but you’re still in 2 of its Signal groups")]);
    }

    #[test]
    fn how_it_goes() {
        let show = |t, busy| view(&[row(1, &[], t)], busy).map(|v| (v.note, v.retry.is_some())).unwrap();
        assert_eq!(show(Trouble::Later, false), ("Signal didn’t take it yet. sigcord keeps trying by itself.".into(), true));
        assert_eq!(show(Trouble::Later, true), ("Trying now.".into(), false));
        assert_eq!(show(Trouble::Refused, false), ("Signal didn’t let this device do it.".into(), true));
        assert!(!show(Trouble::Limited(None), false).1);
        assert_eq!(show(Trouble::Check("Signal wants to check you’re human"), false).0, "Signal wants to check you’re human. sigcord tries again after that.");
    }
}
