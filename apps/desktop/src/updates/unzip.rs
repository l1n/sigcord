//! Unpacking an update's zip of sigcord.app (or, on Linux and Windows, of
//! the app's folder: [`extract_folder`]). We read the zip ourselves
//! rather than hand it to ditto or unzip, so nothing in it can land outside
//! the folder it's unpacked into, whatever the zip says: no absolute paths
//! or `..`, no symlink pointing out of the bundle or with entries written
//! through it, no two entries for one path, only files, folders and
//! symlinks, and size limits. The signature was checked first; this is the
//! second wall.
//!
//! Supported: what `ditto -c -k` writes (stored or deflated entries, data
//! descriptors, Unix modes). Not: zip64, encryption, multi-disk archives.
//!
//! Not translated: why a zip is refused is for the log.

use std::collections::HashSet;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// Far more than sigcord.app holds (about 4,000 files, 180 MB).
const MAX_ENTRIES: usize = 50_000;
const MAX_TOTAL: u64 = 2 << 30;

struct Entry {
    /// Its path's parts: the first is the bundle (`sigcord.app`, or the
    /// folder).
    parts: Vec<String>,
    kind: Kind,
    /// Executable, for files (Windows has no such mark).
    #[cfg_attr(not(unix), allow(dead_code))]
    exec: bool,
    method: u16,
    crc: u32,
    csize: u64,
    usize: u64,
    /// Where its data starts in the zip.
    data: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Dir,
    File,
    Link,
}

fn u16_at(b: &[u8], at: usize) -> Result<u16, String> {
    b.get(at..at + 2).map(|s| u16::from_le_bytes([s[0], s[1]])).ok_or_else(|| "it's cut short".into())
}

fn u32_at(b: &[u8], at: usize) -> Result<u32, String> {
    b.get(at..at + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]])).ok_or_else(|| "it's cut short".into())
}

/// A name's parts, if it's a safe relative path (a folder's ends in `/`).
fn safe_parts(name: &str) -> Result<(Vec<String>, bool), String> {
    let bad = || format!("it has an unsafe path: {name:?}");
    if name.is_empty() || name.starts_with('/') || name.contains('\\') || name.chars().any(|c| c.is_control()) {
        return Err(bad());
    }
    let dir = name.ends_with('/');
    let parts: Vec<String> = name.trim_end_matches('/').split('/').map(str::to_string).collect();
    if parts.iter().any(|p| p.is_empty() || p == "." || p == "..") {
        return Err(bad());
    }
    Ok((parts, dir))
}

