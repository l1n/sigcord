//! Stories, as Signal's apps show, send and keep them (see DESIGN.md,
//! Stories).
//!
//! A story is a photo, a video or a styled text card that its author's
//! friends (Signal's "My Story" and custom lists) or a group's members see
//! for 24 hours. It isn't a message: it has no chat, only its author (and
//! for a group story, its group), and replies to it go to the author's 1:1
//! chat or to the group, naming it by its author and time.
//!
//! The backend fills [`StoryContent`] from Signal's `StoryMessage`; the
//! engine keeps unexpired stories (`engine/stories.rs`) and works out the
//! list and the viewer's lines here ([`StoriesView`]), so the desktop and
//! the phones show the same.

use crate::tr;
use crate::backend::{Attachment, LinkPreview};
use crate::ids::{Aci, GroupId};
use serde::{Deserialize, Serialize};

/// How long a story lasts: Signal's 24 hours, from when it was sent.
pub const LIFESPAN_MS: u64 = 24 * 60 * 60 * 1000;

/// Signal's fixed id for "My Story", the distribution list every account
/// has (its `StoryDistributionListRecord` identifier, all zeros).
pub const MY_STORY: &str = "00000000-0000-0000-0000-000000000000";

/// The text card's font (Signal's `TextAttachment.Style`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextStyle {
    #[default]
    Default,
    Regular,
    Bold,
    Serif,
    Script,
    Condensed,
}

impl TextStyle {
    /// From Signal's enum number (an unknown one is the default).
    pub fn from_wire(n: i32) -> Self {
        match n {
            1 => TextStyle::Regular,
            2 => TextStyle::Bold,
            3 => TextStyle::Serif,
            4 => TextStyle::Script,
            5 => TextStyle::Condensed,
            _ => TextStyle::Default,
        }
    }

    pub fn wire(self) -> i32 {
        self as i32
    }
}

/// A text card's background: one colour, or a gradient (colours ARGB, as
/// Signal sends them).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Background {
    Color { color: u32 },
    /// `angle` in degrees as Signal's proto says: 0 bottom to top, 90 left
    /// to right, 180 top to bottom. `positions` (0 to 1) match `colors`;
    /// empty means evenly spread.
    Gradient {
        colors: Vec<u32>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        positions: Vec<f32>,
        #[serde(default)]
        angle: u32,
    },
}

// Positions are never NaN (they're read as percentages and clamped).
impl Eq for Background {}

impl Default for Background {
    fn default() -> Self {
        Background::Color { color: 0xFF68_88B8 }
    }
}

/// A text story (Signal's `TextAttachment`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextStory {
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub style: TextStyle,
    /// The text's colour (ARGB); none is white.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<u32>,
    /// A highlight behind the text (ARGB), if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_background: Option<u32>,
    #[serde(default)]
    pub background: Background,
    /// A link, shown as a card.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<LinkPreview>,
}

/// What a story shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StoryBody {
    Text(TextStory),
    /// A photo or a video, with its caption (Signal's attachment caption,
    /// styled by the story's body ranges).
    File {
        attachment: Attachment,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        caption: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        ranges: Vec<crate::rich::BodyRange>,
    },
}

/// A story as it travels (Signal's `StoryMessage`, less its group).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoryContent {
    pub body: StoryBody,
    /// Its author lets people reply and react.
    #[serde(default)]
    pub allows_replies: bool,
}

/// Who one of our stories went to, as Signal's sent transcript lists them
/// (`StoryMessageRecipient`): a person, the lists they had it through, and
/// whether they may reply.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoryRecipient {
    pub aci: Aci,
    #[serde(default)]
    pub lists: Vec<String>,
    #[serde(default)]
    pub can_reply: bool,
}

/// Where we post a story.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Audience {
    /// A distribution list (My Story is [`MY_STORY`]) and who's on it now.
    List { id: String, recipients: Vec<Aci> },
    /// A group story: every member of the group.
    Group { group: GroupId },
}

/// A story's whole identity: Signal names one by its author and time.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct StoryRef {
    pub author: Aci,
    pub sent_at: u64,
}

/// The text's colour when the story names none: Signal Desktop's white
/// (`COLOR_WHITE_INT`).
pub const DEFAULT_TEXT_COLOR: u32 = 0xFFFB_FBFB;

