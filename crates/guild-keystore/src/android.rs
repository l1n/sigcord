//! Android: a key in Android Keystore, which never leaves the phone's
//! secure hardware, wraps ours (Keys.kt); the wrapped key is a file. What
//! Signal-Android's KeyStoreHelper does.
//!
//! Not translated: for the log: people get guild-core-files' at_rest/words.rs.

use crate::{failed, Files};
use guild_core::at_rest::{KeyStore, Trouble};
use jni::objects::{JByteArray, JClass, JObject, JValue};
use jni::refs::Global;
use jni::{jni_sig, jni_str, Env, JavaVM};
use std::path::PathBuf;
use std::sync::OnceLock;

/// Keys.kt's class: found once, on a thread that can see the app's own.
static KEYS: OnceLock<(JavaVM, Global<JClass<'static>>)> = OnceLock::new();

/// Called from Kotlin before anything opens (guild-ffi's Keys_nativeInit).
pub fn init(env: &mut Env, class: &JClass) -> jni::errors::Result<()> {
    let _ = KEYS.set((env.get_java_vm()?, env.new_global_ref(class)?));
    Ok(())
}

pub struct Wrapped(Files);

impl Wrapped {
    pub fn new(dir: PathBuf) -> Wrapped {
        Wrapped(Files(dir))
    }
}

/// Keys.kt answers a byte saying how it went, then the bytes. Each name has
/// a key of its own there, so making a new one never touches another's.
fn call(what: &jni::strings::JNIStr, name: &str, data: &[u8]) -> Result<Vec<u8>, Trouble> {
    let (vm, class) = KEYS.get().ok_or(Trouble::NoKeyStore)?;
    let out = vm
        .attach_current_thread(|env| -> jni::errors::Result<Vec<u8>> {
            let name = JObject::from(env.new_string(name)?);
            let data = JObject::from(env.byte_array_from_slice(data)?);
            let r = env.call_static_method(class, what, jni_sig!("(Ljava/lang/String;[B)[B"), &[JValue::Object(&name), JValue::Object(&data)])?.l()?;
            let r = env.cast_local::<JByteArray>(r)?;
            env.convert_byte_array(&r)
        })
        .map_err(|e| failed(format!("Keys.kt: {e}")))?;
    match out.split_first() {
        Some((0, b)) => Ok(b.to_vec()),
        Some((1, _)) => Err(Trouble::Locked),
        Some((2, _)) => Err(Trouble::Missing),
        Some((_, why)) => Err(failed(format!("Android Keystore: {}", String::from_utf8_lossy(why)))),
        None => Err(failed("Android Keystore gave no answer")),
    }
}

impl KeyStore for Wrapped {
    fn load(&self, name: &str) -> Result<Option<Vec<u8>>, Trouble> {
        self.0.read(&format!("{name}.wrapped"))?.map(|f| call(jni_str!("unwrap"), name, &f)).transpose()
    }
    fn store(&self, name: &str, secret: &[u8]) -> Result<(), Trouble> {
        Ok(self.0.write(&format!("{name}.wrapped"), &call(jni_str!("wrap"), name, secret)?)?)
    }
    fn remove(&self, name: &str) -> Result<(), Trouble> {
        self.0.remove(&format!("{name}.wrapped"))?;
        call(jni_str!("forget"), name, &[]).map(|_| ())
    }
}
