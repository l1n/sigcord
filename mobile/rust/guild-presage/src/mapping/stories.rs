//! Signal's stories, received: a `StoryMessage` (its envelope flagged as a
//! story), and our phone's sent transcript of one of ours
//! (`SyncMessage.Sent.storyMessage` with `storyMessageRecipients`). See
//! guild_core::stories and DESIGN.md, Stories.

use super::{aci_from, attachment_of, group_id_of, preview_of, ranges_of};
use guild_core::backend::BackendEvent;
use guild_core::ids::{Aci, GroupId};
use guild_core::stories::{Background, StoryBody, StoryContent, StoryRecipient, TextStory, TextStyle};
use presage::proto::sync_message::Sent;
use presage::proto::{story_message, text_attachment, GroupContextV2, StoryMessage, TextAttachment};

/// The group a story was posted to, if it's a group story.
fn group_of(g: Option<&GroupContextV2>) -> Option<Option<GroupId>> {
    let Some(g) = g else { return Some(None) };
    let mk: [u8; 32] = g.master_key.as_deref()?.try_into().ok()?;
    Some(Some(group_id_of(&mk)))
}

/// What the story shows, or None for one we can't read (no attachment, or
/// a kind newer than ours).
pub fn content_of(s: &StoryMessage) -> Option<StoryContent> {
    let body = match s.attachment.as_ref()? {
        story_message::Attachment::FileAttachment(p) => StoryBody::File {
            attachment: attachment_of(p),
            caption: p.caption.clone().unwrap_or_default(),
            ranges: ranges_of(&s.body_ranges),
        },
        story_message::Attachment::TextAttachment(t) => StoryBody::Text(text_of(t)),
    };
    Some(StoryContent { body, allows_replies: s.allows_replies.unwrap_or(false) })
}

pub fn text_of(t: &TextAttachment) -> TextStory {
    let background = match &t.background {
        Some(text_attachment::Background::Color(c)) => Background::Color { color: *c },
        Some(text_attachment::Background::Gradient(g)) => {
            // Newer apps send colours and positions; older ones only the
            // two ends (still sent, as Signal's apps send both).
            let mut colors = g.colors.clone();
            if colors.is_empty() {
                colors = [g.start_color, g.end_color].into_iter().flatten().collect();
            }
            let positions = if g.positions.len() == colors.len() {
                g.positions.iter().map(|p| if p.is_finite() { p.clamp(0., 1.) } else { 0. }).collect()
            } else {
                vec![]
            };
            match colors.len() {
                0 => Background::default(),
                1 => Background::Color { color: colors[0] },
                _ => Background::Gradient { colors, positions, angle: g.angle.unwrap_or(0) % 360 },
            }
        }
        None => Background::default(),
    };
    TextStory {
        text: t.text.clone().unwrap_or_default(),
        style: TextStyle::from_wire(t.text_style.unwrap_or(0)),
        color: t.text_foreground_color,
        text_background: t.text_background_color,
        background,
        preview: t.preview.as_ref().and_then(preview_of),
    }
}

/// Someone's story reached us.
pub fn story_event(author: Aci, sent_at: u64, s: &StoryMessage) -> Option<BackendEvent> {
    Some(BackendEvent::Story { author, sent_at, group: group_of(s.group.as_ref())?, story: content_of(s)? })
}

/// Our phone posted a story, or changed who has one of ours (a recipient
/// update, which Signal Desktop sends with no story: who has it then).
pub fn sent_event(sent: &Sent, client_ts: u64) -> Option<BackendEvent> {
    let recipients: Vec<StoryRecipient> = sent
        .story_message_recipients
        .iter()
        .filter_map(|r| {
            Some(StoryRecipient {
                aci: aci_from(r.destination_service_id.as_ref(), r.destination_service_id_binary.as_ref())?,
                lists: r.distribution_list_ids.clone(),
                can_reply: r.is_allowed_to_reply.unwrap_or(false),
            })
        })
        .collect();
    let sent_at = sent.timestamp.unwrap_or(client_ts);
    if sent.is_recipient_update.unwrap_or(false) {
        return (!recipients.is_empty()).then_some(BackendEvent::StoryRecipients { sent_at, recipients });
    }
    let s = sent.story_message.as_ref()?;
    Some(BackendEvent::StorySent { sent_at, group: group_of(s.group.as_ref())?, story: content_of(s)?, recipients })
}
