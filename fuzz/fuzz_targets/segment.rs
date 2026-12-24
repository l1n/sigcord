//! Message text → text / Twemoji / custom-emoji segments. Lossless, and
//! shortcode expansion never invents colons or touches colon-free text.
#![no_main]
use guild_core::emoji::{expand_shortcodes, is_emoji_grapheme, segment, Segment};
use guild_core::ids::{Aci, GroupId, GroupRef, PackRef};
use guild_core::manifest::{CustomEmoji, Manifest};
use libfuzzer_sys::fuzz_target;
use std::sync::LazyLock;

static M: LazyLock<Manifest> = LazyLock::new(|| {
    let mut m = Manifest::new("S", Aci::new("o"), GroupRef { id: GroupId([0; 32]), master_key: None });
    for (i, n) in ["party_parrot", "owl", "a1"].iter().enumerate() {
        m.emoji.push(CustomEmoji {
            name: n.to_string(),
            pack: PackRef { pack_id: "aa".into(), pack_key: "bb".into() },
            sticker_id: i as u32,
            fallback: "🦉".into(),
            animated: false,
        });
    }
    m
});

fuzz_target!(|text: &str| {
    for manifest in [None, Some(&*M)] {
        let segs = segment(text, manifest);
        let mut rebuilt = String::new();
        for s in &segs {
            match s {
                Segment::Text { text } => rebuilt.push_str(text),
                Segment::Emoji { text, files } => {
                    assert!(is_emoji_grapheme(text));
                    assert!(!files.is_empty());
                    rebuilt.push_str(text);
                }
                Segment::Custom { name, .. } => {
                    assert!(M.emoji_named(name).is_some());
                    rebuilt.push(':');
                    rebuilt.push_str(name);
                    rebuilt.push(':');
                }
            }
        }
        assert_eq!(rebuilt, text);
        let expanded = expand_shortcodes(text, manifest);
        assert!(expanded.matches(':').count() <= text.matches(':').count());
        if !text.contains(':') {
            assert_eq!(expanded, text);
        }
    }
});
