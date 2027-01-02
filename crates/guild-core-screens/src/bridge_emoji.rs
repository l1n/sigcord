//! A Discord guild's custom emoji and stickers on its bridged server
//! (guild-admind `--bridge`; see DESIGN.md, Custom emoji on a bridge):
//! our names for them, the text each side writes, how they're laid out in
//! Signal sticker packs, and each picture made a sticker Signal takes.
//! Pure, so the bridge only has to carry it out.

use crate::emoji::{image_format, is_signal_reaction_emoji, is_valid_emoji_name, unicode_shortcode};
use std::collections::{BTreeMap, BTreeSet};

// Signal's limits, kept once with the sticker maker's (DESIGN.md, Making
// sticker packs): at most 200 stickers in a pack, 300 KB a sticker, and
// 512 px square (anything bigger only costs bytes).
pub use crate::sticker_maker::{MAX_BYTES as STICKER_MAX_BYTES, MAX_STICKERS as PACK_MAX, SIZE as STICKER_MAX_PX};
/// An animation is shrunk to this before it gives up and keeps its first
/// frame: smaller than this it's no longer worth watching.
const MIN_ANIMATED_PX: u32 = 48;

// ------------------------------------------------------------------ names

/// Our name for a Discord emoji's: ours are `[a-z0-9_]{2,32}`, Discord's
/// are `[A-Za-z0-9_]{2,32}`, so it's lowercased and anything else becomes
/// `_` (Discord never sends that, but a name is only text).
pub fn base_name(discord: &str) -> String {
    let mut s: String = discord.chars().map(|c| c.to_ascii_lowercase()).map(|c| if c.is_ascii_lowercase() || c.is_ascii_digit() { c } else { '_' }).take(32).collect();
    if s.is_empty() {
        s = "emoji".into();
    }
    while s.len() < 2 {
        s.push('_');
    }
    s
}

/// Our names for a guild's emoji, `(Discord id, Discord name)`, none of
/// them in `taken` (the server's own emoji). Discord lets two emoji share
/// a name, and `Pog` and `pog` are one name here, so the older (lower id)
/// gets it and the next `pog_2`, `pog_3`… A name given before (`previous`:
/// id → (Discord name then, ours)) is kept while the Discord name is the
/// same, so what was said with it keeps showing the same emoji.
pub fn assign_names(items: &[(u64, String)], previous: &BTreeMap<u64, (String, String)>, taken: &BTreeSet<String>) -> BTreeMap<u64, String> {
    let mut taken = taken.clone();
    let mut sorted: Vec<&(u64, String)> = items.iter().collect();
    sorted.sort_by_key(|(id, _)| *id);
    sorted.dedup_by_key(|(id, _)| *id);
    let mut out = BTreeMap::new();
    for (id, name) in &sorted {
        if let Some((was, ours)) = previous.get(id) {
            if was == name && is_valid_emoji_name(ours) && !taken.contains(ours) {
                taken.insert(ours.clone());
                out.insert(*id, ours.clone());
            }
        }
    }
    for (id, name) in &sorted {
        if out.contains_key(id) {
            continue;
        }
        let base = base_name(name);
        let mut ours = base.clone();
        let mut k = 2u32;
        while taken.contains(&ours) {
            let suffix = format!("_{k}");
            ours = format!("{}{suffix}", &base[..base.len().min(32 - suffix.len())]);
            k += 1;
        }
        taken.insert(ours.clone());
        out.insert(*id, ours);
    }
    out
}

/// The real emoji official Signal shows for a Discord emoji (its
/// reactions, and its sticker's emoji): one it names (`pepe_heart` ❤️,
/// `thumbsup` 👍), else 🙂, the fallback a new emoji of ours starts with.
pub fn guess_fallback(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    let code = |c: &str| unicode_shortcode(c).filter(|e| is_signal_reaction_emoji(e)).map(String::from);
    if let Some(e) = code(&lower) {
        return e;
    }
    // Words of three letters or more, last first: "x" is ❌, "a" 🅰️.
    for w in lower.split(|c: char| !c.is_ascii_alphabetic()).filter(|w| w.len() >= 3).collect::<Vec<_>>().into_iter().rev() {
        if let Some(e) = code(w) {
            return e;
        }
    }
    crate::admin_view::EMOJI_FALLBACK.into()
}

