//! Each system's place for secrets, behind core's `KeyStore`
//! (docs/design/encryption-at-rest.md, Where the key is). Stores and
//! returns bytes, or says why it can't; every rule and word is core's.
//!
//! | System | Where | Outside it |
//! |---|---|---|
//! | macOS, signed by a team | the login keychain, or where an ad hoc build put it | nothing |
//! | macOS, signed ad hoc | wrapped by the Secure Enclave | the wrapped key, in `keys/` |
//! | iOS | the keychain, this phone only, after its first unlock | nothing |
//! | Android | wrapped by a key in Android Keystore | the wrapped key |
//! | Windows | wrapped by DPAPI | the wrapped key |
//! | Linux | the Secret Service (in a sandbox, the portal) | nothing |
//!
//! Not translated: for the log: people get guild-core-files' at_rest/words.rs.

use guild_core::at_rest::{KeyStore, Trouble};
use std::path::{Path, PathBuf};

#[cfg(any(target_os = "macos", target_os = "ios"))]
pub mod apple;
#[cfg(target_os = "android")]
pub mod android;
#[cfg(windows)]
mod dpapi;
#[cfg(all(target_os = "linux", feature = "secret-service"))]
mod secret_service;

/// This system's, for the account whose files are in `dir` (where it
/// keeps a wrapped key, if that's how it does it).
pub fn system(dir: &Path) -> Box<dyn KeyStore> {
    let keys = dir.join("keys");
    #[cfg(target_os = "macos")]
    return if apple::signed_by_a_team() { Box::new(Since { now: apple::Keychain::login(), before: apple::Enclave::new(keys) }) } else { Box::new(apple::Enclave::new(keys)) };
    #[cfg(target_os = "ios")]
    return {
        let _ = keys;
        Box::new(apple::Keychain::login())
    };
    #[cfg(target_os = "android")]
    return Box::new(android::Wrapped::new(keys));
    #[cfg(windows)]
    return Box::new(dpapi::Dpapi::new(keys));
    #[cfg(all(target_os = "linux", feature = "secret-service"))]
    return {
        let _ = keys;
        Box::new(secret_service::SecretService)
    };
    #[cfg(all(target_os = "linux", not(feature = "secret-service")))]
    {
        let _ = keys;
        Box::new(Nowhere)
    }
}

#[cfg(all(target_os = "linux", not(feature = "secret-service")))]
struct Nowhere;
#[cfg(all(target_os = "linux", not(feature = "secret-service")))]
impl KeyStore for Nowhere {
    fn load(&self, _: &str) -> Result<Option<Vec<u8>>, Trouble> {
        Err(Trouble::NoKeyStore)
    }
    fn store(&self, _: &str, _: &[u8]) -> Result<(), Trouble> {
        Err(Trouble::NoKeyStore)
    }
    fn remove(&self, _: &str) -> Result<(), Trouble> {
        Ok(())
    }
}

/// Where a build keeps secrets now, and where the ones before it did: the
/// day the Mac app gets a team's signature, its accounts' keys are still
/// the ad hoc builds'. One found there is kept in the new place too, and
/// left in the old: that build may be put back.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) struct Since<N, B> {
    pub now: N,
    pub before: B,
}

impl<N: KeyStore, B: KeyStore> KeyStore for Since<N, B> {
    fn load(&self, name: &str) -> Result<Option<Vec<u8>>, Trouble> {
        let now = self.now.load(name);
        if let Ok(Some(_)) = now {
            return now;
        }
        // Whatever the new place says, if the old one has it.
        let Ok(Some(k)) = self.before.load(name) else { return now };
        if now.is_ok() {
            if let Err(t) = self.now.store(name, &k) {
                tracing::warn!("the key stays where an earlier build kept it: {t:?}");
            }
        }
        Ok(Some(k))
    }
    fn store(&self, name: &str, secret: &[u8]) -> Result<(), Trouble> {
        self.now.store(name, secret)
    }
    fn remove(&self, name: &str) -> Result<(), Trouble> {
        self.before.remove(name)?;
        self.now.remove(name)
    }
}

/// Free bytes for us on the disk `path` is on.
#[cfg(unix)]
#[allow(clippy::unnecessary_cast)] // The fields' types differ by system.
pub fn free_space(path: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let p = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut s = std::mem::MaybeUninit::<libc::statvfs>::zeroed();
    // SAFETY: a NUL-terminated path, and room for the answer.
    let s = unsafe { (libc::statvfs(p.as_ptr(), s.as_mut_ptr()) == 0).then(|| s.assume_init())? };
    Some(s.f_bavail as u64 * s.f_frsize as u64)
}

#[cfg(windows)]
pub fn free_space(path: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    let p: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0;
    // SAFETY: a NUL-terminated path, and room for the one answer asked for.
    let ok = unsafe { windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(p.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) };
    (ok != 0).then_some(free)
}

