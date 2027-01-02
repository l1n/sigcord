//! Where the app keeps things, by each OS's custom (docs/design/desktop-platforms.md).
//! The folders keep the old name, signal-guilds, on purpose: renaming them
//! would cut off linked accounts (CLAUDE.md).
//!
//! Not translated: folders and variables, and the name other devices list
//! this one by.

use std::path::{Path, PathBuf};

/// The home folder, else the temp folder.
fn home() -> PathBuf {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from).unwrap_or_else(std::env::temp_dir)
}

/// An environment variable naming a folder, if it's an absolute path (the
/// XDG rule: relative ones are ignored).
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn var_dir(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute())
}

/// The account's stores and settings: ~/Library/Application Support on a
/// Mac, $XDG_DATA_HOME (~/.local/share) on Linux, %APPDATA% on Windows.
pub fn data_root() -> PathBuf {
    if cfg!(target_os = "macos") {
        home().join("Library/Application Support/signal-guilds")
    } else if cfg!(windows) {
        var_dir("APPDATA").unwrap_or_else(|| home().join("AppData/Roaming")).join("signal-guilds")
    } else {
        var_dir("XDG_DATA_HOME").unwrap_or_else(|| home().join(".local/share")).join("signal-guilds")
    }
}

/// What may be deleted at any time (map tiles): ~/Library/Caches on a Mac,
/// $XDG_CACHE_HOME (~/.cache) on Linux, %LOCALAPPDATA% on Windows.
pub fn cache_root() -> PathBuf {
    if cfg!(target_os = "macos") {
        home().join("Library/Caches/signal-guilds")
    } else if cfg!(windows) {
        var_dir("LOCALAPPDATA").unwrap_or_else(|| home().join("AppData/Local")).join("signal-guilds").join("cache")
    } else {
        var_dir("XDG_CACHE_HOME").unwrap_or_else(|| home().join(".cache")).join("signal-guilds")
    }
}

/// Where a pasted picture waits to be sent: a folder of ours, which core
/// takes it from (guild-core's client/picked.rs). The demo has its own.
pub fn pasted_dir() -> PathBuf {
    std::env::temp_dir().join("signal-guilds-pasted")
}

/// The name a newly linked device goes by in Signal's list of devices:
/// Make the app's own folders this account's alone, before anything goes
/// in: they hold messages and keys, and a home folder on Linux may be open
/// to the computer's other people (a Mac's Library isn't, and Windows'
/// AppData gives its own). One that can't be changed is only logged: the
/// app has run that way.
#[cfg_attr(not(feature = "presage"), allow(dead_code))]
pub fn keep_private(folders: &[&Path]) {
    for f in folders {
        if let Err(e) = own_folder(f) {
            tracing::warn!("places: {}: {e}", f.display());
        }
    }
}

/// `folder`, made if it isn't there, with nobody else let in.
pub fn own_folder(folder: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(folder)?.permissions().mode();
        if mode & 0o077 != 0 {
            std::fs::set_permissions(folder, std::fs::Permissions::from_mode(mode & 0o700))?;
        }
    }
    Ok(())
}

/// "sigcord on <this computer's name>".
pub fn device_name() -> String {
    format!("sigcord on {}", computer_name().unwrap_or_else(|| if cfg!(target_os = "macos") { "Mac" } else { "computer" }.into()))
}

/// The name people gave this computer: the Mac's Sharing name, Windows'
/// computer name, the Linux host's pretty name or hostname.
fn computer_name() -> Option<String> {
    let name = if cfg!(target_os = "macos") {
        std::process::Command::new("scutil").args(["--get", "ComputerName"]).output().ok().and_then(|o| String::from_utf8(o.stdout).ok())
    } else if cfg!(windows) {
        std::env::var("COMPUTERNAME").ok()
    } else {
        std::fs::read_to_string("/etc/machine-info")
            .ok()
            .and_then(|s| pretty_hostname(&s))
            .or_else(|| std::fs::read_to_string("/etc/hostname").ok())
            .or_else(|| std::fs::read_to_string("/proc/sys/kernel/hostname").ok())
    };
    name.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// systemd's PRETTY_HOSTNAME= from /etc/machine-info, unquoted.
#[cfg_attr(any(target_os = "macos", windows), allow(dead_code))]
fn pretty_hostname(machine_info: &str) -> Option<String> {
    let v = machine_info.lines().find_map(|l| l.trim().strip_prefix("PRETTY_HOSTNAME="))?;
    let v = v.trim().trim_matches(|c| c == '"' || c == '\'');
    (!v.is_empty()).then(|| v.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_by_os() {
        let d = data_root();
        let c = cache_root();
        if cfg!(target_os = "macos") {
            assert!(d.ends_with("Library/Application Support/signal-guilds"));
            assert!(c.ends_with("Library/Caches/signal-guilds"));
        } else if !cfg!(windows) {
            assert!(d.ends_with("signal-guilds") && c.ends_with("signal-guilds"));
            assert_ne!(d, c);
        }
    }

    #[cfg(unix)]
    #[test]
    fn our_folders_are_ours_alone() {
        use std::os::unix::fs::PermissionsExt;
        let d = std::env::temp_dir().join(format!("sg-places-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        // One from before, open to all, with something in it; and a new one.
        let (old, new) = (d.join("old"), d.join("a/new"));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::set_permissions(&old, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(old.join("store.db"), "x").unwrap();
        keep_private(&[&old, &new]);
        assert_eq!((mode(&old), mode(&new)), (0o700, 0o700));
        assert_eq!(std::fs::read(old.join("store.db")).unwrap(), b"x");
        // Again changes nothing.
        keep_private(&[&old]);
        assert_eq!(mode(&old), 0o700);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn pretty_hostnames() {
        assert_eq!(pretty_hostname("PRETTY_HOSTNAME=\"Ada's Laptop\"\nCHASSIS=laptop\n").as_deref(), Some("Ada's Laptop"));
        assert_eq!(pretty_hostname("CHASSIS=desktop\n"), None);
        assert_eq!(pretty_hostname("PRETTY_HOSTNAME=\n"), None);
        assert!(device_name().starts_with("sigcord on "));
    }
}
