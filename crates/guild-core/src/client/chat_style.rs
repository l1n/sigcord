//! Chat colours and wallpapers for the apps (docs/design/chat-colours.md):
//! what a chat looks like, the page where that's chosen, and the photos.
//! Any change says [`Change::ChatStyle`]: ask for the open chat's look
//! again.

use super::*;
use crate::admin_view::Confirm;
use crate::chat_style::custom::Draft;
use crate::chat_style::deep::Depth;
use crate::chat_style::ink::{Look, Theme};
use crate::chat_style::page::{Page, SwitchId};
use crate::chat_style::{photo, Color, Paper, Place, Reset, SignalPhoto, Styles};

/// A chosen photo is read up to here.
const MOST_READ: u64 = crate::my_profile::PHOTO_MAX_INPUT as u64;

impl Client {
    /// What `chat` looks like in `theme`: from memory, so it can be asked
    /// for as the chat is drawn.
    pub fn chat_look(&self, chat: &GroupId, theme: &Theme) -> Look {
        self.inner.engine.lock().unwrap().chat_look(&Place::Chat(*chat), theme)
    }

    pub fn chat_style_page(&self, place: &Place, theme: &Theme) -> Page {
        self.inner.engine.lock().unwrap().style_page(place, theme)
    }

    fn restyle<T>(&self, place: &Place, f: impl FnOnce(&mut Styles, &[Place]) -> T) -> T {
        let (out, changes) = self.inner.engine.lock().unwrap().restyle(place, f);
        self.emit(changes);
        out
    }

    pub fn set_chat_color(&self, place: &Place, color: Color) {
        self.restyle(place, |s, _| s.set_color(place, Some(color)));
    }

    /// A preset, or none; for a photo, [`Client::set_wallpaper_photo`].
    pub fn set_wallpaper(&self, place: &Place, paper: Paper) {
        self.restyle(place, |s, outer| s.set_paper(place, outer, paper));
    }

    pub fn set_wallpaper_switch(&self, place: &Place, which: SwitchId, on: bool) {
        self.restyle(place, |s, _| match which {
            SwitchId::Blur => s.set_blur(place, on),
            SwitchId::Dim => s.set_dim(place, on),
        });
    }

    pub fn reset_chat_style(&self, place: &Place, what: Reset) {
        self.restyle(place, |s, _| s.reset(place, what));
    }

    /// A picked photo behind `place`'s messages: our own copy of it
    /// (chat_style/photo.rs), for a screen of so many pixels.
    pub async fn set_wallpaper_photo(&self, place: &Place, bytes: Vec<u8>, screen: (u32, u32)) -> CResult<()> {
        let made = tokio::task::spawn_blocking(move || photo::make(&bytes, screen)).await;
        let (copies, about) = made.map_err(|e| ClientError::Io(e.to_string()))?.map_err(|e| ClientError::said(|| e.to_string()))?;
        let changes = self.inner.engine.lock().unwrap().set_wallpaper_photo(place, copies, about, false);
        self.emit(changes);
        Ok(())
    }

    /// [`Client::set_wallpaper_photo`], from the file that was picked. The
    /// file stays as it is.
    pub async fn set_wallpaper_file(&self, place: &Place, path: &std::path::Path, screen: (u32, u32)) -> CResult<()> {
        let path = path.to_path_buf();
        let read = tokio::task::spawn_blocking(move || match std::fs::metadata(&path)?.len() {
            n if n > MOST_READ => Ok(None),
            _ => std::fs::read(&path).map(Some),
        });
        let bytes = read.await.map_err(|e| ClientError::Io(e.to_string()))?.map_err(|e| ClientError::Io(e.to_string()))?;
        let bytes = bytes.ok_or_else(|| ClientError::said(|| crate::my_profile::ProfileError::PhotoTooBig.to_string()))?;
        self.set_wallpaper_photo(place, bytes, screen).await
    }

