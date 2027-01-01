//! Emoji helpers: what Signal accepts as a reaction, custom emoji names, and
//! splitting message text into plain text and `:custom:` emoji.

use crate::manifest::{CustomEmoji, Manifest};
use crate::tr;
use serde::{Deserialize, Serialize};

pub mod complete;
mod search;
pub use search::{search, Found, SEARCH_LIMIT};

/// Signal-Android drops any reaction whose text isn't a single known emoji
/// ("Reaction text is not a valid emoji! Ignoring the message."), so every
/// Signal-level reaction we send has to pass this.
pub fn is_signal_reaction_emoji(s: &str) -> bool {
    if s.is_empty() || s.len() > 48 {
        return false;
    }
    if emojis::get(s).is_some() {
        return true;
    }
    // Tolerate a missing or extra variation selector.
    let stripped: String = s.chars().filter(|c| *c != '\u{FE0F}').collect();
    if emojis::get(&stripped).is_some() {
        return true;
    }
    emojis::get(&format!("{stripped}\u{FE0F}")).is_some()
}

/// `[a-z0-9_]{2,32}`, like Discord.
pub fn is_valid_emoji_name(name: &str) -> bool {
    (2..=32).contains(&name.len())
        && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// What may stand between the colons of a `:shortcode:`.
pub fn is_shortcode(name: &str) -> bool {
    !name.is_empty() && name.len() <= 40 && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'+' || b == b'-')
}

/// Look up a shortcode like `thumbsup` in the Unicode emoji set.
/// Discord-style shortcode (without colons) for a standard emoji, ignoring
/// skin tone: `👍🏽` → `thumbsup`.
pub fn shortcode_of(emoji: &str) -> Option<&'static str> {
    let e = emojis::get(emoji)?;
    preferred_shortcode(e.skin_tone().and_then(|_| e.with_skin_tone(emojis::SkinTone::Default)).unwrap_or(e))
}

/// gemoji lists `+1` before `thumbsup`; Discord shows the word.
fn preferred_shortcode(e: &'static emojis::Emoji) -> Option<&'static str> {
    e.shortcodes().find(|c| c.starts_with(|ch: char| ch.is_ascii_alphabetic())).or(e.shortcode())
}

pub fn unicode_shortcode(name: &str) -> Option<&'static str> {
    emojis::get_by_shortcode(name).map(|e| e.as_str())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "t")]
pub enum Segment {
    Text { text: String },
    /// A standard emoji, drawn with Twemoji (as Discord does): `files` are
    /// image names under `assets/twemoji/72x72/` to try, best first.
    Emoji { text: String, files: Vec<String> },
    Custom { name: String, pack_id: String, pack_key: String, sticker_id: u32, fallback: String },
}

/// A sticker image's format, from its bytes. Signal stickers are PNG,
/// APNG or WebP, still or animated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageFormat {
    Png,
    Apng,
    Webp,
    AnimatedWebp,
}

impl ImageFormat {
    pub fn animated(self) -> bool {
        matches!(self, ImageFormat::Apng | ImageFormat::AnimatedWebp)
    }
}

pub fn image_format(b: &[u8]) -> Option<ImageFormat> {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        // An APNG's acTL chunk comes before the first IDAT.
        let mut i = 8;
        while i + 8 <= b.len() {
            let len = u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) as usize;
            match &b[i + 4..i + 8] {
                b"acTL" => return Some(ImageFormat::Apng),
                b"IDAT" | b"IEND" => return Some(ImageFormat::Png),
                _ => {}
            }
            i = i.checked_add(12 + len)?;
        }
        return Some(ImageFormat::Png);
    }
    if b.len() >= 16 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        // Extended WebP: the VP8X header's animation flag.
        let animated = &b[12..16] == b"VP8X" && b.get(20).is_some_and(|f| f & 0x02 != 0);
        return Some(if animated { ImageFormat::AnimatedWebp } else { ImageFormat::Webp });
    }
    None
}

/// Twemoji's file name for an emoji: lowercase hex code points joined by
/// `-`, with U+FE0F dropped unless the sequence has a zero-width joiner
/// (the rule in twemoji's own `grabTheRightIcon`).
pub fn twemoji_file(emoji: &str) -> String {
    twemoji_name(emoji, emoji.contains('\u{200D}'))
}

