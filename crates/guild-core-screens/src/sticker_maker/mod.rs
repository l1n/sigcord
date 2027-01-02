//! Making a Signal sticker pack (see DESIGN.md, Making sticker packs): a
//! draft kept on this device (title, author, stickers in order, each with
//! its emoji and how its picture is cut out, framed and outlined, and the
//! cover), checked against Signal's rules, then rendered and uploaded as
//! an ordinary Signal pack. Both apps draw what [`DraftView`] says and send
//! back [`Change`]s; the pixels are made here ([`art`]), so both make the
//! same bytes, and Remove background is one model run here on every app
//! (`cutout`, behind the feature of that name). Only picking files and where
//! the model's file lives are the apps' own.
//!
//! Signal's rules, from its own sticker creator (Signal Desktop's): 1 to
//! 200 stickers, each with an emoji; a still is drawn into 512 × 512 and
//! must come out at most 300 KiB; an animated sticker is an APNG, square,
//! 10 to 512 px, at most 300 KiB, looping forever; a title and an author
//! are required (Signal sets no length: [`TITLE_MAX`] and [`AUTHOR_MAX`]
//! are ours). The cover is any sticker, the first unless chosen.

pub mod art;
#[cfg(feature = "cutout")]
pub mod cutout;
mod drafts;

pub use art::{Mask, Source};

/// Remove background's model, as each app ships it (DESIGN.md, Making
/// sticker packs, The model): U²-Net, 8-bit, in the Mac app's resources
/// and the phones' assets under `cutout/`.
pub const MODEL_FILE: &str = "silueta.onnx";
pub use drafts::Drafts;

const NEEDS_EMOJI: Word = word!("Needs an emoji", in "a sticker in a pack that's being made: nobody has picked its emoji");
/// Remove background doesn't take an animation.
const STILLS_ONLY: Word = word!("Background removal works on still pictures.");

use crate::ids::PackRef;
use crate::my_profile::{ProfileError, SquareCrop};
use crate::lang::Word;
use crate::{lang, tr, tr_n, word};
use serde::{Deserialize, Serialize};
use unicode_segmentation::UnicodeSegmentation;

// Signal's limits for stickers, kept here once: the maker, emoji uploads
// (`Client::upload_emoji`), the bridge's stickers (`bridge_emoji`) and
// guild-presage's uploads and downloads all use these.

pub use crate::backend::{STICKER_FILE_MAX as MAX_BYTES, STICKER_SIDE as SIZE, STICKERS_IN_PACK as MAX_STICKERS};
/// An animated sticker's smallest side.
pub const MIN_SIDE: u32 = 10;
/// A title's and an author's length, in characters as people see them.
/// Signal's creator sets none; this is ours (Telegram's title limit), so
/// it fits where Signal shows it.
pub const TITLE_MAX: usize = 64;
pub const AUTHOR_MAX: usize = 64;
/// Emoji per sticker: Signal's manifest has one text for them, which
/// official apps search and show; a few read better than many.
pub const EMOJI_MAX: usize = 3;
/// What's kept of a title or author as typed, before it's checked.
const TYPED_MAX: usize = 256;

/// How a sticker's picture fills its square.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Frame {
    /// All of it, fitted inside (Signal's sticker creator does this).
    #[default]
    Whole,
    /// The cut-out subject, fitted: the background's empty space trimmed.
    Subject,
    /// A square of it ([`SquareCrop`], as the profile photo's); none: the
    /// largest, centred.
    Square {
        #[serde(default)]
        crop: Option<SquareCrop>,
    },
}

/// What was chosen for one sticker's picture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StickerEdit {
    #[serde(default)]
    pub frame: Frame,
    /// Space around the picture, as a share of the side (0 to 0.3).
    #[serde(default)]
    pub padding: f32,
    /// A white outline around the subject.
    #[serde(default)]
    pub outline: bool,
    /// The background removed (with the cut-out's mask).
    #[serde(default)]
    pub cutout: bool,
}

/// One sticker of a draft.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DraftSticker {
    /// Names its files in the draft's folder.
    pub id: String,
    #[serde(default)]
    pub emoji: Vec<String>,
    #[serde(default)]
    pub edit: StickerEdit,
    /// The working copy's size (the picture the right way up).
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub animated: bool,
    /// A cut-out mask is kept for it.
    #[serde(default)]
    pub has_mask: bool,
}

