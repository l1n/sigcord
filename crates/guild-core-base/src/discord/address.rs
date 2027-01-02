//! Where a link goes, and whether its words say another place.

use crate::lang::Word;
use crate::word;
use serde::Serialize;

/// What's offered of a link whose words aren't its address, under it.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct LinkWords {
    pub open: Word,
    pub copy: Word,
    pub copied: Word,
}

pub fn link_words() -> LinkWords {
    LinkWords { open: word!("Open link"), copy: word!("Copy link", in "a button"), copied: word!("Link copied.") }
}

/// The site of a web address: no name, password or port.
pub fn host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let host = rest.split(['/', '?', '#', '\\']).next().unwrap_or(rest);
    let host = host.rsplit('@').next().unwrap_or(host);
    host.split(':').next().unwrap_or(host)
}

/// The end of a file's name, which no site's ends with.
const FILES: [&str; 24] = [
    "pdf", "txt", "png", "jpg", "jpeg", "gif", "webp", "svg", "mp3", "mp4", "wav", "js", "json", "html", "css", "cpp", "exe", "doc", "docx", "csv", "xml", "yml", "yaml", "toml",
];

/// The site `url` goes to, if `words` in its place look like another
/// address: "signal.org" that opens evil.example. Both are shown then.
pub fn elsewhere(words: &str, url: &str) -> Option<String> {
    let real = plain(host(url));
    // Something that turns the letters round is there to mislead.
    let turned = words.contains(|c| matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'));
    let other = |word: &str| {
        let word = word.trim_matches(|c: char| !c.is_alphanumeric());
        let site = plain(host(word));
        let end = site.rsplit('.').next().unwrap_or("");
        let named = site.contains('.') && !site.contains("..") && end.chars().count() > 1 && !end.chars().all(|c| c.is_ascii_digit()) && !FILES.contains(&end);
        let number = site.parse::<std::net::Ipv4Addr>().is_ok();
        (named || number || word.contains("://")) && site != real
    };
    (turned || words.split(|c: char| c.is_whitespace() || "<>()[]{}\"'|,;".contains(c)).any(other)).then_some(real)
}

/// A site's name as it's compared: in small letters, without "www.", and
/// with the dots that only look like one.
fn plain(host: &str) -> String {
    let seen = host.chars().filter(|c| !matches!(c, '\u{200b}'..='\u{200f}' | '\u{2060}'..='\u{2064}' | '\u{ad}' | '\u{feff}'));
    let dots = seen.map(|c| if matches!(c, '․' | '。' | '．' | '｡' | '﹒' | '·') { '.' } else { c });
    let host = dots.collect::<String>().to_lowercase();
    host.strip_prefix("www.").unwrap_or(&host).trim_matches('.').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_that_say_another_place() {
        let to = |words: &str, url: &str| elsewhere(words, url);
        let evil = Some("evil.example".to_string());
        for words in [
            "signal.org",
            "https://signal.org/download",
            "see www.signal.org!",
            "(signal.org)",
            "Signal.ORG/blog",
            "signal․org",
            "sig\u{200b}nal.org",
            "127.0.0.1",
            "http://localhost",
            "evil.example signal.org",
            "gro.\u{202e}langis",
            "ada@example.org",
        ] {
            assert_eq!(to(words, "https://www.evil.example/x"), evil, "{words:?}");
        }
        for words in ["link", "original post", "the docs (v1.2.3)", "etc...", "e.g. this", "photo.png", "3.5", "evil.example", "www.evil.example/x", "https://evil.example", "a/b", "😀"] {
            assert_eq!(to(words, "https://evil.example/x"), None, "{words:?}");
        }
        // Whose it is stands after the @.
        assert_eq!(to("signal.org", "https://signal.org@evil.example:8443/"), evil);
    }
}