/// File names to try for an emoji, best first. Twemoji has a few ZWJ
/// sequences stored without U+FE0F (👁️‍🗨️ is `1f441-200d-1f5e8.png`), so a
/// renderer should fall back to the stripped name.
pub fn twemoji_files(emoji: &str) -> Vec<String> {
    let mut v = vec![twemoji_file(emoji)];
    let stripped = twemoji_name(emoji, false);
    if stripped != v[0] {
        v.push(stripped);
    }
    v
}

fn twemoji_name(emoji: &str, keep_fe0f: bool) -> String {
    let cps: Vec<String> = emoji
        .chars()
        .filter(|c| keep_fe0f || *c != '\u{FE0F}')
        .map(|c| format!("{:x}", c as u32))
        .collect();
    format!("{}.png", cps.join("-"))
}

/// Is this grapheme cluster an emoji that should be drawn as one? Plain
/// characters that merely have an emoji form (digits, ©, ™) only count when
/// they carry the emoji variation selector or a keycap.
pub fn is_emoji_grapheme(g: &str) -> bool {
    let mut chars = g.chars();
    let first = match chars.next() {
        Some(c) => c,
        None => return false,
    };
    let single = chars.next().is_none();
    if single && (first as u32) < 0x2000 {
        return false;
    }
    if single && (first as u32) < 0x1F000 && !emojis::get(g).map(|e| e.as_str() == g).unwrap_or(false) {
        // Text-presentation symbols like ☺ or ✔ without FE0F stay text.
        return false;
    }
    is_signal_reaction_emoji(g)
}

fn push_text_with_emoji(out: &mut Vec<Segment>, s: &str) {
    use unicode_segmentation::UnicodeSegmentation;
    let mut buf = String::new();
    for g in s.graphemes(true) {
        if is_emoji_grapheme(g) {
            if !buf.is_empty() {
                push_plain(out, &buf);
                buf.clear();
            }
            out.push(Segment::Emoji { text: g.to_string(), files: twemoji_files(g) });
        } else {
            buf.push_str(g);
        }
    }
    if !buf.is_empty() {
        push_plain(out, &buf);
    }
}

fn push_plain(out: &mut Vec<Segment>, s: &str) {
    if let Some(Segment::Text { text }) = out.last_mut() {
        text.push_str(s);
    } else {
        out.push(Segment::Text { text: s.to_string() });
    }
}

/// Discord's emoji picker categories, in its order, mapped from the
/// Unicode CLDR groups: what each goes by ([`category_name`] is what it's
/// called).
pub const CATEGORIES: [&str; 8] = ["people", "nature", "food", "activities", "travel", "objects", "symbols", "flags"];

/// A category's heading, and its tab to a screen reader.
pub fn category_name(key: &str) -> &'static str {
    match key {
        "people" => tr!("People", in "a kind of emoji"),
        "nature" => tr!("Nature", in "a kind of emoji"),
        "food" => tr!("Food", in "a kind of emoji"),
        "activities" => tr!("Activities", in "a kind of emoji"),
        "travel" => tr!("Travel", in "a kind of emoji"),
        "objects" => tr!("Objects", in "a kind of emoji"),
        "symbols" => tr!("Symbols", in "a kind of emoji"),
        "flags" => tr!("Flags", in "a kind of emoji"),
        _ => "",
    }
}

fn category_of(g: emojis::Group) -> &'static str {
    use emojis::Group::*;
    match g {
        SmileysAndEmotion | PeopleAndBody => "people",
        AnimalsAndNature => "nature",
        FoodAndDrink => "food",
        Activities => "activities",
        TravelAndPlaces => "travel",
        Objects => "objects",
        Symbols => "symbols",
        Flags => "flags",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogEntry {
    pub emoji: String,
    pub name: String,
    /// Shortcode without colons, e.g. `thumbsup`.
    pub shortcode: Option<String>,
    pub category: String,
    /// Twemoji image names to try, best first.
    pub files: Vec<String>,
}

/// Every standard emoji (without skin-tone variants) in picker order.
pub fn catalog() -> Vec<CatalogEntry> {
    let mut v: Vec<(usize, CatalogEntry)> = emojis::iter()
        .map(|e| {
            let cat = category_of(e.group());
            (
                CATEGORIES.iter().position(|c| *c == cat).unwrap_or(0),
                CatalogEntry {
                    emoji: e.as_str().to_string(),
                    name: e.name().to_string(),
                    shortcode: preferred_shortcode(e).map(String::from),
                    category: cat.to_string(),
                    files: twemoji_files(e.as_str()),
                },
            )
        })
        .collect();
    v.sort_by_key(|(c, _)| *c); // stable: keeps Unicode order within a category
    v.into_iter().map(|(_, e)| e).collect()
}

/// [`catalog`], built once per process (for [`search`] on every keystroke).
pub fn cached_catalog() -> &'static [CatalogEntry] {
    static CATALOG: std::sync::OnceLock<Vec<CatalogEntry>> = std::sync::OnceLock::new();
    CATALOG.get_or_init(catalog)
}

