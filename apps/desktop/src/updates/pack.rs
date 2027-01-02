//! Zipping Linux's and Windows' package: the app's folder, as one zip the
//! updater's own reader takes (`unzip.rs`: deflated entries, Unix modes in
//! the attributes, no zip64), its manifest listing every file in it
//! (`listing.rs`). `sigcord-update-sign pack` runs it for
//! `publish-update-desktop.sh`; the tests make packages with it too. The
//! same folder always makes the same bytes: names in order, no times.
//!
//! Not translated: for whoever publishes.

use super::listing::{self, MANIFEST};
use std::io::Write;
use std::path::Path;

/// The zip of `folder`, its name the zip's one top folder. Files keep
/// whether they run (on Unix; `exe` is marked so everywhere, for Windows'
/// and for a folder made on a filesystem without modes). The manifest in
/// the zip is the folder's with `files` set to what the folder holds (the
/// folder itself isn't changed). Links, anything else that isn't a file or
/// folder, and empty folders are refused.
pub fn pack(folder: &Path, exe: &str) -> Result<Vec<u8>, String> {
    let top = folder.file_name().map(|n| n.to_string_lossy().into_owned()).ok_or("the folder has no name")?;
    let files = listing::files_in(folder)?;
    let manifest = listed(folder, &files)?;
    let mut entries = vec![];
    walk(folder, &top, exe, &manifest, &mut entries)?;
    let mut out = Vec::new();
    let mut cd = Vec::new();
    for (name, mode, data) in &entries {
        let (method, packed): (u16, Vec<u8>) = if data.is_empty() {
            (0, vec![])
        } else {
            let mut e = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
            e.write_all(data).map_err(|e| e.to_string())?;
            (8, e.finish().map_err(|e| e.to_string())?)
        };
        let crc = crc32fast::hash(data);
        let (n, size, csize) = (u16::try_from(name.len()), u32::try_from(data.len()), u32::try_from(packed.len()));
        let (Ok(n), Ok(size), Ok(csize), Ok(local)) = (n, size, csize, u32::try_from(out.len())) else {
            return Err(format!("{name} is too big for a zip without zip64"));
        };
        // 1980-01-01 00:00, DOS's first moment: no times, the same bytes.
        let (time, date): (u16, u16) = (0, 0x21);
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 names
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&time.to_le_bytes());
        out.extend_from_slice(&date.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&csize.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&n.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&packed);
        cd.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        cd.extend_from_slice(&(0x0300u16 | 20).to_le_bytes()); // made on Unix: modes below
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&0x0800u16.to_le_bytes());
        cd.extend_from_slice(&method.to_le_bytes());
        cd.extend_from_slice(&time.to_le_bytes());
        cd.extend_from_slice(&date.to_le_bytes());
        cd.extend_from_slice(&crc.to_le_bytes());
        cd.extend_from_slice(&csize.to_le_bytes());
        cd.extend_from_slice(&size.to_le_bytes());
        cd.extend_from_slice(&n.to_le_bytes());
        cd.extend_from_slice(&[0; 8]); // extra, comment, disk, internal attributes
        cd.extend_from_slice(&(mode << 16).to_le_bytes());
        cd.extend_from_slice(&local.to_le_bytes());
        cd.extend_from_slice(name.as_bytes());
    }
    let (Ok(count), Ok(cd_len), Ok(cd_at)) = (u16::try_from(entries.len()), u32::try_from(cd.len()), u32::try_from(out.len())) else {
        return Err("the folder is too big for a zip without zip64".into());
    };
    if count == u16::MAX {
        return Err("the folder has too many files for a zip without zip64".into());
    }
    out.extend_from_slice(&cd);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_len.to_le_bytes());
    out.extend_from_slice(&cd_at.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    Ok(out)
}

/// `folder`'s manifest with `files` in it: every file the package holds,
/// the manifest too.
fn listed(folder: &Path, files: &[String]) -> Result<Vec<u8>, String> {
    let path = folder.join(MANIFEST);
    let text = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut j: serde_json::Value = serde_json::from_slice(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    j.as_object_mut().ok_or_else(|| format!("{} isn't a JSON object", path.display()))?.insert("files".into(), files.into());
    let mut out = serde_json::to_vec_pretty(&j).map_err(|e| e.to_string())?;
    out.push(b'\n');
    Ok(out)
}

/// `dir`'s entries, as `name` and below, folders first, in name order;
/// the manifest at the top as `manifest`.
fn walk(dir: &Path, name: &str, exe: &str, manifest: &[u8], out: &mut Vec<(String, u32, Vec<u8>)>) -> Result<(), String> {
    out.push((format!("{name}/"), 0o040755, vec![]));
    let mut kids: Vec<_> = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?.collect::<Result<_, _>>().map_err(|e| format!("{}: {e}", dir.display()))?;
    kids.sort_by_key(|e| e.file_name());
    for e in kids {
        let kid = e.file_name().into_string().map_err(|n| format!("{}: a name that isn't UTF-8", Path::new(&n).display()))?;
        let path = e.path();
        let t = e.file_type().map_err(|err| format!("{}: {err}", path.display()))?;
        let full = format!("{name}/{kid}");
        let top = name.find('/').is_none();
        if t.is_dir() {
            walk(&path, &full, exe, manifest, out)?;
        } else if t.is_file() {
            let data = if top && kid == MANIFEST { manifest.to_vec() } else { std::fs::read(&path).map_err(|err| format!("{}: {err}", path.display()))? };
            #[cfg(unix)]
            let runs = std::os::unix::fs::PermissionsExt::mode(&e.metadata().map_err(|err| err.to_string())?.permissions()) & 0o111 != 0;
            #[cfg(not(unix))]
            let runs = false;
            // The executable at the top runs, whatever the filesystem said.
            let runs = runs || (top && kid == exe);
            out.push((full, if runs { 0o100755 } else { 0o100644 }, data));
        } else {
            return Err(format!("{}: only files and folders go in a package", path.display()));
        }
    }
    Ok(())
}
