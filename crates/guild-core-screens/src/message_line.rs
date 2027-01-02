//! What stands for a message in a line somewhere else: over the box while
//! it's answered, in the question before it's deleted, in the name Create
//! Thread suggests. Its text, with what's behind a spoiler covered
//! (docs/design/spoilers.md), or a word for what it is where it has none:
//! answering a photo, the computer said "Replying to Grace: " and nothing
//! after it.

use crate::inbox_words;
use crate::rich;
use crate::views::MessageView;

/// For [`MessageView::line`]: none where its `body` does.
pub fn of(m: &MessageView) -> Option<String> {
    if m.flagged && !m.deleted {
        return Some(crate::notify_fold::FLAGGED.text().into());
    }
    if m.deleted || m.view_once || m.poll.is_some() || m.body.trim().is_empty() {
        return inbox_words::preview(m).or_else(|| m.call.as_ref().map(|c| c.text.clone()));
    }
    m.spans.iter().any(|s| s.style.spoiler).then(|| rich::covered_spans(&m.spans))
}

impl MessageView {
    /// What stands for it in a line somewhere else.
    pub fn in_a_line(&self) -> &str {
        self.line.as_deref().unwrap_or(&self.body)
    }
}
