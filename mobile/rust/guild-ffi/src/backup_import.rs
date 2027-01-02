//! Importing Signal's own on-device backup (guild_core::backup_import), for
//! the phone. How it goes on is the history card's (history_card.rs).
//!
//! ```text
//! backup_import_words → {title, about, how, choose, …}
//! import_backup {folder, key?} → null once it's under way, or
//!                {title, detail, needs_key}: why not
//! stop_import → null
//! ```
//!
//! `folder` is a path, or on Android the `content://` address of a document
//! tree, which BackupFolder.kt lists and opens for us.

use crate::Session;
use guild_core::backup_import::{DiskFolder, Folder, WORDS};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    BackupImportWords,
    ImportBackup {
        folder: String,
        #[serde(default)]
        key: Option<String>,
    },
    StopImport,
}

/// One of these requests, answered; None for every other method.
pub(crate) fn route(s: &Arc<Session>, request: &str) -> Option<String> {
    let head: Value = serde_json::from_str(request).ok()?;
    if !matches!(head.get("method")?.as_str()?, "backup_import_words" | "import_backup" | "stop_import") {
        return None;
    }
    // Not serde's own words: they could quote the request, key and all.
    // Not translated: the app's own mistake.
    let req = serde_json::from_str(request).map_err(|_| anyhow::anyhow!("not a request about backups"));
    Some(match req.and_then(|r| handle(s, r)) {
        Ok(v) => json!({"ok": v}).to_string(),
        Err(e) => json!({"err": format!("{e:#}")}).to_string(),
    })
}

fn handle(s: &Arc<Session>, req: Req) -> anyhow::Result<Value> {
    Ok(match req {
        Req::BackupImportWords => serde_json::to_value(WORDS)?,
        Req::ImportBackup { folder, key } => {
            let c = s.client()?;
            match s.rt.block_on(c.import_backup(folder_at(folder), key.as_deref(), guild_keystore::free_space)) {
                Ok(()) => Value::Null,
                Err(why) => why.json(),
            }
        }
        Req::StopImport => {
            s.client()?.stop_import();
            Value::Null
        }
    })
}

fn folder_at(at: String) -> Arc<dyn Folder> {
    #[cfg(target_os = "android")]
    if at.starts_with("content://") {
        return Arc::new(android::Tree(at));
    }
    Arc::new(DiskFolder::new(at))
}

/// Android gives a folder as a document tree, not a path. BackupFolder.kt
/// lists it and opens its files; it decides nothing.
#[cfg(target_os = "android")]
// Not translated: for the log; people get backup_import's own refusals.
mod android {
    use guild_core::backup_import::{Entry, Folder};
    use jni::objects::{JClass, JObject, JString, JValue};
    use jni::refs::Global;
    use jni::{jni_sig, jni_str, EnvUnowned, JavaVM};
    use std::io::{self, Read};
    use std::os::fd::FromRawFd as _;
    use std::sync::OnceLock;

    static CLASS: OnceLock<(JavaVM, Global<JClass<'static>>)> = OnceLock::new();

    #[no_mangle]
    pub extern "system" fn Java_org_signalguilds_signal_1guilds_BackupFolder_nativeInit<'l>(mut env: EnvUnowned<'l>, class: JClass<'l>) {
        env.with_env(|env| -> jni::errors::Result<()> {
            let _ = CLASS.set((env.get_java_vm()?, env.new_global_ref(class)?));
            Ok(())
        })
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
    }

    pub struct Tree(pub String);

    fn failed(e: impl std::fmt::Display) -> io::Error {
        io::Error::other(format!("BackupFolder.kt: {e}"))
    }

    /// Android's providers name things; a slash there would be a step into
    /// another folder here.
    fn path(names: &[&str]) -> io::Result<String> {
        if names.iter().any(|n| n.is_empty() || n.contains(['/', '\0'])) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Ok(names.join("/"))
    }