/// A pack once uploaded.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Published {
    pub pack: PackRef,
    pub title: String,
    #[serde(default)]
    pub at_ms: u64,
}

/// A pack being made, as kept on disk.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Draft {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub author: String,
    /// In the pack's order.
    #[serde(default)]
    pub stickers: Vec<DraftSticker>,
    /// The cover's sticker id; none: the first.
    #[serde(default)]
    pub cover: Option<String>,
    #[serde(default)]
    pub created_ms: u64,
    #[serde(default)]
    pub updated_ms: u64,
    /// Uploaded: Signal's packs never change, so neither does this draft.
    #[serde(default)]
    pub published: Option<Published>,
}

/// One change to a draft, as the apps send it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "snake_case")]
pub enum Change {
    Title { title: String },
    Author { author: String },
    /// A sticker's emoji, all of them.
    Emoji { sticker: String, emoji: Vec<String> },
    /// The emoji picker's tap: added, or taken off if it was there.
    ToggleEmoji { sticker: String, emoji: String },
    Frame { sticker: String, frame: Frame },
    Padding { sticker: String, padding: f32 },
    Outline { sticker: String, on: bool },
    /// The background removed (it needs a mask) or put back: Undo.
    Cutout { sticker: String, on: bool },
    /// To place `to` (from 0).
    Move { sticker: String, to: usize },
    Cover { sticker: String },
    Remove { sticker: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MakerError {
    NotPicture,
    TooBigToRead,
    Unreadable(String),
    TooManyFrames,
    BadMask,
    Animated,
    NoMask,
    TooBig,
    AnimationTooBig,
    AnimatedWebp,
    NotStickerFormat,
    NotSquare,
    WrongSize,
    MustLoop,
    NotEmoji(String),
    TooManyEmoji,
    Full,
    NoDraft,
    NoSticker,
    Locked,
    NotPublished,
    /// What stops publishing, the first of [`Draft::problems`].
    NotReady(String),
    Io(String),
    /// The background remover's trouble, in words.
    Cutout(String),
}

/// For the person making the pack, in their language.
impl std::fmt::Display for MakerError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(match self {
            MakerError::NotPicture => tr!("That picture isn't a JPEG, PNG, WebP or GIF."),
            MakerError::TooBigToRead => tr!("That picture is too big: pick one under 40 MB."),
            MakerError::Unreadable(why) => return f.write_str(&lang::because(tr!("Couldn't read that picture"), why)),
            MakerError::TooManyFrames => tr!("That animation has too many frames to read."),
            MakerError::BadMask => tr!("The cut-out didn't fit the picture. Try again.", in "a sticker's picture, with its background removed"),
            MakerError::Animated => STILLS_ONLY.text(),
            MakerError::NoMask => tr!("Remove the background first."),
            MakerError::TooBig => tr!("That sticker is over Signal's 300 KB."),
            MakerError::AnimationTooBig => tr!("That animation won't fit in Signal's 300 KB, even made small. Try a shorter one."),
            MakerError::AnimatedWebp => tr!("Signal's animated stickers are APNG, not animated WebP."),
            MakerError::NotStickerFormat => tr!("A sticker must be a PNG, APNG or WebP."),
            MakerError::NotSquare => tr!("A sticker must be square."),
            MakerError::WrongSize => tr!("A sticker must be 10 to 512 pixels wide."),
            MakerError::MustLoop => tr!("An animated sticker must loop forever."),
            MakerError::NotEmoji(typed) => return f.write_str(&tr!("“{typed}” isn't an emoji.")),
            MakerError::TooManyEmoji => return f.write_str(&tr_n!(most = EMOJI_MAX, "A sticker can have at most {most} emoji.")),
            MakerError::Full => return f.write_str(&too_many()),
            MakerError::NoDraft => tr!("That pack draft is gone.", in "a sticker pack that was being made"),
            MakerError::NoSticker => tr!("That sticker is gone from the draft.", in "a sticker pack that's being made"),
            MakerError::Locked => tr!("This pack is published: Signal's packs can't change.", in "a sticker pack"),
            MakerError::NotPublished => tr!("Publish the pack first.", in "a sticker pack"),
            MakerError::Io(why) => return f.write_str(&lang::because(tr!("Couldn't keep the draft", in "a sticker pack that's being made"), why)),
            MakerError::NotReady(words) | MakerError::Cutout(words) => words,
        })
    }
}

