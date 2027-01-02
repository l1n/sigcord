//! Who New Message offers, one list for every app: Note to Self first,
//! then our contacts A to Z, each once, named as we'd name them in a chat
//! (their name, else their number, else core's name for them); and whom a
//! search of it finds. The apps draw the rows.

use crate::backend::Contact;
use crate::ids::Aci;
use crate::lang::Word;
pub use crate::matching::finds;
use crate::{tr, word};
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
pub const NOTE_TO_SELF: Word = word!("Note to Self", in "the name of your chat with yourself, as Signal calls it");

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
    out.insert(0, NewMessagePerson { aci: me.0.clone(), name: NOTE_TO_SELF.text().into(), number: None, me: true });
    out
}

/// Those a search for `query` finds, in the list's order: a name with it
/// in, ignoring case, or a number. Everyone for an empty one.
pub fn matching(people: &[NewMessagePerson], query: &str) -> Vec<NewMessagePerson> {
    people.iter().filter(|p| finds(query, &[&p.name, p.number.as_deref().unwrap_or("")])).cloned().collect()
}

/// New Message's own words, on both apps (the computer's dialog, the
/// phone's sheet). The phone's said "New message", "Search contacts" and
/// "No contacts match.", and nothing of what a username is; the
/// computer's are Discord's ("Select a Friend", "Type the name of a
/// friend") and say what to type.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Words {
    /// The button that opens it (a tooltip on the computer).
    pub open: &'static str,
    pub title: &'static str,
    /// Under the title.
    pub intro: &'static str,
    /// The contacts search's placeholder.
    pub search: &'static str,
    /// A search that finds no one.
    pub empty: &'static str,
    /// Over the username box.
    pub not_in_contacts: &'static str,
    /// The username box's placeholder.
    pub username: &'static str,
    /// Under it, until a search says something.
    pub hint: &'static str,
    pub find: &'static str,
    pub finding: &'static str,
}

pub fn words() -> Words {
    Words {
        open: tr!("New Message", in "a button: starts a chat with somebody"),
        title: tr!("Select a Friend", in "a title: whom to write to"),
        intro: tr!("Start a 1:1 Signal chat. It shows up under Signal, and on their phone as a normal Signal conversation."),
        search: tr!("Type the name of a friend"),
        empty: tr!("No one by that name in your Signal contacts."),
        not_in_contacts: tr!("Not in your contacts?"),
        username: tr!("name.42 or a signal.me link", in "an empty box: what a Signal username looks like"),
        hint: tr!("A username (a name, a dot and digits) or the signal.me link from their QR code. Finding someone doesn't tell them; messaging does."),
        find: tr!("Find", in "a button: looks up a Signal username"),
        finding: tr!("Finding…", in "on a button, while a Signal username is looked up"),
    }
}

/// How a username search went (`Client::find_person`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum Lookup {
    Found,
    NotFound,
    /// Not a username (nor a whole signal.me link).
    Invalid,
    /// Signal couldn't be asked: why.
    Failed { error: String },
}

/// What New Message's username search found: whom, or what to say.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FoundPerson {
    pub aci: Option<String>,
    pub notice: Option<String>,
}

/// What New Message says under the username box after a search for
/// `query` that didn't find anyone: no one has it, it isn't a username
/// (Signal's rule in plain words), or Signal couldn't be asked. None once
/// it found someone.
pub fn lookup_notice(query: &str, outcome: &Lookup) -> Option<String> {
    let q = query.trim();
    let link = crate::own_username::username_link(q).is_some();
    Some(match outcome {
        Lookup::Found => return None,
        Lookup::NotFound if link => tr!("No one on Signal has that username link. They may have reset it.").into(),
        Lookup::NotFound => tr!("No one on Signal has the username {username}.", username = q.trim_start_matches('@')),
        Lookup::Invalid if q.contains("signal.me") => tr!("That isn't a whole username link (signal.me/#eu/…). Copy it again from Signal.").into(),
        Lookup::Invalid => tr!("That isn't a Signal username: a name, a dot and at least two digits, like name.42.").into(),
        Lookup::Failed { error } => tr!("Couldn't look that up: {why}", in "a Signal username", why = error),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contact(aci: &str, name: &str, number: Option<&str>) -> Contact {
        Contact { aci: Aci(aci.into()), name: name.into(), number: number.map(String::from) }
    }

    #[test]
    fn a_username_search_that_found_no_one() {
        assert_eq!(lookup_notice("ada.42", &Lookup::Found), None);
        assert_eq!(lookup_notice(" @nobody.11 ", &Lookup::NotFound).unwrap(), "No one on Signal has the username nobody.11.");
        let link = format!("signal.me/#eu/{}", "a".repeat(64));
        assert!(lookup_notice(&link, &Lookup::NotFound).unwrap().contains("username link"));
        assert!(lookup_notice("signal.me/#eu/short", &Lookup::Invalid).unwrap().contains("whole username link"));
        assert!(lookup_notice("linus", &Lookup::Invalid).unwrap().contains("like name.42"));
        assert_eq!(lookup_notice("ada.42", &Lookup::Failed { error: "offline".into() }).unwrap(), "Couldn't look that up: offline");
        assert_eq!(words().title, "Select a Friend");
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
