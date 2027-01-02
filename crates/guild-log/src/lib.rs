//! The debug log people can share (see docs/design/debug-log.md): one
//! `tracing` setup for the desktop and the phones. Every line is scrubbed
//! ([`scrub()`]) and written to a rolling file in the app's own folder
//! (2 × 5 MB, times in UTC), and on Android and iOS to the system's log too.
//! Panics are logged, and Kotlin and Swift log into it through [`native`].
//!
//! ```text
//! mobile:  guild_log::init(Options::new(dir, "1.0.0 (1001)"))       // everything
//! desktop: registry().with(terminal).with(guild_log::layer(opts)?)  // beside stderr
//!          guild_log::install_panic_hook()
//! then:    size(), tail(n), report(backend, max), export(dir, backend), clear()
//! ```

// A browser's files and clocks (docs/design/web.md, The platform layer).
#[cfg(target_arch = "wasm32")]
extern crate web_std as std;

mod device;
mod file;
pub mod frames;
pub mod scrub;
mod sink;

pub use scrub::scrub;

use std::cell::Cell;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::SystemTime;
use tracing::{Level, Metadata, Subscriber};
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::layer::SubscriberExt as _;
use tracing_subscriber::registry::LookupSpan;
use tracing_subscriber::util::SubscriberInitExt as _;
use tracing_subscriber::{EnvFilter, Layer};

/// Each file's size, and how many: about 10 MB in all.
pub const MAX_BYTES: u64 = 5 << 20;
pub const FILES: usize = 2;

/// info from everything, and debug from ours: `guild_` is a prefix, so it
/// covers guild_core, guild_ffi, guild_presage, guild_desktop and the rest.
/// libsignal-service logs every dropped socket as an ERROR though we
/// reconnect within seconds; our receive loop says how long outages last
/// instead (as the desktop's terminal, main.rs log_filter).
pub const FILTER: &str = "info,guild_=debug,libsignal_service::websocket=off";

/// At the top of a shared log. The apps say it before too, in their
/// person's language (core's `debug_log_words::NOTE`).
// Not translated: whoever reads the log reads English.
pub const NOTE: &str = "The log has no messages, names or numbers, but shows what the app did. Share it only with people you trust.";

pub struct Options {
    /// The app's own folder for it (not one others can read).
    pub dir: PathBuf,
    /// "1.0.0 (1001)": the version people see, and the build.
    pub app: String,
    pub max_bytes: u64,
    pub files: usize,
}

impl Options {
    pub fn new(dir: impl Into<PathBuf>, app: impl Into<String>) -> Self {
        Options { dir: dir.into(), app: app.into(), max_bytes: MAX_BYTES, files: FILES }
    }
}

struct Log {
    file: Mutex<file::RollingFile>,
    app: String,
}

static LOG: OnceLock<Arc<Log>> = OnceLock::new();

thread_local! {
    /// Writing a line now: a panic or event from inside the writer (which
    /// would wait on its own lock) is dropped instead.
    static BUSY: Cell<bool> = const { Cell::new(false) };
}

fn busy() -> bool {
    BUSY.try_with(Cell::get).unwrap_or(true)
}

fn open(opts: Options) -> io::Result<Arc<Log>> {
    let f = file::RollingFile::open(&opts.dir, opts.max_bytes, opts.files)?;
    Ok(Arc::new(Log { file: Mutex::new(f), app: opts.app }))
}

fn filter() -> EnvFilter {
    EnvFilter::try_new(FILTER).unwrap_or_else(|_| EnvFilter::new("info"))
}

fn file_layer<S>(log: Arc<Log>) -> impl Layer<S>
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    // fmt's default time is UTC (RFC 3339, to the microsecond).
    let layer = tracing_subscriber::fmt::layer().with_ansi(false).with_writer(FileWriter(log));
    #[cfg(target_arch = "wasm32")]
    let layer = layer.with_timer(PageClock);
    layer.with_filter(filter())
}