/// The text card's backgrounds Signal's composers offer, in their order:
/// five colours, then three gradients drawn top to bottom (Desktop's
/// `TextStoryCreator` and Android's `TextStoryBackgroundColors`).
pub fn backgrounds() -> Vec<Background> {
    let solid = [0xFF68_8BD4, 0xFF86_87C1, 0xFFB4_7F8C, 0xFF89_9188, 0xFF53_9383].map(|color| Background::Color { color });
    let gradients = [
        [0xFF19_A9FA, 0xFF70_97D7, 0xFFD1_998D, 0xFFFF_C369],
        [0xFF44_37D8, 0xFF6B_70DE, 0xFFB7_74E0, 0xFFFF_8E8E],
        [0xFF00_4044, 0xFF2C_5F45, 0xFF64_8E52, 0xFF93_B864],
    ]
    .map(|c| Background::Gradient { colors: c.to_vec(), positions: vec![0., 0.33, 0.66, 1.], angle: 180 });
    solid.into_iter().chain(gradients).collect()
}

/// How a text card is laid out, worked out once for every app. Signal
/// draws it on a 720×1280 card (9:16) scaled to fit; sizes here are in
/// that card's pixels.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextLayout {
    /// 59 for under 50 characters, 42 under 200, else 32 (Desktop's
    /// `TextAttachment`; Android's 34/24/18 dp are the same steps).
    pub font_px: f32,
    /// Long text (200 characters or more) sits on the left; shorter is
    /// centred.
    pub left: bool,
    /// The text's colour (ARGB).
    pub color: u32,
    /// The highlight behind the text, if any (ARGB).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<u32>,
    /// A font for the style the platforms have without shipping Signal's
    /// (Inter, EB Garamond, Parisienne, Barlow Condensed): "sans", "serif",
    /// "script" or "condensed"; and its weight.
    pub family: String,
    pub bold: bool,
}

pub const CARD_W: f32 = 720.;
pub const CARD_H: f32 = 1280.;

/// The composer's text background, as Signal Desktop's: none; a white
/// fill with the text's colour on it (black if the colour is light); or
/// the colour as the fill with white (or on a light colour, black) text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextBg {
    #[default]
    None,
    Background,
    Inverse,
}

impl TextBg {
    /// The one after, as its button steps through them.
    pub fn next(self) -> Self {
        match self {
            TextBg::None => TextBg::Background,
            TextBg::Background => TextBg::Inverse,
            TextBg::Inverse => TextBg::None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            TextBg::None => tr!("None", in "what's behind a text story's words: no highlight"),
            TextBg::Background => tr!("Background", in "what's behind a text story's words: a white box, and the words in their color"),
            TextBg::Inverse => tr!("Inverse", in "what's behind a text story's words: a box in their color, and white words"),
        }
    }
}

/// A text story's text colour and the highlight behind it (ARGB), as its
/// draft takes them (`TextStory::color`, `text_background`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextColors {
    pub text: u32,
    pub fill: Option<u32>,
}

/// The colours for the colour picked and the text background, the same in
/// every app's composer: dark text on a light colour.
pub fn text_colors(mode: TextBg, color: u32) -> TextColors {
    const WHITE: u32 = 0xFFFF_FFFF;
    const BLACK: u32 = 0xFF00_0000;
    // Light enough that dark text reads on it (white, yellows).
    let ch = |s: u32| ((color >> s) & 0xFF) as f32 / 255.;
    let light = 0.299 * ch(16) + 0.587 * ch(8) + 0.114 * ch(0) > 0.75;
    let (text, fill) = match mode {
        TextBg::None => (color, None),
        TextBg::Background => (if light { BLACK } else { color }, Some(WHITE)),
        TextBg::Inverse => (if light { BLACK } else { WHITE }, Some(color)),
    };
    TextColors { text, fill }
}

