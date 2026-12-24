//! A chat's name as the apps write it in a line: a server's text channel
//! with its "#" ("#general"), anything else (a voice channel, a stage, a
//! plain Signal group, a 1:1 chat) as it is. The inbox's place line and
//! Create Poll's title both name one; each app had its own rule.

/// `name` of a chat of `kind` (a channel view's kind).
pub fn chat_name(kind: &str, name: &str) -> String {
    match kind {
        "text" | "announcement" | "forum" | "media" => format!("#{name}"),
        _ => name.to_string(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn hashes_only_text_channels() {
        assert_eq!(super::chat_name("text", "general"), "#general");
        assert_eq!(super::chat_name("forum", "ideas"), "#ideas");
        assert_eq!(super::chat_name("voice", "lounge"), "lounge");
        assert_eq!(super::chat_name("group", "Family"), "Family");
        assert_eq!(super::chat_name("dm", "Ada"), "Ada");
    }
}