    /// The photos a Signal app had as wallpapers, once: fetched as the
    /// phone sent them with its history, and used where there's still no
    /// wallpaper of the place's own. One that can't be had is left out.
    pub(super) fn signals_wallpapers(&self, photos: Vec<SignalPhoto>) {
        if photos.is_empty() {
            return;
        }
        let c = self.clone();
        self.inner.rt.spawn(async move {
            for p in photos {
                let place = p.chat.map_or(Place::All, Place::Chat);
                let made = match c.attachment_unkept(&p.file).await {
                    // Which screen it'll be on isn't known here: as big as
                    // one is ever kept.
                    Ok(bytes) => tokio::task::spawn_blocking(move || photo::make(&bytes, (photo::MAX_SIDE, photo::MAX_SIDE))).await.ok().and_then(Result::ok),
                    Err(e) => {
                        tracing::info!("a wallpaper from Signal couldn't be fetched: {e}");
                        None
                    }
                };
                let Some((copies, about)) = made else { continue };
                let changes = {
                    let mut e = c.inner.engine.lock().unwrap();
                    match e.styles().own(&place).is_some_and(|o| o.wallpaper.is_some()) {
                        true => vec![],
                        false => {
                            let mut out = e.set_wallpaper_photo(&place, copies, about, false);
                            out.extend(e.restyle(&place, |s, _| s.set_dim(&place, p.dim)).1);
                            out
                        }
                    }
                };
                c.emit(changes);
            }
        });
    }

    /// A wallpaper's photo, or its blurred copy, as a JPEG, and as deep as
    /// the look says ([`Paper::Photo`](crate::chat_style::ink::Paper)). The
    /// first time that copy is made, which takes a moment, and then kept:
    /// not for the UI's thread.
    pub fn wallpaper(&self, id: &str, blurred: bool, depth: Option<Depth>) -> Option<Vec<u8>> {
        let Some(depth) = depth else { return self.wallpaper_as_it_is(id, blurred) };
        let store = self.store();
        if let Some(made) = store.as_ref().and_then(|s| s.deep_wallpaper(id, blurred, depth)) {
            return Some(made);
        }
        let made = photo::deep_copy(&self.wallpaper_as_it_is(id, blurred)?, depth)?;
        if let Some(store) = store {
            let op = crate::store::StoreOp::DeepWallpaper { id: id.into(), blurred, depth, jpeg: made.clone() };
            if let Err(e) = store.write(&[op], false) {
                tracing::warn!("a wallpaper's copy wasn't kept: {e}");
            }
        }
        Some(made)
    }

    fn wallpaper_as_it_is(&self, id: &str, blurred: bool) -> Option<Vec<u8>> {
        if let Some(c) = self.inner.engine.lock().unwrap().held_wallpaper(id) {
            return Some(if blurred { c.blurred.clone() } else { c.plain.clone() });
        }
        self.store()?.wallpaper(id, blurred)
    }

    // ------------------------------------------------ colours of our own

    /// To start from: a new one's, or the one to change.
    pub fn color_draft(&self, id: Option<&str>) -> Draft {
        let e = self.inner.engine.lock().unwrap();
        id.and_then(|id| e.styles().custom().iter().find(|c| c.id == id)).map(Draft::of).unwrap_or_default()
    }

    /// Before it's saved, if it changes more than one chat.
    pub fn save_color_ask(&self, draft: &Draft) -> Option<Confirm> {
        self.inner.engine.lock().unwrap().styles().save_ask(draft.id.as_deref()?)
    }

    /// Save it, and choose a new one for `place`.
    pub fn save_color(&self, place: &Place, draft: &Draft) {
        self.restyle(place, |s, _| {
            if let (Some(id), None) = (s.save_custom(draft.id.as_deref(), draft.ramp()), &draft.id) {
                s.set_color(place, Some(Color::Custom { id }));
            }
        });
    }

    pub fn duplicate_color(&self, id: &str) {
        self.restyle(&Place::All, |s, _| s.duplicate_custom(id));
    }

    /// Before it's deleted, if some chat has it.
    pub fn delete_color_ask(&self, id: &str) -> Option<Confirm> {
        self.inner.engine.lock().unwrap().styles().delete_ask(id)
    }

    pub fn delete_color(&self, id: &str) {
        self.restyle(&Place::All, |s, _| s.delete_custom(id));
    }
}
