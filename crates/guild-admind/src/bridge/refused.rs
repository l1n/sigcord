//! Posts and edits whose files (or words too long for a message) Signal had
//! no room for, for as long as they could wait (guild-signalcli's
//! `uploads/room.rs`), and files that can't go at all: they go as words with
//! a link (see docs/design/bridges.md, No room on Signal's servers).

use super::proto::{FileIn, LinkIn};
use super::with_links;
use guild_core::backend::BackendError;
use guild_core::client::ClientError;
use guild_core::outbox::files_size;
use guild_signalcli::LONGEST;

/// Whether a message was refused for what it needs uploaded, so that none of
/// it arrived. Only a file that signal-cli couldn't upload becomes one of
/// these (guild-signalcli, `map_error`).
pub(super) fn refused(e: &ClientError) -> bool {
    matches!(e, ClientError::Backend(BackendError::RateLimited { .. } | BackendError::Unreachable))
}

/// Where a message is on Discord.
pub(super) fn on_discord(guild: u64, channel: u64, message: u64) -> String {
    format!("https://discord.com/channels/{guild}/{channel}/{message}")
}

/// The name a file had on Discord, as Fletcher says, or an older one's copy
/// in the outbox is called.
pub(super) fn name(f: &FileIn) -> &str {
    f.filename.as_deref().unwrap_or_else(|| name_in(&f.path))
}

/// `fl-`, a number, its name.
fn name_in(path: &str) -> &str {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    match name.strip_prefix("fl-").and_then(|n| n.split_once('-')) {
        Some((n, rest)) if !rest.is_empty() && n.bytes().all(|b| b.is_ascii_hexdigit()) => rest,
        _ => name,
    }
}

/// What stands in a message for files of it that don't go: their names and a
/// link to it on Discord (`url`).
pub(super) fn instead(files: &[&FileIn], url: &str) -> Option<LinkIn> {
    let names: Vec<&str> = files.iter().map(|f| name(f)).collect();
    let paths: Vec<String> = files.iter().map(|f| f.path.clone()).collect();
    (!files.is_empty()).then(|| LinkIn { filename: names.join(", "), size: files_size(&paths), url: url.into() })
}

/// A message's text with nothing to upload, its files among the `links`: the
/// rest of its words is a link to it on Discord (`url`), if they're too long.
pub(super) fn words_only(author: &str, content: &str, links: &[LinkIn], url: String) -> String {
    let long = |text: &str| guild_core::bridge::body(author, text).len().saturating_sub(LONGEST);
    let text = with_links(content, links);
    if long(&text) == 0 {
        return text;
    }
    let whole = [LinkIn { filename: "the whole message".into(), size: 0, url }];
    let cut = |to: usize| with_links(&format!("{}…", &content[..content.floor_char_boundary(to)]), &whole);
    cut(content.len().saturating_sub(long(&cut(content.len()))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_files_name_is_discords() {
        for (path, name) in [
            ("/x/outbox/fl-0a0a0a0a0a0a-Minutes_of-May.pdf", "Minutes_of-May.pdf"),
            ("fl-0a0a0a0a0a0a-fl-1.png", "fl-1.png"),
            ("outbox/owl.png", "owl.png"),
            ("outbox/fl-1.png", "fl-1.png"),
            ("outbox/fl-owls-barn.png", "fl-owls-barn.png"),
        ] {
            assert_eq!(name_in(path), name);
        }
    }

    #[test]
    fn words_alone_need_no_upload() {
        let url = on_discord(1, 20, 901);
        let photo = [FileIn { path: "/nowhere/fl-0a0a0a0a0a0a-owl.png".into(), ..Default::default() }, FileIn { path: "/nowhere/fl-0a0a0a0a0a0a".into(), filename: Some("barn.png".into()), ..Default::default() }];
        let big = [LinkIn { filename: "big.zip".into(), size: 2048, url: "https://files.example/1".into() }];
        let with = |links: &[LinkIn]| [links, &[instead(&[&photo[0], &photo[1]], &url).unwrap()]].concat();
        let owls = "📎 owl.png, barn.png: https://discord.com/channels/1/20/901";
        assert_eq!(words_only("Dee", "two owls", &with(&[]), url.clone()), format!("two owls\n{owls}"));
        assert_eq!(words_only("Dee", "", &with(&big), url.clone()), format!("📎 big.zip (2.0 KB): https://files.example/1\n{owls}"));
        // At the limit to the byte, and cut between letters.
        for (letter, n) in [("o", 1990), ("o", 2600), ("é", 1300), ("🦉", 900)] {
            let t = words_only("Dee", &letter.repeat(n), &with(&big), url.clone());
            let (words, link) = t.split_once('\n').unwrap();
            assert_eq!(link, "📎 the whole message: https://discord.com/channels/1/20/901");
            assert!(words.ends_with(&format!("{letter}…")));
            let left = LONGEST - guild_core::bridge::body("Dee", &t).len();
            assert!(left < letter.len(), "{left} bytes to spare");
        }
    }
}
