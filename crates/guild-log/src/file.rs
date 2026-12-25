//! The log on disk: `sigcord.log`, and when that passes its size, it becomes
//! `sigcord.1.log` (the one before goes to `.2`, and so on) and a new one
//! starts. So at most `files` × `max_bytes`, and reading them oldest first
//! puts the newest lines last.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

pub const NAME: &str = "sigcord";

pub struct RollingFile {
    dir: PathBuf,
    max_bytes: u64,
    files: usize,
    file: File,
    size: u64,
}

impl RollingFile {
    pub fn open(dir: &Path, max_bytes: u64, files: usize) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        let path = dir.join(format!("{NAME}.log"));
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        let size = file.metadata()?.len();
        Ok(RollingFile { dir: dir.to_path_buf(), max_bytes: max_bytes.max(1), files: files.max(1), file, size })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// `n` back: 0 is the one being written.
    fn path(&self, n: usize) -> PathBuf {
        path_of(&self.dir, n)
    }

    pub fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        if self.size > 0 && self.size + bytes.len() as u64 > self.max_bytes {
            self.rotate()?;
        }
        self.file.write_all(bytes)?;
        self.size += bytes.len() as u64;
        Ok(())
    }

    fn rotate(&mut self) -> io::Result<()> {
        // Another process writing the same log (two desktop accounts) may
        // have rotated it already: then carry on in its new file.
        if !self.still_current() {
            return self.reopen();
        }
        for n in (1..self.files).rev() {
            let from = self.path(n - 1);
            if fs::metadata(&from).is_ok() {
                let to = self.path(n);
                let _ = fs::remove_file(&to);
                fs::rename(&from, &to)?;
            }
        }
        if self.files == 1 {
            let _ = fs::remove_file(self.path(0));
        }
        self.reopen()
    }

    fn reopen(&mut self) -> io::Result<()> {
        self.file = OpenOptions::new().create(true).append(true).open(self.path(0))?;
        self.size = self.file.metadata()?.len();
        Ok(())
    }

    #[cfg(unix)]
    fn still_current(&self) -> bool {
        use std::os::unix::fs::MetadataExt;
        match (self.file.metadata(), fs::metadata(self.path(0))) {
            (Ok(a), Ok(b)) => a.ino() == b.ino() && a.dev() == b.dev(),
            _ => false,
        }
    }

    #[cfg(not(unix))]
    fn still_current(&self) -> bool {
        true
    }

    /// Empty: the current file cut to nothing, the older ones gone.
    pub fn clear(&mut self) -> io::Result<()> {
        for n in 1..self.files.max(8) {
            let _ = fs::remove_file(self.path(n));
        }
        self.file.set_len(0)?;
        self.size = 0;
        Ok(())
    }
}

pub fn path_of(dir: &Path, n: usize) -> PathBuf {
    if n == 0 {
        dir.join(format!("{NAME}.log"))
    } else {
        dir.join(format!("{NAME}.{n}.log"))
    }
}

/// The log files in `dir` that exist, oldest first.
pub fn files(dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    for n in (0..16).rev() {
        let p = path_of(dir, n);
        if fs::metadata(&p).is_ok_and(|m| m.is_file()) {
            out.push(p);
        }
    }
    out
}

/// Their total size.
pub fn size(dir: &Path) -> u64 {
    files(dir).iter().filter_map(|p| fs::metadata(p).ok()).map(|m| m.len()).sum()
}