impl std::error::Error for MakerError {}

fn too_many() -> String {
    tr_n!(most = MAX_STICKERS, "Signal allows at most {most} stickers in a pack.")
}

impl From<ProfileError> for MakerError {
    fn from(e: ProfileError) -> MakerError {
        match e {
            ProfileError::PhotoFormat => MakerError::NotPicture,
            ProfileError::PhotoTooBig => MakerError::TooBigToRead,
            ProfileError::PhotoUnreadable(s) => MakerError::Unreadable(s),
            e => MakerError::Unreadable(e.to_string()),
        }
    }
}

impl From<MakerError> for crate::client_error::ClientError {
    fn from(e: MakerError) -> crate::client_error::ClientError {
        crate::client_error::ClientError::said(|| e.to_string())
    }
}

/// What stops a draft being published.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    NoTitle,
    TitleTooLong,
    NoAuthor,
    AuthorTooLong,
    NoStickers,
    TooMany,
    /// Sticker `n` (from 1) has no emoji.
    NeedsEmoji(usize),
}

impl Problem {
    pub fn text(&self) -> String {
        match self {
            Problem::NoTitle => tr!("Give the pack a title.", in "a sticker pack").into(),
            Problem::TitleTooLong => tr_n!(most = TITLE_MAX, "The title is too long: at most {most} characters.", in "a sticker pack's"),
            Problem::NoAuthor => tr!("Add an author: Signal shows it under the title.", in "to a sticker pack").into(),
            Problem::AuthorTooLong => tr_n!(most = AUTHOR_MAX, "The author is too long: at most {most} characters.", in "the name of who made a sticker pack"),
            Problem::NoStickers => tr!("Add at least one sticker.").into(),
            Problem::TooMany => too_many(),
            // For translators: {number} is its place in the pack: the 3rd is "Sticker 3".
            Problem::NeedsEmoji(n) => tr!("Sticker {number} needs an emoji.", number = n),
        }
    }
}

/// Characters as people see them, after trimming.
pub fn length(s: &str) -> usize {
    s.trim().graphemes(true).count()
}

fn typed(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(TYPED_MAX).collect()
}

/// One emoji, as Signal takes a reaction's.
fn check_emoji(e: &str) -> Result<String, MakerError> {
    let e = e.trim();
    if e.graphemes(true).count() != 1 || !crate::emoji::is_signal_reaction_emoji(e) {
        return Err(MakerError::NotEmoji(e.to_string()));
    }
    Ok(e.to_string())
}

impl Draft {
    pub fn new(id: String, author: &str, now_ms: u64) -> Draft {
        Draft { id, title: String::new(), author: typed(author), stickers: vec![], cover: None, created_ms: now_ms, updated_ms: now_ms, published: None }
    }

    fn at(&self, sticker: &str) -> Result<usize, MakerError> {
        self.stickers.iter().position(|s| s.id == sticker).ok_or(MakerError::NoSticker)
    }

    fn sticker_mut(&mut self, sticker: &str) -> Result<&mut DraftSticker, MakerError> {
        let i = self.at(sticker)?;
        Ok(&mut self.stickers[i])
    }

    /// The cover's sticker: the one chosen, else the first.
    pub fn cover_id(&self) -> Option<&str> {
        self.cover.as_deref().filter(|c| self.stickers.iter().any(|s| s.id == *c)).or(self.stickers.first().map(|s| s.id.as_str()))
    }

    /// A new picture's sticker, last.
    pub fn push(&mut self, s: DraftSticker) -> Result<(), MakerError> {
        if self.published.is_some() {
            return Err(MakerError::Locked);
        }
        if self.stickers.len() >= MAX_STICKERS {
            return Err(MakerError::Full);
        }
        self.stickers.push(s);
        Ok(())
    }

