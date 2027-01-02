//! Opening an account's encrypted files on the phones
//! (docs/design/encryption-at-rest.md). Core decides, moves and words it.
//! `sg_start` answers once the files are open, or after a moment if they
//! aren't: `status` then has `opening` (what to show, `{"busy": text}` or
//! `{"screen": Screen}`), and each change comes as `{"type": "opening"}`.

use crate::Session;
use guild_core::at_rest::words::{self, Do, Os};
use guild_core::at_rest::KeyStore;
#[cfg(feature = "presage")]
use serde_json::json;
use serde_json::Value;
use std::ffi::{c_char, CStr};
use std::path::Path;
use std::sync::{mpsc, Arc};

/// Files not open yet: what the screen shows, and where its answer goes.
pub(crate) struct Opening {
    show: Value,
    #[cfg_attr(not(feature = "presage"), allow(dead_code))]
    act: mpsc::Sender<Do>,
}

pub(crate) fn showing(s: &Session) -> Option<Value> {
    s.opening.lock().unwrap().as_ref().map(|o| o.show.clone())
}

/// The line in Privacy & Safety, if there's anything to say.
pub(crate) fn status(s: &Session) -> Option<String> {
    words::status(&s.kept.lock().unwrap().as_ref()?.state, Os::here())
}

// Not translated: the app's own mistake.
pub(crate) fn press(s: &Session, what: Do) -> anyhow::Result<Value> {
    let o = s.opening.lock().unwrap();
    let o = o.as_ref().ok_or_else(|| anyhow::anyhow!("the account is open"))?;
    o.act.send(what).map_err(|_| anyhow::anyhow!("nobody is opening it any more"))?;
    Ok(Value::Null)
}

#[cfg(feature = "presage")]
pub(crate) fn vault(s: &Session) -> guild_core::at_rest::Vault {
    s.kept.lock().unwrap().as_ref().map(|o| o.vault.clone()).unwrap_or_default()
}

/// Open the files of the account whose database is `db`, then the account.
/// Waits for all of it where there's nothing to encrypt or ask, as before.
#[cfg(feature = "presage")]
pub(crate) fn start(s: &Arc<Session>, db: std::path::PathBuf) -> anyhow::Result<()> {
    use guild_core::at_rest::{self as core, Place, Ran, Stopped};
    use std::time::Duration;
    let dir = db.parent().unwrap_or(Path::new(".")).to_path_buf();
    let place = Place { data: dir.join("guild"), db };
    let (act, acts) = mpsc::channel();
    let (tell, told) = mpsc::channel::<Option<anyhow::Result<()>>>();
    let weak = Arc::downgrade(s);
    std::thread::spawn(move || {
        let show = |v: Value| {
            let Some(s) = weak.upgrade() else { return false };
            *s.opening.lock().unwrap() = Some(Opening { show: v, act: act.clone() });
            s.push(json!({"type": "opening"}));
            true
        };
        let keys = guild_keystore::system(&dir);
        let opened = loop {
            let start = core::Start { place: &place, keys: &*keys, db: &guild_presage::at_rest::Sqlite, back: None, free: guild_keystore::free_space(&dir) };
            let last = std::cell::Cell::new(u64::MAX);
            let said = |done: u64, total: u64| {
                let pct = done.saturating_mul(100) / total.max(1);
                if last.replace(pct) != pct {
                    show(json!({"busy": words::moving(done, total, Os::here())}));
                }
            };
            let stopped = match core::open(&start, &said) {
                Ok(o) => break o,
                Err(e) => e,
            };
            tracing::warn!("the account's files can't be opened: {:?}", stopped.trouble);
            if !show(json!({"screen": words::stopped(&stopped, Os::here())})) {
                return;
            }
            let _ = tell.send(None);
            // Until an answer; or the session has gone (the app gave up).
            let what = loop {
                match acts.recv_timeout(Duration::from_secs(1)) {
                    Ok(w) => break w,
                    Err(_) if weak.strong_count() == 0 => return,
                    Err(_) => {}
                }
            };
            let done = match what {
                Do::StartOver => core::start_over(&place).map(|aside| tracing::warn!("starting over; the locked files are in {}", aside.display())),
                Do::StayPlain => core::stay_plain(&place),
                Do::Retry => Ok(()),
                Do::Quit => return,
            };
            if let Err(e) = done {
                let s = Stopped { trouble: e.into(), ..stopped };
                show(json!({"screen": words::stopped(&s, Os::here())}));
            } else {
                show(json!({"busy": guild_core::tr!("Opening your messages…")}));
            }
        };
        tracing::info!("the account's files: {:?}", opened.state);
        let Some(s) = weak.upgrade() else { return };
        *s.kept.lock().unwrap() = Some(opened);
        let r = crate::open_account(&s, &place.db);
        *s.opening.lock().unwrap() = None;
        s.push(json!({"type": "opening"}));
        if let Err(Some(Err(e))) = tell.send(Some(r)).map_err(|e| e.0) {
            // `sg_start` had answered already.
            s.push(json!({"type": "error", "text": crate::refusal::words(&e)}));
        }
        drop(s);
        // This build works, and so does the key (core::after). With
        // nothing for that to do, as while encrypting is off, this ends.
        let build = option_env!("SG_BUILD_NUMBER").unwrap_or(env!("CARGO_PKG_VERSION"));
        for (secs, ran) in [(60, Ran::Minute), (24 * 3600 - 60, Ran::Day)] {
            if !core::more_after(&place, build) {
                return;
            }
            for _ in 0..secs / 5 {
                std::thread::sleep(Duration::from_secs(5));
                if weak.strong_count() == 0 {
                    return;
                }
            }
            core::after(ran, &place, &*keys, build);
        }
    });
    loop {
        match told.recv_timeout(Duration::from_millis(500)) {
            Ok(Some(r)) => return r,
            Ok(None) => return Ok(()),
            // Encrypting under way: show that. Else it's only slow.
            Err(mpsc::RecvTimeoutError::Timeout) if s.opening.lock().unwrap().is_some() => return Ok(()),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => anyhow::bail!(crate::refusal::no(guild_core::word!("Opening the account's files failed; the debug log says why."))),
        }
    }
}

