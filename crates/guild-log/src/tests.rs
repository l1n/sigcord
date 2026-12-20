use super::*;

fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("guild-log-lib-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

/// Runs `f` with only a file layer on `dir`, on this thread.
fn with_file_log(dir: &Path, f: impl FnOnce()) -> String {
    let log = open(Options::new(dir, "1.0 (1)")).unwrap();
    let sub = tracing_subscriber::registry().with(file_layer(log));
    tracing::subscriber::with_default(sub, f);
    file::read(dir, None)
}

#[test]
fn ours_at_debug_others_at_info() {
    let dir = temp("filter");
    let text = with_file_log(&dir, || {
        tracing::debug!(target: "guild_core::client", "ours at debug");
        tracing::debug!(target: "guild_presage", "presage at debug");
        tracing::trace!(target: "guild_core::client", "ours at trace");
        tracing::debug!(target: "hyper::client", "theirs at debug");
        tracing::info!(target: "hyper::client", "theirs at info");
        tracing::debug!(target: "guildhall", "not ours at debug");
        tracing::error!(target: "libsignal_service::websocket", "socket dropped");
    });
    assert!(text.contains("ours at debug"), "{text}");
    assert!(text.contains("presage at debug"), "{text}");
    assert!(text.contains("theirs at info"), "{text}");
    assert!(!text.contains("ours at trace"), "{text}");
    assert!(!text.contains("theirs at debug"), "{text}");
    assert!(!text.contains("not ours at debug"), "{text}");
    assert!(!text.contains("socket dropped"), "{text}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn lines_are_scrubbed_with_utc_times() {
    let dir = temp("scrub");
    let text = with_file_log(&dir, || {
        tracing::warn!(target: "guild_presage", "send to +15551234567 failed");
        tracing::info!(target: "presage", aci = "1b9e4a2c-3d4f-4a5b-8c6d-7e8f9a0b1c2d", "saved contact");
    });
    assert!(text.contains("guild_presage: send to [phone] failed"), "{text}");
    assert!(text.contains("saved contact aci=\"…c2d\""), "{text}");
    assert!(!text.contains("5551234567") && !text.contains("7e8f9a0b"), "{text}");
    for line in text.lines() {
        let time = line.split_whitespace().next().unwrap();
        assert!(time.len() == 27 && time.ends_with('Z') && time.as_bytes()[10] == b'T', "{line}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn native_lines_by_level() {
    let dir = temp("native");
    let text = with_file_log(&dir, || {
        native(1, "RtcEngine", "RingRTC didn't start");
        native(2, "SGBackground", "start: bob@example.com");
        native(3, "Calls", "1:1 call connected");
        native(4, "Video", "debug from Kotlin");
    });
    assert!(text.contains("ERROR native: RtcEngine: RingRTC didn't start"), "{text}");
    assert!(text.contains(" WARN native: SGBackground: start: [email]"), "{text}");
    assert!(text.contains(" INFO native: Calls: 1:1 call connected"), "{text}");
    assert!(!text.contains("debug from Kotlin"), "{text}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn panics_are_logged() {
    let dir = temp("panic");
    install_panic_hook();
    let text = with_file_log(&dir, || {
        let r = std::panic::catch_unwind(|| panic!("boom for +15551234567"));
        assert!(r.is_err());
    });
    assert!(text.contains("ERROR panic: panicked at"), "{text}");
    assert!(text.contains("boom for [phone]"), "{text}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn file_names_and_headers() {
    let t = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_765_791_005);
    assert_eq!(file_name(t), "sigcord-debug-2025-12-15.txt");
    let h = header("demo", t);
    assert!(h.starts_with("sigcord debug log\n"), "{h}");
    assert!(h.contains("\nBackend: demo\n"), "{h}");
    assert!(h.contains("\nSaved:   2025-12-15 09:30:05 UTC\n"), "{h}");
    assert!(h.contains(NOTE), "{h}");
    assert!(h.contains("\nOS:      ") && h.contains("\nDevice:  "), "{h}");
}

/// The one test that opens the process's own log (the others each use a
/// scoped one), as an app does.
#[test]
fn the_app_log_end_to_end() {
    let dir = temp("global");
    assert!(init(Options::new(&dir, "9.9 (99)")));
    // Again: still on, the first one kept.
    assert!(init(Options::new(temp("second"), "0 (0)")));
    assert_eq!(super::dir().as_deref(), Some(dir.as_path()));
    assert_eq!(app(), "9.9 (99)");
    tracing::info!(target: "guild_ffi", "linking: waiting for the phone");
    native(2, "Swift", "call audio session: error 561017449");
    let last = tail(5);
    assert!(last.contains("sigcord 9.9 (99) started on"), "{last}");
    assert!(last.ends_with("WARN native: Swift: call audio session: error 561017449"), "{last}");
    assert!(size() > 0);

    let report = report("Signal", None);
    assert!(report.starts_with("sigcord debug log\nApp:     sigcord 9.9 (99)\n"), "{report}");
    assert!(report.contains("Backend: Signal\n") && report.contains("linking: waiting for the phone"), "{report}");
    let small = super::report("Signal", Some(200));
    assert!(small.len() < report.len() && small.contains("Swift"), "{small}");

    let out = temp("export");
    let path = export(&out, "demo").unwrap();
    let name = path.file_name().unwrap().to_string_lossy().into_owned();
    assert!(name.starts_with("sigcord-debug-") && name.ends_with(".txt"), "{name}");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("Backend: demo\n") && text.contains("linking: waiting for the phone"), "{text}");

    clear().unwrap();
    let after = tail(10);
    assert!(!after.contains("linking"), "{after}");
    assert!(after.contains("started on"), "{after}");
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&out);
}
