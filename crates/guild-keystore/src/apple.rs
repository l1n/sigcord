//! The keychain, and the Secure Enclave for a Mac app signed ad hoc.
//!
//! A login keychain item belongs to the code that made it. Signed ad hoc,
//! code is its exact bytes, so each update would be a stranger and macOS
//! would ask for the login password (tried: encryption-at-rest.md, The Mac
//! and its signature). The Enclave wraps for any app of this user on this
//! Mac: no question, and the wrapped key is no use on any other machine.
//!
//! Not translated: for the log: people get guild-core-files' at_rest/words.rs.

#![allow(non_upper_case_globals)] // Security's own names, in patterns.

use crate::failed;
use core_foundation::base::{CFType, CFTypeRef, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::data::CFData;
use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
use core_foundation::string::{CFString, CFStringRef};
use guild_core::at_rest::{KeyStore, Trouble};
use security_framework_sys::{access_control::*, base::*, item::*, keychain_item::*};

const SERVICE: &str = "sigcord messages";

const NO_SUCH_KEYCHAIN: OSStatus = -25294;
const NOT_AVAILABLE: OSStatus = -25291;
const NO_DEFAULT: OSStatus = -25307;
const AUTH_FAILED: OSStatus = -25293;
const CANCELED: OSStatus = -128;
const NO_INTERACTION: OSStatus = -25308;
type OSStatus = i32;

fn trouble(s: OSStatus) -> Trouble {
    match s {
        NOT_AVAILABLE | NO_DEFAULT | NO_SUCH_KEYCHAIN => Trouble::NoKeyStore,
        // A locked keychain with no way to ask, and an iPhone before its
        // first unlock.
        NO_INTERACTION => Trouble::Locked,
        AUTH_FAILED | CANCELED => Trouble::Refused,
        s => Trouble::Failed(format!("keychain: {s}")),
    }
}

fn s(r: CFStringRef) -> CFString {
    // SAFETY: Security's constants, which live as long as the process.
    unsafe { CFString::wrap_under_get_rule(r) }
}

fn dict(pairs: &[(CFString, CFType)]) -> CFDictionary<CFString, CFType> {
    CFDictionary::from_CFType_pairs(pairs)
}

/// A generic password per secret.
pub struct Keychain {
    /// macOS: this keychain and no other (tests).
    #[cfg(target_os = "macos")]
    only: Option<CFType>,
}

// SAFETY: a CFType we only hand to Security, which locks for itself.
unsafe impl Send for Keychain {}
unsafe impl Sync for Keychain {}

impl Keychain {
    /// The person's own: the Mac's login keychain, the app's on an iPhone.
    pub fn login() -> Keychain {
        Keychain {
            #[cfg(target_os = "macos")]
            only: None,
        }
    }

    /// A Mac answers a locked keychain it can't ask about as it does a
    /// refusal: look which it is.
    fn why(&self, e: OSStatus) -> Trouble {
        #[cfg(target_os = "macos")]
        if e == AUTH_FAILED {
            let mut state = 0;
            let k = self.only.as_ref().map_or(std::ptr::null(), |k| k.as_CFTypeRef());
            // SAFETY: our keychain, or none for the person's default one.
            if unsafe { SecKeychainGetStatus(k, &mut state) } == 0 && state & 1 == 0 {
                return Trouble::Locked;
            }
        }
        trouble(e)
    }

    fn item(&self, name: &str, adding: bool) -> Vec<(CFString, CFType)> {
        // SAFETY: constants.
        let mut q = unsafe {
            vec![
                (s(kSecClass), s(kSecClassGenericPassword).as_CFType()),
                (s(kSecAttrService), CFString::new(SERVICE).as_CFType()),
                (s(kSecAttrAccount), CFString::new(name).as_CFType()),
            ]
        };
        #[cfg(target_os = "macos")]
        if let Some(k) = &self.only {
            // SAFETY: constants.
            q.push(if adding { (s(unsafe { kSecUseKeychain }), k.clone()) } else { (s(unsafe { kSecMatchSearchList }), core_foundation::array::CFArray::from_CFTypes(std::slice::from_ref(k)).as_CFType()) });
        }
        #[cfg(target_os = "ios")]
        if adding {
            // Not in a backup restored to another phone, and there when
            // iOS starts us in the background, once unlocked since boot.
            q.push((s(unsafe { kSecAttrAccessible }), s(unsafe { kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly }).as_CFType()));
        }
        let _ = (&mut q, adding);
        q
    }
}

#[cfg(target_os = "macos")]
extern "C" {
    static kSecMatchSearchList: CFStringRef;
    fn SecKeychainGetStatus(k: CFTypeRef, out: *mut u32) -> OSStatus;
}
#[cfg(target_os = "ios")]
extern "C" {
    static kSecAttrAccessible: CFStringRef;
}

impl KeyStore for Keychain {
    fn load(&self, name: &str) -> Result<Option<Vec<u8>>, Trouble> {
        let mut q = self.item(name, false);
        q.push((s(unsafe { kSecReturnData }), CFBoolean::true_value().as_CFType()));
        let mut out: CFTypeRef = std::ptr::null();
        // SAFETY: a dictionary that outlives the call, and room for the answer.
        match unsafe { SecItemCopyMatching(dict(&q).as_concrete_TypeRef(), &mut out) } {
            errSecSuccess if !out.is_null() => {
                // SAFETY: one item's data was asked for, and is ours to free.
                let d = unsafe { CFData::wrap_under_create_rule(out.cast()) };
                Ok(Some(d.bytes().to_vec()))
            }
            errSecSuccess | errSecItemNotFound => Ok(None),
            e => Err(self.why(e)),
        }
    }

    fn store(&self, name: &str, secret: &[u8]) -> Result<(), Trouble> {
        self.remove(name)?;
        let mut q = self.item(name, true);
        q.push((s(unsafe { kSecValueData }), CFData::from_buffer(secret).as_CFType()));
        // SAFETY: a dictionary that outlives the call; no answer wanted.
        match unsafe { SecItemAdd(dict(&q).as_concrete_TypeRef(), std::ptr::null_mut()) } {
            errSecSuccess => Ok(()),
            e => Err(self.why(e)),
        }
    }

    fn remove(&self, name: &str) -> Result<(), Trouble> {
        // SAFETY: a dictionary that outlives the call.
        match unsafe { SecItemDelete(dict(&self.item(name, false)).as_concrete_TypeRef()) } {
            errSecSuccess | errSecItemNotFound => Ok(()),
            e => Err(self.why(e)),
        }
    }
}

/// Whether Apple issued the certificate this app is signed with: a team's,
/// the same from build to build. Ad hoc has none.
#[cfg(target_os = "macos")]
pub fn signed_by_a_team() -> bool {
    use security_framework_sys::code_signing::*;
    let mut code: SecCodeRef = std::ptr::null_mut();
    let mut req: SecRequirementRef = std::ptr::null_mut();
    // SAFETY: out-pointers to our own locals, freed by the wrappers.
    unsafe {
        if SecCodeCopySelf(0, &mut code) != 0 {
            return false;
        }
        let _code = CFType::wrap_under_create_rule(code as CFTypeRef);
        if SecRequirementCreateWithString(CFString::new("anchor apple generic").as_concrete_TypeRef(), 0, &mut req) != 0 {
            return false;
        }
        let _req = CFType::wrap_under_create_rule(req as CFTypeRef);
        SecCodeCheckValidity(code, 0, req) == 0
    }
}

#[cfg(target_os = "macos")]
pub use enclave::Enclave;

#[cfg(target_os = "macos")]
mod enclave {
    use super::*;
    use crate::Files;
    use core_foundation::error::{CFError, CFErrorRef};
    use core_foundation::number::CFNumber;
    use security_framework_sys::key::*;
    use std::path::PathBuf;

    /// Secrets wrapped by a key the Secure Enclave made for each and never
    /// gives out: `<name>.enclave` holds the Enclave's own sealed handle to
    /// that key, and the secret encrypted to it.
    pub struct Enclave(Files);

    /// The handle's attribute (kSecAttrTokenOID): Security gives and takes
    /// it but its public headers don't name it. CryptoKit's
    /// `dataRepresentation` is the same bytes.
    const HANDLE: &str = "toid";

    fn why(e: CFErrorRef) -> Trouble {
        if e.is_null() {
            return failed("Secure Enclave: no reason given");
        }
        // SAFETY: an error Security handed us to free.
        let e = unsafe { CFError::wrap_under_create_rule(e) };
        match e.code() as i32 {
            NO_INTERACTION => Trouble::Locked,
            _ => failed(format!("Secure Enclave: {} {}", e.domain(), e.code())),
        }
    }

    fn kind() -> Vec<(CFString, CFType)> {
        // SAFETY: constants.
        unsafe {
            vec![
                (s(kSecAttrKeyType), s(kSecAttrKeyTypeECSECPrimeRandom).as_CFType()),
                (s(kSecAttrKeySizeInBits), CFNumber::from(256).as_CFType()),
                (s(kSecAttrTokenID), s(kSecAttrTokenIDSecureEnclave).as_CFType()),
            ]
        }
    }

    const HOW: Algorithm = Algorithm::ECIESEncryptionCofactorVariableIVX963SHA256AESGCM;

    impl Enclave {
        pub fn new(dir: PathBuf) -> Enclave {
            Enclave(Files(dir))
        }

        fn wrap(secret: &[u8]) -> Result<Vec<u8>, Trouble> {
            let mut e: CFErrorRef = std::ptr::null_mut();
            // SAFETY throughout: arguments outlive each call, and what a
            // Create or Copy returns is checked, then owned by a wrapper.
            unsafe {
                let access = SecAccessControlCreateWithFlags(std::ptr::null(), kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly.cast(), 1 << 30, &mut e);
                if access.is_null() {
                    return Err(why(e));
                }
                let access = CFType::wrap_under_create_rule(access as CFTypeRef);
                let private = dict(&[(s(kSecAttrIsPermanent), CFBoolean::false_value().as_CFType()), (s(kSecAttrAccessControl), access)]);
                let mut q = kind();
                q.push((s(kSecPrivateKeyAttrs), private.as_CFType()));
                let key = SecKeyCreateRandomKey(dict(&q).as_concrete_TypeRef(), &mut e);
                if key.is_null() {
                    return Err(why(e));
                }
                let _key = CFType::wrap_under_create_rule(key as CFTypeRef);
                let attrs = SecKeyCopyAttributes(key);
                if attrs.is_null() {
                    return Err(failed("Secure Enclave: a key with no attributes"));
                }
                let attrs: CFDictionary<CFString, CFType> = CFDictionary::wrap_under_create_rule(attrs as CFDictionaryRef);
                let handle = attrs.find(CFString::new(HANDLE)).and_then(|h| h.downcast::<CFData>()).ok_or_else(|| failed("Secure Enclave: a key with no handle"))?;
                let public = SecKeyCopyPublicKey(key);
                if public.is_null() {
                    return Err(failed("Secure Enclave: no public key"));
                }
                let _public = CFType::wrap_under_create_rule(public as CFTypeRef);
                let sealed = SecKeyCreateEncryptedData(public, HOW.into(), CFData::from_buffer(secret).as_concrete_TypeRef(), &mut e);
                if sealed.is_null() {
                    return Err(why(e));
                }
                let sealed = CFData::wrap_under_create_rule(sealed);
                Ok([&(handle.len() as u32).to_le_bytes()[..], handle.bytes(), sealed.bytes()].concat())
            }
        }

        fn unwrap(file: &[u8]) -> Result<Vec<u8>, Trouble> {
            let cut = || failed("the wrapped key's file is damaged");
            let n = u32::from_le_bytes(file.get(..4).ok_or_else(cut)?.try_into().expect("4")) as usize;
            let (handle, sealed) = file[4..].split_at_checked(n).ok_or_else(cut)?;
            let mut e: CFErrorRef = std::ptr::null_mut();
            // SAFETY: as in `wrap`.
            unsafe {
                let mut q = kind();
                q.push((s(kSecAttrKeyClass), s(kSecAttrKeyClassPrivate).as_CFType()));
                q.push((CFString::new(HANDLE), CFData::from_buffer(handle).as_CFType()));
                let key = SecKeyCreateWithData(CFData::from_buffer(&[]).as_concrete_TypeRef(), dict(&q).as_concrete_TypeRef(), &mut e);
                if key.is_null() {
                    // Not this Mac's handle: these files came from another.
                    tracing::warn!("{:?}", why(e));
                    return Err(Trouble::Missing);
                }
                let _key = CFType::wrap_under_create_rule(key as CFTypeRef);
                let plain = SecKeyCreateDecryptedData(key, HOW.into(), CFData::from_buffer(sealed).as_concrete_TypeRef(), &mut e);
                if plain.is_null() {
                    return Err(why(e));
                }
                Ok(CFData::wrap_under_create_rule(plain).bytes().to_vec())
            }
        }
    }

    impl KeyStore for Enclave {
        fn load(&self, name: &str) -> Result<Option<Vec<u8>>, Trouble> {
            self.0.read(&format!("{name}.enclave"))?.map(|f| Enclave::unwrap(&f)).transpose()
        }
        fn store(&self, name: &str, secret: &[u8]) -> Result<(), Trouble> {
            Ok(self.0.write(&format!("{name}.enclave"), &Enclave::wrap(secret)?)?)
        }
        fn remove(&self, name: &str) -> Result<(), Trouble> {
            Ok(self.0.remove(&format!("{name}.enclave"))?)
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use std::ffi::{c_void, CString};
    use std::path::PathBuf;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sg-keystore-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Makes nothing in any keychain. A Mac without an Enclave (a virtual
    /// one) says so.
    #[test]
    fn the_enclave_keeps_a_secret_in_a_folder() {
        let d = tmp("enclave");
        let k = Enclave::new(d.join("keys"));
        match crate::try_out(&k) {
            Err(e) if e.contains("Secure Enclave") => return eprintln!("no Secure Enclave here: {e}"),
            r => r.unwrap(),
        }
        k.store("a", b"made up").unwrap();
        let f = d.join("keys/a.enclave");
        let good = std::fs::read(&f).unwrap();
        assert!(!good.windows(7).any(|w| w == b"made up"));
        // Bent or cut: a reason, never other bytes.
        for bad in [good[..3].to_vec(), good[..40].to_vec(), { let mut b = good.clone(); *b.last_mut().unwrap() ^= 1; b }, { let mut b = good.clone(); b[60] ^= 1; b }] {
            std::fs::write(&f, bad).unwrap();
            assert!(k.load("a").is_err());
        }
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn tests_are_signed_ad_hoc() {
        assert!(!signed_by_a_team());
    }

    extern "C" {
        fn SecKeychainSetUserInteractionAllowed(on: u8) -> OSStatus;
        fn SecKeychainCreate(path: *const i8, len: u32, pass: *const c_void, prompt: u8, access: *const c_void, out: *mut CFTypeRef) -> OSStatus;
        fn SecKeychainLock(k: CFTypeRef) -> OSStatus;
        fn SecKeychainDelete(k: CFTypeRef) -> OSStatus;
    }

    /// A keychain of its own, in a process whose HOME is a temporary
    /// folder: making one adds it to the person's list of keychains, which
    /// is kept under HOME, and theirs is never touched. No question can be
    /// shown.
    #[test]
    fn a_keychain_keeps_a_secret() {
        let home = tmp("home");
        std::fs::create_dir_all(home.join("Library/Preferences")).unwrap();
        std::fs::create_dir_all(home.join("Library/Keychains")).unwrap();
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "--ignored", "--nocapture", "apple::tests::in_a_keychain_of_its_own"])
            .env("HOME", &home)
            .env("CFFIXED_USER_HOME", &home)
            .env("SG_TEST_KEYCHAIN", home.join("Library/Keychains/test.keychain-db"))
            .output()
            .unwrap();
        assert!(out.status.success(), "{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(String::from_utf8_lossy(&out.stdout).contains("1 passed"));
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    #[ignore = "a_keychain_keeps_a_secret runs it"]
    fn in_a_keychain_of_its_own() {
        let Some(path) = std::env::var_os("SG_TEST_KEYCHAIN") else { return };
        let path = CString::new(path.into_string().unwrap()).unwrap();
        let mut k: CFTypeRef = std::ptr::null();
        // SAFETY: our own strings and out-pointer.
        let k = unsafe {
            assert_eq!(SecKeychainSetUserInteractionAllowed(0), 0);
            assert_eq!(SecKeychainCreate(path.as_ptr(), 4, c"test".as_ptr().cast(), 0, std::ptr::null(), &mut k), 0);
            CFType::wrap_under_create_rule(k)
        };
        let kc = Keychain { only: Some(k.clone()) };
        let tried = crate::try_out(&kc);
        kc.store("a", b"made up").unwrap();
        // What an ad hoc build wrapped in the Enclave, as one signed by a
        // team finds it: `system`'s two, but for the keychain.
        let dir = PathBuf::from(std::env::var_os("HOME").unwrap()).join("keys");
        let before = Enclave::new(dir.clone());
        let moved = match before.store("b", b"an earlier build's") {
            Err(e) => Err(format!("no Secure Enclave here: {e:?}")),
            Ok(()) => {
                let both = crate::Since { now: Keychain { only: Some(k.clone()) }, before };
                let found = both.load("b");
                std::fs::remove_dir_all(&dir).unwrap();
                Ok((found, both.load("b")))
            }
        };
        // Locked, with nobody to ask.
        // SAFETY: the keychain above.
        assert_eq!(unsafe { SecKeychainLock(k.as_CFTypeRef()) }, 0);
        let locked = kc.load("a");
        // SAFETY: the same.
        assert_eq!(unsafe { SecKeychainDelete(k.as_CFTypeRef()) }, 0);
        tried.unwrap();
        assert_eq!(locked, Err(Trouble::Locked));
        match moved {
            Err(e) => eprintln!("{e}"),
            Ok(found) => assert_eq!(found, (Ok(Some(b"an earlier build's".to_vec())), Ok(Some(b"an earlier build's".to_vec())))),
        }
    }
}
