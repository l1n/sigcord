//! Posts from Discord, in its markdown (docs/design/bridges-markdown.md):
//! in the dark and the light theme, on a wallpaper, and zoomed in until the
//! chat is narrow. The phone's pictures have the same posts
//! (integration_test/markdown_shots_test.dart).

use super::*;
use crate::appearance::{choose, Choice};
use crate::theme::ThemeId;
use guild_core::chat_style::{page::SwitchId, Paper, Place, Reset};

pub(super) async fn shots(handle: AnyWindowHandle, app: &Entity<GuildApp>, paths: [PathBuf; 7], cx: &mut AsyncApp) {
    let [dark, shown, end, light, paper, cards, narrow] = paths;
    let Ok((you, rt)) = cx.update_window(handle, |_, _, cx| (app.read(cx).client.clone(), app.read(cx).rt.clone())) else { return };
    let Some(ada) = BOTS.get().and_then(|b| b.first().cloned()) else { return };
    let Ok(Some(general)) = cx.update_window(handle, |_, _, cx| app.read(cx).debug_group_of("general")) else { return };
    let a = ada.clone();
    let made = rt
        .spawn(async move {
            for (name, text) in guild_core::demo::DISCORD_POSTS {
                a.bridge_post(&general, name, text, vec![], None).await?;
            }
            Ok::<_, guild_core::ClientError>(())
        })
        .await;
    if !matches!(made, Ok(Ok(()))) {
        tracing::error!("posts from Discord: {made:?}");
    }
    settle(cx, 800).await;
    let _ = cx.update_window(handle, |_, _, cx| {
        app.update(cx, |a, cx| {
            a.debug_select_channel("general", cx);
            a.debug_select_member("", cx);
            a.debug_clear_toasts(cx);
        })
    });
    settle(cx, 400).await;
    frames(handle, cx).await;
    let near = |what: &'static str, cx: &mut AsyncApp| {
        // (The bridge's account wrote them all.)
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_scroll_near("Ada", what, cx)));
    };
    near("drops this preview", cx);
    frames(handle, cx).await;
    let _ = capture(handle, dark, cx);
    near("Night watch", cx);
    let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_reveal_spoilers(cx)));
    frames(handle, cx).await;
    let _ = capture(handle, shown, cx);
    near("Roof rota", cx);
    frames(handle, cx).await;
    let _ = capture(handle, end, cx);
    near("Night watch", cx);

    let _ = cx.update(|cx| choose(Choice::Theme(ThemeId::Light), cx));
    settle(cx, 300).await;
    frames(handle, cx).await;
    let _ = capture(handle, light, cx);
    let place = Place::Chat(general);
    you.set_wallpaper(&place, Paper::Preset { id: "sunset".into() });
    for (path, theme, dim, what) in [(cards, ThemeId::Light, false, "Roof rota"), (paper, crate::theme::DEFAULT, true, "Night watch")] {
        you.set_wallpaper_switch(&place, SwitchId::Dim, dim);
        let _ = cx.update(|cx| choose(Choice::Theme(theme), cx));
        near(what, cx);
        settle(cx, 500).await;
        frames(handle, cx).await;
        let _ = capture(handle, path, cx);
    }
    you.reset_chat_style(&place, Reset::Wallpaper);

    let _ = cx.update(|cx| crate::zoom::choose(200, cx));
    // Once the note has gone.
    settle(cx, 1600).await;
    near("Roof rota", cx);
    frames(handle, cx).await;
    let _ = capture(handle, narrow, cx);
}
