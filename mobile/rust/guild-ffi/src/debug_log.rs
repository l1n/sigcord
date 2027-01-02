//! The debug log (crates/guild-log; see docs/design/debug-log.md) for the
//! phones. Kotlin (DebugLog.kt, over JNI) and Swift (DebugLog.swift) start
//! it before anything else and log into it; Dart (lib/debug_log.dart) shows,
//! shares, clears and sends it.
//!
//! ```text
//! bool  sg_log_init(const char *config)   // {"dir":..., "app":"1.0.0 (1001)"}; the first call wins
//! void  sg_log(i32 level, const char *tag, const char *msg)   // 1 error, 2 warn, 3 info, 4 debug
//! char *sg_log_info(u32 lines)            // {"on","dir","bytes","tail"}
//! char *sg_log_export(const char *req)    // {"dir","backend"} -> {"path"} or {"err"}
//! char *sg_log_report(const char *req)    // {"backend","max_bytes"} -> the text
//! void  sg_log_clear(void)
//! sg_call {"method":"debug_log_send","developer":ACI,"dir":...,"backend":...,"platform":"Android"}
//! ```
//!
//! Strings come back for `sg_free`.

use crate::refusal::{err_json, panicked};
use crate::{from_c, into_c, Session};
use serde_json::{json, Value};
use std::ffi::c_char;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::Arc;

fn init(dir: &str, app: &str) -> bool {
    !dir.is_empty() && guild_log::init(guild_log::Options::new(dir, app))
}

/// # Safety
/// `config` must be a valid NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn sg_log_init(config: *const c_char) -> bool {
    catch_unwind(|| {
        let Some(v) = from_c(config).and_then(|c| serde_json::from_str::<Value>(c).ok()) else { return false };
        init(v["dir"].as_str().unwrap_or(""), v["app"].as_str().unwrap_or(""))
    })
    .unwrap_or(false)
}

/// # Safety
/// `tag` and `msg` must be valid NUL-terminated strings (or NULL).
#[no_mangle]
pub unsafe extern "C" fn sg_log(level: i32, tag: *const c_char, msg: *const c_char) {
    let _ = catch_unwind(|| guild_log::native(level, from_c(tag).unwrap_or("?"), from_c(msg).unwrap_or("")));
}

#[no_mangle]
pub extern "C" fn sg_log_info(lines: u32) -> *mut c_char {
    let out = catch_unwind(|| {
        let dir = guild_log::dir();
        json!({
            "on": dir.is_some(),
            "dir": dir.map(|d| d.to_string_lossy().into_owned()),
            "bytes": guild_log::size(),
            "tail": guild_log::tail(lines.min(500) as usize),
        })
        .to_string()
    })
    .unwrap_or_else(|_| json!({"on": false}).to_string());
    into_c(out)
}

/// # Safety
/// `req` must be a valid NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn sg_log_export(req: *const c_char) -> *mut c_char {
    let out = catch_unwind(|| {
        let v: Value = from_c(req).and_then(|r| serde_json::from_str(r).ok()).unwrap_or(Value::Null);
        let dir = v["dir"].as_str().unwrap_or("");
        if dir.is_empty() {
            // Not translated: the app's own mistake.
            return json!({"err": "no folder to save it in"});
        }
        match guild_log::export(Path::new(dir), v["backend"].as_str().unwrap_or("unknown")) {
            Ok(p) => json!({"path": p.to_string_lossy()}),
            Err(e) => json!({"err": e.to_string()}),
        }
    })
    .unwrap_or_else(|_| json!({"err": panicked().to_string()}));
    into_c(out.to_string())
}

/// # Safety
/// `req` must be a valid NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn sg_log_report(req: *const c_char) -> *mut c_char {
    let out = catch_unwind(|| {
        let v: Value = from_c(req).and_then(|r| serde_json::from_str(r).ok()).unwrap_or(Value::Null);
        guild_log::report(v["backend"].as_str().unwrap_or("unknown"), v["max_bytes"].as_u64())
    })
    .unwrap_or_default();
    into_c(out)
}

#[no_mangle]
pub extern "C" fn sg_log_clear() {
    let _ = catch_unwind(guild_log::clear);
}

/// The one line that goes with a log sent to the developer.
// Not translated: the developer reads it, with the log.
fn line(platform: &str) -> String {
    let app = guild_log::app();
    ["sigcord debug log", app.as_str(), platform].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" ")
}

/// `debug_log_send`, answered; None for every other method.
pub(crate) fn route(s: &Arc<Session>, request: &str) -> Option<String> {
    let head: Value = serde_json::from_str(request).ok()?;
    if head.get("method")?.as_str()? != "debug_log_send" {
        return None;
    }
    let out = catch_unwind(AssertUnwindSafe(|| send(s, &head))).unwrap_or_else(|_| Err(panicked()));
    Some(match out {
        Ok(v) => json!({"ok": v}).to_string(),
        Err(e) => err_json(&e),
    })
}

/// Save the log as a .txt in `dir` and send it to the developer in a 1:1
/// message (Client::send_debug_log).
fn send(s: &Arc<Session>, req: &Value) -> anyhow::Result<Value> {
    let developer = crate::parse_aci(req["developer"].as_str().unwrap_or(""))?;
    // Not translated: the app's own mistake.
    let dir = req["dir"].as_str().filter(|d| !d.is_empty()).ok_or_else(|| anyhow::anyhow!("no folder to save the log in"))?;
    // Not translated: the log has it.
    let path = guild_log::export(Path::new(dir), req["backend"].as_str().unwrap_or("Signal"))?;
    let c = s.client()?;
    // Core removes the file once it's sent (or dropped).
    let at = s.rt.block_on(c.send_debug_log(&developer, &path.to_string_lossy(), &line(req["platform"].as_str().unwrap_or(""))))?;
    tracing::info!("debug log sent to the developer");
    Ok(json!(at))
}