/// An emoji Discord names for a sticker (its `tags`: the emoji itself or
/// its name, maybe a list) or that Fletcher gives, as one Signal takes.
pub fn named_emoji(tags: &str) -> Option<String> {
    tags.split(',').map(str::trim).find_map(|t| {
        if is_signal_reaction_emoji(t) {
            return Some(t.to_string());
        }
        unicode_shortcode(t.trim_matches(':')).filter(|e| is_signal_reaction_emoji(e)).map(String::from)
    })
}

// ------------------------------------------------------------------- text

/// A Discord custom emoji, as its messages and reactions write it:
/// `<:name:id>`, or `<a:name:id>` if it moves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscordEmoji {
    pub id: u64,
    pub name: String,
    pub animated: bool,
}

impl DiscordEmoji {
    pub fn markup(&self) -> String {
        format!("<{}:{}:{}>", if self.animated { "a" } else { "" }, self.name, self.id)
    }
}

/// A whole string that's a Discord custom emoji: `<:name:id>`,
/// `<a:name:id>`, or a reaction's `name:id` (discord.py's `str` of one
/// may come without the brackets, and with or without the colon first).
pub fn parse_discord_emoji(s: &str) -> Option<DiscordEmoji> {
    let s = s.trim();
    let s = s.strip_prefix('<').map(|r| r.strip_suffix('>')).unwrap_or(Some(s))?;
    let (animated, rest) = match s.strip_prefix("a:") {
        Some(r) => (true, r),
        None => (false, s.strip_prefix(':').unwrap_or(s)),
    };
    let (name, id) = rest.split_once(':')?;
    let name_ok = !name.is_empty() && name.len() <= 32 && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    let id_ok = !id.is_empty() && id.len() <= 20 && id.bytes().all(|b| b.is_ascii_digit());
    if !(name_ok && id_ok) {
        return None;
    }
    Some(DiscordEmoji { id: id.parse().ok()?, name: name.to_string(), animated })
}

/// The Discord emoji at the start of `s` (`<:name:id>` or `<a:name:id>`)
/// and its length in bytes.
fn markup_at(s: &str) -> Option<(DiscordEmoji, usize)> {
    let end = s.find('>')?;
    // Names are 32 at most and ids 20 digits, so a `>` further on isn't it.
    if end > 1 + 2 + 32 + 1 + 20 {
        return None;
    }
    let tag = &s[..=end];
    let e = parse_discord_emoji(tag).filter(|_| tag.starts_with("<:") || tag.starts_with("<a:"))?;
    Some((e, end + 1))
}