    pub fn apply(&mut self, change: Change) -> Result<(), MakerError> {
        if self.published.is_some() {
            return Err(MakerError::Locked);
        }
        match change {
            Change::Title { title } => self.title = typed(&title),
            Change::Author { author } => self.author = typed(&author),
            Change::Emoji { sticker, emoji } => {
                let mut list: Vec<String> = vec![];
                for e in &emoji {
                    let e = check_emoji(e)?;
                    if !list.contains(&e) {
                        list.push(e);
                    }
                }
                if list.len() > EMOJI_MAX {
                    return Err(MakerError::TooManyEmoji);
                }
                self.sticker_mut(&sticker)?.emoji = list;
            }
            Change::ToggleEmoji { sticker, emoji } => {
                let e = check_emoji(&emoji)?;
                let s = self.sticker_mut(&sticker)?;
                if let Some(i) = s.emoji.iter().position(|x| *x == e) {
                    s.emoji.remove(i);
                } else if s.emoji.len() >= EMOJI_MAX {
                    return Err(MakerError::TooManyEmoji);
                } else {
                    s.emoji.push(e);
                }
            }
            Change::Frame { sticker, frame } => {
                let s = self.sticker_mut(&sticker)?;
                // The subject is the cut-out's: without one it's the whole.
                s.edit.frame = if frame == Frame::Subject && !s.edit.cutout { Frame::Whole } else { frame };
            }
            Change::Padding { sticker, padding } => {
                let p = if padding.is_finite() { padding.clamp(0.0, art::PADDING_MAX) } else { 0.0 };
                // Kept to a hundredth, so both apps' sliders land alike.
                self.sticker_mut(&sticker)?.edit.padding = (p * 100.0).round() / 100.0;
            }
            Change::Outline { sticker, on } => self.sticker_mut(&sticker)?.edit.outline = on,
            Change::Cutout { sticker, on } => {
                let s = self.sticker_mut(&sticker)?;
                if on && s.animated {
                    return Err(MakerError::Animated);
                }
                if on && !s.has_mask {
                    return Err(MakerError::NoMask);
                }
                cut(s, on);
            }
            Change::Move { sticker, to } => {
                let from = self.at(&sticker)?;
                let s = self.stickers.remove(from);
                let to = to.min(self.stickers.len());
                self.stickers.insert(to, s);
            }
            Change::Cover { sticker } => {
                self.at(&sticker)?;
                self.cover = Some(sticker);
            }
            Change::Remove { sticker } => {
                let i = self.at(&sticker)?;
                self.stickers.remove(i);
                if self.cover.as_deref() == Some(sticker.as_str()) {
                    self.cover = None;
                }
            }
        }
        Ok(())
    }

    /// What stops publishing, in order.
    pub fn problems(&self) -> Vec<Problem> {
        let mut out = vec![];
        match length(&self.title) {
            0 => out.push(Problem::NoTitle),
            n if n > TITLE_MAX => out.push(Problem::TitleTooLong),
            _ => {}
        }
        match length(&self.author) {
            0 => out.push(Problem::NoAuthor),
            n if n > AUTHOR_MAX => out.push(Problem::AuthorTooLong),
            _ => {}
        }
        if self.stickers.is_empty() {
            out.push(Problem::NoStickers);
        }
        if self.stickers.len() > MAX_STICKERS {
            out.push(Problem::TooMany);
        }
        for (i, s) in self.stickers.iter().enumerate() {
            if s.emoji.is_empty() {
                out.push(Problem::NeedsEmoji(i + 1));
            }
        }
        out
    }

    /// The draft as the maker shows it.
    pub fn view(&self) -> DraftView {
        let problems: Vec<String> = self.problems().iter().map(Problem::text).collect();
        let cover = self.cover_id().map(str::to_string);
        let n = self.stickers.len();
        let locked = self.published.is_some();
        DraftView {
            id: self.id.clone(),
            title: self.title.clone(),
            author: self.author.clone(),
            heading: heading(&self.title),
            stickers: self.stickers.iter().enumerate().map(|(i, s)| sticker_view(s, i, n, cover.as_deref() == Some(s.id.as_str()), locked)).collect(),
            count: count_line(n),
            can_add: !locked && n < MAX_STICKERS,
            can_publish: !locked && problems.is_empty(),
            problems: if locked { vec![] } else { problems },
            publish_label: tr!("Publish to Signal", in "a button: uploads the sticker pack").into(),
            published: self.published.as_ref().map(|p| PublishedView {
                link: p.pack.signal_art_url(),
                pack: p.pack.clone(),
                title: p.title.clone(),
                note: tr!("Published and added to your stickers. Anyone with this link can add the pack to their Signal.").into(),
            }),
            locked,
            rules: tr_n!(
                most = MAX_STICKERS,
                "Signal's rules: up to {most} stickers, each with an emoji. Pictures are made {side} × {side} and kept under 300 KB; a published pack can't change.",
                side = SIZE
            ),
            title_max: TITLE_MAX,
            author_max: AUTHOR_MAX,
            emoji_max: EMOJI_MAX,
            labels: Labels::new(),
        }
    }