/// Read the central directory, checking every entry before anything is
/// written.
fn entries(zip: &[u8]) -> Result<Vec<Entry>, String> {
    // The end record: 22 bytes, then a comment of up to 64 KiB.
    let min = zip.len().checked_sub(22).ok_or("it isn't a zip")?;
    let eocd = (min.saturating_sub(0xFFFF)..=min)
        .rev()
        .find(|&i| u32_at(zip, i) == Ok(0x0605_4b50) && u16_at(zip, i + 20).is_ok_and(|c| i + 22 + c as usize == zip.len()))
        .ok_or("it isn't a zip")?;
    let (disk, cd_disk) = (u16_at(zip, eocd + 4)?, u16_at(zip, eocd + 6)?);
    let (here, total) = (u16_at(zip, eocd + 8)?, u16_at(zip, eocd + 10)?);
    let (cd_size, cd_at) = (u32_at(zip, eocd + 12)? as usize, u32_at(zip, eocd + 16)? as usize);
    if disk != 0 || cd_disk != 0 || here != total {
        return Err("it's split over several files".into());
    }
    if total == 0xFFFF || cd_size == 0xFFFF_FFFF || cd_at == 0xFFFF_FFFF {
        return Err("it's a zip64 archive, which updates don't use".into());
    }
    if total as usize > MAX_ENTRIES {
        return Err("it has too many files".into());
    }
    if cd_at.checked_add(cd_size).is_none_or(|end| end > eocd) {
        return Err("its directory is out of bounds".into());
    }
    let mut out = Vec::with_capacity(total as usize);
    let mut at = cd_at;
    let mut sum = 0u64;
    for _ in 0..total {
        if u32_at(zip, at)? != 0x0201_4b50 {
            return Err("its directory is damaged".into());
        }
        let made_by = u16_at(zip, at + 4)?;
        let flags = u16_at(zip, at + 8)?;
        let method = u16_at(zip, at + 10)?;
        let crc = u32_at(zip, at + 16)?;
        let (csize, usize) = (u32_at(zip, at + 20)?, u32_at(zip, at + 24)?);
        let (n, m, k) = (u16_at(zip, at + 28)? as usize, u16_at(zip, at + 30)? as usize, u16_at(zip, at + 32)? as usize);
        let attrs = u32_at(zip, at + 38)?;
        let local = u32_at(zip, at + 42)? as usize;
        let name_bytes = zip.get(at + 46..at + 46 + n).ok_or("its directory is cut short")?;
        at += 46 + n + m + k;
        if flags & 0x41 != 0 {
            return Err("it's encrypted".into());
        }
        if method != 0 && method != 8 {
            return Err(format!("it uses compression method {method}"));
        }
        if csize == 0xFFFF_FFFF || usize == 0xFFFF_FFFF || local == 0xFFFF_FFFF {
            return Err("it's a zip64 archive, which updates don't use".into());
        }
        let name = std::str::from_utf8(name_bytes).map_err(|_| "it has a name that isn't UTF-8")?;
        let (parts, slash) = safe_parts(name)?;
        // Unix modes are in the top half of the external attributes when
        // the zip was made on Unix (as ditto does).
        let mode = if made_by >> 8 == 3 { attrs >> 16 } else { 0 };
        let kind = match mode & 0o170000 {
            0 if slash => Kind::Dir,
            0 => Kind::File,
            0o040000 => Kind::Dir,
            0o100000 if !slash => Kind::File,
            0o120000 if !slash => Kind::Link,
            _ => return Err(format!("{name:?} isn't a file, folder or symlink")),
        };
        if kind == Kind::Dir && usize != 0 {
            return Err(format!("{name:?} is a folder with data"));
        }
        sum += usize as u64;
        if sum > MAX_TOTAL {
            return Err("it unpacks to more than 2 GiB".into());
        }
        // The local header must name the same file; its data follows it.
        if u32_at(zip, local)? != 0x0403_4b50 || u16_at(zip, local + 26)? as usize != n || zip.get(local + 30..local + 30 + n) != Some(name_bytes) {
            return Err(format!("{name:?}'s local header doesn't match its directory entry"));
        }
        let data = local + 30 + n + u16_at(zip, local + 28)? as usize;
        if data.checked_add(csize as usize).is_none_or(|end| end > cd_at) {
            return Err(format!("{name:?}'s data is out of bounds"));
        }
        out.push(Entry { parts, kind, exec: mode & 0o111 != 0, method, crc, csize: csize as u64, usize: usize as u64, data });
    }
    Ok(out)
}

/// An entry's bytes, inflated, checked against its size and CRC, into `w`.
fn copy_out(zip: &[u8], e: &Entry, w: &mut impl Write) -> Result<(), String> {
    let raw = &zip[e.data..e.data + e.csize as usize];
    let mut r: Box<dyn Read> = if e.method == 8 { Box::new(flate2::read::DeflateDecoder::new(raw)) } else { Box::new(raw) };
    let mut crc = crc32fast::Hasher::new();
    let mut left = e.usize;
    let mut buf = vec![0u8; 256 << 10];
    let name = e.parts.join("/");
    loop {
        let n = r.read(&mut buf).map_err(|err| format!("{name}: {err}"))?;
        if n == 0 {
            break;
        }
        if n as u64 > left {
            return Err(format!("{name} is longer than it says"));
        }
        left -= n as u64;
        crc.update(&buf[..n]);
        w.write_all(&buf[..n]).map_err(|err| format!("{name}: {err}"))?;
    }
    if left != 0 {
        return Err(format!("{name} is shorter than it says"));
    }
    if crc.finalize() != e.crc {
        return Err(format!("{name} is damaged (CRC)"));
    }
    Ok(())
}