/// A Discord message's text as ours: each `<:name:id>` the guild's that
/// we have becomes `:ours:` (our apps draw it, official Signal shows the
/// name between colons), and any other (another guild's, or one not
/// synced yet) `:name:`, as Discord itself shows one it can't draw, and as
/// it'll be called here if its picture comes: then our apps draw it.
pub fn to_signal_text(text: &str, ours: impl Fn(u64) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        match markup_at(&rest[i..]) {
            Some((e, n)) => {
                out.push(':');
                out.push_str(&ours(e.id).unwrap_or_else(|| base_name(&e.name)));
                out.push(':');
                rest = &rest[i + n..];
            }
            None => {
                out.push('<');
                rest = &rest[i + 1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Our text as Discord's: each `:ours:` that's one of the guild's emoji
/// becomes its `<:name:id>`, so Discord draws the real one. Others (the
/// server's own emoji, or not an emoji) stay as they are, as
/// `emoji::segment` reads them.
pub fn to_discord_text(text: &str, discord: impl Fn(&str) -> Option<DiscordEmoji>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(':') {
        let after = &rest[start + 1..];
        let Some(end) = after.find(':') else { break };
        let name = &after[..end];
        // Already Discord's markup (`<:x:1>` typed by hand): left alone.
        let before = &rest[..start];
        let mut tail: Vec<char> = before.chars().rev().take(2).collect();
        tail.extend(out.chars().rev().take(2 - tail.len()));
        let markup = tail.first() == Some(&'<') || tail == ['a', '<'];
        if let Some(e) = (!markup && is_valid_emoji_name(name)).then(|| discord(name)).flatten() {
            out.push_str(before);
            out.push_str(&e.markup());
            rest = &after[end + 1..];
            continue;
        }
        // Not one: keep the first colon and look again from the second.
        out.push_str(&rest[..start + 1 + end]);
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

// ------------------------------------------------------------------ packs

/// A pack in a guild's layout: what's in it (Discord ids, a sticker each,
/// in order), and the pack it already is if nothing in it changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedPack {
    pub items: Vec<u64>,
    /// The index in `existing` of the pack it is, unchanged; `None`: a
    /// pack to upload.
    pub reuse: Option<usize>,
}

/// Lay `wanted` (Discord ids) out in packs of at most `max`, given the
/// packs already made (`existing`, each its ids in sticker order). A pack
/// can't change, so one with nothing gone keeps being used; one that lost
/// any goes, and its others are packed again with the new ones. The
/// smallest kept pack is folded in too when that saves a pack, so adding
/// a few at a time doesn't leave a trail of small packs. Kept packs come
/// first, in their order; new ones after, in id order.
pub fn plan_packs(existing: &[Vec<u64>], wanted: &[u64], max: usize) -> Vec<PlannedPack> {
    assert!(max > 0);
    let want: BTreeSet<u64> = wanted.iter().copied().collect();
    let fresh = |ids: Vec<u64>| ids.chunks(max).map(|c| PlannedPack { items: c.to_vec(), reuse: None }).collect::<Vec<_>>();
    let mut seen = BTreeSet::new();
    let mut kept: Vec<usize> = vec![];
    for (i, p) in existing.iter().enumerate() {
        let mut mine = BTreeSet::new();
        let whole = !p.is_empty() && p.len() <= max && p.iter().all(|x| want.contains(x) && !seen.contains(x) && mine.insert(*x));
        if whole {
            seen.extend(mine);
            kept.push(i);
        }
    }
    let mut pool: Vec<u64> = want.iter().filter(|x| !seen.contains(x)).copied().collect();
    while !pool.is_empty() {
        let Some(k) = (0..kept.len()).min_by_key(|&k| (existing[kept[k]].len(), std::cmp::Reverse(kept[k]))) else { break };
        let n = existing[kept[k]].len();
        // Only if that saves a pack.
        if (pool.len() + n).div_ceil(max) > pool.len().div_ceil(max) {
            break;
        }
        pool.extend(existing[kept.remove(k)].iter().copied());
        pool.sort_unstable();
    }
    // However they got that way, never more than one pack over the fewest.
    if kept.len() + pool.len().div_ceil(max) > want.len().div_ceil(max) + 1 {
        return fresh(want.into_iter().collect());
    }
    let mut out: Vec<PlannedPack> = kept.iter().map(|&i| PlannedPack { items: existing[i].clone(), reuse: Some(i) }).collect();
    out.extend(fresh(pool));
    out
}

// --------------------------------------------------------------- pictures

/// A picture made a sticker Signal takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fitted {
    pub bytes: Vec<u8>,
    pub animated: bool,
}

/// Make a picture (PNG, APNG, WebP, GIF or JPEG, still or moving) a
/// sticker: a PNG, APNG or WebP of at most 512 px and 300 KB. One that
/// already is goes as it is. Otherwise it's scaled down until it fits: a
/// GIF becomes an APNG with its frames' own timing, and an animation too
/// big at any reasonable size keeps its first frame. Why it can't be is for
/// the log of whoever runs the bridge.
pub fn fit_sticker(bytes: &[u8]) -> Result<Fitted, String> {
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().map_err(|e| e.to_string())?;
    let (w, h) = reader.into_dimensions().map_err(|e| e.to_string())?;
    if w == 0 || h == 0 {
        // Not translated: for the bridge's log.
        return Err("an empty picture".into());
    }
    if let Some(f) = image_format(bytes) {
        if bytes.len() <= STICKER_MAX_BYTES && w.max(h) <= STICKER_MAX_PX {
            return Ok(Fitted { bytes: bytes.to_vec(), animated: f.animated() });
        }
    }
    let start = w.max(h).min(STICKER_MAX_PX);
    let smaller = |px: u32| px * 3 / 4;
    let frames = crate::sticker_art::decode(bytes, start, false)?;
    if frames.len() > 1 {
        let mut px = start;
        let mut at = frames;
        loop {
            let timed: Vec<(&[u8], u16)> = at.iter().map(|f| (f.pixels.as_slice(), f.delay_ms.min(u16::MAX as u32) as u16)).collect();
            let apng = crate::png::encode_apng_timed(at[0].width, at[0].height, &timed);
            if apng.len() <= STICKER_MAX_BYTES {
                return Ok(Fitted { bytes: apng, animated: true });
            }
            px = smaller(px);
            if px < MIN_ANIMATED_PX {
                break;
            }
            at = crate::sticker_art::decode(bytes, px, false)?;
        }
    }
    let mut px = start;
    loop {
        let first = crate::sticker_art::decode(bytes, px, false)?.swap_remove(0);
        let png = crate::png::encode_rgba(first.width, first.height, &first.pixels);
        if png.len() <= STICKER_MAX_BYTES {
            return Ok(Fitted { bytes: png, animated: false });
        }
        if px <= 16 {
            // Not translated: for the bridge's log.
            return Err("too big for a sticker even at 16 px".into());
        }
        px = smaller(px);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::png::{bouncing_emoji, draw_emoji, Face};

    fn names(items: &[(u64, &str)], previous: &BTreeMap<u64, (String, String)>, taken: &[&str]) -> Vec<String> {
        let items: Vec<(u64, String)> = items.iter().map(|(i, n)| (*i, n.to_string())).collect();
        let taken = taken.iter().map(|s| s.to_string()).collect();
        assign_names(&items, previous, &taken).into_values().collect()
    }

    #[test]
    fn discord_names_become_ours() {
        assert_eq!(base_name("PogChamp"), "pogchamp");
        assert_eq!(base_name("pepe-laugh"), "pepe_laugh");
        assert_eq!(base_name(&"A".repeat(40)), "a".repeat(32));
        assert_eq!((base_name(""), base_name("é")), ("emoji".into(), "__".into()));
        // Discord's two `pog`s (one `Pog`), and one of the server's own.
        assert_eq!(names(&[(30, "pog"), (10, "Pog"), (20, "owl")], &BTreeMap::new(), &["owl"]), ["pog", "owl_2", "pog_2"]);
        let long = "b".repeat(32);
        assert_eq!(names(&[(1, &long), (2, &long)], &BTreeMap::new(), &[]), [long.clone(), format!("{}_2", &long[..30])]);
        // Kept while Discord's name is the same, even once the first is gone.
        let before: BTreeMap<u64, (String, String)> = [(30, ("pog".into(), "pog_2".into()))].into();
        assert_eq!(names(&[(30, "pog")], &before, &[]), ["pog_2"]);
        assert_eq!(names(&[(30, "pogger")], &before, &[]), ["pogger"], "renamed on Discord");
        assert_eq!(names(&[(30, "pog")], &before, &["pog_2"]), ["pog"], "the server took it meanwhile");
    }

    #[test]
    fn fallbacks_are_real_emoji() {
        assert_eq!(guess_fallback("thumbsup"), "👍");
        assert_eq!(guess_fallback("pepe_heart"), "❤️");
        assert_eq!(guess_fallback("Blob_Cat"), "🐱");
        assert_eq!(guess_fallback("kekw"), "🙂");
        assert_eq!(guess_fallback("x_o"), "🙂", "no one-letter words");
        assert_eq!(named_emoji("😀"), Some("😀".into()));
        assert_eq!(named_emoji("grinning"), Some("😀".into()));
        assert_eq!(named_emoji("nope, :smile:"), Some("😄".into()));
        assert_eq!(named_emoji("nope"), None);
    }

    #[test]
    fn discord_markup_both_ways() {
        let pog = DiscordEmoji { id: 123456789012345678, name: "PogChamp".into(), animated: false };
        let dance = DiscordEmoji { id: 42, name: "dance".into(), animated: true };
        assert_eq!(pog.markup(), "<:PogChamp:123456789012345678>");
        assert_eq!(dance.markup(), "<a:dance:42>");
        for s in ["<:PogChamp:123456789012345678>", ":PogChamp:123456789012345678", "PogChamp:123456789012345678"] {
            assert_eq!(parse_discord_emoji(s), Some(pog.clone()), "{s}");
        }
        assert_eq!(parse_discord_emoji("a:dance:42"), Some(dance.clone()));
        for bad in ["👍", "", "<:x:>", "<:x:12a>", "x", "<:a b:1>", ":x:", "<:x:1"] {
            assert_eq!(parse_discord_emoji(bad), None, "{bad}");
        }

        let ours = |id: u64| (id == 42).then(|| "dance_2".to_string());
        assert_eq!(to_signal_text("hi <a:dance:42> and <:PogChamp:7>!", ours), "hi :dance_2: and :pogchamp:!");
        assert_eq!(to_signal_text("a < b, <@123> and <:x:1", ours), "a < b, <@123> and <:x:1");
        let theirs = |n: &str| (n == "dance_2").then(|| dance.clone());
        assert_eq!(to_discord_text(":dance_2: at 10:30 :dance_2::dance_2:", theirs), "<a:dance:42> at 10:30 <a:dance:42><a:dance:42>");
        assert_eq!(to_discord_text("ours :owl: and <:dance_2:1>", theirs), "ours :owl: and <:dance_2:1>");
        assert_eq!(to_discord_text("10:dance_2:", theirs), "10<a:dance:42>");
    }

    #[test]
    fn packs_fill_and_keep() {
        let ids = |r: std::ops::Range<u64>| r.collect::<Vec<_>>();
        let items = |p: &[PlannedPack]| p.iter().map(|p| (p.items.len(), p.reuse)).collect::<Vec<_>>();
        // 450: three packs.
        let first = plan_packs(&[], &ids(0..450), 200);
        assert_eq!(items(&first), [(200, None), (200, None), (50, None)]);
        let made: Vec<Vec<u64>> = first.iter().map(|p| p.items.clone()).collect();
        // The same again: nothing to upload.
        assert!(plan_packs(&made, &ids(0..450), 200).iter().all(|p| p.reuse.is_some()));
        // Five more: only the last pack is made again.
        assert_eq!(items(&plan_packs(&made, &ids(0..455), 200)), [(200, Some(0)), (200, Some(1)), (55, None)]);
        // One gone from the first: that one again, the others kept.
        let gone: Vec<u64> = ids(1..450);
        assert_eq!(items(&plan_packs(&made, &gone, 200)), [(200, Some(1)), (50, Some(2)), (199, None)]);
        // Two new ones fill a small pack rather than start one.
        assert_eq!(items(&plan_packs(&[vec![1, 2]], &[1, 2, 3, 4], 200)), [(4, None)]);
    }

    #[test]
    fn pictures_fit_signal() {
        // A small PNG or APNG goes as it is.
        let png = draw_emoji(64, 0x3D5AFE, Face::Star);
        assert_eq!(fit_sticker(&png).unwrap(), Fitted { bytes: png.clone(), animated: false });
        let apng = bouncing_emoji(64, 0xFF6B6B, Face::Smile, 4);
        assert!(fit_sticker(&apng).unwrap().animated);
        // A big one is scaled to 512.
        let big = draw_emoji(700, 0x3D5AFE, Face::Star);
        let f = fit_sticker(&big).unwrap();
        assert_eq!(crate::sticker_art::decode(&f.bytes, 4096, false).unwrap()[0].width, 512);
        // A GIF moves as an APNG, each frame for as long as it did.
        let gif = {
            use image::codecs::gif::{GifEncoder, Repeat};
            let mut out = vec![];
            let mut enc = GifEncoder::new(&mut out);
            enc.set_repeat(Repeat::Infinite).unwrap();
            for (i, c) in [[255u8, 0, 0, 255], [0, 0, 255, 255], [0, 255, 0, 255]].iter().enumerate() {
                let buf = image::RgbaImage::from_pixel(32, 32, image::Rgba(*c));
                enc.encode_frame(image::Frame::from_parts(buf, 0, 0, image::Delay::from_numer_denom_ms(40 + i as u32 * 100, 1))).unwrap();
            }
            drop(enc);
            out
        };
        let f = fit_sticker(&gif).unwrap();
        assert!(f.animated && image_format(&f.bytes) == Some(crate::emoji::ImageFormat::Apng));
        let back = crate::sticker_art::decode(&f.bytes, 64, false).unwrap();
        assert_eq!(back.iter().map(|f| f.delay_ms).collect::<Vec<_>>(), [40, 140, 240]);
        // Noise too big to move at any size keeps its first frame.
        let mut x = 0x9E37_79B9_7F4A_7C15u64;
        let mut noise = || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x as u8
        };
        let noisy: Vec<Vec<u8>> = (0..60).map(|_| (0..128 * 128 * 4).map(|_| noise()).collect()).collect();
        let heavy = crate::png::encode_apng(128, 128, &noisy, 50);
        let f = fit_sticker(&heavy).unwrap();
        assert!(!f.animated && f.bytes.len() <= STICKER_MAX_BYTES);
        assert!(fit_sticker(b"not a picture").is_err());
    }
}
