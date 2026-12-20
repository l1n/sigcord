//! Who New Message offers, one list for every app: Note to Self first,
//! then our contacts A to Z, each once, named as we'd name them in a chat
//! (their name, else their number, else core's name for them); and whom a
//! search of it finds. The apps draw the rows.

use crate::backend::Contact;
use crate::ids::Aci;
use serde::{Deserialize, Serialize};

/// One row of New Message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewMessagePerson {
    pub aci: String,
    pub name: String,
    /// Under the name, when Signal gave one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<String>,
    /// Us: Note to Self (drawn with its note, not our picture).
    #[serde(default)]
    pub me: bool,
}

/// What Note to Self is called (as Home calls the chat).
pub const NOTE_TO_SELF: &str = "Note to Self";

/// The list from `contacts`: Note to Self first, then everyone else once,
/// by name, ignoring case. `name_of` names someone whose contact has
/// neither a name nor a number.
pub fn people(contacts: Vec<Contact>, me: &Aci, name_of: impl Fn(&Aci) -> String) -> Vec<NewMessagePerson> {
    let mut seen = std::collections::HashSet::new();
    let mut out: Vec<NewMessagePerson> = contacts
        .into_iter()
        .filter(|c| &c.aci != me && seen.insert(c.aci.clone()))
        .map(|c| {
            let number = c.number.map(|n| n.trim().to_string()).filter(|n| !n.is_empty());
            let name = Some(c.name.trim()).filter(|n| !n.is_empty()).map(String::from).or_else(|| number.clone()).unwrap_or_else(|| name_of(&c.aci));
            NewMessagePerson { aci: c.aci.0, name, number, me: false }
        })
        .collect();
    out.sort_by_cached_key(|p| p.name.to_lowercase());
    out.insert(0, NewMessagePerson { aci: me.0.clone(), name: NOTE_TO_SELF.into(), number: None, me: true });
    out
}

/// Those a search for `query` finds, in the list's order: a name with it
/// in, ignoring case, or a number. Everyone for an empty one.
pub fn matching(people: &[NewMessagePerson], query: &str) -> Vec<NewMessagePerson> {
    people.iter().filter(|p| finds(query, &[&p.name, p.number.as_deref().unwrap_or("")])).cloned().collect()
}

/// A search's rule, here and in the share picker's
/// ([`crate::share::matching`]): `query`, trimmed, in any of `texts`,
/// ignoring case. An empty one finds everything.
pub fn finds(query: &str, texts: &[&str]) -> bool {
    let q = query.trim().to_lowercase();
    q.is_empty() || texts.iter().any(|t| t.to_lowercase().contains(&q))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contact(aci: &str, name: &str, number: Option<&str>) -> Contact {
        Contact { aci: Aci(aci.into()), name: name.into(), number: number.map(String::from) }
    }

    #[test]
    fn note_to_self_first_then_everyone_once_a_to_z() {
        let me = Aci("me".into());
        let list = people(
            vec![
                contact("b", "bo", None),
                contact("me", "Myself", None),
                contact("a", " Ada ", Some("+1 555 0100")),
                contact("n", "", Some("+1 555 0199")),
                contact("x", "", None),
                contact("a", "Ada again", None),
            ],
            &me,
            |a| format!("User {}", a.0),
        );
        let names: Vec<&str> = list.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Note to Self", "+1 555 0199", "Ada", "bo", "User x"]);
        assert!(list[0].me && list[0].aci == "me" && !list[1].me);
        assert_eq!(list[2].number.as_deref(), Some("+1 555 0100"));
    }

    #[test]
    fn a_search_finds_names_and_numbers() {
        let list = people(vec![contact("a", "Ada Lovelace", Some("+15550100")), contact("b", "Bo", None)], &Aci("me".into()), |_| String::new());
        let found = |q: &str| matching(&list, q).into_iter().map(|p| p.name).collect::<Vec<_>>();
        assert_eq!(found(""), ["Note to Self", "Ada Lovelace", "Bo"]);
        assert_eq!(found(" LOVE"), ["Ada Lovelace"]);
        assert_eq!(found("0100"), ["Ada Lovelace"]);
        assert_eq!(found("note"), ["Note to Self"]);
        assert!(found("zz").is_empty());
    }
}
