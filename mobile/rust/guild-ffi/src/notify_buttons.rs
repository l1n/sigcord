//! A chat notification's buttons (`guild_core::notify_buttons`), for the
//! phones' native code, which posts them: iOS registers them at launch,
//! before Dart runs, so it can't take them from Dart.
//!
//! ```text
//! notify_buttons → {mark_read, reply, send, reply_placeholder}
//! ```
//!
//! Swift calls `sg_pure` itself (Runner/Pure.h). Kotlin can't call C, so
//! Android has a JNI door to the same `sg_pure` here (Pure.kt).

use guild_core::notify_buttons;
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Req {
    NotifyButtons,
}

pub(crate) const METHODS: [&str; 1] = ["notify_buttons"];

pub(crate) fn route(request: &str) -> Option<String> {
    crate::pure_route::route(request, &METHODS, |r: Req| match r {
        Req::NotifyButtons => json!(notify_buttons::buttons()),
    })
}

/// Android: Pure.kt's way to `sg_pure` (Kotlin can't call C directly).
#[cfg(target_os = "android")]
mod jni_glue {
    use jni::objects::{JClass, JString};
    use jni::EnvUnowned;

    #[no_mangle]
    pub extern "system" fn Java_org_signalguilds_signal_1guilds_Pure_nativeCall<'l>(
        mut env: EnvUnowned<'l>,
        _class: JClass<'l>,
        request: JString<'l>,
    ) -> JString<'l> {
        env.with_env(|env| -> jni::errors::Result<JString<'l>> {
            let out = crate::pure::pure(&request.try_to_string(env)?);
            JString::from_str(env, out)
        })
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    fn ask(req: Value) -> Value {
        serde_json::from_str(&crate::pure::pure(&req.to_string())).unwrap()
    }

    #[test]
    fn through_the_pure_door() {
        let b = ask(json!({"method": "notify_buttons"}))["ok"].clone();
        assert_eq!(b, json!({"mark_read": "Mark As Read", "reply": "Reply", "send": "Send", "reply_placeholder": "Message"}));
        // The menus' word, the same constant.
        assert_eq!(b["mark_read"], ask(json!({"method": "app_words"}))["ok"]["mark_read"]);
    }
}
