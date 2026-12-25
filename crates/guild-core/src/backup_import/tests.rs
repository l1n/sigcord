use super::*;

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("sg-backup-import-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }

    fn put(&self, path: &str) -> &Self {
        let p = self.0.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, path).unwrap();
        self
    }

    fn found(&self) -> Result<Vec<String>, Refusal> {
        snapshots(&DiskFolder::new(&self.0)).map(|l| l.into_iter().map(|s| s.name).collect())
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const OLD: &str = "signal-backup-2026-12-01-08-00-00";
const NEW: &str = "signal-backup-2026-12-20-08-00-00";

#[test]
fn finds_the_newest_whole_snapshot_first() {
    for base in ["", "SignalBackups/", "renamed/"] {
        let d = Dir::new(&format!("find{}", base.len()));
        for s in [OLD, NEW] {
            d.put(&format!("{base}{s}/main")).put(&format!("{base}{s}/metadata"));
        }
        d.put(&format!("{base}files/ab/x"));
        // One being written, and things that aren't snapshots at all.
        d.put(&format!("{base}signal-backup-2026-12-24-08-00-00-tmp/metadata")).put(&format!("{base}signal-backup-evil/main"));
        let root = if base == "renamed/" { d.0.join("renamed") } else { d.0.clone() };
        let l = snapshots(&DiskFolder::new(root)).unwrap();
        assert_eq!(l.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), [NEW, OLD]);
        let mut main = String::new();
        l[0].open_main(&DiskFolder::new(if base == "renamed/" { d.0.join("renamed") } else { d.0.clone() })).unwrap().read_to_string(&mut main).unwrap();
        assert_eq!((main.len() as u64, main), (l[0].main, format!("{base}{NEW}/main")));
    }
}

#[test]
fn says_what_is_wrong_with_a_folder() {
    let d = Dir::new("empty");
    assert_eq!(d.found(), Err(Refusal::NotABackup));
    d.put("signal-2026-01-01-00-00-00.backup");
    assert_eq!(d.found(), Err(Refusal::NotABackup), "Android's old kind");
    d.put(&format!("{NEW}/main"));
    assert_eq!(d.found(), Err(Refusal::Unfinished), "Desktop before its metadata");
    d.put(&format!("{OLD}/main")).put(&format!("{OLD}/metadata"));
    assert_eq!(d.found().unwrap(), [OLD], "the one before it is whole");
    assert_eq!(snapshots(&DiskFolder::new(d.0.join(OLD))), Err(Refusal::OneSnapshot));
    assert_eq!(snapshots(&DiskFolder::new(d.0.join("nowhere"))), Err(Refusal::Unreadable));
    let t = Dir::new("tmp");
    t.put(&format!("{NEW}-tmp/main")).put(&format!("{NEW}-tmp/metadata"));
    assert_eq!(t.found(), Err(Refusal::Unfinished), "Android's, being written");
}

#[test]
fn never_leaves_the_folder() {
    let d = Dir::new("out");
    d.put("secret").put("in/ok");
    let f = DiskFolder::new(d.0.join("in"));
    assert!(f.open(&["ok"]).is_ok());
    for bad in [&["..", "secret"][..], &["../secret"], &["/etc/hosts"], &[""], &["."], &["a\0b"], &["c:x"]] {
        assert!(f.open(bad).is_err(), "{bad:?}");
        assert!(f.list(bad).is_err(), "{bad:?}");
    }
    let s = Snapshot { base: None, name: NEW.into(), main: 1 };
    let up = format!("../{}", "a".repeat(61));
    for name in [up.as_str(), "", "ab", &"A".repeat(64), &"é".repeat(32)] {
        assert_eq!(s.open_file(&f, name).err().map(|e| e.kind()), Some(io::ErrorKind::InvalidInput), "{name}");
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(d.0.join("secret"), d.0.join("in/link")).unwrap();
        std::os::unix::fs::symlink(&d.0, d.0.join("in/up")).unwrap();
        assert!(f.open(&["link"]).is_err() && f.open(&["up", "secret"]).is_err() && f.list(&["up"]).is_err());
        assert_eq!(f.list(&[]).unwrap().len(), 1, "links aren't listed");
    }
}

#[test]
fn takes_a_key_as_signal_shows_it() {
    let key = "o0".repeat(32);
    let shown = (0..16).map(|_| "#=#=").collect::<Vec<_>>().join(" ");
    for typed in [key.as_str(), &shown, &key.to_uppercase(), &format!("\n{}-{}  ", &key[..10], &key[10..])] {
        assert_eq!(RecoveryKey::parse(typed).unwrap().as_str(), key);
    }
    let bad = |t: &str| RecoveryKey::parse(t).err();
    assert_eq!(bad(""), Some(Refusal::BadKey { len: Some(0) }));
    assert_eq!(bad(&key[1..]), Some(Refusal::BadKey { len: Some(63) }));
    assert_eq!(bad(&format!("{key}a")), Some(Refusal::BadKey { len: Some(65) }));
    assert_eq!(bad(&"é".repeat(64)), Some(Refusal::BadKey { len: None }));
    let k = RecoveryKey::parse(&key).unwrap();
    assert!(!format!("{k:?}").contains("o0"), "never in a log");
}
