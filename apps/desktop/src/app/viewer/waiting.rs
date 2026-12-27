//! A photo or video still waiting to be sent, full size: a click on its
//! thumbnail above a composer (the channel's, a thread's) or in New Post
//! opens the viewer, among the ones waiting with it (docs/design/
//! image-viewer.md, Before it's sent). It's the person's own file and nobody
//! has it yet, so there's nothing to copy, save or go to: the viewer zooms,
//! and Remove takes the one shown out of the message. Enter or Space opens
//! a thumbnail with the keyboard on it. Closing gives the keyboard back to
//! what had it, so the caret is where it was. The phone's twin is
//! mobile/app/lib/waiting_view.dart.

use super::*;
use std::path::Path;

/// Where the files shown wait.
#[derive(Clone)]
enum Place {
    Composer(paste::Stage),
    Post(WeakEntity<forum::PostForm>),
}

/// What the viewer knows of files not sent yet.
pub(in crate::app) struct Unsent {
    place: Place,
    window: AnyWindowHandle,
    /// What had the keyboard: the composer, or the thumbnail itself.
    focus: Option<FocusHandle>,
}

impl Unsent {
    /// The viewer closed (`viewer` was its focus): the keyboard goes back,
    /// unless something else took it since.
    pub(super) fn give_back_focus(self, viewer: FocusHandle, cx: &mut Context<GuildApp>) {
        let Some(focus) = self.focus else { return };
        cx.defer(move |cx| {
            let _ = self.window.update(cx, |_, window, cx| {
                if window.focused(cx).is_none_or(|now| now == viewer) {
                    window.focus(&focus, cx);
                }
            });
        });
    }
}

/// How the viewer shows a waiting file: a picture or a video, by its name
/// (as its thumbnail goes); None for anything else.
fn pic(f: &PendingFile) -> Option<Pic> {
    if is_image_path(&f.path) {
        Some(Pic::File(AttSrc::Local(f.clone())))
    } else if guild_core::file_types::type_of_name(&f.path.to_string_lossy()).starts_with("video/") {
        Some(Pic::Video(AttSrc::Local(f.clone())))
    } else {
        None
    }
}

fn path_of(item: &Item) -> Option<&Path> {
    match &item.pic {
        Pic::File(AttSrc::Local(f)) | Pic::Video(AttSrc::Local(f)) => Some(&f.path),
        _ => None,
    }
}

/// A thumbnail to click, or to open with Enter or Space. A click leaves the
/// keyboard with the composer.
fn thumb(id: impl Into<ElementId>, selector: String, name: &str, preview: impl IntoElement) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(move || selector)
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        // Drawn over the picture, so it takes no room.
        .border_2()
        .border_color(gpui_kit::transparent_black())
        .focus_visible(|s| s.border_color(t::accent()))
        .tab_index(0)
        .role(Role::Button)
        .aria_label(guild_core::chat_words::open_waiting(name))
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .child(preview)
}

/// New Post's picture or video, if one is chosen, as [`thumb`].
pub(in crate::app) fn opens_post_file(form: &Entity<forum::PostForm>, app: &Entity<GuildApp>, file: Option<&PathBuf>, preview: Div) -> AnyElement {
    let Some(path) = file.cloned() else { return preview.into_any_element() };
    let (form, app) = (form.downgrade(), app.clone());
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    thumb("post-file-open", "post-file-open".into(), &name, preview)
        .flex_none()
        .on_click(move |_, window, cx| app.update(cx, |a, cx| a.view_post_file(form.clone(), path.clone(), window, cx)))
        .into_any_element()
}

impl GuildApp {
    /// `preview`, the `i`th file's waiting above that composer, opening it
    /// full size if the viewer shows such files.
    pub(in crate::app) fn opens_unsent(&self, at: paste::Stage, i: usize, src: &AttSrc, preview: AnyElement, cx: &mut Context<Self>) -> AnyElement {
        let AttSrc::Local(f) = src else { return preview };
        if pic(f).is_none() {
            return preview;
        }
        let id = if at == paste::Stage::Channel { "waiting-open" } else { "thread-waiting-open" };
        let path = f.path.clone();
        thumb((id, i), format!("{id}-{i}"), &src.name(), preview)
            .size_full()
            .on_click(cx.listener(move |this, _, window, cx| this.view_unsent(at, &path, window, cx)))
            .into_any_element()
    }

