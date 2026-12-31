//! Standard emoji drawn with Twemoji, the set Discord uses, instead of the
//! system emoji font. Images come from `assets/twemoji/72x72` (fetched by
//! `scripts/fetch-twemoji.sh`); graphics CC-BY 4.0, Twitter, Inc and other
//! contributors.

use crate::pictures::img;
use gpui_kit::*;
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

/// A single line of text with any emoji in it drawn as Twemoji. Plain text
/// keeps the caller's styling (and truncation, when there's no emoji).
pub fn line(text: &str, size: Pixels) -> Div {
    let segs = segment(text, None);
    if !segs.iter().any(|s| matches!(s, Segment::Emoji { .. })) {
        return div().truncate().child(SharedString::from(text.to_string()));
    }
    let mut row = div().flex().flex_row().items_center().min_w(px(0.)).overflow_hidden();
    for s in segs {
        row = row.child(match s {
            Segment::Text { text } => div().flex_none().whitespace_nowrap().child(SharedString::from(text)).into_any_element(),
            Segment::Emoji { text, files } => div().flex_none().mx(px(1.)).child(emoji_files(&text, &files, size)).into_any_element(),
            Segment::Custom { fallback, .. } => div().child(SharedString::from(fallback)).into_any_element(),
        });
    }
    row
}

/// Lucide icon (bundled by gpui-kit) tinted with the current text colour,
/// for Discord-style channel glyphs.
pub fn icon(name: &str, size: Pixels) -> Icon {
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
