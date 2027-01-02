//! The page's file picker and downloads. Files chosen are copied into the
//! page's own (web-std), where the app reads them as on any desktop.

use anyhow::Result;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use tokio::sync::oneshot::{self, Receiver, Sender};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{spawn_local, JsFuture};
use web_sys::{Blob, HtmlAnchorElement, HtmlInputElement, Url};

/// A new folder each time: two files may have one name.
fn folder(kind: &str) -> std::io::Result<PathBuf> {
    static N: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(kind).join(N.fetch_add(1, Ordering::Relaxed).to_string());
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn element<T: JsCast>(name: &str) -> Option<T> {
    web_sys::window()?.document()?.create_element(name).ok()?.dyn_into().ok()
}

pub fn choose(multiple: bool) -> Receiver<Result<Option<Vec<PathBuf>>>> {
    let (tx, rx) = oneshot::channel();
    let Some(input) = element::<HtmlInputElement>("input") else { return rx };
    input.set_type("file");
    input.set_multiple(multiple);
    // One of the two is told.
    let tx: Rc<RefCell<Option<Sender<Result<Option<Vec<PathBuf>>>>>>> = Rc::new(RefCell::new(Some(tx)));
    let (none, of) = (tx.clone(), input.clone());
    let chosen = Closure::once_into_js(move || {
        spawn_local(async move {
            let got = copy(&of).await;
            if let Err(e) = &got {
                tracing::warn!("the files chosen can't be read: {e:?}");
            }
            if let Some(tx) = tx.borrow_mut().take() {
                let _ = tx.send(Ok(got.ok()));
            }
        })
    });
    let cancelled = Closure::once_into_js(move || {
        if let Some(tx) = none.borrow_mut().take() {
            let _ = tx.send(Ok(None));
        }
    });
    input.set_onchange(Some(chosen.unchecked_ref()));
    input.set_oncancel(Some(cancelled.unchecked_ref()));
    input.click();
    rx
}

async fn copy(from: &HtmlInputElement) -> std::result::Result<Vec<PathBuf>, JsValue> {
    let failed = |e: std::io::Error| JsValue::from(e.to_string());
    let Some(files) = from.files() else { return Ok(vec![]) };
    let mut paths = vec![];
    for i in 0..files.length() {
        let Some(f) = files.get(i) else { continue };
        let bytes = js_sys::Uint8Array::new(&JsFuture::from(f.array_buffer()).await?).to_vec();
        let path = folder("chosen").map_err(failed)?.join(f.name());
        std::fs::write(&path, bytes).map_err(failed)?;
        paths.push(path);
    }
    Ok(paths)
}

pub fn save(name: Option<&str>) -> Receiver<Result<Option<PathBuf>>> {
    let (tx, rx) = oneshot::channel();
    let _ = tx.send(folder("saved").map(|d| Some(d.join(name.unwrap_or("sigcord")))).map_err(Into::into));
    rx
}

pub fn download(path: &Path) {
    let go = || -> std::result::Result<(), JsValue> {
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        let blob = Blob::new_with_u8_array_sequence(&js_sys::Array::of1(&js_sys::Uint8Array::from(&bytes[..])))?;
        let url = Url::create_object_url_with_blob(&blob)?;
        // Not translated: for the log.
        let link: HtmlAnchorElement = element("a").ok_or("no page")?;
        link.set_href(&url);
        link.set_download(&path.file_name().unwrap_or_default().to_string_lossy());
        link.click();
        // The browser takes it after this returns.
        spawn_local(async move {
            tokio::time::sleep(std::time::Duration::from_secs(60)).await;
            let _ = Url::revoke_object_url(&url);
        });
        Ok(())
    };
    if let Err(e) = go() {
        tracing::warn!("couldn't download {}: {e:?}", path.display());
    }
}
