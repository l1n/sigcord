//! The app bundle side of a Mac update: what's running, whether an
//! unpacked update may replace it, and the replacing itself; and the same
//! steps for the app's folder on Linux and Windows, which `folder.rs`
//! reads, checks and swaps.
//!
//! The swap moves the running sigcord.app aside to `sigcord.app.backup`
//! (a running app keeps its open files), moves the new one into its place,
//! and moves the old one back if that fails. The backup stays until the
//! new build has run for a minute (`guard.rs`); a new build that can't
//! get that far goes aside as `sigcord.app.failed` and the backup comes
//! back ([`put_back`]). Linux and Windows keep the same backup and failed
//! copy beside the app's folder (`sigcord.backup`, `sigcord.failed`), but
//! the folder stays: only the files its package listed move, since the
//! person's own may be in it ([`Swap::Entries`]). Nothing here runs
//! unless the app is inside a .app bundle or a packaged folder.

use super::Build;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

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
pub fn running_bundle() -> Option<PathBuf> {
    bundle_of(&std::env::current_exe().ok()?.canonicalize().ok()?)
}

pub fn bundle_of(exe: &Path) -> Option<PathBuf> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let app = contents.parent()?;
    (macos.file_name()? == "MacOS" && contents.file_name()? == "Contents" && app.extension()? == "app").then(|| app.to_path_buf())
}

/// Why `staged` may not replace `ours` as the update `name (build)`
/// announced: it must be our app (same bundle id), newer than ours, the
/// version the post named, with its executable there and its code
/// signature intact (an ad-hoc signature doesn't say who made it, only
/// that nothing changed since; the update key says who).
pub fn check(staged: &Path, ours: &BundleInfo, name: &str, build: &Build) -> Result<BundleInfo, String> {
    let info = read_info(staged)?;
    if info.id != ours.id {
        return Err(format!("it's {}, not sigcord ({})", info.id, ours.id));
    }
    if info.build <= ours.build {
        return Err(format!("it's build {}, not newer than ours ({})", info.build, ours.build));
    }
    if info.build != *build || info.name != name {
        return Err(format!("it's {} ({}), not {name} ({build}) as posted", info.name, info.build));
    }
    let exe = staged.join("Contents/MacOS").join(&info.exe);
    if info.exe.contains('/') || !std::fs::symlink_metadata(&exe).is_ok_and(|m| m.is_file()) {
        return Err(format!("it has no {}", info.exe));
    }
    let ok = Command::new("/usr/bin/codesign").args(["--verify", "--strict"]).arg(staged).stdout(Stdio::null()).stderr(Stdio::null()).status();
    if !ok.is_ok_and(|s| s.success()) {
        return Err("its code signature is broken, so macOS wouldn't open it".into());
    }
    Ok(info)
}

/// Gatekeeper's quarantine mark, if our download or what we unpacked from
/// it has one (it usually doesn't: we wrote both ourselves), comes off
/// what we unpacked, and nothing else. An ad-hoc signed app with it won't
/// open. Returns whether there was one.
pub fn unquarantine(zip: &Path, staged: &Path) -> Result<bool, String> {
    let has = |p: &Path| Command::new("/usr/bin/xattr").args(["-p", "com.apple.quarantine"]).arg(p).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
    if !has(zip) && !has(staged) {
        return Ok(false);
    }
    let ok = Command::new("/usr/bin/xattr").args(["-dr", "com.apple.quarantine"]).arg(staged).stderr(Stdio::null()).status();
    if ok.is_ok_and(|s| s.success()) {
        Ok(true)
    } else {
        Err("its quarantine mark wouldn't come off".into())
    }
}

/// macOS runs an app opened from where it was downloaded, still
/// quarantined, from a read-only copy in a random folder (App
/// Translocation): nothing written there would last, so it can't update
/// itself until it's moved (to Applications, say) and opened from there.
pub fn translocated(bundle: &Path) -> bool {
    bundle.to_string_lossy().contains("/AppTranslocation/")
}

/// Whether we can put things in `dir` (which a swap needs).
pub fn writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".sigcord-write-test-{}", std::process::id()));
    let ok = std::fs::OpenOptions::new().write(true).create_new(true).open(&probe).is_ok();
    if ok {
        let _ = std::fs::remove_file(&probe);
    }
    ok
}

