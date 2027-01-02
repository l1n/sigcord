//! A contact card we make and send (docs/design/contact-cards.md): whose
//! it is, what of theirs goes, and what it'll look like. The apps hold a
//! [`Draft`] and draw what [`view`] makes of it; nothing goes that isn't in
//! the preview, and nothing of someone's is ticked before the person ticks
//! it. `client/share_contact.rs` finds the people and sends.

use crate::ids::Aci;
use crate::lang::Word;
use crate::special::{label_shown, ContactCard, ContactField, ContactView};
use crate::{tr, word};
use serde::{Deserialize, Serialize};

/// What a row of theirs is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Their Signal account: whoever gets it may write to them.
    Account,
    /// Their profile photo.
    Photo,
    Organization,
    Number,
    Email,
    Address,
}

/// Something of theirs that may go.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Field {
    pub kind: Kind,
    /// An account's id for `Account` and `Photo`; else the words that go.
    pub value: String,
    /// "Mobile", "Work", or their own name for it.
    #[serde(default)]
    pub label: String,
    /// It goes. Off until it's ticked.
    #[serde(default)]
    pub on: bool,
}

/// A card being made: theirs to tick, and what's typed, which goes as it's
/// typed. Empty: someone typed in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Draft {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub fields: Vec<Field>,
    /// Typed.
    #[serde(default)]
    pub number: String,
    #[serde(default)]
    pub email: String,
}

/// Lengths, in characters, of the form's boxes.
pub const NAME_MAX: usize = 100;
pub const NUMBER_MAX: usize = 40;
pub const EMAIL_MAX: usize = 254;
/// The most of each kind taken from the phone's own contacts.
const MOST: usize = 20;
const VALUE_MAX: usize = 500;

/// The form's words, on both apps.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Words {
    /// The attach menu's row, and what's under it on the phone.
    pub menu: &'static str,
    pub menu_note: &'static str,
    /// The list of people.
    pub pick: &'static str,
    pub search: &'static str,
    pub nobody: &'static str,
    /// Its other ways in.
    pub type_in: &'static str,
    pub type_in_note: &'static str,
    /// The phone's own picker.
    pub device: &'static str,
    pub device_note: &'static str,
    /// The form.
    pub title: &'static str,
    pub note: &'static str,
    pub name: &'static str,
    pub choose: &'static str,
    pub number: &'static str,
    pub email: &'static str,
    pub preview: &'static str,
    pub send: &'static str,
    pub name_max: usize,
    pub number_max: usize,
    pub email_max: usize,
}

pub fn words() -> Words {
    Words {
        menu: tr!("Contact", in "a row in a menu: sends one"),
        menu_note: tr!("Someone's name, and how to reach them"),
        pick: tr!("Select contact", in "a heading"),
        search: tr!("Search", in "an empty box to search in: people"),
        nobody: tr!("No contacts", in "in a list of people: nobody was found"),
        type_in: tr!("Type one in", in "a button: a contact"),
        type_in_note: tr!("A name, with a number or an email", in "under a button: to type a contact in"),
        device: tr!("From this phone's contacts"),
        device_note: tr!("sigcord sees only the one you pick", in "under a button: from this phone's contacts"),
        title: tr!("Share contact", in "a heading"),
        note: tr!("They get what's in the card, and nothing else."),
        name: tr!("Name", in "an empty box: a contact's"),
        choose: tr!("Choose what to share"),
        number: tr!("Add a phone number"),
        email: tr!("Add an email"),
        preview: tr!("Preview", in "a heading: what will be sent"),
        send: tr!("Send contact", in "a button"),
        name_max: NAME_MAX,
        number_max: NUMBER_MAX,
        email_max: EMAIL_MAX,
    }
}

const NO_NAME: Word = word!("Give the contact a name.");
const NO_WAY: Word = word!("Choose at least one way to reach them.");
const BAD_NUMBER: Word = word!("That doesn't look like a phone number.");
const BAD_EMAIL: Word = word!("That doesn't look like an email address.");

impl Draft {
    /// Someone Signal knows: their account, a photo if they've one, their
    /// number if we have it. `name`: their own, empty if we've none, for the
    /// number isn't put in its place unasked.
    pub fn of_person(who: &Aci, name: &str, number: Option<&str>, photo: bool) -> Draft {
        let mut d = Draft { name: one_line(name, NAME_MAX), ..Default::default() };
        let mut add = |kind, value: &str| d.fields.push(Field { kind, value: value.into(), label: String::new(), on: false });
        add(Kind::Account, &who.0);
        if photo {
            add(Kind::Photo, &who.0);
        }
        if let Some(n) = number.map(str::trim).filter(|n| !n.is_empty()) {
            add(Kind::Number, n);
        }
        d
    }