    /// A line in the list of drafts.
    pub fn summary(&self) -> DraftSummary {
        let state = if self.published.is_some() { tr!("published", in "a sticker pack of yours, after how many stickers it has") } else { tr!("draft", in "a sticker pack of yours that isn't published, after how many stickers it has") };
        DraftSummary {
            id: self.id.clone(),
            heading: heading(&self.title),
            line: lang::facts([tr_n!(n = self.stickers.len(), "1 sticker", "{n} stickers"), state.into()]),
            cover: self.cover_id().map(str::to_string),
            published: self.published.is_some(),
            updated_ms: self.updated_ms,
            delete: self.delete_confirm(),
        }
    }

    /// Delete's question: the draft goes from this device; a published
    /// pack stays on Signal for anyone with its link.
    fn delete_confirm(&self) -> crate::confirm::Confirm {
        let sure = tr!("Are you sure you want to delete {pack}? Its pictures and choices are deleted from this device.", pack = heading(&self.title));
        let stays = if self.published.is_some() { tr!("The pack stays on Signal: people with its link can still add it.") } else { "" };
        let body = lang::sentences([sure.as_str(), stays]);
        crate::confirm::Confirm { title: tr!("Delete Sticker Pack", in "the heading of a question").into(), body, action: crate::asks::DELETE.text().into(), danger: true, reason: None }
    }
}

/// Turn the cut-out on or off, the frame following: the whole picture
/// becomes the subject (the cut-out's empty space trimmed), and back.
fn cut(s: &mut DraftSticker, on: bool) {
    s.edit.cutout = on;
    s.edit.frame = match (on, s.edit.frame) {
        (true, Frame::Whole) => Frame::Subject,
        (false, Frame::Subject) => Frame::Whole,
        (_, f) => f,
    };
}

fn heading(title: &str) -> String {
    match title.trim() {
        "" => tr!("Untitled pack", in "a sticker pack that's being made, and has no title yet").into(),
        t => t.into(),
    }
}

fn count_line(n: usize) -> String {
    tr_n!(most = MAX_STICKERS, "{n} of {most} stickers", in "how many a sticker pack has, and how many it may have")
}

fn sticker_view(s: &DraftSticker, i: usize, n: usize, cover: bool, locked: bool) -> StickerView {
    let can_cut = !s.animated && !locked;
    let frame_kind = |f: &Frame| match f {
        Frame::Whole => "whole",
        Frame::Subject => "subject",
        Frame::Square { .. } => "square",
    };
    let choice = |kind: &str, label: &str, enabled: bool| FrameChoice { kind: kind.into(), label: label.into(), selected: frame_kind(&s.edit.frame) == kind, enabled: enabled && !locked };
    StickerView {
        id: s.id.clone(),
        number: i + 1,
        emoji: s.emoji.clone(),
        cover,
        animated: s.animated,
        width: s.width,
        height: s.height,
        edit: s.edit,
        cutout: CutoutView {
            can: can_cut,
            on: s.edit.cutout,
            kept: s.has_mask,
            label: if s.edit.cutout { tr!("Undo remove background", in "a button: a sticker's picture has its background again") } else { tr!("Remove background", in "a button: cuts out what a sticker's picture is of") }.into(),
            note: s.animated.then(|| STILLS_ONLY.text().into()),
        },
        frames: vec![
            choice("whole", tr!("Whole picture", in "how a picture fills its sticker"), true),
            choice("square", tr!("Crop square", in "how a picture fills its sticker: a square of it"), true),
            choice("subject", tr!("Fit the cut-out", in "how a picture fills its sticker: what's left once the background is removed, as large as it goes"), s.edit.cutout),
        ],
        padding_label: tr!("Space around: {percent}%", in "round a sticker's picture", percent = (s.edit.padding * 100.0).round() as u32),
        outline_label: tr!("White outline", in "a switch: a white line round what a sticker shows").into(),
        spoken: lang::said([
            tr!("Sticker {number}", in "one of a pack that's being made", number = i + 1),
            s.emoji.join(" "),
            if cover { tr!("cover", in "what a screen reader says of a sticker: it stands for its pack").into() } else { String::new() },
            if s.emoji.is_empty() { NEEDS_EMOJI.to_string() } else { String::new() },
        ]),
        problem: s.emoji.is_empty().then(|| NEEDS_EMOJI.to_string()),
        can_move_up: !locked && i > 0,
        can_move_down: !locked && i + 1 < n,
    }
}

