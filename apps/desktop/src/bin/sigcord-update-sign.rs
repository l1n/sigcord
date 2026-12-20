//! Signs a Mac update's zip for the update group. `publish-update.sh` runs
//! it; it reads files and prints lines, and never sends anything.
//!
//! ```text
//! sigcord-update-sign ZIP     prints key=, public=, trusted=, sig=
//! sigcord-update-sign --public  prints key= and public= only
//! ```
//!
//! The private key is `$SIGCORD_UPDATE_KEY`, else
//! `~/.config/sigcord/update-ed25519`, made (mode 600) if it isn't there.
//! `trusted=yes` when it matches the public key this build was made with
//! (`apps/desktop/update-key.pub`), which is the key the apps built
//! alongside it will check their next update against.

#[allow(dead_code)]
#[path = "../updates/key.rs"]
mod key;

use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let zip = match args.as_slice() {
        [flag] if flag == "--public" => None,
        [zip] if !zip.starts_with('-') => Some(PathBuf::from(zip)),
        _ => {
            eprintln!("usage: sigcord-update-sign ZIP | --public");
            std::process::exit(2);
        }
    };
    let path = std::env::var_os("SIGCORD_UPDATE_KEY")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default().join(".config/sigcord/update-ed25519"));
    let (sk, new) = key::load_or_create(&path).unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(1);
    });
    let public = key::encode(sk.verifying_key().as_bytes());
    println!("key={}{}", path.display(), if new { " (new)" } else { "" });
    println!("public={public}");
    let Some(zip) = zip else { return };
    let trusted = matches!(key::embedded(), Ok(Some(k)) if k == sk.verifying_key());
    println!("trusted={}", if trusted { "yes" } else { "no" });
    let data = std::fs::read(&zip).unwrap_or_else(|e| {
        eprintln!("{}: {e}", zip.display());
        std::process::exit(1);
    });
    let sig = key::sign(&sk, &data);
    // Check it as the app will, before anyone posts it.
    if let Err(e) = key::verify(&sk.verifying_key(), &data, &sig) {
        eprintln!("the signature doesn't verify: {e}");
        std::process::exit(1);
    }
    println!("sig={}", key::encode(&sig));
}