    /// One the phone's own picker gave.
    pub fn of_picked(c: &ContactCard) -> Draft {
        let mut d = Draft { name: one_line(&c.name, NAME_MAX), ..Default::default() };
        if !c.organization.trim().is_empty() && c.organization != c.name {
            d.fields.push(Field { kind: Kind::Organization, value: one_line(&c.organization, VALUE_MAX), label: String::new(), on: false });
        }
        for (kind, list) in [(Kind::Number, &c.numbers), (Kind::Email, &c.emails), (Kind::Address, &c.addresses)] {
            let mut had = vec![];
            for f in list {
                let value = one_line(&f.value, VALUE_MAX);
                if value.is_empty() || had.contains(&value) || had.len() == MOST {
                    continue;
                }
                had.push(value.clone());
                d.fields.push(Field { kind, value, label: one_line(&f.label, NAME_MAX), on: false });
            }
        }
        d
    }

    fn on(&self, kind: Kind) -> impl Iterator<Item = &Field> {
        self.fields.iter().filter(move |f| f.on && f.kind == kind)
    }

    /// Whose profile photo goes with it.
    pub fn photo(&self) -> Option<Aci> {
        self.on(Kind::Photo).next().map(|f| Aci(f.value.clone()))
    }

    /// What goes, its photo aside.
    fn card_so_far(&self) -> ContactCard {
        let of = |kind, typed: &str| -> Vec<ContactField> {
            let mut out: Vec<ContactField> = self.on(kind).map(|f| ContactField { value: f.value.clone(), label: f.label.clone() }).collect();
            let typed = typed.trim();
            if !typed.is_empty() && out.iter().all(|f| f.value != typed) {
                out.push(ContactField { value: typed.into(), label: String::new() });
            }
            out
        };
        ContactCard {
            name: one_line(&self.name, NAME_MAX),
            organization: self.on(Kind::Organization).next().map(|f| f.value.clone()).unwrap_or_default(),
            numbers: of(Kind::Number, &self.number),
            emails: of(Kind::Email, &self.email),
            addresses: of(Kind::Address, ""),
            aci: self.on(Kind::Account).next().map(|f| Aci(f.value.clone())),
            avatar: None,
        }
    }

    /// The card, or why it can't go yet.
    pub fn card(&self) -> Result<ContactCard, &'static str> {
        let c = self.card_so_far();
        match () {
            _ if c.name.is_empty() => Err(NO_NAME.text()),
            _ if !self.number.trim().is_empty() && !is_number(&self.number) => Err(BAD_NUMBER.text()),
            _ if !self.email.trim().is_empty() && !is_email(&self.email) => Err(BAD_EMAIL.text()),
            _ if c.aci.is_none() && c.numbers.is_empty() && c.emails.is_empty() && c.addresses.is_empty() => Err(NO_WAY.text()),
            _ => Ok(c),
        }
    }
}

/// Characters a number is typed with, and a number's worth of digits.
fn is_number(s: &str) -> bool {
    let digits = s.chars().filter(char::is_ascii_digit).count();
    (3..=17).contains(&digits) && s.trim().chars().all(|c| c.is_ascii_digit() || " +-().,/#*".contains(c)) && s.trim().chars().count() <= NUMBER_MAX
}

fn is_email(s: &str) -> bool {
    let s = s.trim();
    s.len() <= EMAIL_MAX && !s.contains(char::is_whitespace) && s.split_once('@').is_some_and(|(who, at)| !who.is_empty() && !at.is_empty() && !at.contains('@'))
}

/// On one line, with nothing invisible to break it, and no longer than `max`.
fn one_line(s: &str, max: usize) -> String {
    let s: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(max).collect()
}

/// A row to tick.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Row {
    pub kind: Kind,
    pub title: String,
    /// Under it: what sending it means, or its label.
    pub note: String,
    pub on: bool,
}

/// The form as it stands.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct View {
    /// The draft's fields, in its order.
    pub rows: Vec<Row>,
    /// The card they'll get.
    pub preview: ContactView,
    /// Whose profile photo is on it.
    pub photo: Option<String>,
    /// Why it can't be sent yet.
    pub refused: Option<&'static str>,
}

