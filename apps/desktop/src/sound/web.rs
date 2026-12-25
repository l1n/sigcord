//! Sounds in a browser: the page's own player, given the file as a blob.

use std::path::Path;
use wasm_bindgen::JsCast;
use web_sys::{Blob, BlobPropertyBag, HtmlAudioElement, Url};

pub struct Player {
    audio: HtmlAudioElement,
    url: String,
}

fn failed(e: wasm_bindgen::JsValue) -> std::io::Error {
    std::io::Error::other(format!("{e:?}"))
}

impl Player {
    pub fn start(path: &Path) -> std::io::Result<Self> {
        let bytes = std::fs::read(path)?;
        let kind = BlobPropertyBag::new();
        kind.set_type(if super::is_wav(path) { "audio/wav" } else { "audio/mp4" });
        let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(&bytes[..]));
        let blob = Blob::new_with_u8_array_sequence_and_options(&parts, &kind).map_err(failed)?;
        let url = Url::create_object_url_with_blob(&blob).map_err(failed)?;
        let audio = HtmlAudioElement::new_with_src(&url).map_err(failed)?;
        let p = Player { audio, url };
        p.play()?;
        Ok(p)
    }

    fn play(&self) -> std::io::Result<()> {
        // What it promises is told by `ended` too.
        let playing = self.audio.play().map_err(failed)?;
        wasm_bindgen_futures::spawn_local(async move {
            if let Err(e) = wasm_bindgen_futures::JsFuture::from(playing).await {
                tracing::warn!("a sound didn't play: {e:?}");
            }
        });
        Ok(())
    }

    pub fn pause(&self, on: bool) {
        if on {
            let _ = self.audio.pause();
        } else {
            let _ = self.play();
        }
    }

    /// Once it's over: whether it played to its end.
    pub fn ended(&self) -> Option<bool> {
        if self.audio.error().is_some() {
            return Some(false);
        }
        self.audio.ended().then_some(true)
    }

    /// Play it to its end with nobody holding it.
    pub fn forget(self) {
        let audio = self.audio.clone();
        let done = wasm_bindgen::closure::Closure::once_into_js(move || drop(self));
        audio.set_onended(Some(done.unchecked_ref()));
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.audio.pause();
        let _ = Url::revoke_object_url(&self.url);
    }
}
