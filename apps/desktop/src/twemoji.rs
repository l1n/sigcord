//! Standard emoji drawn with Twemoji, the set Discord uses, instead of the
//! system emoji font. Images come from `assets/twemoji/72x72` (fetched by
//! `scripts/fetch-twemoji.sh`); graphics CC-BY 4.0, Twitter, Inc and other
//! contributors.

use crate::both_ways::{self, BothWays};
use crate::one_line::{self, Piece};
use crate::pictures::img;
use gpui_kit::*;
use guild_core::bidi::{self, Bit};
use guild_core::emoji::{segment, twemoji_files, Segment};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex, OnceLock};

/// Where the PNGs live: `$GUILD_TWEMOJI_DIR`, next to the binary (an app
/// bundle's Resources, or `twemoji/` beside it), or the repo checkout.
pub fn dir() -> Option<&'static PathBuf> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| {
        let mut candidates: Vec<PathBuf> = vec![];
        if let Some(d) = std::env::var_os("GUILD_TWEMOJI_DIR") {
            candidates.push(d.into());
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(bin) = exe.parent() {
                candidates.push(bin.join("../Resources/twemoji/72x72"));
                candidates.push(bin.join("twemoji/72x72"));
            }
        }
        #[cfg(target_arch = "wasm32")]
        candidates.push(std::path::Path::new(crate::web::RESOURCES).join("twemoji/72x72"));
        #[cfg(not(target_arch = "wasm32"))]
        candidates.push(PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/twemoji/72x72")));
        let found = candidates.into_iter().find(|d| guild_core::files::exists(d.join("1f44d.png")));
        if found.is_none() {
            tracing::warn!("Twemoji images not found; run scripts/fetch-twemoji.sh (falling back to the system emoji font)");
        }
        found
    })
    .as_ref()
}

static CACHE: LazyLock<Mutex<HashMap<String, Option<Arc<Image>>>>> = LazyLock::new(Default::default);

/// The image for the first of `files` that exists, cached.
pub fn image(files: &[String]) -> Option<Arc<Image>> {
    let dir = dir()?;
    let key = files.first()?.clone();
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    cache
        .entry(key)
        .or_insert_with(|| {
            files
                .iter()
                .find_map(|f| std::fs::read(dir.join(f)).ok())
                .map(|bytes| Arc::new(Image::from_bytes(ImageFormat::Png, bytes)))
        })
        .clone()
}

/// One emoji at `size`, falling back to the character itself.
pub fn emoji(text: &str, size: Pixels) -> AnyElement {
    emoji_files(text, &twemoji_files(text), size)
}

pub fn emoji_files(text: &str, files: &[String], size: Pixels) -> AnyElement {
    match image(files) {
        Some(src) => img(src).size(size).flex_none().into_any_element(),
        None => div().text_size(size * 0.8).child(SharedString::from(text.to_string())).into_any_element(),
    }
}

/// A single line of text with any emoji in it drawn as Twemoji, in the
/// caller's styling. Cut with "…" where there's no room (but not yet one in
/// Arabic or Hebrew with an emoji).
pub fn line(text: &str, size: Pixels) -> Div {
    let text = &*one_line::flat(text);
    let segs = segment(text, None);
    if !segs.iter().any(|s| matches!(s, Segment::Emoji { .. })) {
        return div().truncate().child(SharedString::from(text.to_string()));
    }
    let row = div().flex().flex_row().items_center().min_w(px(0.)).overflow_hidden();
    let draw = |s: &Segment| match s {
        Segment::Text { text } => words(text),
        Segment::Emoji { text, files } => div().flex_none().mx(px(1.)).child(emoji_files(text, files, size)).into_any_element(),
        Segment::Custom { fallback, .. } => div().child(SharedString::from(fallback)).into_any_element(),
    };
    if bidi::any(text) {
        return row.child(line_both_ways(&segs, draw));
    }
    row.child(one_line::row(segs.iter().map(|s| match s {
        Segment::Text { text } => Piece::Text(SharedString::from(text.to_string())),
        _ => Piece::Whole(div().flex_none().child(draw(s)).into_any_element()),
    })))
}