/// Android: DebugLog.kt's way in (Kotlin can't call C directly).
#[cfg(target_os = "android")]
mod jni_glue {
    use jni::objects::{JClass, JString};
    use jni::sys::{jboolean, jint};
    use jni::EnvUnowned;

    #[no_mangle]
    pub extern "system" fn Java_org_signalguilds_signal_1guilds_DebugLog_nativeInit<'l>(
        mut env: EnvUnowned<'l>,
        _class: JClass<'l>,
        dir: JString<'l>,
        app: JString<'l>,
    ) -> jboolean {
        env.with_env(|env| -> jni::errors::Result<bool> { Ok(super::init(&dir.try_to_string(env)?, &app.try_to_string(env)?)) })
            .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
    }

    #[no_mangle]
    pub extern "system" fn Java_org_signalguilds_signal_1guilds_DebugLog_nativeLog<'l>(
        mut env: EnvUnowned<'l>,
        _class: JClass<'l>,
        level: jint,
        tag: JString<'l>,
        msg: JString<'l>,
    ) {
        env.with_env(|env| -> jni::errors::Result<()> {
            guild_log::native(level, &tag.try_to_string(env)?, &msg.try_to_string(env)?);
            Ok(())
        })
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::{CStr, CString};

    fn take(p: *mut c_char) -> String {
        // SAFETY: from into_c, freed here.
        unsafe {
            let s = CStr::from_ptr(p).to_string_lossy().into_owned();
            crate::sg_free(p);
            s
        }
    }

    fn c(s: &str) -> CString {
        CString::new(s).unwrap()
    }

    /// The one test here that opens the process's log (as the app does),
    /// then sends it to a demo bot standing in for the developer.
    #[test]
    fn init_log_read_export_clear_and_send() {
        let root = std::env::temp_dir().join(format!("sg-ffi-debuglog-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("logs");
        let cfg = c(&json!({"dir": dir, "app": "1.0.0 (1001)"}).to_string());
        // SAFETY: valid NUL-terminated strings, here and below.
        assert!(unsafe { sg_log_init(cfg.as_ptr()) });
        unsafe { sg_log(2, c("SGBackground").as_ptr(), c("can't stay connected: bob@example.com").as_ptr()) };
        // The log is the process's: the other tests here, running beside
        // this one, write to it too once it's open, so our line needn't be
        // the last. The whole of it (a fresh folder), not its last 5.
        let info: Value = serde_json::from_str(&take(sg_log_info(500))).unwrap();
        assert_eq!(info["on"], true);
        assert!(info["bytes"].as_u64().unwrap() > 0);
        let tail = info["tail"].as_str().unwrap();
        assert!(tail.contains("sigcord 1.0.0 (1001) started on"), "{tail}");
        assert!(tail.lines().any(|l| l.ends_with("WARN native: SGBackground: can't stay connected: [email]")), "{tail}");

        let out = root.join("shared");
        let req = c(&json!({"dir": out, "backend": "demo"}).to_string());
        let r: Value = serde_json::from_str(&take(unsafe { sg_log_export(req.as_ptr()) })).unwrap();
        let path = std::path::PathBuf::from(r["path"].as_str().unwrap());
        assert!(path.starts_with(&out) && path.extension().unwrap() == "txt", "{path:?}");
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("sigcord debug log\nApp:     sigcord 1.0.0 (1001)\n") && text.contains("Backend: demo\n"), "{text}");
        let none: Value = serde_json::from_str(&take(unsafe { sg_log_export(c("{}").as_ptr()) })).unwrap();
        assert!(none["err"].is_string());

        let report = take(unsafe { sg_log_report(c(r#"{"backend":"Signal","max_bytes":100}"#).as_ptr()) });
        assert!(report.starts_with("sigcord debug log\n") && report.contains("Backend: Signal\n"), "{report}");

        // Send: a demo session (the mock network), a bot as the developer.
        let h = crate::start(&json!({"mode": "demo", "live": false}).to_string()).unwrap();
        let s = crate::session(h).unwrap();
        let (dev, me) = {
            let d = s.demo.lock().unwrap();
            let d = d.as_ref().unwrap();
            (d.bots[0].clone(), d.you.me())
        };
        let sent = crate::call(h, &json!({"method": "debug_log_send", "developer": dev.me().0, "dir": out, "backend": "demo", "platform": "Android"}).to_string());
        assert!(sent.contains("\"ok\""), "{sent}");
        let chat = guild_core::ids::dm_group(&me).unwrap();
        crate::test_wait::until_blocking("the developer has it", || !dev.messages(&chat, 5, None).is_empty());
        let got = dev.messages(&chat, 5, None).pop().unwrap();
        assert_eq!(got.body, "sigcord debug log 1.0.0 (1001) Android");
        assert_eq!(got.attachments.len(), 1);
        assert!(got.attachments[0].file_name.as_deref().unwrap().starts_with("sigcord-debug-"));
        let bad = crate::call(h, &json!({"method": "debug_log_send", "developer": "", "dir": out}).to_string());
        assert!(bad.contains("\"err\""), "{bad}");
        crate::stop(h);

        sg_log_clear();
        let info: Value = serde_json::from_str(&take(sg_log_info(50))).unwrap();
        assert!(!info["tail"].as_str().unwrap().contains("SGBackground"), "{info}");
        let _ = std::fs::remove_dir_all(&root);
    }
}