/// Where `target`, a symlink at `at` (parts from the bundle down), points,
/// as parts from the bundle down; `None` if it leaves the bundle.
fn resolve(at: &[String], target: &str) -> Option<Vec<String>> {
    if target.is_empty() || target.starts_with('/') || target.contains('\0') {
        return None;
    }
    let mut path: Vec<String> = at[..at.len() - 1].to_vec();
    for p in target.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                path.pop();
                // Popping the bundle itself is leaving it.
                if path.is_empty() {
                    return None;
                }
            }
            p => path.push(p.to_string()),
        }
    }
    Some(path)
}

/// Unpack `zip` into `dest`, a new empty folder, and return the app bundle
/// it holds (`dest/sigcord.app`). Anything unsafe in its directory stops it
/// before a single file is written. Damage found while writing, or a chain
/// of symlinks found to lead out, stops it part way: the caller removes
/// `dest` on any error.
pub fn extract(zip: &[u8], dest: &Path) -> Result<PathBuf, String> {
    extract_with(zip, dest, |top| top.ends_with(".app"))
}

/// [`extract`] for Linux's and Windows' package: one folder (`sigcord`),
/// whatever its name, held to the same rules.
pub fn extract_folder(zip: &[u8], dest: &Path) -> Result<PathBuf, String> {
    extract_with(zip, dest, |_| true)
}

