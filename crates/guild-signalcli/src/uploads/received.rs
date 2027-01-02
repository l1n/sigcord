//! The files signal-cli has fetched. It keeps each for good, under the id it
//! gives it, in `attachments` beside its accounts.

use super::login;
use std::io;
use std::path::Path;

/// Delete the one called `id`. Whoever sent it had a say in that name (its
/// ending is theirs), so it's taken only for a file's right there.
pub(super) fn remove(config: Option<&Path>, id: &str) -> io::Result<()> {
    let plain = !id.starts_with('.') && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b));
    if id.is_empty() || !plain {
        return Err(io::Error::other("that's no file of signal-cli's"));
    }
    std::fs::remove_file(login::folder(config)?.join("attachments").join(id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_file_right_there_goes() {
        let dir = std::env::temp_dir().join(format!("sg-received-{}", uuid::Uuid::new_v4().simple()));
        let all = dir.join("attachments");
        std::fs::create_dir_all(all.join("folder")).unwrap();
        for f in ["data.png", "attachments/aB3_-x.png", "attachments/.hidden", "attachments/folder/x"] {
            std::fs::write(dir.join(f), b"x").unwrap();
        }
        remove(Some(&dir), "aB3_-x.png").unwrap();
        assert!(!all.join("aB3_-x.png").exists());
        let up = dir.join("data.png").to_string_lossy().into_owned();
        for id in ["", ".", "..", "../data.png", "x/../../data.png", up.as_str(), ".hidden", "folder/x", "folder", "gone.png"] {
            assert!(remove(Some(&dir), id).is_err(), "{id}");
        }
        assert!(dir.join("data.png").exists() && all.join(".hidden").exists() && all.join("folder/x").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
