//! A message's files made ready to go: without the location, camera and
//! dates written into them ([`crate::clean_media`]; see DESIGN.md, Taking
//! the location out of what we send). Everything that hands the backend a
//! file asks here first.

use super::*;
use crate::clean_media::{self, Trouble};
use crate::outbox::{remove_files, SendProgress};

/// Files as they may go. Copies made for that are removed when it's
/// dropped, so it's held until the backend is done with them.
pub(super) struct Ready {
    pub paths: Vec<String>,
    made: Vec<PathBuf>,
}

impl Drop for Ready {
    fn drop(&mut self) {
        remove_files(&self.made);
    }
}

/// Where copies made ready wait, emptied at every start (a crash leaves
/// them). Named as `remove_files` knows such folders.
pub(super) fn copies_dir(data: &std::path::Path) -> PathBuf {
    data.join("outgoing").join("outbox")
}

impl From<Trouble> for BackendError {
    fn from(t: Trouble) -> Self {
        match t {
            Trouble::Stopped => BackendError::Cancelled,
            t => BackendError::Other(t.to_string()),
        }
    }
}

impl Client {
    /// `paths`, each as it is if there's nothing in it to take out. One in
    /// the outbox is ours, and is changed there; anyone else's stays as it
    /// is, and a copy goes. Off the caller's thread, and stopped by
    /// `progress`'s cancel.
    pub(super) async fn ready_files(&self, paths: &[String], progress: &SendProgress) -> Result<Ready, Trouble> {
        if paths.is_empty() {
            return Ok(Ready { paths: vec![], made: vec![] });
        }
        let ours = self.outbox_dir();
        let spare = self.inner.opts.data_dir.as_deref().map(copies_dir).unwrap_or_else(|| std::env::temp_dir().join("signal-guilds-ready").join("outbox"));
        let (paths, vault, progress) = (paths.to_vec(), self.vault().clone(), progress.clone());
        let job = move || {
            let mut out = Ready { paths: vec![], made: vec![] };
            for p in paths {
                let path = std::path::Path::new(&p);
                let ours = ours.as_ref().is_some_and(|d| path.starts_with(d));
                // A folder of its own, as `remove_files` knows them: the
                // file's name is what recipients see.
                let place = || spare.join(uuid::Uuid::new_v4().simple().to_string());
                match clean_media::ready(path, ours, &place, &vault, &|| progress.is_cancelled())? {
                    Some(copy) => {
                        out.paths.push(copy.to_string_lossy().into_owned());
                        out.made.push(copy);
                    }
                    None => out.paths.push(p),
                }
            }
            Ok(out)
        };
        tokio::task::spawn_blocking(job).await.map_err(|e| Trouble::Io(std::io::Error::other(e.to_string())))?
    }
}
