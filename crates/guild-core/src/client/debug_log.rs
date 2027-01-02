//! Debug log › Send to developer (see docs/design/debug-log.md): the
//! scrubbed log as an attachment in an ordinary 1:1 message, so it goes
//! end-to-end encrypted like any other, and shows in our chat with them.

use super::*;

impl Client {
    /// Sends the log file at `path` to `developer` with one line of text
    /// ("sigcord debug log 1.0.0 (1001) Android"). The apps ask first, and
    /// never offer it in the demo. The file is ours from here: the outbox
    /// removes it once it's sent or dropped (a failed send stays in the
    /// chat to retry, and needs it till then), as a searched GIF's.
    pub async fn send_debug_log(&self, developer: &Aci, path: &str, line: &str) -> CResult<u64> {
        let queued = if *developer == self.me() {
            Err(ClientError::Invalid(word!("The developer contact is this account.").into()))
        } else {
            self.open_dm(developer).and_then(|g| Ok((g, self.file_message(&g, path, line, OutgoingMessage::default())?)))
        };
        match queued {
            Ok((g, msg)) => self.send_queued(&g, msg, vec![path.into()]).await,
            Err(e) => {
                let _ = std::fs::remove_file(path);
                Err(e)
            }
        }
    }
}
