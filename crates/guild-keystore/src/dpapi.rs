//! Windows: DPAPI wraps the key for this person on this computer, and the
//! wrapped key is a file. What Signal Desktop's safeStorage does there.
//!
//! Not translated: for the log: people get guild-core-files' at_rest/words.rs.

use crate::{failed, Files};
use guild_core::at_rest::{KeyStore, Trouble};
use std::path::PathBuf;
use windows_sys::Win32::Foundation::{GetLastError, LocalFree};
use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};

/// Mixed in, so another program's DPAPI data isn't taken for ours.
const OURS: &[u8] = b"sigcord messages";

pub struct Dpapi(Files);

impl Dpapi {
    pub fn new(dir: PathBuf) -> Dpapi {
        Dpapi(Files(dir))
    }
}

fn blob(b: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB { cbData: b.len() as u32, pbData: b.as_ptr().cast_mut() }
}

fn call(data: &[u8], wrap: bool) -> Result<Vec<u8>, u32> {
    let (data, ours) = (blob(data), blob(OURS));
    let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
    let (none, void) = (std::ptr::null_mut(), std::ptr::null());
    // SAFETY: both blobs outlive the call and are only read; `out` is
    // Windows' to fill and ours to free.
    unsafe {
        let ok = if wrap {
            CryptProtectData(&data, std::ptr::null(), &ours, void, std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        } else {
            CryptUnprotectData(&data, none, &ours, void, std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        };
        if ok == 0 {
            return Err(GetLastError());
        }
        let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData.cast());
        Ok(bytes)
    }
}

impl KeyStore for Dpapi {
    fn load(&self, name: &str) -> Result<Option<Vec<u8>>, Trouble> {
        let Some(f) = self.0.read(&format!("{name}.dpapi"))? else { return Ok(None) };
        call(&f, false).map(Some).map_err(|e| match e {
            // NTE_BAD_KEY_STATE, ERROR_INVALID_DATA: another person's or
            // another computer's, or the password was reset from outside.
            0x8009_000B | 13 => Trouble::Missing,
            e => failed(format!("DPAPI: {e:#x}")),
        })
    }
    fn store(&self, name: &str, secret: &[u8]) -> Result<(), Trouble> {
        let f = call(secret, true).map_err(|e| failed(format!("DPAPI: {e:#x}")))?;
        Ok(self.0.write(&format!("{name}.dpapi"), &f)?)
    }
    fn remove(&self, name: &str) -> Result<(), Trouble> {
        Ok(self.0.remove(&format!("{name}.dpapi"))?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpapi_keeps_a_secret_in_a_folder() {
        let d = std::env::temp_dir().join(format!("sg-dpapi-{}", std::process::id()));
        let k = Dpapi::new(d.join("keys"));
        crate::try_out(&k).unwrap();
        k.store("a", b"made up").unwrap();
        let f = d.join("keys/a.dpapi");
        let good = std::fs::read(&f).unwrap();
        assert!(!good.windows(7).any(|w| w == b"made up"));
        let mut bent = good.clone();
        *bent.last_mut().unwrap() ^= 1;
        for bad in [bent, good[..20].to_vec(), vec![]] {
            std::fs::write(&f, bad).unwrap();
            assert!(k.load("a").is_err());
        }
        std::fs::remove_dir_all(&d).unwrap();
    }
}