pub fn text_layout(t: &TextStory) -> TextLayout {
    use unicode_segmentation::UnicodeSegmentation;
    let n = t.text.graphemes(true).count();
    let font_px = if n < 50 {
        59.
    } else if n < 200 {
        42.
    } else {
        32.
    };
    let family = match t.style {
        TextStyle::Serif => "serif",
        TextStyle::Script => "script",
        TextStyle::Condensed => "condensed",
        _ => "sans",
    };
    TextLayout {
        font_px,
        left: n >= 200,
        color: t.color.unwrap_or(DEFAULT_TEXT_COLOR),
        fill: t.text_background,
        family: family.into(),
        bold: t.style == TextStyle::Bold,
    }
}

/// How long a story shows before the next (Signal Desktop's
/// `getStoryDuration`): 5 s; text a second more for each 15 characters
/// past the first 15, and 2 s more with a link; a photo's caption the same.
/// A video plays its own length, at most [`MAX_VIDEO_MS`] (the apps know
/// it once it's open; this is the wait until then); a GIF three times
/// round, 5 to 30 s.
pub fn duration_ms(body: &StoryBody) -> u64 {
    use unicode_segmentation::UnicodeSegmentation;
    let by_text = |s: &str| {
        let n = s.graphemes(true).count() as u64;
        5000 + n.div_ceil(15).saturating_sub(1) * 1000
    };
    match body {
        StoryBody::Text(t) if t.text.is_empty() && t.preview.is_none() => 4000,
        StoryBody::Text(t) => by_text(&t.text) + if t.preview.is_some() { 2000 } else { 0 },
        StoryBody::File { attachment, caption, .. } if !is_video(attachment) && !caption.is_empty() => by_text(caption),
        StoryBody::File { .. } => 5000,
    }
}

/// The longest a video story plays (Desktop and Android stop at 30 s).
pub const MAX_VIDEO_MS: u64 = 30_000;

/// A GIF's or a video's time on screen, once its length is known.
pub fn video_ms(length_ms: u64, gif: bool) -> u64 {
    if gif {
        (length_ms * 3).clamp(5000, MAX_VIDEO_MS)
    } else {
        length_ms.min(MAX_VIDEO_MS)
    }
}

pub fn is_video(a: &Attachment) -> bool {
    a.content_type.starts_with("video/")
}

/// "Now", "5m", "2h": how Signal labels a story's age (`formatTimestamp`).
pub fn age_label(sent_at: u64, now: u64) -> String {
    let mins = now.saturating_sub(sent_at) / 60_000;
    match mins {
        0 => tr!("Now", in "how old a story is: seconds").into(),
        1..=59 => tr!("{n}m", in "minutes, short: 5m", n = mins),
        _ => tr!("{n}h", in "hours, short: 8h", n = mins / 60),
    }
}

/// What a story is in a word, for a reply's quote and notifications:
/// "Photo", "Video", "GIF", or a text story's text.
pub fn what(body: &StoryBody) -> String {
    match body {
        StoryBody::Text(t) if !t.text.trim().is_empty() => t.text.trim().to_string(),
        StoryBody::Text(t) => t.preview.as_ref().map(|p| p.url.clone()).unwrap_or_else(|| tr!("Text", in "what a story is, in a word").into()),
        StoryBody::File { attachment, .. } if attachment.gif => tr!("GIF", in "what a story is, in a word").into(),
        StoryBody::File { attachment, .. } if is_video(attachment) => tr!("Video", in "what a story is, in a word").into(),
        StoryBody::File { attachment, .. } if attachment.content_type.starts_with("image/") => tr!("Photo", in "what a story is, in a word").into(),
        StoryBody::File { .. } => tr!("File", in "what a story is, in a word").into(),
    }
}

/// One story, as the list and the viewer show it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StoryView {
    pub author: Aci,
    pub sent_at: u64,
    pub is_me: bool,
    pub author_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<GroupId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_name: Option<String>,
    /// "Ada", or for a group story "Ada to Family" (Desktop's header).
    pub title: String,
    /// "Now", "5m", "2h".
    pub time: String,
    pub body: StoryBody,
    /// A text story's layout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<TextLayout>,
    /// A photo or video: "Photo", "Video", "GIF"; a text story's text.
    pub what: String,
    pub video: bool,
    pub allows_replies: bool,
    /// Replying and reacting are offered: theirs, its author allows it
    /// (a group's always do), and we're still in the group.
    pub can_reply: bool,
    /// "Reply to Ada" or "Reply to Group", the reply box's hint.
    pub reply_hint: String,
    pub viewed: bool,
    /// How long it shows (see [`duration_ms`]).
    pub duration_ms: u64,
    /// When it goes (24 hours after it was sent).
    pub expires_at: u64,
    /// Ours: who has viewed it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub views: Option<ViewsView>,
    /// Replies and reactions to it that we hold (a group story's, in the
    /// group), and our own to someone's 1:1 story.
    #[serde(default)]
    pub replies: u32,
    /// Its lists, for ours ("My Story"), and how many it went to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audience: Option<String>,
}

