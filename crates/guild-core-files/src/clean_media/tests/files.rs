//! Files on disk: whose they are, where the clean one goes, encrypted or
//! not, stopped, and without room.

use super::*;
use std::io::Read;

fn spare(d: &Dir) -> PathBuf {
    d.0.join("spare").join("outbox").join("1")
}

#[test]
fn someones_own_file_is_never_changed() {
    let d = Dir::new();
    for (name, b) in samples() {
        let path = d.0.join(name);
        std::fs::write(&path, &b).unwrap();
        let copy = ready(&path, false, &|| spare(&d), &Vault::plain(), &no_halt).unwrap().expect("a copy");
        assert_eq!(std::fs::read(&path).unwrap(), b, "{name}: as it was");
        assert_eq!(copy.file_name(), path.file_name(), "under its own name");
        assert_no_trace(&std::fs::read(&copy).unwrap(), name);
        assert!(matches!(check_file(&path), Err(Trouble::Io(_))) && check_file(&copy).is_ok());
        assert!(ready(&copy, false, &|| panic!("no copy"), &Vault::plain(), &no_halt).unwrap().is_none(), "a clean one goes as it is");
    }
}

/// The outbox's own is changed where it is: a video without being written
/// again, a photo by one put in its place, encrypted or not, and a file we
/// may only read.
#[test]
fn ours_is_changed_where_it_is() {
    for vault in [Vault::plain(), Vault::made_up()] {
        let d = Dir::new();
        for (name, b) in samples() {
            let path = d.0.join(name);
            vault.write(&path, &b).unwrap();
            if name == "mp4" {
                let mut p = std::fs::metadata(&path).unwrap().permissions();
                p.set_readonly(true);
                std::fs::set_permissions(&path, p).unwrap();
            }
            assert!(ready(&path, true, &|| panic!("no copy"), &vault, &no_halt).unwrap().is_none());
            let out = vault.read(&path).unwrap();
            assert_no_trace(&out, name);
            assert_eq!(out, clean(b).unwrap(), "{name}: the same as in memory");
            assert_eq!(crate::at_rest::is_sealed(&path), vault.encrypts());
        }
        assert_eq!(std::fs::read_dir(&d.0).unwrap().count(), samples().len(), "nothing left beside them");
    }
}

/// An encrypted file read from anywhere in it, across its chunks.
#[test]
fn an_encrypted_file_from_the_middle() {
    let (d, vault) = (Dir::new(), Vault::made_up());
    for len in [0usize, 1, 65535, 65536, 65537, 200_000] {
        let b: Vec<u8> = (0..len).map(|i| (i * 31 % 251) as u8).collect();
        let path = d.0.join("a");
        vault.write(&path, &b).unwrap();
        let mut f = crate::at_rest::open_file(&path).unwrap();
        assert_eq!(f.seek(SeekFrom::End(0)).unwrap(), len as u64);
        for at in [0, 1, 65530, 65536, 131_000, len.saturating_sub(3), len + 5] {
            f.seek(SeekFrom::Start(at as u64)).unwrap();
            let mut got = vec![0; 40];
            let n = crate::at_rest::read_up_to(&mut f, &mut got).unwrap();
            assert_eq!(got[..n], b[at.min(len)..(at + 40).min(len)], "{len} from {at}");
        }
    }
}

#[test]
fn stopped_or_damaged_leaves_nothing() {
    let d = Dir::new();
    let path = d.0.join("a.jpg");
    let b = formats::jpeg(6, true);
    std::fs::write(&path, &b).unwrap();
    assert!(matches!(ready(&path, false, &|| spare(&d), &Vault::plain(), &|| true), Err(Trouble::Stopped)));
    assert!(matches!(ready(&path, true, &|| spare(&d), &Vault::plain(), &|| true), Err(Trouble::Stopped)));
    assert_eq!(std::fs::read(&path).unwrap(), b);
    let half = d.0.join("half.mp4");
    std::fs::write(&half, &movies::phone_video()[..400]).unwrap();
    assert!(matches!(ready(&half, false, &|| spare(&d), &Vault::plain(), &no_halt), Err(Trouble::Damaged)));
    assert!(!spare(&d).exists());
    // Nowhere to write the copy: it doesn't go, and says why.
    let e = ready(&path, false, &|| path.join("not a folder"), &Vault::plain(), &no_halt).unwrap_err();
    assert!(e.to_string().starts_with(NO_COPY.text()), "{e}");
    let gone = ready(&d.0.join("gone"), false, &|| spare(&d), &Vault::plain(), &no_halt).unwrap_err();
    assert!(matches!(gone, Trouble::Io(e) if e.kind() == io::ErrorKind::NotFound));
}

