//! A menu's mute and notification entries, once for both apps (see
//! DESIGN.md, Shared logic): a server's, a category's, a channel's, a 1:1
//! chat's and a plain group's, in Discord's words and order. Each app
//! draws them its own way (the computer's right-click menus, the phone's
//! sheets), but which entries there are, what they say and what their
//! pages offer is decided here. The apps had drifted: the computer had
//! Notification Settings and Mute Server as two rows that opened the same
//! page, and a channel's menu with every length and level inline; the
//! phone had one "Mute and notifications" row, "Muted" once muted, and no
//! way to mute a category on either.
//!
//! Discord's menus (its desktop right-click, and its blog's "How to manage
//! your Discord desktop notifications"): a server, a category and a
//! channel have Mute … (a submenu of lengths) and Notification Settings (a
//! submenu of levels, a channel's and a category's first following what's
//! above it); once muted, Mute … gives way to Unmute …, with until when
//! under it. A 1:1 chat has only Mute @name. A plain Signal group keeps its
//! levels: Signal's groups have mentions, as a server's channels do.

use crate::choices::{self, Above, Choice, LevelChoice};
use crate::lang::Word;
use crate::views::NotifyLevel;
use crate::when::Local;
use crate::word;
use serde::{Deserialize, Serialize};

/// The row that opens a place's levels.
pub const NOTIFICATION_SETTINGS: Word = word!("Notification Settings", in "a menu, and the title of what it opens");

/// Under the levels: what a mute and Nothing each let through (engine's
/// maybe_notify).
pub const LEVELS_NOTE: Word = word!("A mention still notifies while muted, but not with Nothing.");

/// What a menu's entries are for.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
    /// "server", "category", "dm" (a 1:1 chat), "group" (a plain Signal
    /// group), or a server channel's kind ("text", "voice", "forum", …).
    pub kind: String,
    /// Who a 1:1 chat is with, for Discord's "Mute @Ada".
    pub name: String,
    /// Note to Self: nobody to name.
    pub note_to_self: bool,
    /// A server's channel in a category: its levels follow the category's
    /// first ("Use Category Default").
    pub in_category: bool,
}

/// Which kind of entry: Mute opens its lengths, Unmute unmutes at once,
/// Levels opens the notification levels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryKind {
    #[default]
    Mute,
    Unmute,
    Levels,
}

/// One entry of a menu.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub kind: EntryKind,
    /// "Mute Server", "Unmute Channel", "Mute @Ada", "Notification Settings";
    /// also the title of the page it opens.
    pub label: String,
    /// Under the row: Unmute's "Muted until Today at 4:00 PM".
    pub note: Option<String>,
    /// Mute's page: the lengths (`secs` None: until turned back on).
    pub lengths: Vec<Choice>,
    /// Notification Settings' page: the levels, the one on marked.
    pub levels: Vec<LevelChoice>,
    /// Under the page's choices.
    pub footnote: Option<String>,
}

/// Who Mute and Unmute name: whom a 1:1 chat is with ("Mute @Ada", as
/// Discord's); anything else goes by its kind (`choices::mute_label`).
fn who(place: &Place) -> Option<&str> {
    Some(place.name.trim()).filter(|name| place.kind == "dm" && !place.note_to_self && !name.is_empty())
}

/// What a place's levels follow by default: a channel its category or its
/// server, a category its server; None where there's nothing above it.
fn parent(place: &Place) -> Option<Above> {
    match place.kind.as_str() {
        "server" | "dm" | "group" => None,
        "category" => Some(Above::Server),
        _ if place.in_category => Some(Above::Category),
        _ => Some(Above::Server),
    }
}

/// `place`'s entries, top to bottom: Mute (or, while muted, Unmute with
/// until when, `until` None for until turned back on), then Notification
/// Settings with `level` on. A 1:1 chat has no levels, as Discord's and
/// Signal's don't, except one set before (on an older build), so it can
/// be put back.
pub fn entries(place: &Place, level: NotifyLevel, muted: bool, until: Option<Local>, now: Local, clock24: bool) -> Vec<Entry> {
    let mut out = vec![];
    if muted {
        let note = choices::muted_until(until, now, clock24);
        out.push(Entry { kind: EntryKind::Unmute, label: choices::unmute_label(&place.kind, who(place)), note: Some(note), ..Default::default() });
    } else {
        out.push(Entry { kind: EntryKind::Mute, label: choices::mute_label(&place.kind, who(place)), lengths: choices::mute_choices(), ..Default::default() });
    }
    let leftover = !matches!(level, NotifyLevel::Default | NotifyLevel::All);
    if place.kind != "dm" || leftover {
        out.push(Entry {
            kind: EntryKind::Levels,
            label: NOTIFICATION_SETTINGS.text().into(),
            levels: choices::levels_under(parent(place), level),
            footnote: (place.kind != "dm").then(|| LEVELS_NOTE.text().into()),
            ..Default::default()
        });
    }
    out
}

/// The notification settings' key for a server's category: categories'
/// ids are only unique in their server, and this can't be read as a
/// group's or a server's.
pub fn category_target(server: &str, category: &str) -> String {
    format!("category:{server}:{category}")
}