/// Turn `:thumbsup:`-style shortcodes into the emoji itself before sending,
/// like Discord does. The server's own custom emoji names are left alone.
pub fn expand_shortcodes(text: &str, manifest: Option<&Manifest>) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find(':') {
        let after = &rest[start + 1..];
        match after.find(':') {
            Some(end) => {
                let name = &after[..end];
                let custom = manifest.map(|m| m.emoji_named(name).is_some()).unwrap_or(false);
                // `a:b:c` or `10:30:00` aren't shortcodes: the opening colon
                // must not follow a letter or digit.
                let prev = rest[..start].chars().last().or_else(|| out.chars().last());
                let glued = prev.map(|c| c.is_alphanumeric()).unwrap_or(false);
                let valid = !glued && is_shortcode(name);
                match (custom, valid.then(|| unicode_shortcode(name)).flatten()) {
                    (false, Some(e)) => {
                        out.push_str(&rest[..start]);
                        out.push_str(e);
                        rest = &after[end + 1..];
                    }
                    _ => {
                        out.push_str(&rest[..start + 1]);
                        rest = after;
                    }
                }
            }
            None => break,
        }
    }
    out.push_str(rest);
    out
}

/// Split text into runs of text and the server's custom emoji. `:name:`
/// tokens that aren't server emoji stay as text, so official clients and we
/// show the same characters.
pub fn segment(text: &str, manifest: Option<&Manifest>) -> Vec<Segment> {
    let mut out: Vec<Segment> = vec![];
    let push_text = |out: &mut Vec<Segment>, s: &str| {
        if !s.is_empty() {
            push_text_with_emoji(out, s);
        }
    };
    let Some(m) = manifest else {
        push_text(&mut out, text);
        return out;
    };
    let mut rest = text;
    while let Some(start) = rest.find(':') {
        let after = &rest[start + 1..];
        if let Some(end) = after.find(':') {
            let name = &after[..end];
            if let Some(e) = is_valid_emoji_name(name).then(|| m.emoji_named(name)).flatten() {
                push_text(&mut out, &rest[..start]);
                out.push(custom_segment(e));
                rest = &after[end + 1..];
                continue;
            }
            // Not an emoji: keep the first colon as text and resume at the second.
            push_text(&mut out, &rest[..start + 1 + end]);
            rest = &after[end..];
        } else {
            break;
        }
    }
    push_text(&mut out, rest);
    out
}

pub fn custom_segment(e: &CustomEmoji) -> Segment {
    Segment::Custom {
        name: e.name.clone(),
        pack_id: e.pack.pack_id.clone(),
        pack_key: e.pack.pack_key.clone(),
        sticker_id: e.sticker_id,
        fallback: e.fallback.clone(),
    }
}

