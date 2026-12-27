//! Choosing files, saving them and handing them to the system: GPUI's
//! dialogs, and in a browser, which GPUI has none for, the page's
//! (web.rs): its file picker, and downloads.

use anyhow::Result;
use gpui_kit::{App, PathPromptOptions};
use std::future::Future;
use std::path::{Path, PathBuf};

#[cfg(target_arch = "wasm32")]
mod web;

/// Ask for files: at once, not when it's awaited. As GPUI's, the outer
/// error is a dialog that went without an answer.
pub fn choose(options: PathPromptOptions, cx: &App) -> impl Future<Output = Result<Result<Option<Vec<PathBuf>>>>> + 'static {
    #[cfg(target_arch = "wasm32")]
    let (rx, _) = (web::choose(options.multiple), cx);
    #[cfg(not(target_arch = "wasm32"))]
    let rx = cx.prompt_for_paths(options);
    async move { Ok(rx.await?) }
}

/// Ask where to save a file, called `name` unless they say otherwise. Say
/// [`saved`] once it's written.
pub fn save(dir: &Path, name: Option<&str>, cx: &App) -> impl Future<Output = Result<Result<Option<PathBuf>>>> + 'static {
    #[cfg(target_arch = "wasm32")]
    let (rx, _, _) = (web::save(name), dir, cx);
    #[cfg(not(target_arch = "wasm32"))]
    let rx = cx.prompt_for_new_path(dir, name);
    async move { Ok(rx.await?) }
}

/// The file [`save`] asked for is whole: a page's goes to the browser as a
/// download only now.
pub fn saved(path: &Path) {
    #[cfg(target_arch = "wasm32")]
    web::download(path);
    #[cfg(not(target_arch = "wasm32"))]
    let _ = path;
}

/// Open it in the system's app for it; a page can only download it. It was
/// fetched first, and sigcord may be locked by now: then once it's open.
pub fn open(path: &Path, cx: &mut App) {
    if crate::app_lock::look(cx) {
        let path = path.to_path_buf();
        return crate::app_lock::hold(Box::new(move |_, _, cx| open(&path, cx)), cx);
    }
    #[cfg(target_arch = "wasm32")]
    web::download(path);
    #[cfg(not(target_arch = "wasm32"))]
    cx.open_with_system(path);
}
