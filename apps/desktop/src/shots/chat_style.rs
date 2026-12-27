//! The states of chat colours and wallpapers (docs/design/chat-colours.md):
//! #general on a photo in a dark theme and on a gradient in Light, the page
//! where they're chosen, and the colour editor. All of it is taken back
//! after.

use super::*;
use crate::appearance::{choose, Choice};
use crate::theme::ThemeId;
use guild_core::chat_style::{Color, Paper, Place, Reset};

pub(super) async fn shots(handle: AnyWindowHandle, app: &Entity<GuildApp>, you: &Client, rt: &crate::bridge::Rt, chat: guild_core::GroupId, paths: [PathBuf; 4], cx: &mut AsyncApp) {
    let [photo, light, page, editor] = paths;
    let place = Place::Chat(chat);
    you.set_chat_color(&place, Color::Preset { id: "fluorescent".into() });
    let (y, p) = (you.clone(), place.clone());
    let _ = rt.spawn(async move { y.set_wallpaper_photo(&p, picture(1440, 900, 0x27_4690, 0xf6_ae2d, 0xff_f3c4, true), (1440, 900)).await }).await;
    settle(cx, 600).await;
    frames(handle, cx).await;
    let _ = capture(handle, photo, cx);

    let form = cx.update_window(handle, |_, w, cx| app.update(cx, |a, cx| crate::app::chat_style::page::open(cx.entity(), a, place.clone(), w, cx))).ok();
    settle(cx, 400).await;
    frames(handle, cx).await;
    let _ = capture(handle, page, cx);
    if let Some(form) = form {
        let _ = cx.update_window(handle, |_, _, cx| form.update(cx, |f, cx| f.debug_edit(cx)));
        frames(handle, cx).await;
        let _ = capture(handle, editor, cx);
    }
    let _ = cx.update_window(handle, |_, w, cx| {
        use gpui_kit::component::WindowExt as _;
        w.close_all_dialogs(cx);
    });

    you.set_wallpaper(&place, Paper::Preset { id: "peach".into() });
    let _ = cx.update(|cx| choose(Choice::Theme(ThemeId::Light), cx));
    settle(cx, 400).await;
    frames(handle, cx).await;
    let _ = capture(handle, light, cx);
    let _ = cx.update(|cx| choose(Choice::Theme(crate::theme::DEFAULT), cx));
    for what in [Reset::Color, Reset::Wallpaper] {
        you.reset_chat_style(&place, what);
    }
}