fn words(text: &str) -> AnyElement {
    div().flex_none().whitespace_nowrap().child(SharedString::from(text.to_string())).into_any_element()
}

/// The same over as many rows as it takes, in the width there is: what
/// someone wrote and can be read nowhere else (a poll's question).
pub fn rows(text: &str, size: Pixels) -> Div {
    let text = &*one_line::flat(text);
    let segs = segment(text, None);
    if !segs.iter().any(|s| matches!(s, Segment::Emoji { .. })) {
        return div().child(SharedString::from(text.to_string()));
    }
    let bits: Vec<Bit> = segs.iter().map(|s| if let Segment::Text { text } = s { Bit::Text(text) } else { Bit::Whole }).collect();
    let cut = bidi::line(&bits, bidi::starts_right(&bits).unwrap_or(false));
    let pieces = cut.pieces.iter().map(|p| match (&segs[p.bit], bits[p.bit]) {
        // A word wider than the row breaks at its edge.
        (_, Bit::Text(text)) => div().flex_shrink_0().max_w_full().child(SharedString::from(p.turned.as_deref().unwrap_or(&text[p.text.clone()]).to_string())).into_any_element(),
        (Segment::Emoji { text, files }, _) => div().flex_none().mx(px(1.)).child(emoji_files(text, files, size)).into_any_element(),
        (Segment::Custom { fallback, .. }, _) => div().child(SharedString::from(fallback)).into_any_element(),
        (Segment::Text { .. }, _) => div().into_any_element(),
    });
    let pieces = pieces.collect();
    div().child(both_ways::rows(cut.clone(), pieces))
}

/// Arabic or Hebrew with an emoji among it (docs/design/right-to-left.md).
fn line_both_ways(segs: &[Segment], draw: impl Fn(&Segment) -> AnyElement) -> BothWays {
    let bits: Vec<Bit> = segs.iter().map(|s| if let Segment::Text { text } = s { Bit::Text(text) } else { Bit::Whole }).collect();
    let cut = bidi::line(&bits, bidi::starts_right(&bits).unwrap_or(false));
    let pieces = cut.pieces.iter().map(|p| match bits[p.bit] {
        Bit::Text(text) => words(p.turned.as_deref().unwrap_or(&text[p.text.clone()])),
        _ => div().flex_none().child(draw(&segs[p.bit])).into_any_element(),
    });
    both_ways::row(cut.clone(), pieces.collect())
}

/// Lucide icon (bundled by gpui-kit) tinted with the current text colour,
/// for Discord-style channel glyphs.
pub fn icon(name: &str, size: Pixels) -> Icon {
    // Not translated: a file's name.
    Icon(svg().path(SharedString::from(format!("icons/{name}.svg"))).size(size).flex_none())
}

/// See [`icon`]. GPUI's own svg takes no colour from what it's in, and
/// without one it isn't drawn at all.
#[derive(IntoElement)]
pub struct Icon(Svg);

impl Styled for Icon {
    fn style(&mut self) -> &mut StyleRefinement {
        self.0.style()
    }
}

impl InteractiveElement for Icon {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.0.interactivity()
    }
}

impl Icon {
    fn tinted(mut self, around: Hsla) -> Svg {
        self.style().text.color.get_or_insert(around);
        self.0
    }
}

impl RenderOnce for Icon {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        self.tinted(window.text_style().color)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn an_icon_has_a_colour() {
        let of = |i: Icon| i.tinted(red()).style().text.color;
        assert_eq!(of(icon("sun", px(16.))), Some(red()));
        assert_eq!(of(icon("sun", px(16.)).text_color(blue())), Some(blue()));
    }
}
