//! The computer's glyph for each of core's icon names
//! (`guild_core::channel_icon`), Lucide's, once for every list that draws
//! a chat's icon: the channel list and header, the quick switcher, groups
//! in common, an event's channel.

/// Lucide's glyph for core's icon `name`.
pub(crate) fn glyph(name: &str) -> &'static str {
    match name {
        "locked" => "lock",
        "announcement" => "megaphone",
        "forum" => "message-square-text",
        "media" => "image",
        "voice" => "volume-2",
        "stage" => "radio-tower",
        "group" => "users",
        "dm" => "user",
        "thread" => "messages-square",
        _ => "hash",
    }
}

/// The glyph of a chat of `kind` (a channel view's, or "thread"); `locked`:
/// a text channel only some may see.
pub(crate) fn of(kind: &str, locked: bool) -> &'static str {
    glyph(guild_core::channel_icon::icon(kind, locked))
}

#[cfg(test)]
mod tests {
    use super::of;

    #[test]
    fn each_of_cores_names_its_own_glyph() {
        let kinds = ["text", "announcement", "forum", "media", "voice", "stage", "group", "dm", "thread"];
        let glyphs: std::collections::BTreeSet<_> = kinds.iter().map(|k| of(k, false)).collect();
        assert_eq!(glyphs.len(), kinds.len());
        assert_eq!((of("text", true), of("voice", false), of("stage", false)), ("lock", "volume-2", "radio-tower"));
    }
}