/// The same time in a browser, where fmt's own asks a clock that isn't there.
#[cfg(target_arch = "wasm32")]
struct PageClock;

#[cfg(target_arch = "wasm32")]
impl tracing_subscriber::fmt::time::FormatTime for PageClock {
    fn format_time(&self, w: &mut tracing_subscriber::fmt::format::Writer<'_>) -> std::fmt::Result {
        let (y, mo, d, h, mi, s) = device::utc(SystemTime::now());
        write!(w, "{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z")
    }
}

/// The file's layer, for an app that has a subscriber of its own (the
/// desktop's terminal output). The first call opens the log; later calls
/// (or a failed open) give `None`.
pub fn layer<S>(opts: Options) -> Option<impl Layer<S>>
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    if LOG.get().is_some() {
        return None;
    }
    let log = open(opts).map_err(|e| eprintln!("no debug log: {e}")).ok()?;
    let log = LOG.get_or_init(|| log).clone();
    Some(file_layer(log))
}

/// Everything, for the phones: the file, the system log, `log` crate
/// records, panics. First call wins; true once the log is open.
pub fn init(opts: Options) -> bool {
    if LOG.get().is_some() {
        return true;
    }
    let Some(file) = layer(opts) else {
        return LOG.get().is_some();
    };
    let system = tracing_subscriber::fmt::layer()
        .without_time()
        .with_ansi(false)
        .with_level(false)
        .with_writer(SystemWriter)
        .with_filter(filter());
    let _ = tracing_subscriber::registry().with(file).with(cfg!(any(target_os = "android", target_os = "ios")).then_some(system)).try_init();
    install_panic_hook();
    started();
    true
}

/// The first line of each run: which app, where.
pub fn started() {
    if let Some(log) = LOG.get() {
        tracing::info!(target: "guild_log", "sigcord {} started on {}, {}", log.app, device::os(), device::model());
    }
}

/// Panics go in the log (with a backtrace) before the usual report.
pub fn install_panic_hook() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if !busy() {
                let bt = std::backtrace::Backtrace::force_capture();
                tracing::error!(target: "panic", "{info}\n{bt}{}", frames::places());
            }
            before(info);
        }));
    });
}

/// A line from Kotlin, Swift or Dart. `level`: 1 error, 2 warn, 3 info,
/// 4 debug, 5 trace.
pub fn native(level: i32, tag: &str, msg: &str) {
    let tag: String = tag.chars().take(40).collect();
    let msg = match msg.char_indices().nth(8000) {
        Some((i, _)) => &msg[..i],
        None => msg,
    };
    match level {
        ..=1 => tracing::error!(target: "native", "{tag}: {msg}"),
        2 => tracing::warn!(target: "native", "{tag}: {msg}"),
        3 => tracing::info!(target: "native", "{tag}: {msg}"),
        4 => tracing::debug!(target: "native", "{tag}: {msg}"),
        _ => tracing::trace!(target: "native", "{tag}: {msg}"),
    }
}

// ------------------------------------------------------------ the writers

/// One event's text, scrubbed and written when fmt is done with it.
struct FileWriter(Arc<Log>);

struct FileEvent<'a> {
    buf: Vec<u8>,
    log: &'a Log,
}

