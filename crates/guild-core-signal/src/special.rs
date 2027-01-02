//! What people send from official Signal that is neither text, files, a
//! sticker nor a poll: shared contacts, payments, gift badges, replies and
//! reactions to stories, and messages from a newer Signal that we can't
//! read. The backend dropped these as if they were control messages, so
//! the sender saw "delivered" and we showed nothing. Each now shows as
//! Signal Desktop shows it, or as a notice where it needs the phone (see
//! DESIGN.md, What official Signal sends).
//!
//! The backend fills [`Special`] from Signal's protobufs; the engine turns
//! it into a [`SpecialView`] with every line worked out, so the desktop and
//! the phones say the same.

use crate::backend::Attachment;
use crate::ids::Aci;
use crate::lang::Word;
use crate::{tr, word};
use serde::{Deserialize, Serialize};

/// Kept with the message ([`crate::backend::MessageMeta::special`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Special {
    /// Shared contacts. Signal sends one; the protobuf allows more.
    Contact { cards: Vec<ContactCard> },
    /// MobileCoin: the phone's alone. We only say it happened.
    Payment {
        what: PaymentKind,
        /// In MOB, when it's known: only from our phone's history (a live
        /// message carries a receipt for the phone, not the amount).
        #[serde(default, skip_serializing_if = "String::is_empty")]
        amount: String,
        /// The sender's note, if any.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        note: String,
    },
    /// Redeemed on the phone.
    GiftBadge,
    /// The message's text answers a story (ours, or `author`'s), the one
    /// sent at `sent_at` (Signal's `StoryContext`).
    StoryReply {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        author: Option<Aci>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sent_at: Option<u64>,
    },
    /// An emoji reaction to a story.
    StoryReaction {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        author: Option<Aci>,
        emoji: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sent_at: Option<u64>,
    },
    /// From a newer Signal: it says it needs a later protocol version.
    Unsupported,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaymentKind {
    /// A payment was made.
    Payment,
    /// "Activate Payments so I can pay you."
    ActivationRequest,
    /// "I can take payments now."
    Activated,
}

/// A shared contact, as its sender's phone had it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactCard {
    /// Signal Desktop's name for it: the full name, else the organisation.
    #[serde(default)]
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub organization: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub numbers: Vec<ContactField>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub emails: Vec<ContactField>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub addresses: Vec<ContactField>,
    /// Their Signal account, if it was shared (Signal's own since 2026).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aci: Option<Aci>,
    /// Fetched like any attachment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<Attachment>,
}

impl ContactCard {
    /// As it's shown. `owner`: the Signal account a number belongs to, if
    /// we know it.
    pub fn view(&self, owner: &dyn Fn(&str) -> Option<Aci>) -> ContactView {
        ContactView {
            name: if self.name.is_empty() { UNKNOWN_CONTACT.text().into() } else { self.name.clone() },
            organization: if self.organization == self.name { String::new() } else { self.organization.clone() },
            numbers: self.numbers.iter().map(ContactField::shown).collect(),
            emails: self.emails.iter().map(ContactField::shown).collect(),
            addresses: self.addresses.iter().map(ContactField::shown).collect(),
            avatar: self.avatar.clone(),
            aci: self.aci.clone().or_else(|| self.numbers.iter().find_map(|f| owner(&f.value))).map(|a| a.0),
        }
    }
}

/// A number, email or address, with its label ("Mobile", "Work", or the
/// sender's own).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactField {
    pub value: String,
    #[serde(default)]
    pub label: String,
}

impl ContactField {
    fn shown(&self) -> ContactField {
        ContactField { value: self.value.clone(), label: label_shown(&self.label).into() }
    }
}

/// A `ContactField`'s label as it's shown. Kept and sent, one of Signal's
/// own is in English: guild-presage reads it back (contacts.rs).
pub(crate) fn label_shown(label: &str) -> &str {
    match label {
        "Home" => tr!("Home", in "beside a contact's number, email or address"),
        "Mobile" => tr!("Mobile", in "beside a contact's number or email"),
        "Work" => tr!("Work", in "beside a contact's number, email or address"),
        own => own,
    }
}