/// Wrapped keys as files, for the systems that wrap rather than keep.
#[cfg_attr(any(target_os = "ios", target_os = "linux"), allow(dead_code))]
pub(crate) struct Files(PathBuf);

#[cfg_attr(any(target_os = "ios", target_os = "linux"), allow(dead_code))]
impl Files {
    fn read(&self, name: &str) -> std::io::Result<Option<Vec<u8>>> {
        match std::fs::read(self.0.join(name)) {
            Ok(b) => Ok(Some(b)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// On the disk before it returns: messages may come to depend on it.
    fn write(&self, name: &str, bytes: &[u8]) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.0)?;
        #[cfg(unix)]
        std::fs::set_permissions(&self.0, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
        guild_core::at_rest::Vault::plain().write_synced(self.0.join(name), bytes)
    }

    fn remove(&self, name: &str) -> std::io::Result<()> {
        match std::fs::remove_file(self.0.join(name)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

#[cfg_attr(any(target_os = "ios", target_os = "linux"), allow(dead_code))]
pub(crate) fn failed(e: impl std::fmt::Display) -> Trouble {
    Trouble::Failed(e.to_string())
}

/// What every key store has to do, for each one's tests and the phones'
/// self-test: keep bytes, give them back, tell none from some, forget.
#[doc(hidden)]
pub fn try_out(k: &dyn KeyStore) -> Result<(), String> {
    let name = "store-key-test-0000";
    let step = |what: &str, ok: bool| if ok { Ok(()) } else { Err(what.to_string()) };
    let e = |t| format!("{t:?}");
    k.remove(name).map_err(e)?;
    step("none is none", k.load(name).map_err(e)?.is_none())?;
    k.store(name, &[7; 32]).map_err(e)?;
    step("what was kept", k.load(name).map_err(e)?.as_deref() == Some(&[7; 32][..]))?;
    k.store(name, &[8; 32]).map_err(e)?;
    step("replaced", k.load(name).map_err(e)?.as_deref() == Some(&[8; 32][..]))?;
    step("another name", k.load("store-key-test-0001").map_err(e)?.is_none())?;
    k.remove(name).map_err(e)?;
    k.remove(name).map_err(e)?;
    step("forgotten", k.load(name).map_err(e)?.is_none())
}

#[cfg(test)]
mod tests {
    use super::{KeyStore, Since, Trouble};
    use std::collections::HashMap;
    use std::sync::Mutex;

    /// A key store in memory, that can be made to refuse.
    #[derive(Default)]
    struct Kept(Mutex<HashMap<String, Vec<u8>>>, Mutex<Option<Trouble>>);
    impl Kept {
        fn ok(&self) -> Result<(), Trouble> {
            self.1.lock().unwrap().clone().map_or(Ok(()), Err)
        }
        fn has(&self, n: &str) -> bool {
            self.0.lock().unwrap().contains_key(n)
        }
    }
    impl KeyStore for Kept {
        fn load(&self, n: &str) -> Result<Option<Vec<u8>>, Trouble> {
            self.ok()?;
            Ok(self.0.lock().unwrap().get(n).cloned())
        }
        fn store(&self, n: &str, b: &[u8]) -> Result<(), Trouble> {
            self.ok()?;
            self.0.lock().unwrap().insert(n.into(), b.into());
            Ok(())
        }
        fn remove(&self, n: &str) -> Result<(), Trouble> {
            self.0.lock().unwrap().remove(n);
            Ok(())
        }
    }

    /// The first build signed by a team opens what the ad hoc ones
    /// encrypted, and that one still can.
    #[test]
    fn an_earlier_builds_key_is_found_and_left_there() {
        let k = Since { now: Kept::default(), before: Kept::default() };
        crate::try_out(&k).unwrap();
        k.before.store("a", b"made up").unwrap();
        // The keychain refuses today: the key's still to be had.
        *k.now.1.lock().unwrap() = Some(Trouble::Refused);
        assert_eq!(k.load("a").unwrap().unwrap(), b"made up");
        assert_eq!(k.load("b"), Err(Trouble::Refused), "one that isn't there either");
        *k.now.1.lock().unwrap() = None;
        assert_eq!(k.load("a").unwrap().unwrap(), b"made up");
        assert!(k.now.has("a") && k.before.has("a"));
        k.before.0.lock().unwrap().clear();
        assert_eq!(k.load("a").unwrap().unwrap(), b"made up");
        // A new one is the new place's alone.
        k.store("c", b"new").unwrap();
        assert!(k.now.has("c") && !k.before.has("c"));
    }

    #[test]
    fn free_space_is_something() {
        assert!(super::free_space(&std::env::temp_dir()).unwrap() > 0);
        assert_eq!(super::free_space(std::path::Path::new("/nowhere/at/all")), None);
    }
}