impl<'a> MakeWriter<'a> for FileWriter {
    type Writer = FileEvent<'a>;
    fn make_writer(&'a self) -> FileEvent<'a> {
        FileEvent { buf: Vec::new(), log: &self.0 }
    }
}

impl io::Write for FileEvent<'_> {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.buf.extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for FileEvent<'_> {
    fn drop(&mut self) {
        if self.buf.is_empty() || busy() {
            return;
        }
        BUSY.with(|b| b.set(true));
        let text = String::from_utf8_lossy(&self.buf);
        let clean = scrub(&text);
        let mut f = self.log.file.lock().unwrap_or_else(|e| e.into_inner());
        let _ = f.write(clean.as_bytes());
        drop(f);
        BUSY.with(|b| b.set(false));
    }
}

/// The same for the system's log, which wants each event's level.
struct SystemWriter;

struct SystemEvent {
    buf: Vec<u8>,
    level: Level,
}

impl<'a> MakeWriter<'a> for SystemWriter {
    type Writer = SystemEvent;
    fn make_writer(&'a self) -> SystemEvent {
        SystemEvent { buf: Vec::new(), level: Level::INFO }
    }
    fn make_writer_for(&'a self, meta: &Metadata<'_>) -> SystemEvent {
        SystemEvent { buf: Vec::new(), level: *meta.level() }
    }
}

impl io::Write for SystemEvent {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.buf.extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for SystemEvent {
    fn drop(&mut self) {
        if self.buf.is_empty() || busy() {
            return;
        }
        BUSY.with(|b| b.set(true));
        let text = String::from_utf8_lossy(&self.buf);
        sink::system(self.level, &scrub(&text));
        BUSY.with(|b| b.set(false));
    }
}

// ------------------------------------------------------- reading it back

/// Where the log is, once open.
pub fn dir() -> Option<PathBuf> {
    LOG.get().map(|l| l.file.lock().unwrap_or_else(|e| e.into_inner()).dir().to_path_buf())
}

/// "1.0.0 (1001)", as given to [`init`].
pub fn app() -> String {
    LOG.get().map(|l| l.app.clone()).unwrap_or_default()
}

/// All the files' bytes.
pub fn size() -> u64 {
    dir().map(|d| file::size(&d)).unwrap_or(0)
}

/// The last `n` lines.
pub fn tail(n: usize) -> String {
    dir().map(|d| file::tail(&d, n)).unwrap_or_default()
}

/// Empty it (the lines from before are gone; new ones go on).
pub fn clear() -> io::Result<()> {
    let Some(log) = LOG.get() else { return Ok(()) };
    log.file.lock().unwrap_or_else(|e| e.into_inner()).clear()?;
    started();
    Ok(())
}

/// What a shared log starts with: the app, the device, the backend ("demo"
/// or "Signal": never the account), and the note.
// Not translated: in the log.
pub fn header(backend: &str, now: SystemTime) -> String {
    let model = device::model();
    format!(
        "sigcord debug log\n\
         App:     sigcord {}\n\
         OS:      {}\n\
         Device:  {}\n\
         Backend: {backend}\n\
         Saved:   {}\n\
         Times are UTC, oldest first.\n\
         {NOTE}\n\
         ----------------------------------------------------------------\n",
        app(),
        device::os(),
        if model.is_empty() { "unknown" } else { &model },
        device::utc_time(now),
    )
}

/// The header and the log; only the newest `max_bytes` of the log if given
/// (a clipboard can't take 10 MB everywhere).
pub fn report(backend: &str, max_bytes: Option<u64>) -> String {
    let log = dir().map(|d| file::read(&d, max_bytes)).unwrap_or_default();
    format!("{}{log}", header(backend, SystemTime::now()))
}

/// "sigcord-debug-2026-12-15.txt"
// Not translated: a file's name, the same wherever it's opened.
pub fn file_name(now: SystemTime) -> String {
    format!("sigcord-debug-{}.txt", device::utc_date(now))
}

/// The report as a .txt in `out_dir` (for the share sheet, or to attach).
// Not translated: the apps' own mistake.
pub fn export(out_dir: &Path, backend: &str) -> io::Result<PathBuf> {
    std::fs::create_dir_all(out_dir)?;
    let now = SystemTime::now();
    let path = out_dir.join(file_name(now));
    let dir = dir().ok_or_else(|| io::Error::other("the debug log isn't on"))?;
    let text = format!("{}{}", header(backend, now), file::read(&dir, None));
    std::fs::write(&path, text)?;
    Ok(path)
}

#[cfg(test)]
mod tests;