/// `--dart-define=SG_AT_REST_SELFTEST=true`: this phone's own key store,
/// and a made-up account moved over with it, in `dir` (emptied after). Only
/// that build calls it. Answers "PASS …" or why
/// not; free with `sg_free`.
///
/// # Safety
/// `dir` is a NUL-terminated string.
#[no_mangle]
// Not translated: ours, for the log.
pub unsafe extern "C" fn sg_at_rest_selftest(dir: *const c_char) -> *mut c_char {
    let dir = CStr::from_ptr(dir).to_string_lossy().into_owned();
    let r = std::panic::catch_unwind(|| selftest(&Path::new(&dir).join("sg-at-rest-selftest")));
    let r = match r {
        Ok(Ok(s)) => format!("PASS {s}"),
        Ok(Err(e)) => format!("FAIL {e:#}"),
        Err(_) => "FAIL it panicked".into(),
    };
    tracing::info!("at-rest selftest: {r}");
    crate::into_c(r)
}

// Not translated: ours, for the log.
fn selftest(dir: &Path) -> anyhow::Result<String> {
    use guild_core::at_rest::{after_with, open_as, Place, Ran, Start, State, Trouble};
    use guild_core::mock::MockNetwork;
    use guild_core::{Client, ClientOptions};
    /// Every name asked for, to forget them at the end.
    struct Noted(Box<dyn KeyStore>, std::sync::Mutex<Vec<String>>);
    impl KeyStore for Noted {
        fn load(&self, n: &str) -> Result<Option<Vec<u8>>, Trouble> {
            self.0.load(n)
        }
        fn store(&self, n: &str, b: &[u8]) -> Result<(), Trouble> {
            self.1.lock().unwrap().push(n.into());
            self.0.store(n, b)
        }
        fn remove(&self, n: &str) -> Result<(), Trouble> {
            self.0.remove(n)
        }
    }
    #[cfg(not(feature = "presage"))]
    struct NoDb;
    #[cfg(not(feature = "presage"))]
    impl guild_core::at_rest::SignalDb for NoDb {
        fn seal(&self, _: &Path, _: &Path, _: &str, _: &dyn Fn(u64)) -> anyhow::Result<()> {
            anyhow::bail!("no presage in this build")
        }
    }
    const SECRET: &str = "the owls meet at the lighthouse";
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir)?;
    let keys = Noted(guild_keystore::system(dir), Default::default());
    guild_keystore::try_out(&*keys.0).map_err(|e| anyhow::anyhow!("the key store: {e}"))?;
    let place = Place { db: dir.join("presage.db"), data: dir.join("guild") };
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
    let net = MockNetwork::new();
    let me = net.account("Owner");
    let say = |vault, send: bool| -> anyhow::Result<usize> {
        rt.block_on(async {
            let c = Client::start(Arc::new(if send { me.clone() } else { net.link_device(&me) }), ClientOptions { data_dir: Some(place.data.clone()), vault, ..Default::default() }).await;
            if send {
                c.create_server("Night Owls", None).await?;
            }
            let g = c.servers().iter().find(|s| s.id != guild_core::HOME).and_then(|s| c.manifest(&guild_core::ServerId(s.id.clone()))).and_then(|m| m.channels.iter().next().map(|c| c.group.id)).ok_or_else(|| anyhow::anyhow!("no server"))?;
            if send {
                for i in 0..200 {
                    c.send_text(&g, &format!("{SECRET} {i}"), None).await?;
                }
            }
            let n = c.messages(&g, 1000, None).iter().filter(|m| m.body.starts_with(SECRET)).count();
            c.shutdown();
            Ok(n)
        })
    };
    anyhow::ensure!(say(Default::default(), true)? == 200, "the plain account");
    #[cfg(feature = "presage")]
    let db = {
        // presage's own, never linked: its tables, as an account's.
        anyhow::ensure!(rt.block_on(guild_presage::PresageBackend::open(&place.db))?.is_none());
        guild_presage::at_rest::Sqlite
    };
    #[cfg(not(feature = "presage"))]
    let db = NoDb;
    after_with(true, Ran::Minute, &place, &keys, "selftest");
    let start = Start { place: &place, keys: &keys, db: &db, back: None, free: guild_keystore::free_space(dir) };
    let t = std::time::Instant::now();
    let o = open_as(true, &start, "a later run", &|_, _| {}).map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let took = t.elapsed();
    anyhow::ensure!(o.state == State::Encrypted, "{:?}", o.state);
    after_with(true, Ran::Day, &place, &keys, "selftest");
    let t = std::time::Instant::now();
    let o = open_as(true, &start, "a third", &|_, _| {}).map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let key = t.elapsed();
    anyhow::ensure!(say(o.vault.clone(), false)? == 200, "the messages after the move");
    #[cfg(feature = "presage")]
    anyhow::ensure!(rt.block_on(guild_presage::PresageBackend::open_in(&place.db, &o.vault))?.is_none());
    fn plain(dir: &Path, files: &mut usize) -> anyhow::Result<()> {
        for e in std::fs::read_dir(dir)?.flatten() {
            if e.path().is_dir() {
                plain(&e.path(), files)?;
                continue;
            }
            // presage's thread may still be closing, its journal going.
            let b = match std::fs::read(e.path()) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                b => b?,
            };
            *files += 1;
            anyhow::ensure!(!b.windows(10).any(|w| w == b"lighthouse") && !b.starts_with(b"SQLite"), "{} can be read", e.path().display());
        }
        Ok(())
    }
    let mut files = 0;
    plain(dir, &mut files)?;
    for n in keys.1.lock().unwrap().iter() {
        let _ = keys.0.remove(n);
    }
    anyhow::ensure!(open_as(true, &start, "a fourth", &|_, _| {}).is_err_and(|e| e.trouble == Trouble::Missing), "opened without its key");
    let _ = std::fs::remove_dir_all(dir);
    Ok(format!("moved in {took:?}, the key in {key:?}, {files} files, none readable"))
}

