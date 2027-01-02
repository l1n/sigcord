//! A received video or GIF as a file for the app's own player (see
//! DESIGN.md, Videos and GIFs). Players read files, not bytes, so the
//! attachment (from the attachment cache) is written to this app's private
//! data, under `play/` (0700, each file 0600), named by its id's hash with
//! the extension its type gives (never the sender's file name). Copies stay
//! for the session, at most [`BUDGET`] of them, and the folder is emptied
//! at every start. Never a shared temp folder, nothing handed to the system.

use super::*;

/// Where players' copies wait, in the data folder.
const DIR: &str = "play";

/// The most the copies may hold together; the oldest go first.
pub const BUDGET: u64 = 256 * 1024 * 1024;

impl Client {
    /// `a` as a file the platform's player can open. Only videos (Signal's
    /// GIFs are videos); an error leaves nothing behind.
    pub async fn play_file(&self, a: &Attachment) -> CResult<PathBuf> {
        let ext = crate::media::player_ext(&a.content_type).ok_or_else(|| ClientError::Invalid(word!("That isn't a video.").into()))?;
        let dir = self.play_dir().ok_or_else(|| ClientError::Io(tr!("no private folder to play it from", in "why a video can't be played").into()))?;
        let path = dir.join(played_name(&a.id, ext));
        if crate::files::is_file(&path) {
            // Used now: the budget keeps it over older ones.
            let _ = std::fs::File::options().append(true).open(&path).and_then(|f| f.set_modified(std::time::SystemTime::now()));
            return Ok(path);
        }
        let bytes = self.attachment(&a.id).await?;
        let p2 = path.clone();
        tokio::task::spawn_blocking(move || write_private(&dir, &p2, &bytes))
            .await
            .map_err(|e| ClientError::Io(e.to_string()))?
            .map_err(|e| ClientError::Io(e.to_string()))?;
        Ok(path)
    }

    /// Send a video file as a GIF: flagged, so Signal's apps loop it,
    /// silently (the demo's bots; ours come from the GIF picker).
    pub async fn send_gif_file(&self, group: &GroupId, path: &str) -> CResult<u64> {
        self.send_file_as(group, path, "", OutgoingMessage { gif: true, ..Default::default() }).await
    }

    /// Files deleted here (client/data_settings.rs): the player's copies go
    /// with them.
    pub(super) fn drop_played(&self, gone: &[crate::storage_use::StoredFile]) {
        let Some(dir) = self.play_dir() else { return };
        for f in gone {
            if let Some(ext) = crate::media::player_ext(&f.file.content_type) {
                let _ = std::fs::remove_file(dir.join(played_name(&f.file.id, ext)));
            }
        }
    }

    fn play_dir(&self) -> Option<PathBuf> {
        self.inner.opts.data_dir.as_ref().map(|d| d.join(DIR))
    }
}

fn played_name(id: &str, ext: &str) -> String {
    format!("{}.{ext}", &crate::control::sha256_hex(id.as_bytes())[..32])
}

/// Write `bytes` to `path` in `dir` readable by us alone, whole or not at
/// all, then trim the folder to [`BUDGET`].
fn write_private(dir: &std::path::Path, path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    let tmp = dir.join(format!(".{}.part", uuid::Uuid::new_v4().simple()));
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let written = o.open(&tmp).and_then(|mut f| {
        std::io::Write::write_all(&mut f, bytes)?;
        f.sync_all()
    });
    if let Err(e) = written.and_then(|_| std::fs::rename(&tmp, path)) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    trim(dir, BUDGET, path);
    Ok(())
}

/// Delete the least recently used copies until the folder holds at most
/// `budget`, never `keep` (the one just asked for).
fn trim(dir: &std::path::Path, budget: u64, keep: &std::path::Path) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = rd
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok().filter(|m| m.is_file())?;
            Some((m.modified().unwrap_or(std::time::UNIX_EPOCH), m.len(), e.path()))
        })
        .collect();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    files.sort();
    for (_, len, p) in files {
        if total <= budget {
            break;
        }
        if p != keep && std::fs::remove_file(&p).is_ok() {
            total -= len;
        }
    }
}

/// Empty the players' folder (at start: last session's copies).
pub(super) fn sweep(data_dir: &std::path::Path) {
    match std::fs::remove_dir_all(data_dir.join(DIR)) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => tracing::warn!("couldn't clear the players' copies: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp() -> PathBuf {
        std::env::temp_dir().join(format!("sg-play-{}", uuid::Uuid::new_v4().simple()))
    }

    #[test]
    fn copies_are_ours_alone_and_whole() {
        let root = temp();
        let dir = root.join(DIR);
        let p = dir.join("a.mp4");
        write_private(&dir, &p, b"movie").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"movie");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
            assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600);
        }
        // No half-written copies left beside it.
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        sweep(&root);
        assert!(!dir.exists());
        sweep(&root);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_oldest_copies_go_past_the_budget() {
        let dir = temp();
        std::fs::create_dir_all(&dir).unwrap();
        let t0 = std::time::SystemTime::now() - Duration::from_secs(100);
        for (i, name) in ["old.mp4", "mid.mp4", "new.mp4"].iter().enumerate() {
            let p = dir.join(name);
            std::fs::write(&p, [0u8; 10]).unwrap();
            std::fs::File::options().append(true).open(&p).unwrap().set_modified(t0 + Duration::from_secs(i as u64 * 10)).unwrap();
        }
        // The oldest is the one asked for now: it stays, the next goes.
        trim(&dir, 20, &dir.join("old.mp4"));
        let mut left: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
        left.sort();
        assert_eq!(left, ["new.mp4", "old.mp4"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
