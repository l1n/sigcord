//! A message as we keep it, in memory and in the store. The engine makes
//! these; the store, search and the media lists read them, so they live
//! below it (`engine` gives them their old names too).

use crate::backend::*;
use crate::ids::*;
use serde::{Deserialize, Serialize};

/// The pseudo-server holding every Signal group that isn't part of a server.
pub const HOME: &str = "home";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StoredMessage {
    pub author: Aci,
    pub sent_at: u64,
    pub received_at: u64,
    pub body: String,
    #[serde(default)]
    pub quote: Option<Quote>,
    #[serde(default)]
    pub sticker: Option<Sticker>,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
    #[serde(default)]
    pub edited: bool,
    #[serde(default)]
    pub deleted: bool,
    /// Disappearing messages: seconds it lives once seen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_in: Option<u32>,
    /// When its timer started (ms): when we sent it, or first saw it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expire_start: Option<u64>,
    /// View-once media: its attachments never kept, only [`Self::once`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub view_once: bool,
    /// What view-once media is, and its pointer until it's opened (see
    /// DESIGN.md, View-once media). None for one stored before we kept it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub once: Option<Once>,
    /// Mentions and formatting in `body`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ranges: Vec<crate::rich::BodyRange>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poll: Option<Poll>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub previews: Vec<LinkPreview>,
    /// From someone's history answer, not from Signal: who shared it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imported: Option<Aci>,
    /// A call's line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call: Option<crate::backend::CallInfo>,
    /// What official Signal sends besides text and files (see
    /// [`crate::special`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub special: Option<crate::special::Special>,
    /// Who has viewed or played it (see DESIGN.md, Viewed receipts): for
    /// ours, whoever sent a viewed receipt; for someone else's, us (here
    /// or on another device), so it's told once.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub viewed_by: Vec<Aci>,
    /// Signal's id for it on its way to us, for "Report spam" (see
    /// DESIGN.md, Reporting).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_guid: Option<String>,
    /// Deleted while it showed as the video of the card above it
    /// ([`crate::card_video`]): it had no row, so no line says it's gone.
    /// Any other deleted message leaves one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub was_in_card: bool,
}

impl StoredMessage {
    /// When a disappearing message must be gone (ms), once its timer runs.
    pub fn expire_at(&self) -> Option<u64> {
        Some(self.expire_start? + u64::from(self.expires_in?) * 1000)
    }
}

/// A view-once message's media, as kept.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Once {
    /// A video (else a photo).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub video: bool,
    /// Someone else's, unopened: its attachment's pointer, until it's
    /// opened (here or on another of our devices) or expires.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media: Option<Attachment>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Poll {
    pub question: String,
    pub options: Vec<String>,
    #[serde(default)]
    pub allow_multiple: bool,
    #[serde(default)]
    pub ended: bool,
    /// Each voter's latest vote.
    #[serde(default)]
    pub votes: Vec<Vote>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Vote {
    pub voter: Aci,
    /// The voter's own counter for this poll: a higher one replaces a lower.
    pub count: u32,
    /// Chosen options (none: the vote was withdrawn).
    pub options: Vec<u32>,
}