fn extract_with(zip: &[u8], dest: &Path, top_ok: impl Fn(&str) -> bool) -> Result<PathBuf, String> {
    let list = entries(zip)?;
    let top = list.first().map(|e| e.parts[0].clone()).ok_or("it's empty")?;
    if !top_ok(&top) {
        return Err(format!("it holds {top:?}, not an app"));
    }
    // APFS (and NTFS) ignore case, so `A` and `a` would be the same file.
    let mut seen = HashSet::new();
    let mut links = HashSet::new();
    for e in &list {
        if e.parts[0] != top {
            return Err(format!("it holds more than {top}"));
        }
        if e.parts.len() == 1 && e.kind != Kind::Dir {
            return Err(format!("{top} isn't a folder"));
        }
        if !seen.insert(e.parts.join("/").to_lowercase()) {
            return Err(format!("it names {} twice", e.parts.join("/")));
        }
        if e.kind == Kind::Link {
            links.insert(e.parts.join("/").to_lowercase());
        }
    }
    // Nothing may be written through a symlink: no entry under one.
    for e in &list {
        for i in 1..e.parts.len() {
            if links.contains(&e.parts[..i].join("/").to_lowercase()) {
                return Err(format!("{} is inside a symlink", e.parts.join("/")));
            }
        }
    }
    // Symlink targets, read and checked before anything is written.
    let mut targets = Vec::new();
    for e in list.iter().filter(|e| e.kind == Kind::Link) {
        if e.usize > 4096 {
            return Err(format!("{}'s link is too long", e.parts.join("/")));
        }
        let mut t = Vec::new();
        copy_out(zip, e, &mut t)?;
        let t = String::from_utf8(t).map_err(|_| format!("{}'s link isn't UTF-8", e.parts.join("/")))?;
        if resolve(&e.parts, &t).is_none() {
            return Err(format!("{} points outside the app ({t})", e.parts.join("/")));
        }
        targets.push((e, t));
    }

    std::fs::create_dir_all(dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    let path_of = |e: &Entry| e.parts.iter().fold(dest.to_path_buf(), |p, s| p.join(s));
    for e in &list {
        let p = path_of(e);
        match e.kind {
            Kind::Dir => std::fs::create_dir_all(&p).map_err(|err| format!("{}: {err}", p.display()))?,
            Kind::File => {
                if let Some(parent) = p.parent() {
                    std::fs::create_dir_all(parent).map_err(|err| format!("{}: {err}", parent.display()))?;
                }
                // A new file only: never one that's there, or a link's.
                let mut opts = std::fs::OpenOptions::new();
                opts.write(true).create_new(true);
                // Unix modes (Windows has none to give).
                #[cfg(unix)]
                std::os::unix::fs::OpenOptionsExt::mode(&mut opts, if e.exec { 0o755 } else { 0o644 });
                let mut f = opts.open(&p).map_err(|err| format!("{}: {err}", p.display()))?;
                copy_out(zip, e, &mut f)?;
            }
            Kind::Link => {}
        }
    }
    // Symlinks last, so nothing was written through one.
    for (e, t) in &targets {
        let p = path_of(e);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).map_err(|err| format!("{}: {err}", parent.display()))?;
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(t, &p).map_err(|err| format!("{}: {err}", p.display()))?;
        // A Mac app's links (Linux's and Windows' packages have none): not
        // on Windows.
        #[cfg(not(unix))]
        return Err(format!("{}: can't make the link to {t} here", p.display()));
    }
    // And followed for real (chains included), each must stay inside.
    let root = dest.join(&top).canonicalize().map_err(|e| format!("{top}: {e}"))?;
    for (e, t) in &targets {
        match path_of(e).canonicalize() {
            Ok(real) if real.starts_with(&root) => {}
            _ => return Err(format!("{} points outside the app, or nowhere ({t})", e.parts.join("/"))),
        }
    }
    Ok(dest.join(top))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A zip as ditto writes one (made on Unix, modes in the attributes),
    /// built by hand so tests can make bad ones too. Entries: name, Unix
    /// mode, data; deflated when `deflate`.
    pub fn make_zip(entries: &[(&str, u32, &[u8])], deflate: bool) -> Vec<u8> {
        let mut out = Vec::new();
        let mut cd = Vec::new();
        for (name, mode, data) in entries {
            let packed = if deflate && !data.is_empty() {
                let mut e = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
                e.write_all(data).unwrap();
                e.finish().unwrap()
            } else {
                data.to_vec()
            };
            let method: u16 = if deflate && !data.is_empty() { 8 } else { 0 };
            let crc = crc32fast::hash(data);
            let local = out.len() as u32;
            out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&method.to_le_bytes());
            out.extend_from_slice(&[0; 4]);
            out.extend_from_slice(&crc.to_le_bytes());
            out.extend_from_slice(&(packed.len() as u32).to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(&packed);
            cd.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            cd.extend_from_slice(&(0x0300u16 | 21).to_le_bytes());
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&method.to_le_bytes());
            cd.extend_from_slice(&[0; 4]);
            cd.extend_from_slice(&crc.to_le_bytes());
            cd.extend_from_slice(&(packed.len() as u32).to_le_bytes());
            cd.extend_from_slice(&(data.len() as u32).to_le_bytes());
            cd.extend_from_slice(&(name.len() as u16).to_le_bytes());
            cd.extend_from_slice(&[0; 8]);
            cd.extend_from_slice(&(mode << 16).to_le_bytes());
            cd.extend_from_slice(&local.to_le_bytes());
            cd.extend_from_slice(name.as_bytes());
        }
        let cd_at = out.len() as u32;
        out.extend_from_slice(&cd);
        out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(cd.len() as u32).to_le_bytes());
        out.extend_from_slice(&cd_at.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    const D: u32 = 0o040755;
    const F: u32 = 0o100644;
    const X: u32 = 0o100755;
    const L: u32 = 0o120755;

    pub fn tmp(tag: &str) -> PathBuf {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let d = std::env::temp_dir().join(format!("sigcord-update-test-{}-{tag}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    /// Unix only: the app has a link, which Windows refuses to make.
    #[test]
    #[cfg(unix)]
    fn unpacks_an_app() {
        for deflate in [false, true] {
            let zip = make_zip(
                &[
                    ("sigcord.app/", D, b""),
                    ("sigcord.app/Contents/", D, b""),
                    ("sigcord.app/Contents/Info.plist", F, b"<plist/>"),
                    ("sigcord.app/Contents/MacOS/guild-desktop", X, &[7u8; 5000]),
                    ("sigcord.app/Contents/Resources/Current", L, b"twemoji"),
                    ("sigcord.app/Contents/Resources/twemoji/1f600.png", F, b"png"),
                ],
                deflate,
            );
            let d = tmp("ok");
            let app = extract(&zip, &d).unwrap();
            assert_eq!(app, d.join("sigcord.app"));
            use std::os::unix::fs::PermissionsExt;
            let exe = app.join("Contents/MacOS/guild-desktop");
            assert_eq!(std::fs::read(&exe).unwrap(), vec![7u8; 5000]);
            assert_eq!(std::fs::metadata(&exe).unwrap().permissions().mode() & 0o777, 0o755);
            assert_eq!(std::fs::metadata(app.join("Contents/Info.plist")).unwrap().permissions().mode() & 0o777, 0o644);
            assert_eq!(std::fs::read_link(app.join("Contents/Resources/Current")).unwrap(), PathBuf::from("twemoji"));
            assert_eq!(std::fs::read(app.join("Contents/Resources/Current/1f600.png")).unwrap(), b"png");
            std::fs::remove_dir_all(&d).unwrap();
        }
    }

    #[test]
    #[cfg(unix)]
    #[cfg_attr(not(target_os = "macos"), ignore = "a macOS app: codesign, ditto, open, CoreGraphics")]
    fn unpacks_what_ditto_makes() {
        // The real tool publish-update.sh uses, on a little bundle with a
        // folder, an executable and a symlink.
        let src = tmp("ditto-src");
        let app = src.join("sigcord.app/Contents");
        std::fs::create_dir_all(app.join("MacOS")).unwrap();
        std::fs::write(app.join("Info.plist"), b"<plist/>").unwrap();
        std::fs::write(app.join("MacOS/guild-desktop"), vec![42u8; 100_000]).unwrap();
        std::fs::set_permissions(app.join("MacOS/guild-desktop"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        std::os::unix::fs::symlink("MacOS/guild-desktop", app.join("link")).unwrap();
        let zip = src.join("u.zip");
        let ok = std::process::Command::new("/usr/bin/ditto")
            .args(["-c", "-k", "--norsrc", "--noextattr", "--noacl", "--keepParent"])
            .arg(src.join("sigcord.app"))
            .arg(&zip)
            .status()
            .unwrap();
        assert!(ok.success());
        let d = tmp("ditto-out");
        let out = extract(&std::fs::read(&zip).unwrap(), &d).unwrap();
        assert_eq!(std::fs::read(out.join("Contents/MacOS/guild-desktop")).unwrap(), vec![42u8; 100_000]);
        assert_eq!(std::fs::read_link(out.join("Contents/link")).unwrap(), PathBuf::from("MacOS/guild-desktop"));
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(out.join("Contents/MacOS/guild-desktop")).unwrap().permissions().mode() & 0o111, 0o111);
        std::fs::remove_dir_all(&src).unwrap();
        std::fs::remove_dir_all(&d).unwrap();
    }

    fn refuses(entries: &[(&str, u32, &[u8])], why: &str) {
        let d = tmp("bad");
        // A marker next to where it unpacks: an escape would land here.
        let err = extract(&make_zip(entries, true), &d.join("out")).expect_err(why);
        assert!(!d.join("out").exists(), "{why}: nothing is written when it's refused ({err})");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn refuses_paths_out_of_the_folder() {
        refuses(&[("sigcord.app/", D, b""), ("sigcord.app/../../evil", F, b"x")], "..");
        refuses(&[("../evil.app/", D, b"")], ".. first");
        refuses(&[("/tmp/evil.app/", D, b"")], "absolute");
        refuses(&[("sigcord.app/", D, b""), ("sigcord.app/a\\..\\..\\evil", F, b"x")], "backslashes");
        refuses(&[("sigcord.app/", D, b""), ("sigcord.app//etc", F, b"x")], "an empty part");
        refuses(&[("sigcord.app/", D, b""), ("sigcord.app/./x", F, b"x")], ".");
        refuses(&[("sigcord.app/", D, b""), ("other.app/x", F, b"x")], "two tops");
        refuses(&[("sigcord.app", F, b"x")], "the app is a file");
        refuses(&[("evil.sh", X, b"#!/bin/sh")], "not an app");
        refuses(&[("sigcord.app/", D, b""), ("sigcord.app/x", F, b"1"), ("sigcord.app/X", F, b"2")], "the same path twice (APFS ignores case)");
        refuses(&[("sigcord.app/", D, b""), ("sigcord.app/fifo", 0o010644, b"")], "a fifo");
    }

    #[test]
    fn refuses_symlinks_that_escape() {
        refuses(&[("sigcord.app/", D, b""), ("sigcord.app/out", L, b"/etc")], "an absolute link");
        refuses(&[("sigcord.app/", D, b""), ("sigcord.app/out", L, b"../..")], "a link out");
        refuses(&[("sigcord.app/", D, b""), ("sigcord.app/Contents/out", L, b"../../x")], "a link out from deeper");
        refuses(&[("sigcord.app/", D, b""), ("sigcord.app/self", L, b"..")], "a link to the folder holding the app");
        // Writing through a link, even one pointing inside.
        refuses(&[("sigcord.app/", D, b""), ("sigcord.app/a", L, b"b"), ("sigcord.app/a/evil", F, b"x")], "a file under a link");
        refuses(&[("sigcord.app/", D, b""), ("sigcord.app/a", L, b"b"), ("sigcord.app/A/evil", F, b"x")], "under a link, other case");
    }

    #[test]
    fn a_chain_of_links_is_followed() {
        // Each looks fine on its own; together they leave the app.
        let d = tmp("chain");
        let zip = make_zip(&[("sigcord.app/", D, b""), ("sigcord.app/C/", D, b""), ("sigcord.app/C/up", L, b".."), ("sigcord.app/C/out", L, b"up/..")], false);
        assert!(extract(&zip, &d).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn unpacks_a_folder_and_refuses_the_same() {
        let zip = make_zip(&[("sigcord/", D, b""), ("sigcord/guild-desktop", X, b"\x7fELF"), ("sigcord/twemoji/72x72/1f600.png", F, b"png")], true);
        let d = tmp("folder");
        let app = extract_folder(&zip, &d).unwrap();
        assert_eq!(app, d.join("sigcord"));
        assert_eq!(std::fs::read(app.join("twemoji/72x72/1f600.png")).unwrap(), b"png");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(app.join("guild-desktop")).unwrap().permissions().mode() & 0o777, 0o755);
        }
        std::fs::remove_dir_all(&d).unwrap();
        // The Mac's wants an app; and the folder's rules are the Mac's.
        assert!(extract(&zip, &tmp("folder-mac")).unwrap_err().contains("not an app"));
        for (entries, why) in [
            (vec![("sigcord/", D, &b""[..]), ("sigcord/../../evil", F, b"x")], ".."),
            (vec![("guild-desktop", X, b"x")], "a program, not a folder"),
            (vec![("sigcord/", D, b""), ("other/x", F, b"x")], "two tops"),
            (vec![("sigcord/", D, b""), ("sigcord/x", F, b"1"), ("sigcord/X", F, b"2")], "the same path twice"),
            (vec![("sigcord/", D, b""), ("sigcord/out", L, b"../..")], "a link out"),
        ] {
            let d = tmp("folder-bad");
            assert!(extract_folder(&make_zip(&entries, true), &d.join("out")).is_err(), "{why}");
            assert!(!d.join("out").exists(), "{why}: nothing written");
            let _ = std::fs::remove_dir_all(&d);
        }
    }

    #[test]
    fn refuses_damage() {
        let good = make_zip(&[("sigcord.app/", D, b""), ("sigcord.app/f", F, &[1u8; 300])], false);
        let d = tmp("damage");
        assert!(extract(&good[..good.len() - 5], &d).is_err(), "truncated");
        assert!(extract(b"not a zip at all, not even close", &d).is_err());
        assert!(extract(b"", &d).is_err());
        // A flipped byte in a file's data: its CRC catches it.
        let mut bad = good.clone();
        let at = bad.windows(4).position(|w| w == [1, 1, 1, 1]).unwrap();
        bad[at] = 2;
        assert!(extract(&bad, &d).is_err(), "CRC");
        let _ = std::fs::remove_dir_all(&d);
    }
}