/// Text official clients should see for a message containing custom emoji:
/// unchanged, since `:name:` is already readable. Kept as a hook in case we
/// later want to append fallbacks.
pub fn plain_fallback(text: &str) -> String {
    text.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn twemoji_names() {
        assert_eq!(twemoji_file("👍"), "1f44d.png");
        assert_eq!(twemoji_file("❤️"), "2764.png"); // FE0F dropped
        assert_eq!(twemoji_file("👋🏽"), "1f44b-1f3fd.png");
        assert_eq!(twemoji_file("🏳️‍🌈"), "1f3f3-fe0f-200d-1f308.png"); // ZWJ keeps FE0F
        assert_eq!(twemoji_file("🇸🇪"), "1f1f8-1f1ea.png");
        assert_eq!(twemoji_file("1️⃣"), "31-20e3.png");
        assert_eq!(twemoji_files("👁️‍🗨️"), vec!["1f441-fe0f-200d-1f5e8-fe0f.png", "1f441-200d-1f5e8.png"]);
        assert_eq!(shortcode_of("👍🏽"), Some("thumbsup"));
        assert_eq!(shortcode_of("🦉"), Some("owl"));
    }

    #[test]
    fn emoji_graphemes() {
        for yes in ["👍", "❤️", "👨‍👩‍👧", "🏳️‍🌈", "1️⃣", "🇸🇪", "👋🏽", "☺️", "©️"] {
            assert!(is_emoji_grapheme(yes), "{yes}");
        }
        for no in ["a", "1", "©", "™", "☺", "#", " ", "é", ""] {
            assert!(!is_emoji_grapheme(no), "{no:?}");
        }
    }

    #[test]
    fn segments_standard_emoji() {
        let segs = segment("hi 👋🏽 there ❤️!", None);
        assert_eq!(
            segs,
            vec![
                Segment::Text { text: "hi ".into() },
                Segment::Emoji { text: "👋🏽".into(), files: vec!["1f44b-1f3fd.png".into()] },
                Segment::Text { text: " there ".into() },
                Segment::Emoji { text: "❤️".into(), files: vec!["2764.png".into()] },
                Segment::Text { text: "!".into() },
            ]
        );
    }

    #[test]
    fn sticker_formats() {
        let png = crate::png::draw_emoji(16, 0x112233, crate::png::Face::Eyes);
        assert_eq!(image_format(&png), Some(ImageFormat::Png));
        // An APNG: the signature, IHDR, then acTL before IDAT.
        let chunk = |t: &[u8], d: &[u8]| [&(d.len() as u32).to_be_bytes()[..], t, d, &[0; 4]].concat();
        let apng = [&png[..8], &chunk(b"IHDR", &[0; 13]), &chunk(b"acTL", &[0; 8]), &chunk(b"IDAT", &[0; 4])].concat();
        assert_eq!(image_format(&apng), Some(ImageFormat::Apng));
        let webp = |flags: u8| [&b"RIFF\0\0\0\0WEBPVP8X"[..], &[10, 0, 0, 0, flags, 0, 0, 0]].concat();
        assert_eq!(image_format(&webp(0x02)), Some(ImageFormat::AnimatedWebp));
        assert_eq!(image_format(&webp(0x10)), Some(ImageFormat::Webp));
        assert_eq!(image_format(b"GIF89a......"), None);
        assert!(ImageFormat::Apng.animated() && !ImageFormat::Webp.animated());
    }

    #[test]
    fn shortcodes_expand_except_custom() {
        use crate::ids::{Aci, GroupId, GroupRef, PackRef};
        let mut m = Manifest::new("S", Aci::new("o"), GroupRef { id: GroupId([0; 32]), master_key: None });
        m.emoji.push(crate::manifest::CustomEmoji {
            name: "fire".into(),
            pack: PackRef { pack_id: "a".into(), pack_key: "b".into() },
            sticker_id: 0,
            fallback: "🔥".into(),
            animated: false,
        });
        assert_eq!(expand_shortcodes(":thumbsup: at 10:30 :nope: :+1:", None), "👍 at 10:30 :nope: 👍");
        assert_eq!(expand_shortcodes(":fire: :heart:", Some(&m)), ":fire: ❤️");
        assert_eq!(expand_shortcodes("::: a:b:c", None), "::: a:b:c");
    }

    #[test]
    fn catalog_is_in_picker_order() {
        let c = catalog();
        assert!(c.len() > 1800);
        assert_eq!(c[0].category, "people");
        assert_eq!(c.last().unwrap().category, "flags");
        let order: Vec<usize> = c.iter().map(|e| CATEGORIES.iter().position(|x| *x == e.category).unwrap()).collect();
        assert!(order.windows(2).all(|w| w[0] <= w[1]));
        assert_eq!(CATEGORIES.map(category_name), ["People", "Nature", "Food", "Activities", "Travel", "Objects", "Symbols", "Flags"]);
    }
}
