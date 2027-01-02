//! New Group (an ordinary Signal group, outside any server) and Introduce
//! (one with two people we know and a message to them both): the words,
//! what the forms hold, and what's said once it's made (see DESIGN.md,
//! Plain Signal groups, Starting one). `client/new_group.rs` makes them;
//! the apps draw this.

use crate::new_message::NewMessagePerson;
use crate::{lang, tr};
use serde::{Deserialize, Serialize};

/// Both dialogs' own words, on both apps.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Words {
    /// The button beside New Message, and the dialog's title.
    pub new_group: &'static str,
    pub intro: &'static str,
    /// The people search's placeholder.
    pub search: &'static str,
    /// A search that finds no one.
    pub empty: &'static str,
    pub name: &'static str,
    pub photo: &'static str,
    pub change_photo: &'static str,
    pub remove_photo: &'static str,
    pub create: &'static str,
    pub creating: &'static str,
    /// Go to the group we already have.
    pub open_existing: &'static str,
    /// The row in a person's menu.
    pub introduce_to: &'static str,
    /// Introduce's message box.
    pub message: &'static str,
    pub introduce: &'static str,
    pub introducing: &'static str,
    /// Back to picking the other person.
    pub back: &'static str,
}

pub fn words() -> Words {
    Words {
        new_group: tr!("New Group", in "a button, and the title of what it opens: makes an ordinary Signal group"),
        intro: tr!("An ordinary Signal group. It shows up under Signal, and in everyone's Signal app."),
        search: tr!("Search people", in "an empty box to search in"),
        empty: tr!("No one by that name in your Signal contacts."),
        name: tr!("Group name (required)", in "an empty box to write in"),
        photo: tr!("Add photo", in "a button: for a new group"),
        change_photo: tr!("Change photo", in "a button: a new group's"),
        remove_photo: tr!("Remove photo", in "a button: a new group's"),
        create: tr!("Create Group", in "a button"),
        creating: tr!("Creating…", in "on a button, while the group is being made"),
        open_existing: tr!("Open", in "a button: opens a group you already have"),
        introduce_to: tr!("Introduce to…", in "somebody's menu: to somebody else you know"),
        message: tr!("Message to both", in "over a box: what two people you introduce to each other will read"),
        introduce: tr!("Introduce", in "a button: introduces two people to each other"),
        introducing: tr!("Introducing…", in "on a button, while two people are being introduced"),
        back: tr!("Back", in "a button: to pick another person"),
    }
}

/// A group we already have with just the people picked, as Signal's apps
/// point out when making another.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExistingGroup {
    /// Base64 Signal group id.
    pub group: String,
    pub title: String,
    /// New Group's line, or Introduce's checkbox.
    pub label: String,
}

/// A username search from New Group or Introduce: whom to add, or what to
/// say.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoundPerson {
    pub person: Option<NewMessagePerson>,
    pub notice: Option<String>,
}

/// Introduce, once both people are picked: everything to confirm.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntroduceForm {
    /// Names this form (see [`NewGroupAsk::key`]).
    pub key: String,
    /// "Introduce Ada to Linus".
    pub title: String,
    /// The group's name to start from, and the message: both to edit.
    pub name: String,
    pub message: String,
    /// What confirming does, and what they'll see of each other.
    pub note: String,
    /// Post in this one instead (on until turned off).
    pub existing: Option<ExistingGroup>,
}

/// What a form asks for.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewGroupAsk {
    /// The form's own, from when it opened ([`new_key`]): however often
    /// it's sent (a double click, a retry), it makes one group and posts
    /// one message.
    pub key: String,
    #[serde(default)]
    pub title: String,
    /// A picture file for the group's photo.
    #[serde(default)]
    pub photo: Option<String>,
    /// ACIs, besides us.
    pub members: Vec<String>,
    /// Introduce's message, posted in it; None for New Group.
    #[serde(default)]
    pub message: Option<String>,
    /// Introduce: post in this group we have (base64), and make none.
    #[serde(default)]
    pub existing: Option<String>,
}

/// The group, and what to say about it (someone invited, or left out).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewGroupMade {
    pub group: String,
    pub notice: Option<String>,
}

/// A form's key.
pub fn new_key() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Whether a name is really a phone number, which never goes to others.
fn is_number(name: &str) -> bool {
    name.chars().any(|c| c.is_ascii_digit()) && name.chars().all(|c| c.is_ascii_digit() || " +-().".contains(c))
}

