//! Cameras that aren't there, for the tests and the shots on Linux:
//! stand-ins/cameras.c answers for /dev/video* as the kernel's drivers do,
//! loaded into a copy of this program (LD_PRELOAD). It needs a C compiler
//! and the kernel's headers, which whatever builds this has.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Say in a camera's file what's wrong with it (or nothing).
pub struct Cameras {
    dir: PathBuf,
    /// How much of the log has been looked at.
    seen: Cell<usize>,
}

/// A usual webcam's modes: 720p30 as fast as it can be read.
pub const WEBCAM: &str = "card=Front_Camera YUYV:640x480@30 NV12:1280x720@30+64 YUYV:1280x720@10";

impl Cameras {
    /// Whether this process was started with them.
    pub fn here() -> Option<Cameras> {
        std::env::var_os("SG_CAMERAS").map(|d| Cameras { dir: d.into(), seen: Cell::default() })
    }

    /// Build them in `dir` (new, of the caller's own), for `command` to be
    /// started with.
    pub fn load_into(command: &mut Command, dir: &Path) -> std::io::Result<Cameras> {
        let source = dir.join("cameras.c");
        std::fs::write(&source, include_str!("../../stand-ins/cameras.c"))?;
        let (lib, jpeg, dev) = (dir.join("cameras.so"), dir.join("corners.jpg"), dir.join("dev"));
        let out = Command::new("cc").args(["-shared", "-fPIC", "-O1", "-o"]).args([&lib, &source]).arg("-ldl").output()?;
        if !out.status.success() {
            return Err(std::io::Error::other(String::from_utf8_lossy(&out.stderr).into_owned()));
        }
        std::fs::write(&jpeg, include_bytes!("corners.jpg"))?;
        std::fs::create_dir_all(&dev)?;
        command.env("LD_PRELOAD", &lib).env("SG_CAMERAS", &dev).env("SG_CAMERAS_JPEG", &jpeg);
        Ok(Cameras { dir: dev, seen: Cell::default() })
    }

    /// Put camera `n` there, or change it (stand-ins/cameras.c says how
    /// one is described). In one step: the library reads it as it likes.
    pub fn set(&self, n: u32, what: &str) {
        let new = self.dir.join("new");
        std::fs::write(&new, what).unwrap();
        std::fs::rename(new, self.dir.join(format!("video{n}"))).unwrap();
    }

    pub fn unplug(&self, n: u32) {
        let _ = std::fs::remove_file(self.dir.join(format!("video{n}")));
    }

    /// What's been done to the cameras since the last look. The file stays:
    /// taken away after reading it, a line written in between went with it.
    pub fn log(&self) -> Vec<String> {
        let said = std::fs::read_to_string(self.dir.join("log")).unwrap_or_default();
        let whole = said.rfind('\n').map_or(0, |end| end + 1);
        let new = said[self.seen.replace(whole)..whole].lines();
        new.map(String::from).collect()
    }
}
