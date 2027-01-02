//! The running copy of the app: where it is, which build it is, and opening
//! it again once it has quit (linking again, going back to the old build).
//! Every build has this; replacing itself with a newer one is `updates/`,
//! which a store's build leaves out (`updates/none.rs`).

use guild_core::updates::Build;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The running app, for the debug log and as an update sees it.
#[derive(Clone, Debug)]
pub struct Installed {
    /// sigcord.app, or Linux's and Windows' folder.
    #[cfg_attr(not(any(feature = "presage", feature = "screenshot")), allow(dead_code))]
    pub bundle: PathBuf,
    pub info: BundleInfo,
}

impl Installed {
    pub fn running() -> Option<Installed> {
        #[cfg(not(feature = "app-store"))]
        if !cfg!(target_os = "macos") {
            let dir = crate::updates::folder::running()?;
            return match crate::updates::folder::read_info(&dir) {
                Ok(info) => Some(Installed { bundle: dir, info }),
                Err(e) => {
                    tracing::warn!("updates: {}: {e}", dir.display());
                    None
                }
            };
        }
        let bundle = running_bundle()?;
        match read_info(&bundle) {
            Ok(info) => Some(Installed { bundle, info }),
            Err(e) => {
                tracing::warn!("{}: {e}", bundle.display());
                None
            }
        }
    }
}

/// What an Info.plist says about its bundle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BundleInfo {
    pub id: String,
    /// CFBundleShortVersionString, as people read it ("0.1.0").
    pub name: String,
    /// CFBundleVersion: what's compared (bundle.sh writes the build time).
    pub build: Build,
    pub exe: String,
}

/// `app`'s Info.plist, read with plutil (XML or binary).
// Not translated: for the log.
pub fn read_info(app: &Path) -> Result<BundleInfo, String> {
    let plist = app.join("Contents/Info.plist");
    let out = Command::new("/usr/bin/plutil")
        .args(["-convert", "json", "-o", "-"])
        .arg(&plist)
        .stderr(Stdio::null())
        .output()
        .map_err(|e| format!("plutil: {e}"))?;
    if !out.status.success() {
        return Err("its Info.plist can't be read".into());
    }
    let j: serde_json::Value = serde_json::from_slice(&out.stdout).map_err(|_| "its Info.plist can't be read")?;
    let s = |k: &str| j.get(k).and_then(|v| v.as_str()).map(str::to_string).ok_or_else(|| format!("its Info.plist has no {k}"));
    let build_text = s("CFBundleVersion")?;
    Ok(BundleInfo {
        id: s("CFBundleIdentifier")?,
        name: s("CFBundleShortVersionString")?,
        build: Build::parse(&build_text).ok_or_else(|| format!("its CFBundleVersion {build_text:?} isn't a version number"))?,
        exe: s("CFBundleExecutable")?,
    })
}

/// The .app this process runs from (…/sigcord.app/Contents/MacOS/exe),
/// or `None` for a bare binary (cargo run, ./dev ui).
fn running_bundle() -> Option<PathBuf> {
    bundle_of(&std::env::current_exe().ok()?.canonicalize().ok()?)
}

fn bundle_of(exe: &Path) -> Option<PathBuf> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let app = contents.parent()?;
    (macos.file_name()? == "MacOS" && contents.file_name()? == "Contents" && app.extension()? == "app").then(|| app.to_path_buf())
}

/// Open the app again once this one has quit (linking again). An error to
/// show if it can't be done.
pub fn reopen() -> Result<(), String> {
    let by_hand = |why: &str| {
        tracing::warn!("couldn't reopen: {why}");
        guild_core::tr!("Quit sigcord and open it again to link.").to_string()
    };
    // Not translated: for the log.
    let me = Installed::running().ok_or_else(|| by_hand("not running from an installed app"))?;
    relaunch_after_exit(&me.bundle, &["-n"]).map_err(|e| by_hand(&e.to_string()))
}

/// Once we've quit, open `bundle` with `open` and `flags` (on Linux and
/// Windows: start the app in the folder `bundle`, with our own arguments).
pub fn relaunch_after_exit(bundle: &Path, flags: &[&str]) -> std::io::Result<()> {
    #[cfg(not(feature = "app-store"))]
    if !cfg!(target_os = "macos") {
        // The old app, just put back: its own executable does the waiting.
        use crate::updates::{folder, relaunch};
        let exe = bundle.join(folder::read_info(bundle).map_err(std::io::Error::other)?.exe);
        let job = relaunch::Job { pid: std::process::id(), app: bundle.to_path_buf(), dir: None, ticks: 0, cwd: std::env::current_dir().ok() };
        return relaunch::spawn(&exe, &job, &std::env::args_os().skip(1).collect::<Vec<_>>()).map(|_| ());
    }
    let mut cmd: Vec<&std::ffi::OsStr> = vec!["/usr/bin/open".as_ref()];
    cmd.extend(flags.iter().map(|f| std::ffi::OsStr::new(*f)));
    cmd.push(bundle.as_os_str());
    run_after_exit(std::process::id(), &cmd).map(|_| ())
}

/// Run `cmd` once process `pid` has gone (or after a minute), from a
/// detached shell that outlives us.
fn run_after_exit(pid: u32, cmd: &[&std::ffi::OsStr]) -> std::io::Result<std::process::Child> {
    Command::new("/bin/sh")
        .arg("-c")
        .arg(r#"pid=$1; shift; i=0; while kill -0 "$pid" 2>/dev/null && [ $i -lt 600 ]; do sleep 0.1; i=$((i + 1)); done; exec "$@""#)
        .arg("sigcord-relaunch")
        .arg(pid.to_string())
        .args(cmd)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_bundle() {
        assert_eq!(bundle_of(Path::new("/Applications/sigcord.app/Contents/MacOS/guild-desktop")), Some(PathBuf::from("/Applications/sigcord.app")));
        assert_eq!(bundle_of(Path::new("/x/apps/desktop/target/debug/guild-desktop")), None);
        assert_eq!(bundle_of(Path::new("/x/sigcord/Contents/MacOS/guild-desktop")), None);
        // Tests run as a bare binary: no updates.
        assert_eq!(running_bundle(), None);
    }

    /// The icons are in the binary, not read from the cargo folder of the
    /// computer that built it, which nobody else has.
    #[test]
    fn the_icons_come_along() {
        use gpui_kit::AssetSource;
        let icon = gpui_kit::assets::AllAssets.load("icons/inbox.svg").unwrap().unwrap();
        assert!(matches!(icon, std::borrow::Cow::Borrowed(_)), "read from a file");
    }

    /// Unix only: the relaunch is a shell script waiting on a process id.
    #[test]
    #[cfg(unix)]
    fn relaunches_only_once_we_have_gone() {
        let d = std::env::temp_dir().join(format!("sigcord-reopen-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let mark = d.join("opened");
        // Stands in for this app: a process that goes when told.
        let mut app = Command::new("/bin/sleep").arg("30").spawn().unwrap();
        let mut waiter = run_after_exit(app.id(), &["/usr/bin/touch".as_ref(), mark.as_os_str()]).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(400));
        assert!(!mark.exists(), "not while the app runs");
        app.kill().unwrap();
        app.wait().unwrap();
        assert!(waiter.wait().unwrap().success());
        assert!(mark.exists(), "once it has gone");
        std::fs::remove_dir_all(&d).unwrap();
    }
}