pub fn view(d: &Draft) -> View {
    let c = d.card_so_far();
    let labelled = |f: &Field, what: &str| if f.label.is_empty() { what.to_string() } else { label_shown(&f.label).to_string() };
    let rows = d
        .fields
        .iter()
        .map(|f| {
            let (title, note) = match f.kind {
                // Signal's line.
                Kind::Account => (
                    tr!("Signal account", in "a row to tick: to share whose it is").to_string(),
                    match c.name.as_str() {
                        "" => tr!("Anyone you share this with will be able to message them.").into(),
                        name => tr!("Anyone you share this with will be able to message {name}."),
                    },
                ),
                Kind::Photo => (tr!("Profile photo", in "a row to tick: to share theirs").into(), tr!("The one Signal shows you.", in "somebody's profile photo").into()),
                Kind::Organization => (f.value.clone(), tr!("Organization", in "under a row to tick: what of a contact it shares").into()),
                Kind::Number => (f.value.clone(), labelled(f, tr!("Phone number", in "under a row to tick: what of a contact it shares"))),
                Kind::Email => (f.value.clone(), labelled(f, tr!("Email", in "under a row to tick: what of a contact it shares"))),
                Kind::Address => (f.value.clone(), labelled(f, tr!("Address", in "under a row to tick: what of a contact it shares"))),
            };
            Row { kind: f.kind, title, note, on: f.on }
        })
        .collect();
    // Before a name's typed, a grey one stands in for it.
    let mut preview = c.view(&|_| None);
    if c.name.is_empty() {
        preview.name = words().name.into();
    }
    View { rows, preview, photo: d.photo().map(|a| a.0), refused: d.card().err() }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ADA: &str = "00000000-0000-4000-8000-000000000001";

    fn ada() -> Draft {
        Draft::of_person(&Aci(ADA.into()), "Ada", Some("+15555550100"), true)
    }

    fn tick(d: &mut Draft, kind: Kind) {
        d.fields.iter_mut().filter(|f| f.kind == kind).for_each(|f| f.on = true);
    }

    /// Nobody's number, account or photo goes, nor shows as going, before
    /// it's ticked.
    #[test]
    fn nothing_is_ticked_at_first() {
        let d = ada();
        let v = view(&d);
        assert_eq!(v.rows.iter().map(|r| (r.kind, r.on)).collect::<Vec<_>>(), [(Kind::Account, false), (Kind::Photo, false), (Kind::Number, false)]);
        assert_eq!((v.refused, v.photo), (Some(NO_WAY.text()), None));
        assert_eq!(v.preview, ContactView { name: "Ada".into(), ..Default::default() });
        assert_eq!(d.card(), Err(NO_WAY.text()));
        assert!(v.rows[0].note.ends_with("message Ada."));
    }

    /// What's ticked goes, and is what the preview shows.
    #[test]
    fn only_whats_ticked_goes() {
        let mut d = ada();
        tick(&mut d, Kind::Number);
        let c = d.card().unwrap();
        assert_eq!((c.numbers[0].value.as_str(), c.aci, view(&d).preview.aci), ("+15555550100", None, None));
        let mut d = ada();
        tick(&mut d, Kind::Account);
        let c = d.card().unwrap();
        assert_eq!((c.numbers.len(), c.aci), (0, Some(Aci(ADA.into()))));
        assert_eq!(view(&d).preview.aci.as_deref(), Some(ADA));
        assert_eq!(d.photo(), None);
        tick(&mut d, Kind::Photo);
        assert_eq!((d.photo(), view(&d).photo.as_deref()), (Some(Aci(ADA.into())), Some(ADA)));
        // A photo alone reaches nobody.
        let mut d = ada();
        tick(&mut d, Kind::Photo);
        assert_eq!(d.card(), Err(NO_WAY.text()));
    }

    #[test]
    fn typed_in() {
        let mut d = Draft::default();
        assert_eq!(view(&d).refused, Some(NO_NAME.text()));
        assert_eq!(view(&d).preview.name, "Name");
        d.name = "  Bo\n Peep ".into();
        assert_eq!(view(&d).refused, Some(NO_WAY.text()));
        for (number, email, refused) in [
            ("12", "", Some(BAD_NUMBER.text())),
            ("call me", "", Some(BAD_NUMBER.text())),
            ("555-0100", "bo at example", Some(BAD_EMAIL.text())),
            ("555-0100", "", None),
            ("+1 (555) 555-0100", "bo@example.org", None),
            ("", "bo@example.org", None),
        ] {
            (d.number, d.email) = (number.into(), email.into());
            assert_eq!(view(&d).refused, refused, "{number} {email}");
        }
        assert_eq!(d.card().unwrap(), ContactCard { name: "Bo Peep".into(), emails: vec![ContactField { value: "bo@example.org".into(), label: String::new() }], ..Default::default() });
        // The number they already have, typed: once.
        let mut d = ada();
        tick(&mut d, Kind::Number);
        d.number = " +15555550100".into();
        assert_eq!(d.card().unwrap().numbers.len(), 1);
    }

    /// From the phone's picker: nothing ticked, nothing twice, nothing
    /// that breaks a line.
    #[test]
    fn picked_on_the_phone() {
        let f = |v: &str, l: &str| ContactField { value: v.into(), label: l.into() };
        let c = ContactCard {
            name: "Bo".into(),
            organization: "Night Owls".into(),
            numbers: vec![f("555-0100", "Mobile"), f("555-0100", "Work"), f(" ", "Home")],
            emails: vec![f("bo@example.org", "")],
            addresses: vec![f("1 Lane\nTown", "Home")],
            ..Default::default()
        };
        let mut d = Draft::of_picked(&c);
        let rows: Vec<_> = view(&d).rows.into_iter().map(|r| (r.title, r.note, r.on)).collect();
        let row = |t: &str, n: &str| (t.to_string(), n.to_string(), false);
        assert_eq!(rows, [row("Night Owls", "Organization"), row("555-0100", "Mobile"), row("bo@example.org", "Email"), row("1 Lane Town", "Home")]);
        tick(&mut d, Kind::Address);
        assert_eq!(d.card().unwrap().addresses, [f("1 Lane Town", "Home")]);
        let many = ContactCard { numbers: (0..100).map(|n| f(&format!("555-0{n:03}"), "")).collect(), ..c };
        assert_eq!(Draft::of_picked(&many).fields.iter().filter(|f| f.kind == Kind::Number).count(), MOST);
    }
}
