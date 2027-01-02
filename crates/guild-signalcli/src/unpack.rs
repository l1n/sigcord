//! signal-cli unpacks its libraries, some 200 MB, at each start, and leaves
//! them there when it's stopped from outside. Where /tmp is in memory that
//! adds up (2.8 GB on 2027-01-02). So they go in a folder of its own, which
//! is emptied first.

use std::io::Read;
use std::path::Path;
use tokio::process::Command;

/// Have `cmd`, signal-cli at `binary`, unpack into `dir`. One that's still
/// stopping keeps what it has open.
pub(crate) fn into(cmd: &mut Command, binary: &Path, dir: &Path) -> std::io::Result<()> {
    match std::fs::remove_dir_all(dir) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
        _ => std::fs::create_dir_all(dir)?,
    }
    let there = format!("-Djava.io.tmpdir={}", dir.display());
    match is_elf(binary) {
        true => cmd.arg(there),
        // Java's start script would take an argument for signal-cli's.
        false => cmd.env("JAVA_OPTS", there),
    };
    Ok(())
}

/// Whether it's the program made for Linux, which takes Java's settings as
/// arguments.
fn is_elf(binary: &Path) -> bool {
    let mut magic = [0; 4];
    std::fs::File::open(binary).and_then(|mut f| f.read_exact(&mut magic)).is_ok() && &magic == b"\x7fELF"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_unpacks_into_a_folder_of_its_own_emptied_at_each_start() {
        let t = std::env::temp_dir().join(format!("sg-unpack-{}", std::process::id()));
        std::fs::create_dir_all(&t).unwrap();
        let (dir, native, script) = (t.join("data/unpacked"), t.join("native"), t.join("script"));
        std::fs::write(&native, b"\x7fELF and so on").unwrap();
        std::fs::write(&script, "#!/bin/sh\n").unwrap();
        let there = format!("-Djava.io.tmpdir={}", dir.display());
        for (binary, args, env) in [(&native, vec![there.as_str()], None), (&script, vec![], Some(there.as_str())), (&t.join("none"), vec![], Some(there.as_str()))] {
            let mut cmd = Command::new(binary);
            into(&mut cmd, binary, &dir).unwrap();
            let cmd = cmd.as_std();
            assert_eq!(cmd.get_args().collect::<Vec<_>>(), args);
            assert_eq!(cmd.get_envs().find(|(k, _)| *k == "JAVA_OPTS").and_then(|(_, v)| v), env.map(std::ffi::OsStr::new));
            assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
            // What the last one left.
            std::fs::create_dir(dir.join("libsignal1")).unwrap();
            std::fs::write(dir.join("libsignal1/it.so"), "x").unwrap();
        }
        std::fs::remove_dir_all(&t).unwrap();
    }
}