/// Views of one of ours, from viewed receipts.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewsView {
    pub count: u32,
    /// "3 views", "1 view", "No views yet", or with our story view
    /// receipts off "Views off" (Signal shows none then).
    pub label: String,
    /// Newest first.
    pub by: Vec<Viewer>,
    pub receipts_on: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Viewer {
    pub aci: Aci,
    pub name: String,
    pub time: String,
}

/// A person's or a group's stories: one row of the list.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StoryRow {
    /// What hiding takes: the person's 1:1 chat, or the group.
    pub chat: GroupId,
    pub name: String,
    /// The person, for their photo; none for a group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aci: Option<Aci>,
    pub is_group: bool,
    /// The ring: a story here not yet viewed.
    pub unviewed: bool,
    pub newest_at: u64,
    pub time: String,
    /// Oldest first, as the viewer plays them.
    pub stories: Vec<StoryView>,
    /// Where the viewer starts: the oldest not yet viewed, else the first.
    pub start: usize,
    pub hidden: bool,
}

/// The Stories tab.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StoriesView {
    /// Stories on (Signal's "Turn off stories" hides the tab).
    pub on: bool,
    /// Ours, oldest first.
    pub mine: Vec<StoryView>,
    /// Everyone else's: unviewed first, then newest first (Signal's order).
    pub rows: Vec<StoryRow>,
    /// Hidden people and groups, in the same order, under "Hidden stories".
    pub hidden: Vec<StoryRow>,
    /// Rows (not hidden) with a story not yet viewed: the tab's badge.
    pub unviewed: u32,
    /// Our story view receipts (Signal's setting): without them, ours say
    /// "Views off".
    pub view_receipts: bool,
}

/// Where a story can be posted: My Story, or a group we're in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Destination {
    /// [`MY_STORY`] (or a custom list's id), or a group (base64).
    pub id: String,
    pub name: String,
    /// "All Signal connections", "Group story · 4 members".
    pub detail: String,
    pub is_group: bool,
}

/// A story to post, as the composer builds it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)] // one at a time, briefly
pub enum Draft {
    Text(TextStory),
    /// A photo or a video file, and its caption (a video gets none, as in
    /// Signal Desktop).
    File {
        path: String,
        #[serde(default)]
        caption: String,
    },
}

/// What [`crate::backend::Backend::send_story`] sends: the story, under
/// its time, to one audience.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutgoingStory {
    pub sent_at: u64,
    pub audience: Audience,
    pub allows_replies: bool,
    pub body: OutgoingBody,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OutgoingBody {
    Text(TextStory),
    /// A local file, uploaded by the backend.
    File { path: String, caption: String, content_type: String },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_colors_put_dark_text_on_light_colours() {
        const WHITE: u32 = 0xFFFF_FFFF;
        const BLACK: u32 = 0xFF00_0000;
        let red = 0xFFE5_3935;
        let c = |mode, color| {
            let t = text_colors(mode, color);
            (t.text, t.fill)
        };
        assert_eq!(c(TextBg::None, red), (red, None));
        assert_eq!(c(TextBg::Background, red), (red, Some(WHITE)));
        assert_eq!(c(TextBg::Background, WHITE), (BLACK, Some(WHITE)));
        assert_eq!(c(TextBg::Inverse, red), (WHITE, Some(red)));
        assert_eq!(c(TextBg::Inverse, WHITE), (BLACK, Some(WHITE)));
        assert_eq!(c(TextBg::Inverse, 0xFFFF_EB3B), (BLACK, Some(0xFFFF_EB3B)), "a yellow is light");
        assert_eq!(TextBg::Inverse.next(), TextBg::None);
        assert_eq!(serde_json::to_value(TextBg::Background).unwrap(), "background");
    }
}
