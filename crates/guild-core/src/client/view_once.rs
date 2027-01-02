//! Opening someone's view-once photo or video, once (see DESIGN.md,
//! View-once media). The media comes straight from Signal's file servers,
//! never through the attachment cache. Once it's in, the message is viewed
//! here and its pointer gone, and our other devices are told (Signal's
//! `ViewOnceOpen` sync), as Signal's apps do on opening, not on closing.
//!
//! A photo is handed back as bytes, to show from memory. A video, which a
//! player needs as a file, is written to this app's private data, under
//! `view-once/`, and deleted when the view closes, and at the next start
//! if the app died first. Never to a shared temp folder, and never logged.

use super::*;
use crate::engine::view_once::OnceRefusal;
use serde::Serialize;

/// Where open videos wait, in the data folder.
const DIR: &str = "view-once";

/// View-once media, opened: show it now, then [`Client::close_view_once`].
#[derive(Clone, Debug, Serialize)]
pub struct OpenedOnce {
    pub video: bool,
    pub content_type: String,
    /// The photo or video itself.
    #[serde(skip)]
    pub bytes: Vec<u8>,
    /// A video's private file for the player; none for a photo, or with
    /// no data folder (the desktop's demo).
    pub path: Option<String>,
}

impl Client {
    /// Open someone's view-once message, once. An error leaves it as it
    /// was (a failed download can be tried again), unless it's viewed,
    /// ours, or already opening.
    pub async fn open_view_once(&self, r: &MessageRef) -> CResult<OpenedOnce> {
        let once = self.inner.engine.lock().unwrap().once_begin(r).map_err(refused)?;
        let Some(media) = once.media else {
            self.inner.engine.lock().unwrap().once_not_opened(r);
            return Err(refused(OnceRefusal::Viewed));
        };
        let got = self.inner.cdn.fetch("view-once", self.inner.backend.attachment(&media.id)).await;
        let file = match (&got, once.video) {
            (Ok(b), true) => self.once_file(b, &media.content_type).map(Some),
            _ => Ok(None),
        };
        let (bytes, path) = match (got, file) {
            (Ok(b), Ok(p)) => (b, p),
            (Err(e), _) => {
                self.inner.engine.lock().unwrap().once_not_opened(r);
                return Err(e.into());
            }
            (_, Err(e)) => {
                self.inner.engine.lock().unwrap().once_not_opened(r);
                return Err(ClientError::Io(e.to_string()));
            }
        };
        let ch = self.inner.engine.lock().unwrap().once_opened(r);
        self.emit(ch);
        let (c, target) = (self.clone(), r.clone());
        tokio::spawn(async move {
            match c.inner.backend.view_once_opened(&target).await {
                Ok(()) | Err(BackendError::Unsupported(_)) => {}
                Err(e) => tracing::warn!("couldn't tell our other devices a view-once message was opened: {e}"),
            }
        });
        // Viewed too, as Signal-Android and iOS do on opening: a viewed sync,
        // and a receipt to the sender if the account sends them (DESIGN.md,
        // Viewed receipts).
        self.viewed(r);
        Ok(OpenedOnce { video: once.video, content_type: media.content_type, bytes, path: path.map(|p| p.to_string_lossy().into_owned()) })
    }

    /// The view closed: delete any file it left.
    pub fn close_view_once(&self) {
        if let Some(dir) = self.once_dir() {
            sweep(&dir);
        }
    }

    /// Erase view-once media unopened since before `now` less 30 days
    /// (tests; the event loop does this as time passes).
    #[doc(hidden)]
    pub fn expire_at(&self, now: u64) {
        let ch = self.inner.engine.lock().unwrap().expire(now);
        self.emit(ch);
    }

    fn once_dir(&self) -> Option<PathBuf> {
        self.inner.opts.data_dir.as_ref().map(|d| d.join(DIR))
    }

    /// A video, to a file only we can read, named at random.
    fn once_file(&self, bytes: &[u8], content_type: &str) -> std::io::Result<PathBuf> {
        let Some(dir) = self.once_dir() else { return Err(std::io::Error::other(tr!("no private folder for the video", in "why a video to be seen once can't be opened"))) };
        sweep(&dir);
        std::fs::create_dir_all(&dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
        }
        let ext = match content_type {
            "video/quicktime" => "mov",
            "video/x-m4v" => "m4v",
            "video/webm" => "webm",
            "video/3gpp" => "3gp",
            _ => "mp4",
        };
        let path = dir.join(format!("{}.{ext}", uuid::Uuid::new_v4().simple()));
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            o.mode(0o600);
        }
        let mut f = o.open(&path)?;
        std::io::Write::write_all(&mut f, bytes)?;
        f.sync_all()?;
        Ok(path)
    }
}

fn refused(why: OnceRefusal) -> ClientError {
    ClientError::said(|| why.text().into())
}

/// Delete what a view left (at close, and at start in case the app died
/// while one was open).
pub(super) fn sweep(dir: &std::path::Path) {
    match std::fs::remove_dir_all(dir) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => tracing::warn!("couldn't clear view-once files: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sweep_removes_what_a_view_left_and_minds_no_folder() {
        let dir = std::env::temp_dir().join(format!("sg-once-sweep-{}", uuid::Uuid::new_v4().simple()));
        sweep(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.mp4"), b"x").unwrap();
        sweep(&dir);
        assert!(!dir.exists());
    }
}