/// Where the old app waits until the new one has started.
pub fn backup_of(bundle: &Path) -> PathBuf {
    sibling(bundle, "", ".backup")
}

/// Where the new app waits, next to the old one, to be renamed into place.
/// Neither name ends in .app, so Launch Services and Spotlight leave them
/// alone.
pub fn incoming_of(bundle: &Path) -> PathBuf {
    sibling(bundle, ".", ".incoming")
}

/// Where a new build that didn't start goes when the old one comes back.
pub fn failed_of(bundle: &Path) -> PathBuf {
    sibling(bundle, "", ".failed")
}

fn sibling(bundle: &Path, before: &str, after: &str) -> PathBuf {
    let name = bundle.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "sigcord.app".into());
    bundle.with_file_name(format!("{before}{name}{after}"))
}

/// The app has run a while (the new one, after an update: see
/// `guard.rs`): its backup, any half-done swap, and a build that didn't
/// start can go.
pub fn after_start(bundle: &Path) {
    if Swap::current() == Swap::Entries {
        // Only what the swap listed in them (`folder.rs`).
        return super::folder::after_start(bundle);
    }
    for p in [backup_of(bundle), incoming_of(bundle), failed_of(bundle)] {
        if std::fs::symlink_metadata(&p).is_ok() {
            match std::fs::remove_dir_all(&p) {
                Ok(()) => tracing::info!("updates: removed {}", p.display()),
                Err(e) => tracing::warn!("updates: couldn't remove {}: {e}", p.display()),
            }
        }
    }
}

/// How the app's copy is swapped for another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Swap {
    /// The whole bundle, in two renames: the Mac's, whose sigcord.app
    /// holds only what we put there.
    Whole,
    /// What the package listed, the folder staying (`folder.rs`): Linux's
    /// and Windows'. Their folder is wherever the person unzipped it, with
    /// their own things in it or beside it; and Windows renames a running
    /// .exe, but not the folder it's in.
    Entries,
}

impl Swap {
    pub const fn current() -> Swap {
        if cfg!(target_os = "macos") {
            Swap::Whole
        } else {
            Swap::Entries
        }
    }
}

/// Why an install didn't happen.
#[derive(Debug, PartialEq, Eq)]
pub enum InstallError {
    /// The bundle's folder can't be written: show the zip instead.
    NotWritable(PathBuf),
    Failed(String),
}

/// Put `staged` (an unpacked, checked app) in place of `bundle`, keeping
/// the old one as its backup. On failure, `bundle` is as it was.
pub fn install(staged: &Path, bundle: &Path) -> Result<(), InstallError> {
    install_with(staged, bundle, &mut |a, b| std::fs::rename(a, b))
}

/// [`install`], with the renames that do the swap given, so tests can make
/// one fail.
pub fn install_with(staged: &Path, bundle: &Path, rename: &mut dyn FnMut(&Path, &Path) -> std::io::Result<()>) -> Result<(), InstallError> {
    install_as(Swap::current(), staged, bundle, rename)
}

/// [`install_with`], swapping as `how` says.
pub fn install_as(how: Swap, staged: &Path, bundle: &Path, rename: &mut dyn FnMut(&Path, &Path) -> std::io::Result<()>) -> Result<(), InstallError> {
    let dir = bundle.parent().ok_or_else(|| InstallError::Failed("the app has no folder".into()))?;
    if translocated(bundle) || !writable(dir) {
        return Err(InstallError::NotWritable(dir.to_path_buf()));
    }
    if how == Swap::Entries {
        return super::folder::install(staged, bundle, rename);
    }
    let incoming = incoming_of(bundle);
    let backup = backup_of(bundle);
    for p in [&incoming, &backup] {
        if std::fs::symlink_metadata(p).is_ok() {
            std::fs::remove_dir_all(p).map_err(|e| InstallError::Failed(format!("{}: {e}", p.display())))?;
        }
    }
    // Next to the old app first, so the swap is two renames on one volume.
    if std::fs::rename(staged, &incoming).is_err() {
        let copied = Command::new("/usr/bin/ditto").arg(staged).arg(&incoming).stderr(Stdio::null()).status();
        if !copied.is_ok_and(|s| s.success()) {
            let _ = std::fs::remove_dir_all(&incoming);
            return Err(InstallError::Failed(format!("couldn't copy the update to {}", dir.display())));
        }
    }
    // On failure the update goes back where it was, for another try.
    let unstage = || {
        if std::fs::rename(&incoming, staged).is_err() {
            let _ = std::fs::remove_dir_all(&incoming);
        }
    };
    if let Err(e) = rename(bundle, &backup) {
        unstage();
        return Err(match e.kind() {
            std::io::ErrorKind::PermissionDenied => InstallError::NotWritable(dir.to_path_buf()),
            _ => InstallError::Failed(format!("couldn't move the old app aside: {e}")),
        });
    }
    if let Err(e) = rename(&incoming, bundle) {
        // Put the old one back, as if nothing happened.
        let back = rename(&backup, bundle);
        unstage();
        return Err(InstallError::Failed(match back {
            Ok(()) => format!("couldn't move the new app into place: {e}"),
            Err(e2) => format!("couldn't move the new app into place ({e}), nor the old one back ({e2}): it's at {}", backup.display()),
        }));
    }
    // Launch Services should know the new copy now, not whenever it looks.
    // (Not from tests: their fake apps aren't for it to remember.)
    if cfg!(test) {
        return Ok(());
    }
    let _ = Command::new("/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister")
        .arg("-f")
        .arg(bundle)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    Ok(())
}