/// Android: Keys.kt's way in, before anything opens.
#[cfg(target_os = "android")]
mod jni_glue {
    use jni::objects::JClass;
    use jni::EnvUnowned;

    #[no_mangle]
    pub extern "system" fn Java_org_signalguilds_signal_1guilds_Keys_nativeInit<'l>(mut env: EnvUnowned<'l>, class: JClass<'l>) {
        env.with_env(|env| guild_keystore::android::init(env, &class)).resolve::<jni::errors::ThrowRuntimeExAndDefault>()
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use serde_json::{json, Value};

    /// The phones' self-test, with this Mac's Secure Enclave: a made-up
    /// account moved over in a temporary folder. (A test isn't signed by a
    /// team, so it never reaches a keychain: guild_keystore::system.)
    #[test]
    #[cfg(feature = "presage")]
    fn the_selftest_passes_here() {
        assert!(!guild_keystore::apple::signed_by_a_team());
        let d = std::env::temp_dir().join(format!("sg-ffi-at-rest-{}", std::process::id()));
        match super::selftest(&d) {
            Err(e) if e.to_string().contains("Secure Enclave") => eprintln!("no Secure Enclave here: {e}"),
            r => println!("{}", r.unwrap()),
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// An account whose key is gone, as Dart meets it: `start` answers, and
    /// `status` says what to show, until the person starts over; the files
    /// are set aside, and it's an install to link.
    #[test]
    #[cfg(feature = "presage")]
    fn a_locked_account_says_so_and_can_start_over() {
        let d = std::env::temp_dir().join(format!("sg-ffi-locked-{}-{}", std::process::id(), guild_core::ids::now_ms()));
        std::fs::create_dir_all(d.join("guild")).unwrap();
        guild_core::at_rest::Vault::made_up().write(d.join("guild/guild-state.json.z"), b"made up").unwrap();
        let ask = |h, r: Value| -> Value { serde_json::from_str(&crate::call(h, &r.to_string())).unwrap() };
        let h = crate::start_session(&json!({"mode": "presage", "db_path": d.join("presage.db")}).to_string()).unwrap();
        let st = ask(h, json!({"method": "status"}))["ok"].clone();
        assert_eq!(st["ready"], false);
        let screen = &st["opening"]["screen"];
        assert_eq!(screen["buttons"][1], json!({"do": "start_over", "label": "Link Again"}), "{st}");
        assert!(!d.join("presage.db").exists(), "nothing made beside it");
        ask(h, json!({"method": "at_rest_do", "do": "start_over"}));
        let mut last = Value::Null;
        for _ in 0..400 {
            last = ask(h, json!({"method": "status"}))["ok"].clone();
            if last["opening"].is_null() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        assert!(last["opening"].is_null() && last["ready"] == false, "{last}");
        assert!(!d.join("guild/guild-state.json.z").exists());
        let aside = std::fs::read_dir(&d).unwrap().flatten().find(|e| e.file_name().to_string_lossy().starts_with("locked-")).unwrap();
        assert!(aside.path().join("guild/guild-state.json.z").exists());
        crate::stop(h);
        let _ = std::fs::remove_dir_all(&d);
    }
}
