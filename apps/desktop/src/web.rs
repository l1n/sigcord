//! The app in a browser tab (docs/design/web.md): how it starts there. The
//! rest is the app as it is; what the page has instead of a device or a
//! folder is beside what it stands in for (sound/web.rs, player/web.rs),
//! and core says what's missing (`DesktopOs::Web`).

use crate::{launch, start_demo, Begin, CallEngine, Rt, Start};
use gpui_kit::*;
use std::borrow::Cow;
use std::path::Path;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

/// Where the page puts what a desktop build has beside its binary: the
/// emoji, the icons, the fonts.
pub const RESOURCES: &str = "/app";

/// The page's loader calls this with those files in one piece
/// (scripts/web.py packs them).
#[wasm_bindgen]
pub async fn start(resources: Vec<u8>) -> Result<(), JsValue> {
    // Ours first: GPUI's takes no for an answer, ours doesn't.
    init_logging();
    gpui_kit::platform::web_init();
    // Not translated: no language is set yet, and the page that shows it (web/page.js) is in English.
    unpack(&resources).ok_or("sigcord's files came damaged. Reload the page.")?;
    drop(resources);
    let rt = Rt::new(tokio::runtime::Handle::current());
    let (demo, calls) = start_demo(&rt, std::env::temp_dir().join("signal-guilds-demo"), true).await.map_err(|e| format!("{e:#}"))?;
    let client = demo.you.clone();
    // Its world lasts as long as the page.
    std::mem::forget(demo);
    // Characters our fonts lack come from the browser's.
    let platform = gpui_web::WebPlatform::new_with_backend_and_font_fallback(false, Default::default(), gpui_web::CanvasFontFallback::EmojiAndCjk);
    launch(Application::with_platform(Rc::new(platform)).with_assets(crate::icons::WithOurs(Icons)), Start::Ready(client), Begin { rt, calls: CallEngine::Demo(calls), shots: None, keep_running: false });
    Ok(())
}

/// To the browser's console, and the debug log.
fn init_logging() {
    use tracing_subscriber::prelude::*;
    let file = guild_log::layer(guild_log::Options::new(crate::app::debug_log::log_dir(false), crate::app::debug_log::app_version()));
    let console = tracing_subscriber::fmt::layer().without_time().with_ansi(false).with_writer(|| Console(vec![]));
    tracing_subscriber::registry().with(console.with_filter(tracing_subscriber::EnvFilter::new("info"))).with(file).init();
    guild_log::started();
}

/// A line for the console, written when it's whole.
struct Console(Vec<u8>);

impl std::io::Write for Console {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Drop for Console {
    fn drop(&mut self) {
        web_sys::console::log_1(&String::from_utf8_lossy(&self.0).trim_end().into());
    }
}

/// Each file is its path's length, its path, its own length and itself,
/// the lengths 32 bits, little-endian.
fn unpack(mut rest: &[u8]) -> Option<()> {
    fn part<'a>(rest: &mut &'a [u8]) -> Option<&'a [u8]> {
        let (len, after) = rest.split_first_chunk::<4>()?;
        let (it, after) = after.split_at_checked(u32::from_le_bytes(*len) as usize)?;
        *rest = after;
        Some(it)
    }
    while !rest.is_empty() {
        let path = Path::new(RESOURCES).join(std::str::from_utf8(part(&mut rest)?).ok()?);
        std::fs::create_dir_all(path.parent()?).ok()?;
        std::fs::write(&path, part(&mut rest)?).ok()?;
    }
    Some(())
}

/// The fonts packed, for GPUI, which sees none of the browser's.
pub fn fonts() -> Vec<Cow<'static, [u8]>> {
    let Ok(dir) = std::fs::read_dir(Path::new(RESOURCES).join("fonts")) else { return vec![] };
    dir.flatten().filter_map(|f| std::fs::read(f.path()).ok()).map(Cow::Owned).collect()
}

/// gpui-kit's icons, which a desktop build carries inside it.
struct Icons;

impl AssetSource for Icons {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(std::fs::read(Path::new(RESOURCES).join(path)).ok().map(Cow::Owned))
    }
    fn list(&self, _: &str) -> Result<Vec<SharedString>> {
        Ok(vec![])
    }
}
