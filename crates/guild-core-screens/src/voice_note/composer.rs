//! Where a voice message may be recorded: at a composer files may wait at.

use super::ALONE;
use crate::paste::{upload_refusal, Chat, Composer};

/// Why a voice message can't be recorded at that composer now; None if it
/// can. Where files can't wait, neither can a recording, in the same words
/// ([`upload_refusal`]); and it goes alone, so not while files wait to go
/// (`waiting` of them). Slowmode isn't a reason, as for files: it holds
/// the send, not the recording.
pub fn refusal(chat: Option<&Chat>, at: Composer, waiting: usize) -> Option<&'static str> {
    if let Some(why) = upload_refusal(chat, at) {
        return Some(why);
    }
    (waiting > 0).then(|| ALONE.text())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paste::Thread;

    fn chat(kind: &str) -> Chat {
        Chat { kind: kind.into(), can_send: true, age_gate: false }
    }

    #[test]
    fn records_where_files_may_wait_and_alone() {
        assert_eq!(refusal(None, Composer::Chat, 0), Some("Open a chat to send files."));
        assert_eq!(refusal(Some(&chat("text")), Composer::Chat, 0), None);
        assert_eq!(refusal(Some(&chat("dm")), Composer::Chat, 0), None);
        assert_eq!(refusal(Some(&chat("text")), Composer::Chat, 1), Some(ALONE.text()));
        let no = Chat { can_send: false, ..chat("text") };
        assert_eq!(refusal(Some(&no), Composer::Chat, 0), Some("You don't have permission to send files here."));
        assert_eq!(refusal(Some(&chat("forum")), Composer::Chat, 0), Some("Files go in a post here: start one with New Post."));
        let open = Thread { archived: false, sending: false };
        assert_eq!(refusal(Some(&chat("forum")), Composer::Thread(Some(open)), 0), None);
        assert_eq!(refusal(Some(&chat("text")), Composer::Thread(Some(Thread { archived: true, ..open })), 0), Some("This thread is archived."));
        // Where files can't wait at all, that's the reason, not the files.
        assert_eq!(refusal(Some(&no), Composer::Chat, 2), Some("You don't have permission to send files here."));
    }
}