    impl Folder for Tree {
        fn list(&self, dir: &[&str]) -> io::Result<Vec<Entry>> {
            let (vm, class) = CLASS.get().ok_or_else(|| failed("not ready"))?;
            let dir = path(dir)?;
            let got = vm
                .attach_current_thread(|env| -> jni::errors::Result<Option<String>> {
                    let (tree, dir) = (JObject::from(env.new_string(&self.0)?), JObject::from(env.new_string(&dir)?));
                    let r = env.call_static_method(class, jni_str!("list"), jni_sig!("(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;"), &[JValue::Object(&tree), JValue::Object(&dir)])?.l()?;
                    if r.is_null() {
                        return Ok(None);
                    }
                    Ok(Some(env.cast_local::<JString>(r)?.try_to_string(env)?))
                })
                .map_err(failed)?
                .ok_or_else(|| failed("couldn't list it"))?;
            // A line each: "d" or "f", its size, its name.
            let entry = |l: &str| {
                let mut p = l.splitn(3, '\t');
                Some(Entry { dir: p.next()? == "d", size: p.next()?.parse().ok()?, name: p.next()?.into() })
            };
            Ok(got.lines().filter_map(entry).collect())
        }

        fn open(&self, file: &[&str]) -> io::Result<Box<dyn Read + Send>> {
            let (vm, class) = CLASS.get().ok_or_else(|| failed("not ready"))?;
            let file = path(file)?;
            let fd = vm
                .attach_current_thread(|env| -> jni::errors::Result<i32> {
                    let (tree, file) = (JObject::from(env.new_string(&self.0)?), JObject::from(env.new_string(&file)?));
                    env.call_static_method(class, jni_str!("open"), jni_sig!("(Ljava/lang/String;Ljava/lang/String;)I"), &[JValue::Object(&tree), JValue::Object(&file)])?.i()
                })
                .map_err(failed)?;
            match fd {
                -1 => Err(io::ErrorKind::NotFound.into()),
                fd if fd < 0 => Err(failed("couldn't open it")),
                // SAFETY: Kotlin detached it, so it's ours alone to close.
                fd => Ok(Box::new(unsafe { std::fs::File::from_raw_fd(fd) })),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};
    use std::time::{Duration, Instant};

    fn ok(h: u64, req: Value) -> Value {
        let out: Value = serde_json::from_str(&crate::call(h, &req.to_string())).unwrap();
        assert!(out.get("err").is_none(), "{out}");
        out["ok"].clone()
    }

    #[test]
    fn asks_for_the_key_then_imports() {
        let h = crate::start_session(r#"{"mode":"demo","live":false}"#).unwrap();
        assert_eq!(ok(h, json!({"method": "backup_import_words"}))["title"], "Import a Signal backup");
        let dir = std::env::temp_dir().join(format!("sg-ffi-import-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let import = |key: Option<&str>| ok(h, json!({"method": "import_backup", "folder": dir, "key": key}));
        let none = import(None);
        assert_eq!((&none["title"], &none["needs_key"]), (&json!("There’s no Signal backup in that folder"), &json!(false)));
        let snap = dir.join("SignalBackups/signal-backup-2026-12-20-08-00-00");
        std::fs::create_dir_all(&snap).unwrap();
        for f in ["main", "metadata"] {
            std::fs::write(snap.join(f), "made up").unwrap();
        }
        assert_eq!(import(None)["needs_key"], true);
        assert_eq!(import(Some("nope"))["title"], "That isn’t a whole recovery key");
        assert_eq!(import(Some(&guild_core::demo::old_backup::key())), Value::Null);
        ok(h, json!({"method": "stop_import"}));
        let t = Instant::now();
        while ok(h, json!({"method": "history_card"}))["title"] != "The import was stopped" {
            assert!(t.elapsed() < Duration::from_secs(60), "it never stops");
            std::thread::sleep(Duration::from_millis(10));
        }
        // A request that doesn't parse isn't quoted back.
        let out = crate::call(h, &json!({"method": "import_backup", "key": "secret"}).to_string());
        assert!(out.contains("err") && !out.contains("secret"), "{out}");
        crate::stop(h);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