/// A category's key back as its server and category.
pub fn parse_category_target(key: &str) -> Option<(&str, &str)> {
    key.strip_prefix("category:")?.split_once(':')
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: Local = Local { ms: 1_765_810_800_000, offset: 0 };

    fn place(kind: &str) -> Place {
        Place { kind: kind.into(), ..Default::default() }
    }

    fn labels(e: &[Entry]) -> Vec<&str> {
        e.iter().map(|e| e.label.as_str()).collect()
    }

    #[test]
    fn a_server_a_category_and_a_channel_have_mute_then_notification_settings() {
        let e = entries(&place("server"), NotifyLevel::Default, false, None, NOW, false);
        assert_eq!(labels(&e), ["Mute Server", "Notification Settings"]);
        assert_eq!(e[0].kind, EntryKind::Mute);
        assert_eq!(e[0].lengths, choices::mute_choices(), "the lengths are its page");
        assert!(e[0].levels.is_empty() && e[0].note.is_none());
        assert_eq!(e[1].kind, EntryKind::Levels);
        let lv: Vec<&str> = e[1].levels.iter().map(|l| l.label.as_str()).collect();
        assert_eq!(lv, ["All Messages", "Only @mentions", "Nothing"], "nothing above a server");
        assert_eq!(e[1].footnote.as_deref(), Some(LEVELS_NOTE.text()));

        let cat = entries(&place("category"), NotifyLevel::Default, false, None, NOW, false);
        assert_eq!(labels(&cat), ["Mute Category", "Notification Settings"]);
        assert_eq!(cat[1].levels[0].label, "Use Server Default");
        assert!(cat[1].levels[0].on);

        let chan = entries(&Place { kind: "text".into(), in_category: true, ..Default::default() }, NotifyLevel::Mentions, false, None, NOW, false);
        assert_eq!(labels(&chan), ["Mute Channel", "Notification Settings"]);
        assert_eq!(chan[1].levels[0].label, "Use Category Default");
        let on: Vec<&str> = chan[1].levels.iter().filter(|l| l.on).map(|l| l.label.as_str()).collect();
        assert_eq!(on, ["Only @mentions"]);
        let loose = entries(&place("voice"), NotifyLevel::Default, false, None, NOW, false);
        assert_eq!(loose[1].levels[0].label, "Use Server Default", "no category above it");
    }

    #[test]
    fn muted_it_offers_unmute_with_until_when() {
        let e = entries(&place("server"), NotifyLevel::Default, true, None, NOW, false);
        assert_eq!(labels(&e), ["Unmute Server", "Notification Settings"]);
        assert_eq!(e[0].kind, EntryKind::Unmute);
        assert_eq!(e[0].note.as_deref(), Some("Muted until you turn it back on"));
        assert!(e[0].lengths.is_empty(), "Unmute does it at once");
        let hour = Local { ms: NOW.ms + 3_600_000, offset: 0 };
        let e = entries(&place("text"), NotifyLevel::Default, true, Some(hour), NOW, false);
        assert_eq!(e[0].label, "Unmute Channel");
        assert_eq!(e[0].note.as_deref(), Some("Muted until Today at 4:00 PM"));
        assert_eq!(entries(&place("text"), NotifyLevel::Default, true, Some(hour), NOW, true)[0].note.as_deref(), Some("Muted until Today at 16:00"));
    }

    #[test]
    fn a_dm_names_who_its_with_and_has_only_a_mute() {
        let ada = Place { kind: "dm".into(), name: "Ada".into(), ..Default::default() };
        assert_eq!(labels(&entries(&ada, NotifyLevel::Default, false, None, NOW, false)), ["Mute @Ada"]);
        assert_eq!(labels(&entries(&ada, NotifyLevel::All, true, None, NOW, false)), ["Unmute @Ada"]);
        let me = Place { kind: "dm".into(), name: "Note to Self".into(), note_to_self: true, ..Default::default() };
        assert_eq!(labels(&entries(&me, NotifyLevel::Default, false, None, NOW, false)), ["Mute Conversation"]);
        // A level set before stays reachable, to put back.
        let left = entries(&ada, NotifyLevel::Nothing, false, None, NOW, false);
        assert_eq!(labels(&left), ["Mute @Ada", "Notification Settings"]);
        assert!(left[1].footnote.is_none(), "no mentions in a 1:1 chat");
        assert!(left[1].levels.iter().any(|l| l.level == NotifyLevel::Nothing && l.on));
        // A plain group keeps its levels: Signal's groups have mentions.
        let g = entries(&place("group"), NotifyLevel::Default, false, None, NOW, false);
        assert_eq!(labels(&g), ["Mute Group", "Notification Settings"]);
        assert_eq!(g[1].levels[0].label, "All Messages");
    }

    #[test]
    fn a_categorys_key_reads_back_and_isnt_a_groups() {
        let k = category_target("srv1", "cat9");
        assert_eq!(parse_category_target(&k), Some(("srv1", "cat9")));
        assert_eq!(parse_category_target("srv1"), None);
        assert!(crate::ids::GroupId::from_base64(&k).is_err());
    }
}
