//! Members' files on their way to Discord. signal-cli fetches a message's
//! files before it tells us of it, tries each once, and then no longer knows
//! where it was on Signal's servers (`AttachmentHelper.downloadAttachment`).
//! So one that isn't there now won't come, and Discord hears that it's
//! missing; what else goes wrong may pass.

use super::*;
use guild_core::backend::{Attachment, BackendError};
use guild_core::client::ClientError;

/// The waits before signal-cli is asked for a file again. Members' other
/// messages wait behind it.
const AGAIN: [Duration; 2] = if cfg!(test) { [Duration::from_millis(10); 2] } else { [Duration::from_secs(1), Duration::from_secs(4)] };

/// A message's files for Fletcher, each with its place in the message, and
/// the names of those that can't be had.
#[derive(Default)]
pub(super) struct FilesOut {
    pub files: Vec<FileOut>,
    pub at: Vec<usize>,
    pub missing: Vec<String>,
}

impl Bridge {
    pub(super) async fn files_out(&self, attachments: &[Attachment]) -> FilesOut {
        let mut out = FilesOut::default();
        for (i, a) in attachments.iter().enumerate() {
            let name = name_out(a);
            match self.file_out(a, &name).await {
                Ok(f) => {
                    out.files.push(f);
                    out.at.push(i);
                }
                Err(e) => {
                    tracing::warn!("bridge: a member's file is missing on Discord: {e}");
                    out.missing.push(name);
                }
            }
        }
        out
    }

    async fn file_out(&self, a: &Attachment, name: &str) -> Result<FileOut, String> {
        let bytes = self.received(a).await?;
        // From an app that left its place in it, say: Discord doesn't get
        // that (guild_core::clean_media).
        let Ok(Ok(bytes)) = tokio::task::spawn_blocking(move || guild_core::clean_media::clean(bytes)).await else {
            return Err("it's damaged".into());
        };
        let path = self.outbox.join(format!("{}-{name}", uuid::Uuid::new_v4().simple()));
        std::fs::write(&path, &bytes).map_err(|e| format!("couldn't save it: {e}"))?;
        Ok(FileOut { path: path.to_string_lossy().into_owned(), filename: name.into(), content_type: a.content_type.clone(), size: bytes.len() as u64 })
    }

    async fn received(&self, a: &Attachment) -> Result<Vec<u8>, String> {
        for wait in AGAIN {
            match self.client.attachment_unkept(&a.id).await {
                Ok(bytes) => return Ok(bytes),
                // Not its name, which is in signal-cli's words.
                Err(ClientError::Backend(BackendError::NotFound(_))) => return Err("signal-cli doesn't have it".into()),
                Err(_) => tokio::time::sleep(wait).await,
            }
        }
        self.client.attachment_unkept(&a.id).await.map_err(|e| match e {
            ClientError::Backend(e) => guild_core::cdn::kind(&e).into(),
            e => e.to_string(),
        })
    }
}