/// What the apps show, every line worked out here.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SpecialView {
    /// "contact", "payment", "gift_badge", "story_reply", "story_reaction"
    /// or "unsupported".
    pub kind: String,
    /// The notice's emoji.
    pub icon: String,
    pub title: String,
    /// The main line: "Grace sent you a gift badge", "Reacted ❤️ to your
    /// story"; for a story reply, the line above its text.
    pub text: String,
    /// The sender's own words under it (a payment's note), if any.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// Smaller, under it: what to do on the phone.
    #[serde(default)]
    pub detail: String,
    /// One line for notifications, search results, quotes and replies.
    pub summary: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contacts: Vec<ContactView>,
    /// A story reply's or reaction's story, while it's still here to open
    /// (see DESIGN.md, Stories).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub story: Option<StoryLink>,
}

/// The story a reply answers, as Signal Desktop quotes it: "Ada · Story"
/// over "Photo", "Video" or a text story's text.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StoryLink {
    pub author: Aci,
    pub sent_at: u64,
    /// "Ada · Story", "You · Story".
    pub label: String,
    pub what: String,
}

impl Special {
    /// The story a reply or reaction names, if it says which.
    pub fn story_ref(&self) -> Option<crate::stories::StoryRef> {
        match self {
            Special::StoryReply { author: Some(author), sent_at: Some(sent_at) } | Special::StoryReaction { author: Some(author), sent_at: Some(sent_at), .. } => {
                Some(crate::stories::StoryRef { author: author.clone(), sent_at: *sent_at })
            }
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ContactView {
    pub name: String,
    #[serde(default)]
    pub organization: String,
    #[serde(default)]
    pub numbers: Vec<ContactField>,
    #[serde(default)]
    pub emails: Vec<ContactField>,
    #[serde(default)]
    pub addresses: Vec<ContactField>,
    #[serde(default)]
    pub avatar: Option<Attachment>,
    /// The Signal account on the card, or one we know by one of its
    /// numbers: Message opens a chat with it.
    #[serde(default)]
    pub aci: Option<String>,
}

/// Who's who, for the lines.
pub struct Names<'a> {
    /// We sent it (from the phone).
    pub mine: bool,
    pub author_name: String,
    /// In a 1:1 chat: who it's with.
    pub peer_name: Option<String>,
    /// Is this us? And a name for anyone else.
    pub is_me: &'a dyn Fn(&Aci) -> bool,
    pub name_of: &'a dyn Fn(&Aci) -> String,
    /// The Signal account a number belongs to, among those we know.
    pub number_owner: &'a dyn Fn(&str) -> Option<Aci>,
}

pub const UNKNOWN_CONTACT: Word = word!("Unknown contact", in "a shared contact without a name");

/// Whose story a reply or a reaction is to.
enum Whose {
    Mine,
    Theirs(String),
    /// Its author isn't known here.
    Someones,
}

impl Special {
    pub fn kind(&self) -> &'static str {
        match self {
            Special::Contact { .. } => "contact",
            Special::Payment { .. } => "payment",
            Special::GiftBadge => "gift_badge",
            Special::StoryReply { .. } => "story_reply",
            Special::StoryReaction { .. } => "story_reaction",
            Special::Unsupported => "unsupported",
        }
    }

    /// Words search looks in: a contact's name, organisation, numbers and
    /// emails, a payment's note, a story reaction's emoji.
    pub fn search_text(&self) -> String {
        match self {
            Special::Contact { cards } => cards
                .iter()
                .flat_map(|c| {
                    [c.name.as_str(), c.organization.as_str()]
                        .into_iter()
                        .chain(c.numbers.iter().map(|f| f.value.as_str()))
                        .chain(c.emails.iter().map(|f| f.value.as_str()))
                })
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("\n"),
            Special::Payment { note, .. } => note.clone(),
            Special::StoryReaction { emoji, .. } => emoji.clone(),
            _ => String::new(),
        }
    }

    pub fn view(&self, n: &Names) -> SpecialView {
        let peer = n.peer_name.clone().filter(|p| !p.is_empty());
        let whose = |author: &Option<Aci>| match author {
            Some(a) if (n.is_me)(a) => Whose::Mine,
            Some(a) => Whose::Theirs((n.name_of)(a)),
            None => Whose::Someones,
        };
        let mut v = SpecialView { kind: self.kind().into(), ..Default::default() };
        match self {
            Special::Contact { cards } => {
                let first = cards.first().map(|c| c.name.as_str()).filter(|s| !s.is_empty());
                v.icon = "👤".into();
                v.title = tr!("Contact", in "over a contact that somebody shared").into();
                v.text = first.unwrap_or(UNKNOWN_CONTACT.text()).into();
                v.summary = match first {
                    Some(name) => tr!("👤 Contact: {name}", in "a shared contact in a list of messages"),
                    None => tr!("👤 Contact", in "a shared contact in a list of messages").into(),
                };
                v.contacts = cards.iter().map(|c| c.view(n.number_owner)).collect();
            }
            Special::Payment { what, amount, note } => {
                v.icon = "💳".into();
                let said = (*what == PaymentKind::Payment && !note.is_empty()).then_some(note);
                let (title, text, detail, summary) = match (what, n.mine) {
                    (PaymentKind::Payment, false) => (
                        tr!("Payment received", in "over a payment in a chat"),
                        if amount.is_empty() {
                            tr!("{name} sent you a payment", name = n.author_name)
                        } else {
                            tr!("{name} sent you a payment of {amount} MOB", name = n.author_name)
                        },
                        tr!("Payments need Signal on your phone: check it there for this payment's status.").to_string(),
                        match said {
                            Some(note) => tr!("💳 Payment received: {note}", in "a payment in a list of messages, and what was written with it"),
                            None => tr!("💳 Payment received").to_string(),
                        },
                    ),
                    (PaymentKind::Payment, true) => (
                        tr!("Payment sent", in "over a payment in a chat"),
                        match &peer {
                            Some(p) if amount.is_empty() => tr!("You sent {name} a payment", name = p),
                            Some(p) => tr!("You sent {name} a payment of {amount} MOB", name = p),
                            None if amount.is_empty() => tr!("You sent a payment").into(),
                            None => tr!("You sent a payment of {amount} MOB"),
                        },
                        tr!("Payments need Signal on your phone: check it there for this payment's status.").to_string(),
                        match said {
                            Some(note) => tr!("💳 Payment sent: {note}", in "a payment in a list of messages, and what was written with it"),
                            None => tr!("💳 Payment sent").to_string(),
                        },
                    ),
                    (PaymentKind::ActivationRequest, false) => (
                        tr!("Activate payments", in "over a request in a chat"),
                        tr!("{name} wants you to activate Payments. Only send payments to people you trust.", name = n.author_name),
                        tr!("Payments can be activated in Signal on your phone, in Settings › Payments.", in "Settings and Payments as Signal's app has them in your language").to_string(),
                        tr!("💳 Asked you to activate Payments", in "in a list of messages, after who").to_string(),
                    ),
                    (PaymentKind::ActivationRequest, true) => (
                        tr!("Activate payments", in "over a request in a chat"),
                        match &peer {
                            Some(p) => tr!("You asked {name} to activate Payments.", name = p),
                            None => tr!("You sent a request to activate Payments.").into(),
                        },
                        String::new(),
                        tr!("💳 Asked to activate Payments", in "in a list of messages, after who").to_string(),
                    ),
                    (PaymentKind::Activated, false) => (
                        tr!("Payments", in "over a line in a chat: what Signal calls sending money"),
                        tr!("{name} can now accept Payments.", name = n.author_name),
                        String::new(),
                        tr!("💳 Can now accept Payments", in "in a list of messages, after who").to_string(),
                    ),
                    (PaymentKind::Activated, true) => (tr!("Payments", in "over a line in a chat: what Signal calls sending money"), tr!("You activated Payments.").to_string(), String::new(), tr!("💳 Activated Payments", in "in a list of messages, after who").to_string()),
                };
                v.title = title.into();
                v.text = text;
                v.note = note.clone();
                v.detail = detail;
                v.summary = summary;
            }
            Special::GiftBadge => {
                v.icon = "🎁".into();
                v.title = tr!("Gift badge", in "over one that was sent in a chat").into();
                if n.mine {
                    v.text = match &peer {
                        Some(p) => tr!("You sent {name} a gift badge", name = p),
                        None => tr!("You sent a gift badge").into(),
                    };
                    v.detail = tr!("Open Signal on your phone to see it.", in "a gift badge you sent").into();
                } else {
                    v.text = tr!("{name} sent you a gift badge", name = n.author_name);
                    v.detail = tr!("Open Signal on your phone to redeem it.", in "a gift badge").into();
                }
                v.summary = tr!("🎁 Gift badge", in "in a list of messages").into();
            }
            Special::StoryReply { author, .. } => {
                v.icon = "↩️".into();
                v.title = tr!("Story", in "over a reply or a reaction to one, in a chat").into();
                v.text = match whose(author) {
                    Whose::Mine => tr!("Replied to your story").into(),
                    Whose::Theirs(name) => tr!("Replied to a story from {name}"),
                    Whose::Someones => tr!("Replied to a story").into(),
                };
                v.summary = v.text.clone();
            }
            Special::StoryReaction { author, emoji, .. } => {
                v.icon = emoji.clone();
                v.title = tr!("Story", in "over a reply or a reaction to one, in a chat").into();
                v.text = match whose(author) {
                    Whose::Mine => tr!("Reacted {emoji} to your story"),
                    Whose::Theirs(name) => tr!("Reacted {emoji} to a story from {name}"),
                    Whose::Someones => tr!("Reacted {emoji} to a story"),
                };
                v.summary = v.text.clone();
            }
            Special::Unsupported => {
                v.icon = "ℹ️".into();
                v.title = tr!("Unsupported message", in "what sigcord can't show").into();
                v.text = tr!("This message can't be shown in sigcord yet.").into();
                v.detail = if n.mine {
                    tr!("One of your devices sent it with a newer Signal feature. Your phone can show it.", in "a message sigcord can't show").into()
                } else {
                    tr!("{name} sent it with a newer Signal feature. Signal on your phone can show it.", in "a message sigcord can't show", name = n.author_name)
                };
                v.summary = tr!("Unsupported message", in "what sigcord can't show").into();
            }
        }
        v
    }
}

/// Does a number typed on a contact card name this E.164 number? Cards
/// hold numbers as their sender typed them: with spaces and dashes, and
/// often without the country code ("(555) 010-0199", "07700 900123").
pub fn same_number(typed: &str, e164: &str) -> bool {
    let digits = |s: &str| s.chars().filter(char::is_ascii_digit).collect::<String>();
    let (t, e) = (digits(typed), digits(e164));
    if t.is_empty() || e.is_empty() {
        return false;
    }
    if t == e {
        return true;
    }
    // "+44 …" or "0044 …" is already international: only an exact match.
    let international = typed.trim_start().starts_with('+') || t.starts_with("00");
    if international {
        return t.strip_prefix("00") == Some(e.as_str());
    }
    // A national number, its trunk 0 dropped: the E.164's ending, and long
    // enough not to match by chance.
    let national = t.trim_start_matches('0');
    national.len() >= 7 && e.len() > national.len() && e.ends_with(national)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names<'a>(mine: bool, is_me: &'a dyn Fn(&Aci) -> bool, name_of: &'a dyn Fn(&Aci) -> String, owner: &'a dyn Fn(&str) -> Option<Aci>) -> Names<'a> {
        Names { mine, author_name: if mine { "You".into() } else { "Grace".into() }, peer_name: Some("Grace".into()), is_me, name_of, number_owner: owner }
    }

    #[test]
    fn numbers_match_as_people_type_them() {
        assert!(same_number("+1 (555) 010-0199", "+15550100199"));
        assert!(same_number("(555) 010-0199", "+15550100199"));
        assert!(same_number("07700 900123", "+447700900123"));
        assert!(same_number("0044 7700 900123", "+447700900123"));
        assert!(!same_number("+44 555 010 0199", "+15550100199"), "another country's code");
        assert!(!same_number("0199", "+15550100199"), "too short to tell");
        assert!(!same_number("", "+15550100199"));
        assert!(!same_number("555-010-0198", "+15550100199"));
    }

    #[test]
    fn each_kind_says_what_signal_desktop_says() {
        let me = Aci("me".into());
        let ada = Aci("ada".into());
        let is_me = |a: &Aci| a.0 == "me";
        let name_of = |a: &Aci| if a.0 == "ada" { "Ada".to_string() } else { "?".into() };
        let owner = |n: &str| same_number(n, "+15550100199").then(|| Aci("ada".into()));
        let theirs = names(false, &is_me, &name_of, &owner);
        let ours = names(true, &is_me, &name_of, &owner);

        let card = Special::Contact {
            cards: vec![ContactCard {
                name: "Ada Lovelace".into(),
                numbers: vec![ContactField { value: "(555) 010-0199".into(), label: "Mobile".into() }],
                ..Default::default()
            }],
        };
        let v = card.view(&theirs);
        assert_eq!((v.kind.as_str(), v.summary.as_str()), ("contact", "👤 Contact: Ada Lovelace"));
        assert_eq!(v.contacts[0].aci.as_deref(), Some("ada"), "Message: the number is Ada's account");
        assert!(card.search_text().contains("Ada Lovelace"));
        let nameless = Special::Contact { cards: vec![ContactCard::default()] }.view(&theirs);
        assert_eq!((nameless.summary.as_str(), nameless.contacts[0].name.as_str(), nameless.contacts[0].aci.as_deref()), ("👤 Contact", UNKNOWN_CONTACT.text(), None));

        let paid = Special::Payment { what: PaymentKind::Payment, amount: String::new(), note: "pizza".into() };
        assert_eq!(paid.view(&theirs).title, "Payment received");
        assert_eq!(paid.view(&theirs).summary, "💳 Payment received: pizza");
        assert_eq!((paid.view(&ours).text.as_str(), paid.view(&ours).note.as_str()), ("You sent Grace a payment", "pizza"));
        let known = Special::Payment { what: PaymentKind::Payment, amount: "1.5".into(), note: String::new() };
        assert_eq!(known.view(&theirs).text, "Grace sent you a payment of 1.5 MOB");
        assert!(Special::Payment { what: PaymentKind::ActivationRequest, amount: String::new(), note: String::new() }.view(&theirs).text.starts_with("Grace wants you to activate Payments"));

        let gift = Special::GiftBadge.view(&theirs);
        assert_eq!((gift.text.as_str(), gift.detail.as_str(), gift.summary.as_str()), ("Grace sent you a gift badge", "Open Signal on your phone to redeem it.", "🎁 Gift badge"));
        assert_eq!(Special::GiftBadge.view(&ours).text, "You sent Grace a gift badge");

        assert_eq!(Special::StoryReply { author: Some(me.clone()), sent_at: None }.view(&theirs).text, "Replied to your story");
        assert_eq!(Special::StoryReply { author: Some(ada.clone()), sent_at: None }.view(&ours).text, "Replied to a story from Ada");
        assert_eq!(Special::StoryReply { author: None, sent_at: None }.view(&theirs).text, "Replied to a story");
        assert_eq!(Special::StoryReaction { author: Some(me), emoji: "❤️".into(), sent_at: None }.view(&theirs).text, "Reacted ❤️ to your story");
        assert_eq!(Special::StoryReaction { author: Some(ada), emoji: "🔥".into(), sent_at: None }.view(&ours).summary, "Reacted 🔥 to a story from Ada");

        let odd = Special::Unsupported.view(&theirs);
        assert_eq!((odd.text.as_str(), odd.summary.as_str()), ("This message can't be shown in sigcord yet.", "Unsupported message"));
    }

    #[test]
    fn stored_form_is_tagged_and_skips_empties() {
        let s = Special::StoryReaction { author: None, emoji: "👍".into(), sent_at: None };
        assert_eq!(serde_json::to_string(&s).unwrap(), r#"{"kind":"story_reaction","emoji":"👍"}"#);
        assert_eq!(serde_json::from_str::<Special>(r#"{"kind":"gift_badge"}"#).unwrap(), Special::GiftBadge);
    }
}
