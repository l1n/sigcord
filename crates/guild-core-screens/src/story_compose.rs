//! The story composer's choices and words, once for both apps (see
//! DESIGN.md, Shared logic): Signal's five styles and their names, the
//! eight text colours, the longest text, when a video is too long, and
//! what the composer says. Each app had its own copies; they agreed but
//! for how a video's length read ("0:12" on the computer, "12 s" on the
//! phone) and the text's count (shown near the end on the computer,
//! never on the phone). Signal's composer: its clock for the length, and
//! the count as the text nears its end.

use crate::inbox_words::{PHOTO, VIDEO};
use crate::stories::{TextBg, TextStyle, MAX_VIDEO_MS};
use crate::tr;
use serde::{Deserialize, Serialize};

/// Signal's styles, in its composers' order.
pub const STYLES: [TextStyle; 5] = [TextStyle::Regular, TextStyle::Bold, TextStyle::Serif, TextStyle::Script, TextStyle::Condensed];

/// The text colours offered (ARGB): white and black, and six more.
pub const COLORS: [u32; 8] = [0xFFFF_FFFF, 0xFF00_0000, 0xFFFF_5D5D, 0xFFFF_C65D, 0xFF5D_E08C, 0xFF5D_C8FF, 0xFF8C_6DFF, 0xFFFF_6DC8];

/// Signal's Android stops a text story at 700 characters.
pub const MAX_TEXT: usize = 700;

/// How near the end the count shows.
const COUNT_FROM: usize = MAX_TEXT - 100;

/// A style's name on its button.
pub fn style_label(s: TextStyle) -> &'static str {
    match s {
        TextStyle::Default | TextStyle::Regular => tr!("Regular", in "a style of letters for a story"),
        TextStyle::Bold => tr!("Bold", in "a style of letters for a story"),
        TextStyle::Serif => tr!("Serif", in "a style of letters for a story"),
        TextStyle::Script => tr!("Script", in "a style of letters for a story: as if written by hand"),
        TextStyle::Condensed => tr!("Condensed", in "a style of letters for a story: narrow ones"),
    }
}

/// A video longer than a story takes (Signal's 30 s, with a second's
/// grace for how files round their length).
pub fn too_long(length_ms: u64) -> bool {
    length_ms > MAX_VIDEO_MS + 1000
}

/// The count under the text once it nears the end: "650 / 700"; None
/// before.
pub fn text_count(chars: usize) -> Option<String> {
    (chars > COUNT_FROM).then(|| format!("{chars} / {MAX_TEXT}"))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StyleChoice {
    pub style: TextStyle,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextBgChoice {
    pub mode: TextBg,
    pub label: String,
}

/// What the composer offers and says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComposeWords {
    pub styles: Vec<StyleChoice>,
    pub colors: Vec<u32>,
    /// The text backgrounds, in the order their button steps through.
    pub text_bgs: Vec<TextBgChoice>,
    pub max_text: usize,
    pub text_hint: String,
    pub caption_hint: String,
    /// Under a video that's too long.
    pub too_long: String,
    /// Under a video, in place of the caption.
    pub video_note: String,
}

pub fn words() -> ComposeWords {
    let bgs = [TextBg::None, TextBg::Background, TextBg::Inverse];
    ComposeWords {
        styles: STYLES.iter().map(|&s| StyleChoice { style: s, label: style_label(s).into() }).collect(),
        colors: COLORS.to_vec(),
        text_bgs: bgs.iter().map(|&b| TextBgChoice { mode: b, label: b.label().into() }).collect(),
        max_text: MAX_TEXT,
        text_hint: tr!("Add text", in "in the empty box of a story that's only text").into(),
        caption_hint: crate::chat_words::ADD_CAPTION.text().into(),
        too_long: tr!("Videos on stories can be 30 seconds at most.").into(),
        video_note: tr!("Videos are shared without a caption, as in Signal.").into(),
    }
}

/// A picked video's length, as its line says it: "0:12".
pub fn video_length(length_ms: u64) -> String {
    crate::media::clock(length_ms)
}

/// What the composer calls the picked file, the same on every app: its
/// kind, and a video's length once it's known ("Video · 0:04"), as
/// Signal's apps name media; never its file's name. Android's photo picker
/// hands over a copy named by its media id ("1000000078.mp4"), and keeps
/// the real name from us on purpose (MediaProvider's PickerDbFacade
/// answers `<media-id>.<extension>` for DISPLAY_NAME), while iOS and the
/// computer showed the real one.
pub fn file_label(video: bool, length_ms: Option<u64>) -> String {
    match (video, length_ms) {
        (false, _) => PHOTO.text().into(),
        (true, None) => VIDEO.text().into(),
        (true, Some(ms)) => crate::lang::facts([VIDEO.text(), &video_length(ms)]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_and_limits() {
        let w = words();
        assert_eq!(w.styles.iter().map(|s| s.label.as_str()).collect::<Vec<_>>(), ["Regular", "Bold", "Serif", "Script", "Condensed"]);
        assert_eq!((w.colors.len(), w.colors[0], w.colors[1]), (8, 0xFFFF_FFFF, 0xFF00_0000));
        assert_eq!(w.text_bgs.iter().map(|b| b.label.as_str()).collect::<Vec<_>>(), ["None", "Background", "Inverse"]);
        assert_eq!(w.text_bgs[0].mode.next(), w.text_bgs[1].mode, "the button's order");
        assert!(!too_long(30_000) && !too_long(31_000) && too_long(31_001));
        assert_eq!(text_count(600), None);
        assert_eq!(text_count(650).as_deref(), Some("650 / 700"));
        assert_eq!(text_count(720).as_deref(), Some("720 / 700"));
        assert_eq!(video_length(12_400), "0:12");
    }

    #[test]
    fn a_picked_file_goes_by_its_kind_never_its_name() {
        assert_eq!(file_label(true, Some(4_000)), "Video · 0:04");
        assert_eq!(file_label(true, Some(75_400)), "Video · 1:15", "to the nearest second");
        assert_eq!(file_label(true, None), "Video", "its length not read yet");
        assert_eq!(file_label(false, None), "Photo");
        assert_eq!(file_label(false, Some(4_000)), "Photo");
    }
}