/// The outbox's copy, stopped after each thing written to it and in the
/// middle of the long ones, as when the app is killed: the next try takes
/// out all that's left, whatever was still there to say where it is.
#[test]
fn stopped_anywhere_the_next_try_finishes() {
    let d = Dir::new();
    let path = d.0.join("a.mp4");
    let kinds = movies::kinds();
    let many = kinds.len();
    for (i, (what, b)) in kinds.into_iter().chain(samples()).enumerate() {
        let whole = clean(b.clone()).unwrap();
        let mut n = 0u32;
        loop {
            std::fs::write(&path, &b).unwrap();
            let left = std::cell::Cell::new(n);
            let halt = || left.replace(left.get().saturating_sub(1)) == 0;
            let done = ready(&path, true, &|| panic!("no copy"), &Vault::plain(), &halt);
            let there = std::fs::read(&path).unwrap();
            assert!(there.len() >= whole.len());
            if done.is_ok() {
                assert!(there == whole);
                break;
            }
            assert!(ready(&path, true, &|| panic!("no copy"), &Vault::plain(), &no_halt).unwrap().is_none());
            let after = std::fs::read(&path).unwrap();
            assert_no_trace(&after, &format!("{what}, stopped at {n}"));
            assert!(after == whole, "{what}, stopped at {n}: the same in the end");
            n += 1;
        }
        assert!(n > if i < many { 40 } else { 0 }, "{what}: {n} steps");
        assert_eq!(std::fs::read_dir(&d.0).unwrap().count(), 1, "{what}: nothing left beside it");
    }
}

/// The same with the process really gone: this test runs itself again,
/// and that one dies part way.
#[test]
fn killed_part_way_the_next_try_finishes() {
    const DIE: &str = "SG_CLEAN_DIE";
    if let Ok(v) = std::env::var(DIE) {
        let (n, path) = v.split_once(' ').unwrap();
        let left = std::cell::Cell::new(n.parse::<u32>().unwrap());
        let halt = || {
            if left.replace(left.get().saturating_sub(1)) == 0 {
                std::process::abort();
            }
            false
        };
        ready(Path::new(path), true, &|| panic!("no copy"), &Vault::plain(), &halt).unwrap();
        return;
    }
    let d = Dir::new();
    let path = d.0.join("a.mp4");
    let b = movies::kinds().remove(1).1;
    for n in [1, 9, 40, 80] {
        std::fs::write(&path, &b).unwrap();
        let me = std::env::current_exe().unwrap();
        let out = std::process::Command::new(me).args(["--exact", "clean_media::tests::files::killed_part_way_the_next_try_finishes"]).env(DIE, format!("{n} {}", path.display())).output().unwrap();
        assert!(!out.status.success(), "it died at {n}");
        assert!(ready(&path, true, &|| panic!("no copy"), &Vault::plain(), &no_halt).unwrap().is_none());
        assert!(std::fs::read(&path).unwrap() == clean(b.clone()).unwrap(), "killed at {n}");
    }
}

/// A long video costs its index, not its length: what's read is counted.
#[test]
fn a_long_video_is_hardly_read() {
    struct Counted<'a>(Cursor<&'a [u8]>, u64);
    impl Read for Counted<'_> {
        fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
            let n = self.0.read(b)?;
            self.1 += n as u64;
            Ok(n)
        }
    }
    impl Seek for Counted<'_> {
        fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
            self.0.seek(to)
        }
    }
    let b = movies::long(32 << 20);
    let mut c = Counted(Cursor::new(&b), 0);
    let p = plan(&mut Src::new(&mut c).unwrap()).unwrap().unwrap();
    let steps = p.in_place().expect("nothing moves");
    let written: u64 = steps.iter().flatten().map(|(_, p)| p.len()).sum();
    assert!(c.1 < 1 << 18 && written < 1 << 14, "{} read, {written} written of {}", c.1, b.len());
}

/// The files the tests make, for fuzzing to start from (see
/// fuzz/fuzz_targets/clean_media.rs).
#[test]
#[ignore = "writes them into SG_SEEDS"]
fn seeds() {
    let to = PathBuf::from(std::env::var("SG_SEEDS").expect("SG_SEEDS"));
    std::fs::create_dir_all(&to).unwrap();
    for (name, b) in samples() {
        std::fs::write(to.join(format!("made-{}", name.replace(", ", "-"))), b).unwrap();
    }
}

/// Real photos and videos, which stay out of the repo as they say where
/// they were taken: `SG_SAMPLES=<folder> ./dev test --lib real_samples --
/// --ignored`. Each cleaned copy goes in its `cleaned`, to be opened in
/// something else.
#[test]
#[ignore = "needs a folder of samples"]
fn real_samples() {
    let from = PathBuf::from(std::env::var("SG_SAMPLES").expect("SG_SAMPLES"));
    let to = from.join("cleaned");
    std::fs::create_dir_all(&to).unwrap();
    for f in std::fs::read_dir(&from).unwrap().flatten().filter(|f| f.path().is_file()) {
        let name = f.file_name().to_string_lossy().into_owned();
        let b = std::fs::read(f.path()).unwrap();
        let start = std::time::Instant::now();
        let out = match clean(b.clone()) {
            Ok(out) => out,
            Err(e) => {
                eprintln!("{name}: {e}");
                continue;
            }
        };
        eprintln!("{name}: {} bytes to {}, {:?}", b.len(), out.len(), start.elapsed());
        assert!(is_clean(&out).unwrap());
        if ImageReader::new(Cursor::new(&b)).with_guessed_format().unwrap().format().is_some_and(|f| f.reading_enabled()) {
            assert_same_picture(&b, &out, &name);
        }
        std::fs::write(to.join(&name), out).unwrap();
    }
}
