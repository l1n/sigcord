//! Discord's optional reason for a kick, ban or timeout: a line the
//! moderator types, which rides on the change itself
//! (`ManifestDelta::reason`) and shows in the audit log ("Ada banned
//! Linus: spamming"). Core cleans it on the way out and again on the way
//! in, and words it; the apps only draw the field and the line (see
//! docs/design/control-group-protocol.md, A moderator's reason).

use serde::{Deserialize, Serialize};

/// The most characters a reason keeps (Discord's limit).
pub const MAX_CHARS: usize = 512;

/// The audit log kinds a change's reason is shown on: what a moderator
/// does to a member.
pub const KINDS: [&str; 5] = ["member_kick", "member_ban", "member_unban", "member_timeout", "member_timeout_remove"];

/// A reason as we send, keep and show it: one line (control characters
/// and runs of spaces become one space), trimmed, cut to [`MAX_CHARS`]
/// characters (never splitting one); None when nothing's left.
/// Reads only as far as it keeps, so a sender can't make us work through
/// a huge one.
pub fn clean(raw: &str) -> Option<String> {
    let (mut out, mut n, mut gap) = (String::new(), 0, false);
    for c in raw.chars() {
        if c.is_whitespace() || c.is_control() {
            gap = !out.is_empty();
            continue;
        }
        let need = if gap { 2 } else { 1 };
        if n + need > MAX_CHARS {
            break;
        }
        if gap {
            out.push(' ');
        }
        out.push(c);
        n += need;
        gap = false;
    }
    (!out.is_empty()).then_some(out)
}

/// How an audit log line ends for a reason: "Ada banned Linus" + ": spamming".
/// Nothing without one.
pub fn audit_words(reason: &str) -> String {
    if reason.is_empty() {
        String::new()
    } else {
        format!(": {reason}")
    }
}

/// Why the change that made a snapshot was made, if its author said. It
/// rides beside the snapshot, never in it: no JSON (the store, full
/// snapshots), no part of any id, and never a difference between two
/// snapshots, so a snapshot is the same snapshot however it reached us
/// (that's why it's always equal).
#[derive(Clone, Debug, Default)]
pub struct ChangeReason(pub Option<String>);

impl PartialEq for ChangeReason {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for ChangeReason {}

/// The optional Reason field the Kick, Ban and Time Out dialogs add, as
/// Discord's do.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReasonField {
    pub label: String,
    /// In it while empty: that it's optional, and where it shows.
    pub placeholder: String,
    /// Under it: who gets it.
    pub hint: String,
    /// The most characters it takes.
    pub max: u32,
}