/// All of it, oldest first; only the newest `max_bytes` if given, starting
/// at a whole line.
pub fn read(dir: &Path, max_bytes: Option<u64>) -> String {
    let files = files(dir);
    let mut want = max_bytes.unwrap_or(u64::MAX);
    // Newest first, until there's enough; then put back in order.
    let mut parts: Vec<Vec<u8>> = vec![];
    for p in files.iter().rev() {
        if want == 0 {
            break;
        }
        let Ok(mut f) = File::open(p) else { continue };
        let len = f.metadata().map(|m| m.len()).unwrap_or(0);
        let take = len.min(want);
        // Cut short: one byte more, to see whether the cut is at a line's
        // start (that byte is a newline) or in the middle of one.
        let extra = u64::from(take < len);
        let mut buf = vec![];
        if f.seek(SeekFrom::Start(len - take - extra)).is_ok() && f.take(take + extra).read_to_end(&mut buf).is_ok() {
            if take < len {
                // Start at the next whole line.
                let nl = buf.iter().position(|&c| c == b'\n').map(|i| i + 1).unwrap_or(buf.len());
                buf.drain(..nl);
                want = 0;
            } else {
                want -= take;
            }
            parts.push(buf);
        }
    }
    let bytes: Vec<u8> = parts.into_iter().rev().flatten().collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// The last `n` lines.
pub fn tail(dir: &Path, n: usize) -> String {
    if n == 0 {
        return String::new();
    }
    // Lines are short; 512 bytes a line is plenty to find them.
    let text = read(dir, Some((n as u64 * 512).max(4096)));
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("guild-log-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn rotates_at_its_size_and_keeps_its_count() {
        let dir = temp("rotate");
        let mut f = RollingFile::open(&dir, 100, 2).unwrap();
        for i in 0..30 {
            f.write(format!("line {i:02} xxxxxxxxxxx\n").as_bytes()).unwrap();
        }
        // 20 bytes a line, 5 a file: lines 20..29 in two files, nothing older.
        assert_eq!(files(&dir), vec![dir.join("sigcord.1.log"), dir.join("sigcord.log")]);
        assert!(!dir.join("sigcord.2.log").exists());
        for p in files(&dir) {
            assert!(fs::metadata(&p).unwrap().len() <= 100, "{p:?}");
        }
        let all = read(&dir, None);
        let first = all.lines().next().unwrap();
        assert_eq!(first, "line 20 xxxxxxxxxxx");
        assert_eq!(all.lines().last().unwrap(), "line 29 xxxxxxxxxxx");
        assert_eq!(all.lines().count(), 10);
        assert_eq!(size(&dir), 200);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn more_files_shift_along() {
        let dir = temp("three");
        let mut f = RollingFile::open(&dir, 40, 3).unwrap();
        for i in 0..10 {
            f.write(format!("{i:019}\n").as_bytes()).unwrap();
        }
        let names: Vec<_> = files(&dir).iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["sigcord.2.log", "sigcord.1.log", "sigcord.log"]);
        let all = read(&dir, None);
        let nums: Vec<u64> = all.lines().map(|l| l.parse().unwrap()).collect();
        assert_eq!(nums, vec![4, 5, 6, 7, 8, 9]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_oversized_line_still_goes_in() {
        let dir = temp("big");
        let mut f = RollingFile::open(&dir, 10, 2).unwrap();
        f.write(b"a line much longer than ten bytes\n").unwrap();
        f.write(b"next\n").unwrap();
        assert_eq!(read(&dir, None), "a line much longer than ten bytes\nnext\n");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reopening_appends() {
        let dir = temp("reopen");
        RollingFile::open(&dir, 1000, 2).unwrap().write(b"one\n").unwrap();
        RollingFile::open(&dir, 1000, 2).unwrap().write(b"two\n").unwrap();
        assert_eq!(read(&dir, None), "one\ntwo\n");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_newest_bytes_from_a_whole_line() {
        let dir = temp("newest");
        let mut f = RollingFile::open(&dir, 50, 2).unwrap();
        for i in 0..8 {
            f.write(format!("line {i}\n").as_bytes()).unwrap();
        }
        // 7 bytes a line; 20 bytes cut into line 5, so 6 and 7 come back.
        assert_eq!(read(&dir, Some(20)), "line 6\nline 7\n");
        assert_eq!(tail(&dir, 3), "line 5\nline 6\nline 7");
        assert_eq!(tail(&dir, 100).lines().count(), 8);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn newest_bytes_span_files() {
        let dir = temp("span");
        let mut f = RollingFile::open(&dir, 21, 2).unwrap();
        for i in 0..5 {
            f.write(format!("line {i}\n").as_bytes()).unwrap();
        }
        // sigcord.1.log has 0..2, sigcord.log has 3 and 4.
        assert_eq!(fs::read_to_string(dir.join("sigcord.log")).unwrap(), "line 3\nline 4\n");
        // Exactly line 2's start, then just into it.
        assert_eq!(read(&dir, Some(21)), "line 2\nline 3\nline 4\n");
        assert_eq!(read(&dir, Some(17)), "line 3\nline 4\n");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn clear_empties_and_writing_goes_on() {
        let dir = temp("clear");
        let mut f = RollingFile::open(&dir, 20, 2).unwrap();
        for _ in 0..5 {
            f.write(b"0123456789\n").unwrap();
        }
        assert!(dir.join("sigcord.1.log").exists());
        f.clear().unwrap();
        assert_eq!(size(&dir), 0);
        assert!(!dir.join("sigcord.1.log").exists());
        f.write(b"after\n").unwrap();
        assert_eq!(read(&dir, None), "after\n");
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn another_writer_rotating_first_is_followed() {
        let dir = temp("two");
        let mut a = RollingFile::open(&dir, 30, 2).unwrap();
        let mut b = RollingFile::open(&dir, 30, 2).unwrap();
        a.write(b"a1 xxxxxxxxxxxxxxxxxxxx\n").unwrap();
        b.write(b"b1\n").unwrap();
        // a rotates (its count passes 30); b's count hasn't, so b goes on
        // in what is now sigcord.1.log until it would rotate: then it sees
        // a already did, and follows it instead of rotating again.
        a.write(b"a2 xxxxxxxxxxxxxxxxxxxx\n").unwrap();
        b.write(b"b2 xxxxxxxxxxxxxxxxxxxx\n").unwrap();
        b.write(b"b3 xxxxx\n").unwrap();
        let cur = fs::read_to_string(dir.join("sigcord.log")).unwrap();
        assert_eq!(cur, "a2 xxxxxxxxxxxxxxxxxxxx\nb3 xxxxx\n");
        assert!(!dir.join("sigcord.2.log").exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
