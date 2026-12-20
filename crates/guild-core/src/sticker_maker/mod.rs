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

use crate::ids::PackRef;
use crate::my_profile::{ProfileError, SquareCrop};
use serde::{Deserialize, Serialize};
use unicode_segmentation::UnicodeSegmentation;

// Signal's limits for stickers, kept here once: the maker, emoji uploads
// (`Client::upload_emoji`), the bridge's stickers (`bridge_emoji`) and
// guild-presage's uploads and downloads all use these.

/// Stickers in a pack, at most (Signal's sticker creator; presage's too).
pub const MAX_STICKERS: usize = 200;
/// A sticker's side, at most: a still is drawn into 512 × 512.
pub const SIZE: u32 = 512;
/// An animated sticker's smallest side.
pub const MIN_SIDE: u32 = 10;
/// A sticker's file, at most: 300 KiB.
pub const MAX_BYTES: usize = 300 * 1024;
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

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MakerError {
    #[error("That picture isn't a JPEG, PNG, WebP or GIF.")]
    NotPicture,
    #[error("That picture is too big: pick one under 40 MB.")]
    TooBigToRead,
    #[error("Couldn't read that picture: {0}")]
    Unreadable(String),
    #[error("That animation has too many frames to read.")]
    TooManyFrames,
    #[error("The cut-out didn't fit the picture. Try again.")]
    BadMask,
    #[error("Background removal works on still pictures.")]
    Animated,
    #[error("Remove the background first.")]
    NoMask,
    #[error("That sticker is over Signal's 300 KB.")]
    TooBig,
    #[error("That animation won't fit in Signal's 300 KB, even made small. Try a shorter one.")]
    AnimationTooBig,
    #[error("Signal's animated stickers are APNG, not animated WebP.")]
    AnimatedWebp,
    #[error("A sticker must be a PNG, APNG or WebP.")]
    NotStickerFormat,
    #[error("A sticker must be square.")]
    NotSquare,
    #[error("A sticker must be 10 to 512 pixels wide.")]
    WrongSize,
    #[error("An animated sticker must loop forever.")]
    MustLoop,
    #[error("“{0}” isn't an emoji.")]
    NotEmoji(String),
    #[error("A sticker can have at most {EMOJI_MAX} emoji.")]
    TooManyEmoji,
    #[error("Signal allows at most {MAX_STICKERS} stickers in a pack.")]
    Full,
    #[error("That pack draft is gone.")]
    NoDraft,
    #[error("That sticker is gone from the draft.")]
    NoSticker,
    #[error("This pack is published: Signal's packs can't change.")]
    Locked,
    #[error("Publish the pack first.")]
    NotPublished,
    /// What stops publishing, the first of [`Draft::problems`].
    #[error("{0}")]
    NotReady(String),
    #[error("Couldn't keep the draft: {0}")]
    Io(String),
    /// The background remover's trouble, in words.
    #[error("{0}")]
    Cutout(String),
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

impl From<MakerError> for crate::ClientError {
    fn from(e: MakerError) -> crate::ClientError {
        crate::ClientError::Invalid(e.to_string())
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
            Problem::NoTitle => "Give the pack a title.".into(),
            Problem::TitleTooLong => format!("The title is too long: at most {TITLE_MAX} characters."),
            Problem::NoAuthor => "Add an author: Signal shows it under the title.".into(),
            Problem::AuthorTooLong => format!("The author is too long: at most {AUTHOR_MAX} characters."),
            Problem::NoStickers => "Add at least one sticker.".into(),
            Problem::TooMany => format!("Signal allows at most {MAX_STICKERS} stickers in a pack."),
            Problem::NeedsEmoji(n) => format!("Sticker {n} needs an emoji."),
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
    pub(crate) fn push(&mut self, s: DraftSticker) -> Result<(), MakerError> {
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
            publish_label: "Publish to Signal".into(),
            published: self.published.as_ref().map(|p| PublishedView {
                link: p.pack.signal_art_url(),
                pack: p.pack.clone(),
                title: p.title.clone(),
                note: "Published and added to your stickers. Anyone with this link can add the pack to their Signal.".into(),
            }),
            locked,
            rules: format!(
                "Signal's rules: up to {MAX_STICKERS} stickers, each with an emoji. Pictures are made {SIZE} × {SIZE} and kept under 300 KB; a published pack can't change."
            ),
            title_max: TITLE_MAX,
            author_max: AUTHOR_MAX,
            emoji_max: EMOJI_MAX,
            labels: Labels::new(),
        }
    }

    /// A line in the list of drafts.
    pub fn summary(&self) -> DraftSummary {
        let n = self.stickers.len();
        let count = if n == 1 { "1 sticker".to_string() } else { format!("{n} stickers") };
        DraftSummary {
            id: self.id.clone(),
            heading: heading(&self.title),
            line: if self.published.is_some() { format!("{count} · published") } else { format!("{count} · draft") },
            cover: self.cover_id().map(str::to_string),
            published: self.published.is_some(),
            updated_ms: self.updated_ms,
            delete: self.delete_confirm(),
        }
    }

    /// Delete's question: the draft goes from this device; a published
    /// pack stays on Signal for anyone with its link.
    fn delete_confirm(&self) -> crate::admin_view::Confirm {
        let mut body = format!("Are you sure you want to delete {}? Its pictures and choices are deleted from this device.", heading(&self.title));
        if self.published.is_some() {
            body.push_str(" The pack stays on Signal: people with its link can still add it.");
        }
        crate::admin_view::Confirm { title: "Delete Sticker Pack".into(), body, action: "Delete".into(), danger: true, reason: None }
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
        "" => "Untitled pack".into(),
        t => t.into(),
    }
}

fn count_line(n: usize) -> String {
    format!("{n} of {MAX_STICKERS} stickers")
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
            label: if s.edit.cutout { "Undo remove background".into() } else { "Remove background".into() },
            note: s.animated.then(|| "Background removal works on still pictures.".into()),
        },
        frames: vec![
            choice("whole", "Whole picture", true),
            choice("square", "Crop square", true),
            choice("subject", "Fit the cut-out", s.edit.cutout),
        ],
        padding_label: format!("Space around: {}%", (s.edit.padding * 100.0).round() as u32),
        outline_label: "White outline".into(),
        problem: s.emoji.is_empty().then(|| "Needs an emoji".into()),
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
            title: s("Title"),
            title_hint: s("Name your pack"),
            author: s("Author"),
            add: s("Add pictures"),
            empty: s("Add pictures to make stickers: photos, drawings, GIFs or animated PNGs."),
            pick_one: s("Choose a sticker to edit it."),
            emoji: s("Emoji"),
            add_emoji: s("Add emoji"),
            frame: s("Frame"),
            zoom: s("Zoom"),
            across: s("Left ↔ right"),
            down: s("Up ↕ down"),
            cover: s("Cover"),
            set_cover: s("Make it the cover"),
            earlier: s("Move earlier"),
            later: s("Move later"),
            remove: s("Remove sticker"),
            light: s("On light"),
            dark: s("On dark"),
            publishing: s("Publishing…"),
            copy_link: s("Copy link"),
            copied: s("Link copied."),
            view_pack: s("View pack"),
            servers: s("Add it to a server's stickers"),
            delete: s("Delete"),
            adding: s("Adding pictures…"),
            // A picture takes 1-2 s on a Mac and 2-6 s on a phone: long
            // enough that it has to say it's still working.
            cutout_loading: s("Getting the background remover ready: the first time takes a few seconds…"),
            cutout_working: s("Removing the background: this takes a few seconds…"),
            cutout_missing: s("The background remover is missing from this copy of the app."),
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
            heading: "Create sticker pack".into(),
            note: "Packs you make here are published to Signal: anyone with the link can add them, in Signal or here.".into(),
            new_label: "New pack".into(),
            empty: "No packs yet.".into(),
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
    pub delete: crate::admin_view::Confirm,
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
        let label = if has_it { format!("In {name}") } else { format!("Add to {name}") };
        PackServer { id, name, has_it, label }
    }
}

#[cfg(test)]
mod tests;