/// The field, in the same words on both apps. It's no secret: the change
/// goes to everyone's sigcord app in the server, theirs too (they're
/// still in the control group when it's sent).
pub fn field() -> ReasonField {
    ReasonField {
        label: "Reason".into(),
        placeholder: "Optional: shown in the audit log".into(),
        hint: "Everyone's sigcord app in the server gets it, theirs too.".into(),
        max: MAX_CHARS as u32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reason_is_one_trimmed_line() {
        assert_eq!(clean("  spamming  "), Some("spamming".into()));
        assert_eq!(clean("spamming\n\ninvite\tlinks\r\n"), Some("spamming invite links".into()));
        assert_eq!(clean("a\u{0}b\u{7}c"), Some("a b c".into()), "control characters are gaps");
        assert_eq!(clean(""), None);
        assert_eq!(clean(" \n\t "), None);
        // Emoji and other scripts stay whole, joiners and all.
        assert_eq!(clean("👨‍👩‍👧 Löschen 削除"), Some("👨‍👩‍👧 Löschen 削除".into()));
    }

    #[test]
    fn a_reason_keeps_at_most_512_characters() {
        let long = "x".repeat(MAX_CHARS + 50);
        assert_eq!(clean(&long).unwrap().chars().count(), MAX_CHARS);
        // Counted in characters, not bytes.
        let owls = "🦉".repeat(MAX_CHARS + 1);
        let kept = clean(&owls).unwrap();
        assert_eq!(kept.chars().count(), MAX_CHARS);
        assert_eq!(kept.len(), MAX_CHARS * 4);
        // A cut never leaves a space at the end.
        let words = format!("{} b", "a".repeat(MAX_CHARS - 1));
        assert_eq!(clean(&words).unwrap(), "a".repeat(MAX_CHARS - 1));
        // Exactly the limit is kept whole.
        let exact = format!("{} b", "a".repeat(MAX_CHARS - 2));
        assert_eq!(clean(&exact).unwrap(), exact);
        // A huge one costs no more than reading 512 characters' worth.
        let huge = "y".repeat(8 * 1024 * 1024);
        assert_eq!(clean(&huge).unwrap().len(), MAX_CHARS);
    }

    #[test]
    fn the_audit_line_ends_with_it() {
        assert_eq!(audit_words("spamming"), ": spamming");
        assert_eq!(audit_words(""), "");
    }

    #[test]
    fn it_never_makes_two_snapshots_differ() {
        assert_eq!(ChangeReason(Some("a".into())), ChangeReason(None));
    }

    #[test]
    fn the_field_takes_what_clean_keeps() {
        let f = field();
        assert_eq!((f.label.as_str(), f.max as usize), ("Reason", MAX_CHARS));
        assert!(f.placeholder.starts_with("Optional"));
    }

    use crate::ids::{Aci, GroupId, GroupRef};
    use crate::manifest::{Manifest, Member};

    fn server() -> (Manifest, Aci, Aci) {
        let (owner, linus) = (Aci::new("owner"), Aci::new("linus"));
        let mut m = Manifest::new("S", owner.clone(), GroupRef { id: GroupId([1; 32]), master_key: None });
        m.members.insert(linus.clone(), Member::default());
        (m, owner, linus)
    }

    /// From the edit to the delta, to the snapshot it makes on arrival,
    /// to the audit record: the reason goes along, and nothing else
    /// notices it.
    #[test]
    fn the_reason_rides_on_the_change_and_lands_in_the_audit_log() {
        let (base, owner, linus) = server();
        let mut ours = base.next_version(&owner);
        ours.members.remove(&linus);
        ours.removed.insert(linus.clone());
        ours.bans.insert(linus.clone());
        let mut plain = ours.clone();
        ours.reason = ChangeReason(clean("  spamming\ninvites "));
        let d = crate::delta::diff(&base, &ours);
        assert_eq!(d.reason.as_deref(), Some("spamming invites"));
        // Not part of the id: the same change without it has the same one.
        let bare = crate::delta::diff(&base, &plain);
        assert_eq!((bare.reason.as_deref(), &bare.id), (None, &d.id));
        assert_eq!(d.chain_id(), d.id);
        // Nor of the snapshot: its JSON (stored, or sent whole) has none.
        plain.reason = ChangeReason(None);
        assert_eq!(serde_json::to_string(&ours).unwrap(), serde_json::to_string(&plain).unwrap());
        assert!(!serde_json::to_string(&ours).unwrap().contains("spamming"));
        // Arriving, it's cleaned again and kept beside the snapshot...
        let mut wire = d.clone();
        wire.reason = Some(format!("\t{}", "z".repeat(MAX_CHARS * 2)));
        assert_eq!(crate::delta::apply(&base, &wire).reason.0.map(|r| r.len()), Some(MAX_CHARS));
        let got = crate::delta::apply(&base, &d);
        assert_eq!(got, Manifest { id: d.id.clone(), ..ours.clone() });
        assert_eq!(got.reason.0.as_deref(), Some("spamming invites"));
        // ...for the audit log, on the ban only.
        let log = crate::audit::describe(&base, &got, &|a| a.0.clone());
        let ban = log.iter().find(|r| r.kind == "member_ban").unwrap();
        assert_eq!(ban.reason, "spamming invites");
        assert!(log.iter().filter(|r| r.kind != "member_ban").all(|r| r.reason.is_empty()), "{log:?}");
        // The next edit starts without it.
        assert_eq!(got.next_version(&owner).reason.0, None);
        // A delta from before reasons (none) applies without one.
        assert_eq!(crate::delta::apply(&base, &bare).reason.0, None);
    }

    /// An edit that lost a race is redone on the winner with its reason.
    #[test]
    fn a_redone_edit_keeps_its_reason() {
        let (base, owner, linus) = server();
        let mut ours = base.next_version(&owner);
        ours.members.get_mut(&linus).unwrap().timeout_until = Some(9);
        ours.reason = ChangeReason(Some("cool off".into()));
        let mut theirs = base.next_version(&Aci::new("other"));
        theirs.name = "T".into();
        let redone = crate::delta::rebase(&base, &ours, &theirs, &owner);
        assert_eq!(redone.reason.0.as_deref(), Some("cool off"));
        assert_eq!(crate::delta::diff(&theirs, &redone).reason.as_deref(), Some("cool off"));
    }
}