/// The maker's draft, as both apps draw it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DraftView {
    pub id: String,
    /// As typed.
    pub title: String,
    pub author: String,
    /// The title, or "Untitled pack".
    pub heading: String,
    pub stickers: Vec<StickerView>,
    /// "3 of 200 stickers".
    pub count: String,
    pub can_add: bool,
    /// What stops publishing, in words.
    pub problems: Vec<String>,
    pub can_publish: bool,
    pub publish_label: String,
    pub published: Option<PublishedView>,
    /// Published: nothing changes any more.
    pub locked: bool,
    /// Signal's rules, in a line.
    pub rules: String,
    pub title_max: usize,
    pub author_max: usize,
    pub emoji_max: usize,
    pub labels: Labels,
}

/// The editor's words, the same on every app.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Labels {
    pub title: String,
    pub title_hint: String,
    pub author: String,
    pub add: String,
    pub empty: String,
    pub pick_one: String,
    pub emoji: String,
    pub add_emoji: String,
    pub frame: String,
    pub zoom: String,
    pub across: String,
    pub down: String,
    pub cover: String,
    pub set_cover: String,
    pub earlier: String,
    pub later: String,
    pub remove: String,
    pub light: String,
    pub dark: String,
    pub publishing: String,
    pub copy_link: String,
    pub copied: String,
    /// Opens the published pack in the pack view (it opens there once
    /// published, too).
    pub view_pack: String,
    pub servers: String,
    pub delete: String,
    /// While pictures are being added.
    pub adding: String,
    /// While Remove background's model loads (the first time).
    pub cutout_loading: String,
    /// While it runs.
    pub cutout_working: String,
    /// The app has no model to run.
    pub cutout_missing: String,
}

impl Labels {
    fn new() -> Self {
        let s = |t: &str| t.to_string();
        Labels {
            title: s(tr!("Title", in "over the box for a sticker pack's name")),
            title_hint: s(tr!("Name your pack", in "in the empty box for a sticker pack's name")),
            author: s(tr!("Author", in "over the box for who made a sticker pack")),
            add: s(tr!("Add pictures", in "a button: each becomes a sticker")),
            empty: s(tr!("Add pictures to make stickers: photos, drawings, GIFs or animated PNGs.")),
            pick_one: s(tr!("Choose a sticker to edit it.")),
            emoji: s(tr!("Emoji", in "over the emoji a sticker stands for")),
            add_emoji: s(tr!("Add emoji", in "a button: another that a sticker stands for")),
            frame: s(tr!("Frame", in "over the choices of how a picture fills its sticker")),
            zoom: s(tr!("Zoom", in "a slider: how large the picture is in its sticker")),
            across: s(tr!("Left ↔ right", in "a slider: where in the picture a sticker's square is")),
            down: s(tr!("Up ↕ down", in "a slider: where in the picture a sticker's square is")),
            cover: s(tr!("Cover", in "on a sticker: it stands for its pack")),
            set_cover: s(tr!("Make it the cover", in "a button: this sticker stands for its pack")),
            earlier: s(tr!("Move earlier", in "a button: a sticker, one place towards the first of its pack")),
            later: s(tr!("Move later", in "a button: a sticker, one place towards the last of its pack")),
            remove: s(tr!("Remove sticker", in "a button: takes it out of the pack that's being made")),
            light: s(tr!("On light", in "under a sticker as it looks on a light background")),
            dark: s(tr!("On dark", in "under a sticker as it looks on a dark background")),
            publishing: s(tr!("Publishing…", in "a sticker pack is being uploaded")),
            copy_link: s(tr!("Copy link", in "a button: a sticker pack's link")),
            copied: s(tr!("Link copied.")),
            view_pack: s(tr!("View pack", in "a button: shows the sticker pack that was published")),
            servers: s(tr!("Add it to a server's stickers", in "a heading over servers: where to add the sticker pack")),
            delete: crate::asks::DELETE.to_string(),
            adding: s(tr!("Adding pictures…")),
            // A picture takes 1-2 s on a Mac and 2-6 s on a phone: long
            // enough that it has to say it's still working.
            cutout_loading: s(tr!("Getting the background remover ready: the first time takes a few seconds…")),
            cutout_working: s(tr!("Removing the background: this takes a few seconds…")),
            cutout_missing: s(tr!("The background remover is missing from this copy of the app.")),
        }
    }
}

