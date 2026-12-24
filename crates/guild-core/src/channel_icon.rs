//! Which icon a chat gets, by its kind, for every list that draws one:
//! the channel list and the header, the quick switcher, the inbox, groups
//! in common, an event's channel. Each app had a map per list, and they
//! disagreed: the phone's groups in common drew a stage as a voice
//! channel and a media channel as a forum, the computer's switcher and
//! groups in common had no plain group or locked channel, the phone's
//! inbox a person for a 1:1 chat. Core names the icon; each app maps the
//! name to its own glyph once (the computer's Lucide, the phone's
//! Material).

/// The icon of a chat of `kind` (a channel view's kind, or "thread" for a
/// thread): its kind's own, or a lock for a text channel only some may
/// see. The names: "text", "locked", "announcement", "forum", "media",
/// "voice", "stage", "group", "dm", "thread".
pub fn icon(kind: &str, locked: bool) -> &'static str {
    match kind {
        "announcement" => "announcement",
        "forum" => "forum",
        "media" => "media",
        "voice" => "voice",
        "stage" => "stage",
        "group" => "group",
        "dm" => "dm",
        "thread" => "thread",
        _ if locked => "locked",
        _ => "text",
    }
}

#[cfg(test)]
mod tests {
    use super::icon;

    #[test]
    fn each_kind_its_own() {
        let kinds = ["text", "announcement", "forum", "media", "voice", "stage", "group", "dm", "thread"];
        let names: std::collections::BTreeSet<_> = kinds.iter().map(|k| icon(k, false)).collect();
        assert_eq!(names.len(), kinds.len(), "no two kinds share one");
        assert_eq!((icon("text", true), icon("text", false), icon("", false)), ("locked", "text", "text"));
        // A lock only where the kind has no icon of its own.
        assert_eq!((icon("voice", true), icon("announcement", true)), ("voice", "announcement"));
    }
}
