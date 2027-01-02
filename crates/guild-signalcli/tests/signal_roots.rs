//! Signal's root certificates are in five lists, as each system loads its own
//! (crates/guild-calls/certs/README.md). Every list must have them all: one
//! that lacks the root Signal's servers use next can't connect any more.

use rustls::pki_types::{pem::PemObject, CertificateDer};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

// From this crate's folder, so that ./dev test-changed follows them.
const ROOTS: &str = "../../crates/guild-calls/certs/signal";
const VENDORED: &str = "../../third_party/presage/libsignal-service/certs";

/// Asked as it runs: a worktree's cache may have been built in another.
fn at(path: &str) -> PathBuf {
    Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join(path)
}

fn read(path: &str) -> String {
    std::fs::read_to_string(at(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// The roots kept in `dir`, without `.pem`.
fn files(dir: &str) -> BTreeSet<String> {
    let all = std::fs::read_dir(at(dir)).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap());
    all.filter_map(|f| f.strip_suffix(".pem").map(String::from)).collect()
}

/// The roots `text` names.
fn named(text: &str) -> BTreeSet<String> {
    let words = text.split(|c: char| !c.is_ascii_alphanumeric() && c != '-');
    words.filter(|w| w.starts_with("signal-root-ca-")).map(String::from).collect()
}

#[test]
fn every_list_has_every_root() {
    let roots = files(ROOTS);
    assert!(roots.len() >= 3, "{roots:?}");
    assert_eq!(files(VENDORED), roots, "{VENDORED}");
    for name in &roots {
        assert_eq!(read(&format!("{VENDORED}/{name}.pem")), read(&format!("{ROOTS}/{name}.pem")), "{name}");
    }
    for list in [
        "../../third_party/presage/libsignal-service/src/configuration.rs",
        "../../crates/guild-calls/src/tls.rs",
        "../../crates/guild-signalcli/src/uploads/servers.rs",
        "../../mobile/app/android/app/src/main/kotlin/org/signalguilds/signal_guilds/SignalTls.kt",
        "../../mobile/app/ios/Runner/SignalTls.swift",
        "../../crates/guild-calls/certs/README.md",
    ] {
        assert_eq!(named(&read(list)), roots, "{list}");
    }
}

/// Android takes the folder as it is; the iPhone's project names each file,
/// and has it in the app only as one of the Runner's resources.
#[test]
fn the_phones_apps_carry_every_root() {
    assert!(read("../../mobile/app/android/app/build.gradle").contains(&format!("assets.srcDir(\"../../{ROOTS}\")")));
    let project = read("../../mobile/app/ios/Runner.xcodeproj/project.pbxproj");
    for name in files(ROOTS) {
        assert_eq!(project.matches(&format!("path = \"../{ROOTS}/{name}.pem\"")).count(), 1, "{name}");
        // Where it's made one, and in the target's list of them.
        assert_eq!(project.matches(&format!("/* {name}.pem in Resources */")).count(), 2, "{name}");
    }
}

/// The README's table, by which a person checks a file against Signal's.
#[test]
fn the_readme_has_each_roots_fingerprint() {
    let readme = read("../../crates/guild-calls/certs/README.md");
    for name in files(ROOTS) {
        let der = CertificateDer::from_pem_slice(read(&format!("{ROOTS}/{name}.pem")).as_bytes()).unwrap();
        let hex: Vec<String> = Sha256::digest(&der).iter().map(|b| format!("{b:02X}")).collect();
        let row = readme.lines().find(|l| l.contains(&format!("`{name}.pem`"))).unwrap();
        assert!(row.contains(&hex.join(":")), "{name}");
    }
}