/// The list of packs being made and made.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DraftList {
    pub heading: String,
    pub note: String,
    pub new_label: String,
    pub empty: String,
    pub drafts: Vec<DraftSummary>,
    /// [`MODEL_FILE`], for the phones to find in their assets.
    pub model_file: String,
}

impl DraftList {
    pub fn new(drafts: Vec<DraftSummary>) -> Self {
        DraftList {
            heading: tr!("Create sticker pack", in "a heading").into(),
            note: tr!("Packs you make here are published to Signal: anyone with the link can add them, in Signal or here.").into(),
            new_label: tr!("New pack", in "a button: begins a sticker pack").into(),
            empty: tr!("No packs yet.", in "a list of the sticker packs you've made").into(),
            drafts,
            model_file: MODEL_FILE.into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StickerView {
    pub id: String,
    /// Its place, from 1.
    pub number: usize,
    pub emoji: Vec<String>,
    pub cover: bool,
    pub animated: bool,
    /// The picture's size, for choosing a square of it.
    pub width: u32,
    pub height: u32,
    pub edit: StickerEdit,
    pub cutout: CutoutView,
    pub frames: Vec<FrameChoice>,
    pub padding_label: String,
    pub outline_label: String,
    /// How a screen reader says it: "Sticker 3, 🎉, cover".
    #[serde(default)]
    pub spoken: String,
    /// What it still needs ("Needs an emoji").
    pub problem: Option<String>,
    pub can_move_up: bool,
    pub can_move_down: bool,
}

/// Remove background, as the sticker allows it (the same model on every
/// app: `cutout`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CutoutView {
    /// A still picture, not published: the cut-out can work on it.
    pub can: bool,
    pub on: bool,
    /// The mask is kept: turning it back on needs no new one (a `Cutout`
    /// change, not the model again).
    pub kept: bool,
    /// "Remove background", or "Undo remove background".
    pub label: String,
    pub note: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FrameChoice {
    /// "whole", "square" or "subject", as [`Frame`]'s `kind`.
    pub kind: String,
    pub label: String,
    pub selected: bool,
    pub enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PublishedView {
    pub pack: PackRef,
    /// signal.art's link, to copy or share.
    pub link: String,
    pub title: String,
    pub note: String,
}

/// A draft in the maker's list.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DraftSummary {
    pub id: String,
    pub heading: String,
    /// "3 stickers · draft".
    pub line: String,
    /// The sticker to show for it.
    pub cover: Option<String>,
    pub published: bool,
    pub updated_ms: u64,
    /// The question before Delete.
    pub delete: crate::confirm::Confirm,
}

/// A server we could add a published pack to (we manage its emoji).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackServer {
    pub id: String,
    pub name: String,
    /// It already has the pack.
    pub has_it: bool,
    /// "Add to Night Owls", or "In Night Owls".
    pub label: String,
}

impl PackServer {
    pub fn new(id: String, name: String, has_it: bool) -> Self {
        let label = if has_it { tr!("In {server}", in "a server whose stickers have this pack already", server = name) } else { crate::views::sticker_pack::add_to(&name) };
        PackServer { id, name, has_it, label }
    }
}

#[cfg(test)]
mod tests;