/// What to call someone to somebody else: their own Signal name rather
/// than ours for them (a contact's name can be private), never a number;
/// None when we know neither.
pub fn name_to_others(profile: &str, contact: &str) -> Option<String> {
    [profile, contact].into_iter().map(str::trim).find(|n| !n.is_empty() && !is_number(n)).map(String::from)
}

/// "Ada" of "Ada Lovelace".
fn first(name: &str) -> &str {
    name.split_whitespace().next().unwrap_or(name)
}

/// The group's name and the message to start from, for two people by the
/// names others may see: by first name, unless they share it.
// Not translated: both are for two other people, whatever they read.
pub fn introduction(a: Option<&str>, b: Option<&str>) -> (String, String) {
    let (Some(a), Some(b)) = (a, b) else {
        return ("Introduction".into(), "You two should meet!".into());
    };
    let (x, y) = if first(a).to_lowercase() == first(b).to_lowercase() { (a, b) } else { (first(a), first(b)) };
    let name = format!("{x} & {y}");
    let name = if name.chars().count() > crate::plain_group::TITLE_MAX { "Introduction".into() } else { name };
    (name, format!("{x}, meet {y}! {y}, meet {x}!"))
}

/// What Introduce says before it's confirmed. The profiles: a Signal
/// group's members hold each other's profile keys.
pub fn introduce_note() -> &'static str {
    tr!("This makes a Signal group with the three of you and posts your message there. They'll see each other's Signal name and photo, and can message each other from there.")
}

pub fn introduce_title(a: &str, b: Option<&str>) -> String {
    match b {
        Some(b) => tr!("Introduce {name} to {other}", in "a title: two people, to each other", name = a, other = b),
        None => tr!("Introduce {name} to…", in "a title, while the other person is being picked", name = a),
    }
}

/// What to say once it's made: nothing when everyone's in. `invited`
/// can't be added by us, so Signal asks them first; `left_out` are neither
/// in nor invited; `posted`: a message went to those who are in.
pub fn made_notice(invited: &[String], left_out: &[String], posted: bool) -> Option<String> {
    let mut out = vec![];
    if !invited.is_empty() {
        out.push(tr!("{names} couldn't be added directly, so Signal invited them instead. They won't see any messages until they accept.", names = lang::list(invited)));
        if posted {
            out.push(tr!("Your message won't be there when they do, so say hello again then.").into());
        }
    }
    if !left_out.is_empty() {
        out.push(tr!("{names} couldn't be added. Try again from the group's {button}.", names = lang::list(left_out), button = crate::plain_group::INVITE_PEOPLE));
    }
    (!out.is_empty()).then(|| lang::sentences(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_introduction_names_them_as_others_may_see_them() {
        let said = |a: Option<&str>, b: Option<&str>| introduction(a, b);
        assert_eq!(said(Some("Ada Lovelace"), Some("Linus")), ("Ada & Linus".into(), "Ada, meet Linus! Linus, meet Ada!".into()));
        assert_eq!(said(Some("Sam Reed"), Some("sam Poe")).0, "Sam Reed & sam Poe", "both first names the same: whole names");
        assert_eq!(said(None, Some("Linus")), ("Introduction".into(), "You two should meet!".into()));
        let long = "x".repeat(30);
        assert_eq!(said(Some(&long), Some("Bo")).0, "Introduction", "past Signal's 32 characters");
    }

    #[test]
    fn never_a_number_and_their_own_name_first() {
        assert_eq!(name_to_others("Ada", "Ada (plumber)").as_deref(), Some("Ada"));
        assert_eq!(name_to_others(" ", "Ada").as_deref(), Some("Ada"));
        assert_eq!(name_to_others("", "+1 (555) 010-0199"), None);
        assert_eq!(name_to_others("+15550100", "Bo").as_deref(), Some("Bo"));
        assert_eq!(name_to_others("7 of 9", "").as_deref(), Some("7 of 9"));
    }

    #[test]
    fn nobody_lost_without_a_word() {
        let n = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(made_notice(&[], &[], true), None);
        let s = made_notice(&n(&["Ada"]), &[], true).unwrap();
        assert!(s.starts_with("Ada couldn't be added directly") && s.contains("until they accept") && s.contains("say hello again"), "{s}");
        assert!(!made_notice(&n(&["Ada"]), &[], false).unwrap().contains("hello"));
        let s = made_notice(&n(&["Ada"]), &n(&["Bo", "Cy"]), false).unwrap();
        assert!(s.contains("Bo and Cy couldn't be added."), "{s}");
    }
}
