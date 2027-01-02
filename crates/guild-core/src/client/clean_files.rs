//! A message's files made ready to go: without the location, camera and
//! dates written into them ([`crate::clean_media`]; see DESIGN.md, Taking
//! the location out of what we send). Everything that hands the backend a
//! file asks here first. Photos are made the size they go at on the way
//! ([`crate::photo_quality`]).

use super::*;
use crate::clean_media::{self, Trouble};
use crate::outbox::{remove_files, SendProgress};
use crate::photo_quality::{self, Quality};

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

/// Our own control files (`history-ID.bin`, `snapshot-ID.sgz`) that were on
/// their way when the app last died.
pub(super) fn sweep_control_files(data: &std::path::Path) {
    for f in std::fs::read_dir(data.join("outgoing")).into_iter().flatten().flatten() {
        let name = f.file_name();
        if [("history-", ".bin"), ("snapshot-", ".sgz")].iter().any(|(a, b)| name.to_string_lossy().starts_with(a) && name.to_string_lossy().ends_with(b)) {
            let _ = std::fs::remove_file(f.path());
        }
    }
}

/// A copy of the photo at `path` as it goes at `q`, under its own name
/// with the kind it is now; None if it goes as it is.
fn smaller(path: &std::path::Path, q: Quality, place: &dyn Fn() -> PathBuf, vault: &Vault) -> std::io::Result<Option<PathBuf>> {
    let name = path.to_string_lossy();
    if !photo_quality::applies(&name) || crate::at_rest::file_len(path)? > photo_quality::MAX_INPUT {
        return Ok(None);
    }
    let Some(made) = photo_quality::shrink(&vault.read(path)?, q) else { return Ok(None) };
    let dir = place();
    std::fs::create_dir_all(&dir)?;
    let mut to = dir.join(path.file_name().unwrap_or("photo".as_ref()));
    // "x.jpeg" stays what it's called.
    let is = |e: &str| to.extension().is_some_and(|x| x.eq_ignore_ascii_case(e));
    if !(is(made.ext) || made.ext == "jpg" && is("jpeg")) {
        to.set_extension(made.ext);
    }
    if let Err(e) = vault.write_private(&to, &made.bytes) {
        remove_files(&[to]);
        return Err(e);
    }
    Ok(Some(to))
}

impl Client {
    /// `paths`, each as it is if there's nothing in it to take out. One in
    /// the outbox is ours, and is changed there; anyone else's stays as it
    /// is, and a copy goes. Off the caller's thread, and stopped by
    /// `progress`'s cancel. `photos`: how big photos go; None: as they are.
    pub(super) async fn ready_files(&self, paths: &[String], photos: Option<Quality>, progress: &SendProgress) -> Result<Ready, Trouble> {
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
                let small = match photos {
                    Some(q) => smaller(path, q, &place, &vault).map_err(Trouble::Io)?,
                    None => None,
                };
                if let Some(copy) = small {
                    // Ours, so cleaned where it is, and removed after.
                    out.paths.push(copy.to_string_lossy().into_owned());
                    out.made.push(copy.clone());
                    if let Some(other) = clean_media::ready(&copy, true, &place, &vault, &|| progress.is_cancelled())? {
                        *out.paths.last_mut().unwrap() = other.to_string_lossy().into_owned();
                        out.made.push(other);
                    }
                    continue;
                }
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