    /// The viewer on the file at `path`, among those waiting above that
    /// composer.
    pub(in crate::app) fn view_unsent(&mut self, at: paste::Stage, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let items: Vec<Item> = self.staged(at).iter().filter_map(|f| Some(unsent_item(f, pic(f)?))).collect();
        let Some(index) = items.iter().position(|i| path_of(i) == Some(path)) else { return };
        self.open_unsent(items, index, Place::Composer(at), window, cx);
    }

    fn view_post_file(&mut self, form: WeakEntity<forum::PostForm>, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let f = PendingFile { size: std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0), path, photos: None };
        // By its bytes, as the form shows it.
        let shown = if media::image_head(&f.path).is_some() { Pic::File(AttSrc::Local(f.clone())) } else { Pic::Video(AttSrc::Local(f.clone())) };
        self.open_unsent(vec![unsent_item(&f, shown)], 0, Place::Post(form), window, cx);
    }

    fn open_unsent(&mut self, items: Vec<Item>, index: usize, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        let focus = window.focused(cx);
        self.open_viewer(items, index, window, cx);
        if let Some(v) = self.viewing.open.as_mut() {
            v.unsent = Some(Unsent { place, window: window.window_handle(), focus });
        }
    }

    /// Remove: the file shown out of the message. The one after it shows
    /// (the one before, after the last); with none left the viewer closes.
    pub(super) fn viewer_remove(&mut self, cx: &mut Context<Self>) {
        let Some(v) = self.viewing.open.as_mut() else { return };
        let Some(place) = v.unsent.as_ref().map(|u| u.place.clone()) else { return };
        let Some(path) = path_of(&v.items[v.index]).map(Path::to_path_buf) else { return };
        if v.items.len() == 1 {
            self.close_viewer(cx);
        } else {
            v.items.remove(v.index);
            v.index = v.index.min(v.items.len() - 1);
            (v.dims, v.zoom, v.pan) = (None, 1., (0., 0.));
            // A video removed stops.
            self.stop_viewer_video(cx);
        }
        match place {
            Place::Composer(at) => {
                if let Some(staged) = self.staged_mut(at) {
                    staged.retain(|f| f.path != path);
                }
            }
            Place::Post(form) => {
                let _ = form.update(cx, |f, cx| f.drop_file(&path, cx));
            }
        }
        cx.notify();
    }

    /// The screenshots' click on the `i`th file waiting above the channel's
    /// composer.
    #[allow(dead_code)]
    pub fn debug_view_unsent(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = self.staged(paste::Stage::Channel).get(i).map(|f| f.path.clone()) {
            self.view_unsent(paste::Stage::Channel, &path, window, cx);
        }
    }

    /// What the viewer shows, for the tests: its name, its place and how
    /// many there are.
    #[cfg(test)]
    pub(in crate::app) fn viewer_shows(&self) -> Option<(String, usize, usize)> {
        self.viewing.open.as_ref().map(|v| (v.items[v.index].name.clone(), v.index, v.items.len()))
    }
}

fn unsent_item(f: &PendingFile, pic: Pic) -> Item {
    let src = AttSrc::Local(f.clone());
    Item { name: src.name(), size: src.size(), pic, at: None, link: None, forward: None }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn what_opens() {
        let kind = |name: &str| pic(&PendingFile { path: PathBuf::from(name), size: 1, photos: None }).map(|p| p.video());
        for n in ["a.png", "a.JPG", "a.webp", "a.gif"] {
            assert_eq!(kind(n), Some(false), "{n}");
        }
        for n in ["a.mp4", "a.MOV", "a.m4v"] {
            assert_eq!(kind(n), Some(true), "{n}");
        }
        for n in ["a.txt", "a.pdf", "a.heic", "README"] {
            assert_eq!(kind(n), None, "{n}");
        }
    }
}