/// The new build at `bundle` didn't start: move it aside (to
/// `sigcord.app.failed`) and the backup back into its place. On failure,
/// as much as was moved goes back.
pub fn put_back(bundle: &Path) -> Result<(), String> {
    if Swap::current() == Swap::Entries {
        return super::folder::put_back(bundle);
    }
    let (backup, failed) = (backup_of(bundle), failed_of(bundle));
    if !std::fs::symlink_metadata(&backup).is_ok_and(|m| m.is_dir()) {
        return Err(format!("there's no {} to go back to", backup.display()));
    }
    if std::fs::symlink_metadata(&failed).is_ok() {
        std::fs::remove_dir_all(&failed).map_err(|e| format!("{}: {e}", failed.display()))?;
    }
    std::fs::rename(bundle, &failed).map_err(|e| format!("couldn't move the new app aside: {e}"))?;
    if let Err(e) = std::fs::rename(&backup, bundle) {
        let _ = std::fs::rename(&failed, bundle);
        return Err(format!("couldn't move the old app back: {e}"));
    }
    if !cfg!(test) {
        let _ = Command::new("/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister")
            .arg("-f")
            .arg(bundle)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    Ok(())
}

/// Once we've quit, open `bundle` with `open` and `flags` (on Linux and
/// Windows: start the app in the folder `bundle`, with our own arguments).
#[cfg_attr(not(any(feature = "presage", feature = "screenshot")), allow(dead_code))]
pub fn relaunch_after_exit(bundle: &Path, flags: &[&str]) -> std::io::Result<()> {
    if !cfg!(target_os = "macos") {
        // The old app, just put back: its own executable does the waiting.
        let exe = bundle.join(super::folder::read_info(bundle).map_err(std::io::Error::other)?.exe);
        let job = super::relaunch::Job { pid: std::process::id(), app: bundle.to_path_buf(), dir: None, ticks: 0, cwd: std::env::current_dir().ok() };
        return super::relaunch::spawn(&exe, &job, &std::env::args_os().skip(1).collect::<Vec<_>>()).map(|_| ());
    }
    let mut cmd: Vec<&std::ffi::OsStr> = vec!["/usr/bin/open".as_ref()];
    cmd.extend(flags.iter().map(|f| std::ffi::OsStr::new(*f)));
    cmd.push(bundle.as_os_str());
    run_after_exit(std::process::id(), &cmd).map(|_| ())
}

/// Once we've quit, open the new build at `bundle` (`open` with `flags`)
/// and watch its first minute and a half (see [`watch_after_exit`]).
/// `dir` is the update cache, where its first start leaves its pid.
pub fn relaunch_watched(bundle: &Path, dir: &Path, flags: &[&str]) -> std::io::Result<()> {
    if !cfg!(target_os = "macos") {
        // The old build, now in the backup, watches: if the new one won't
        // start, the helper still runs.
        let exe = std::env::current_exe()?;
        let name = exe.file_name().ok_or_else(|| std::io::Error::other("no executable name"))?;
        let job = super::relaunch::Job { pid: std::process::id(), app: bundle.to_path_buf(), dir: Some(dir.to_path_buf()), ticks: 900, cwd: std::env::current_dir().ok() };
        return super::relaunch::spawn(&backup_of(bundle).join(name), &job, &std::env::args_os().skip(1).collect::<Vec<_>>()).map(|_| ());
    }
    let mut open: Vec<&std::ffi::OsStr> = vec!["/usr/bin/open".as_ref()];
    open.extend(flags.iter().map(|f| std::ffi::OsStr::new(*f)));
    watch_after_exit(std::process::id(), bundle, dir, &open, 900).map(|_| ())
}

/// The relaunch after a swap, from a detached shell that outlives us:
/// once process `pid` has gone (or after a minute), `open` the new build
/// at `bundle`. If macOS won't open it at all, the old app goes back
/// ([`put_back`], in shell) and opens instead. Then, for up to `ticks`
/// tenths of a second, until the swap's record (`swap.json`) goes after
/// the new build's first minute: if the build started (its pid in
/// `first-run.pid`) and that process has gone without a clean quit (which
/// removes the pid file), it's opened once more, and its start finds the
/// last one crashed and puts the old app back (`guard.rs`).
pub fn watch_after_exit(pid: u32, bundle: &Path, dir: &Path, open: &[&std::ffi::OsStr], ticks: u32) -> std::io::Result<std::process::Child> {
    const SCRIPT: &str = r#"
pid=$1 app=$2 backup=$3 failed=$4 swap=$5 pidf=$6 ticks=$7
shift 7
i=0; while kill -0 "$pid" 2>/dev/null && [ $i -lt 600 ]; do sleep 0.1; i=$((i + 1)); done
if ! "$@" "$app"; then
  [ -d "$backup" ] || exit 1
  rm -rf "$failed"
  mv "$app" "$failed" || exit 1
  if mv "$backup" "$app"; then exec "$@" "$app"; fi
  mv "$failed" "$app"
  exit 1
fi
i=0
while [ $i -lt "$ticks" ]; do
  sleep 0.1; i=$((i + 1))
  [ -e "$swap" ] || exit 0
  [ -s "$pidf" ] || continue
  p=$(cat "$pidf" 2>/dev/null)
  [ -n "$p" ] || continue
  kill -0 "$p" 2>/dev/null && continue
  [ -e "$pidf" ] || continue
  exec "$@" "$app"
done
"#;
    let (swap, pidf) = (dir.join(super::guard::SWAP), dir.join(super::guard::PID));
    Command::new("/bin/sh")
        .arg("-c")
        .arg(SCRIPT)
        .arg("sigcord-relaunch")
        .arg(pid.to_string())
        .arg(bundle)
        .arg(backup_of(bundle))
        .arg(failed_of(bundle))
        .arg(swap)
        .arg(pidf)
        .arg(ticks.to_string())
        .args(open)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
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

/// Finder, with `path` selected.
pub fn show_in_finder(path: &Path) {
    let _ = Command::new("/usr/bin/open").arg("-R").arg(path).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::updates::unzip::tests::tmp;

    /// A fake sigcord.app at `dir/name`: Info.plist, an executable (a copy
    /// of /usr/bin/true, so codesign has real code to sign) and a marker
    /// file saying which it is. Signed ad hoc like bundle.sh's.
    pub fn fake_app(dir: &Path, name: &str, id: &str, short: &str, build: &str, marker: &str) -> PathBuf {
        let app = dir.join(name);
        std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        std::fs::create_dir_all(app.join("Contents/Resources")).unwrap();
        std::fs::write(
            app.join("Contents/Info.plist"),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>guild-desktop</string>
  <key>CFBundleIdentifier</key><string>{id}</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>{short}</string>
  <key>CFBundleVersion</key><string>{build}</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
"#
            ),
        )
        .unwrap();
        std::fs::copy("/usr/bin/true", app.join("Contents/MacOS/guild-desktop")).unwrap();
        std::fs::write(app.join("Contents/Resources/marker"), marker).unwrap();
        let ok = Command::new("/usr/bin/codesign").args(["--force", "--sign", "-", "--identifier", id]).arg(&app).stderr(Stdio::null()).status().unwrap();
        assert!(ok.success(), "codesign");
        app
    }

    fn marker(app: &Path) -> String {
        std::fs::read_to_string(app.join("Contents/Resources/marker")).unwrap()
    }

    #[test]
    fn finds_the_bundle() {
        assert_eq!(bundle_of(Path::new("/Applications/sigcord.app/Contents/MacOS/guild-desktop")), Some(PathBuf::from("/Applications/sigcord.app")));
        assert_eq!(bundle_of(Path::new("/x/apps/desktop/target/debug/guild-desktop")), None);
        assert_eq!(bundle_of(Path::new("/x/sigcord/Contents/MacOS/guild-desktop")), None);
        // Tests run as a bare binary: no updates.
        assert_eq!(running_bundle(), None);
    }

    #[test]
    #[cfg_attr(not(target_os = "macos"), ignore = "a macOS app: codesign, ditto, open, CoreGraphics")]
    fn reads_info_and_checks_the_update() {
        let d = tmp("check");
        let ours = read_info(&fake_app(&d.join("a"), "sigcord.app", "org.signalguilds.desktop", "0.1.0", "20261215.1432", "old")).unwrap();
        assert_eq!(
            ours,
            BundleInfo { id: "org.signalguilds.desktop".into(), name: "0.1.0".into(), build: Build::parse("20261215.1432").unwrap(), exe: "guild-desktop".into() }
        );
        let b = |s: &str| Build::parse(s).unwrap();

        let new = fake_app(&d.join("b"), "sigcord.app", "org.signalguilds.desktop", "0.1.1", "20261216.0900", "new");
        assert_eq!(check(&new, &ours, "0.1.1", &b("20261216.0900")).map(|i| i.name), Ok("0.1.1".into()));
        // Not what the post said.
        assert!(check(&new, &ours, "0.1.1", &b("20261216.0901")).is_err());
        assert!(check(&new, &ours, "0.1.2", &b("20261216.0900")).is_err());

        // Another app, signed with the update key or not, isn't installed.
        let other = fake_app(&d.join("c"), "sigcord.app", "com.example.other", "0.1.1", "20261216.0900", "other");
        assert!(check(&other, &ours, "0.1.1", &b("20261216.0900")).unwrap_err().contains("com.example.other"));
        // Ours again, or older: a replayed post doesn't downgrade.
        let same = fake_app(&d.join("d"), "sigcord.app", "org.signalguilds.desktop", "0.1.0", "20261215.1432", "same");
        assert!(check(&same, &ours, "0.1.0", &b("20261215.1432")).is_err());
        let older = fake_app(&d.join("e"), "sigcord.app", "org.signalguilds.desktop", "0.0.9", "20261101.0000", "older");
        assert!(check(&older, &ours, "0.0.9", &b("20261101.0000")).is_err());

        // Changed after signing: macOS wouldn't open it.
        std::fs::write(new.join("Contents/Resources/marker"), "tampered").unwrap();
        assert!(check(&new, &ours, "0.1.1", &b("20261216.0900")).unwrap_err().contains("signature"));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    #[cfg_attr(not(target_os = "macos"), ignore = "a macOS app: codesign, ditto, open, CoreGraphics")]
    fn swaps_and_keeps_a_backup() {
        let d = tmp("swap");
        let bundle = fake_app(&d.join("Applications"), "sigcord.app", "org.signalguilds.desktop", "0.1.0", "1", "old");
        let staged = fake_app(&d.join("cache/staged"), "sigcord.app", "org.signalguilds.desktop", "0.1.1", "2", "new");
        assert_eq!(install(&staged, &bundle), Ok(()));
        assert_eq!(marker(&bundle), "new");
        assert_eq!(marker(&backup_of(&bundle)), "old");
        assert!(!staged.exists(), "moved, not copied");
        assert!(!incoming_of(&bundle).exists());
        // The new app's first start clears the backup.
        after_start(&bundle);
        assert!(!backup_of(&bundle).exists());
        assert_eq!(marker(&bundle), "new");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    #[cfg_attr(not(target_os = "macos"), ignore = "a macOS app: codesign, ditto, open, CoreGraphics")]
    fn rolls_back_when_the_new_one_cant_go_in() {
        let d = tmp("rollback");
        let bundle = fake_app(&d.join("Applications"), "sigcord.app", "org.signalguilds.desktop", "0.1.0", "1", "old");
        let staged = fake_app(&d.join("cache/staged"), "sigcord.app", "org.signalguilds.desktop", "0.1.1", "2", "new");
        // The first rename (old → backup) works, the second (new → in
        // place) fails, the third (backup → back) works.
        let mut n = 0;
        let r = install_with(&staged, &bundle, &mut |a, b| {
            n += 1;
            if n == 2 {
                Err(std::io::Error::other("disk full"))
            } else {
                std::fs::rename(a, b)
            }
        });
        assert!(matches!(&r, Err(InstallError::Failed(m)) if m.contains("disk full")), "{r:?}");
        assert_eq!(marker(&bundle), "old", "the old app is back where it was");
        assert!(!backup_of(&bundle).exists());
        assert!(!incoming_of(&bundle).exists(), "nothing left half done");
        assert_eq!(marker(&staged), "new", "the update is back, for another try");
        // And the next try works.
        assert_eq!(install(&staged, &bundle), Ok(()));
        assert_eq!(marker(&bundle), "new");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    #[cfg(unix)]
    #[cfg_attr(not(target_os = "macos"), ignore = "a macOS app: codesign, ditto, open, CoreGraphics")]
    fn a_folder_it_cant_write_is_said_so() {
        use std::os::unix::fs::PermissionsExt;
        let d = tmp("readonly");
        let apps = d.join("Applications");
        let bundle = fake_app(&apps, "sigcord.app", "org.signalguilds.desktop", "0.1.0", "1", "old");
        let staged = fake_app(&d.join("cache/staged"), "sigcord.app", "org.signalguilds.desktop", "0.1.1", "2", "new");
        std::fs::set_permissions(&apps, std::fs::Permissions::from_mode(0o555)).unwrap();
        assert!(!writable(&apps));
        assert_eq!(install(&staged, &bundle), Err(InstallError::NotWritable(apps.clone())));
        assert_eq!(marker(&bundle), "old");
        assert!(staged.exists(), "the update is still there to show in Finder");
        std::fs::set_permissions(&apps, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    #[cfg_attr(not(target_os = "macos"), ignore = "a macOS app: codesign, ditto, open, CoreGraphics")]
    fn leftovers_from_a_crash_dont_block_the_next_try() {
        let d = tmp("leftovers");
        let bundle = fake_app(&d.join("Applications"), "sigcord.app", "org.signalguilds.desktop", "0.1.0", "1", "old");
        std::fs::create_dir_all(incoming_of(&bundle).join("junk")).unwrap();
        std::fs::create_dir_all(backup_of(&bundle).join("junk")).unwrap();
        let staged = fake_app(&d.join("cache/staged"), "sigcord.app", "org.signalguilds.desktop", "0.1.1", "2", "new");
        assert_eq!(install(&staged, &bundle), Ok(()));
        assert_eq!(marker(&bundle), "new");
        assert_eq!(marker(&backup_of(&bundle)), "old");
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// Unix only: the relaunch is a shell script waiting on a process id.
    #[test]
    #[cfg(unix)]
    fn relaunches_only_once_we_have_gone() {
        let d = tmp("relaunch");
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

    #[test]
    #[cfg_attr(not(target_os = "macos"), ignore = "a macOS app: codesign, ditto, open, CoreGraphics")]
    fn quarantine_comes_off_only_when_its_there() {
        let d = tmp("quarantine");
        let staged = fake_app(&d.join("staged"), "sigcord.app", "org.signalguilds.desktop", "0.1.1", "2", "new");
        let zip = d.join("u.zip");
        std::fs::write(&zip, b"zip").unwrap();
        assert_eq!(unquarantine(&zip, &staged), Ok(false));
        let q = Command::new("/usr/bin/xattr").args(["-w", "com.apple.quarantine", "0081;00000000;sigcord;"]).arg(&zip).status().unwrap();
        assert!(q.success());
        let q = Command::new("/usr/bin/xattr").args(["-w", "com.apple.quarantine", "0081;00000000;sigcord;"]).arg(staged.join("Contents/Info.plist")).status().unwrap();
        assert!(q.success());
        assert_eq!(unquarantine(&zip, &staged), Ok(true));
        let still = Command::new("/usr/bin/xattr").args(["-p", "com.apple.quarantine"]).arg(staged.join("Contents/Info.plist")).stderr(Stdio::null()).status().unwrap();
        assert!(!still.success(), "gone from what we unpacked");
        std::fs::remove_dir_all(&d).unwrap();
    }
}
