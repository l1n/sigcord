//! The states of chat colours and wallpapers (docs/design/chat-colours.md):
//! #general on each kind of wallpaper, as deep colour and on cards, in a
//! dark theme and in Light, the page where they're chosen, and the colour
//! editor. All of it is taken back after.

use super::*;
use crate::appearance::{choose, Choice};
use crate::theme::ThemeId;
use guild_core::chat_style::page::SwitchId;
use guild_core::chat_style::{Color, Paper, Place, Reset};

pub(super) async fn shots(handle: AnyWindowHandle, app: &Entity<GuildApp>, you: &Client, rt: &crate::bridge::Rt, chat: guild_core::GroupId, papers: [[PathBuf; 4]; 3], page: [PathBuf; 3], nested: PathBuf, cx: &mut AsyncApp) {
    let place = Place::Chat(chat);
    let [deep, cards, editor] = page;
    // From wherever the states before left it, and back there after.
    let _ = cx.update_window(handle, |_, _, cx| {
        app.update(cx, |a, cx| {
            a.debug_close_menus(cx);
            a.debug_clear_toasts(cx);
            a.debug_select_channel("general", cx);
            // The member list, with nobody's profile over it.
            a.debug_select_member("", cx);
        })
    });
    // (Drawn by hand all through: a locked Mac draws nothing by itself.)
    frames(handle, cx).await;
    // The same messages as in the phone's pictures (chat_style_shots.dart).
    let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_scroll_near("Grace", "2am build", cx)));
    frames(handle, cx).await;
    for (paper, [deep, cards, light, light_cards]) in [Some("sunset"), Some("aqua"), None].into_iter().zip(papers) {
        match paper {
            Some(id) => you.set_wallpaper(&place, Paper::Preset { id: id.into() }),
            None => {
                let (y, p) = (you.clone(), place.clone());
                let _ = rt.spawn(async move { y.set_wallpaper_photo(&p, scene(1720, 1120), (1720, 1120)).await }).await;
            }
        }
        for (path, theme, dim) in [(light, ThemeId::Light, true), (light_cards, ThemeId::Light, false), (cards, crate::theme::DEFAULT, false), (deep, crate::theme::DEFAULT, true)] {
            you.set_wallpaper_switch(&place, SwitchId::Dim, dim);
            let _ = cx.update(|cx| choose(Choice::Theme(theme), cx));
            settle(cx, 300).await;
            frames(handle, cx).await;
            // Core is slow here, unoptimised (dev-loop.toml), and makes a
            // photo's deep copy the first time it's shown.
            for _ in 0..600 {
                if app.read_with(cx, |a, _| a.debug_wallpaper_ready()) {
                    break;
                }
                settle(cx, 100).await;
            }
            frames(handle, cx).await;
            let _ = capture(handle, path, cx);
        }
    }
    let _ = cx.update(|cx| choose(Choice::Theme(ThemeId::Nested), cx));
    you.set_wallpaper_switch(&place, SwitchId::Dim, false);
    settle(cx, 500).await;
    frames(handle, cx).await;
    let _ = capture(handle, nested, cx);
    let _ = cx.update(|cx| choose(Choice::Theme(crate::theme::DEFAULT), cx));

    // The page, over the photo.
    you.set_chat_color(&place, Color::Preset { id: "fluorescent".into() });
    let form = cx.update_window(handle, |_, w, cx| app.update(cx, |a, cx| crate::app::chat_style::page::open(cx.entity(), a, place.clone(), w, cx))).ok();
    for (path, dim) in [(cards, false), (deep, true)] {
        you.set_wallpaper_switch(&place, SwitchId::Dim, dim);
        settle(cx, 300).await;
        frames(handle, cx).await;
        for _ in 0..600 {
            if form.as_ref().is_none_or(|f| f.read_with(cx, |f, _| f.debug_ready())) {
                break;
            }
            settle(cx, 100).await;
        }
        frames(handle, cx).await;
        let _ = capture(handle, path, cx);
    }
    if let Some(form) = form {
        let _ = cx.update_window(handle, |_, _, cx| form.update(cx, |f, cx| f.debug_edit(cx)));
        frames(handle, cx).await;
        let _ = capture(handle, editor, cx);
    }
    let _ = cx.update_window(handle, |_, w, cx| {
        use gpui_kit::component::WindowExt as _;
        w.close_all_dialogs(cx);
    });
    for what in [Reset::Color, Reset::Wallpaper] {
        you.reset_chat_style(&place, what);
    }
    let _ = cx.update_window(handle, |_, _, cx| {
        app.update(cx, |a, cx| {
            a.debug_select_channel("memes", cx);
            a.debug_select_member("Ada", cx);
        })
    });
    settle(cx, 400).await;
}

/// What's open now, in a server with a wallpaper: as deep colour, and on
/// cards.
pub(super) async fn beside(handle: AnyWindowHandle, you: &Client, server: &guild_core::ServerId, paths: [PathBuf; 2], cx: &mut AsyncApp) {
    let place = Place::Server(server.clone());
    you.set_wallpaper(&place, Paper::Preset { id: "aqua".into() });
    for (path, dim) in paths.into_iter().zip([true, false]) {
        you.set_wallpaper_switch(&place, SwitchId::Dim, dim);
        settle(cx, 300).await;
        frames(handle, cx).await;
        let _ = capture(handle, path, cx);
    }
    you.reset_chat_style(&place, Reset::Wallpaper);
    settle(cx, 200).await;
    frames(handle, cx).await;
}

/// A lake at dusk, as the phone's shots have it (chat_style_shots.dart),
/// out of 430 by 560.
pub(super) fn scene(w: u32, h: u32) -> Vec<u8> {
    const FAR: &[(f32, f32)] = &[(0., 330.), (70., 250.), (120., 300.), (190., 214.), (262., 310.), (330., 262.), (430., 340.), (430., 400.), (0., 400.)];
    const NEAR: &[(f32, f32)] = &[(0., 360.), (60., 318.), (140., 352.), (230., 300.), (320., 356.), (430., 316.), (430., 400.), (0., 400.)];
    const LEFT: &[(f32, f32)] = &[(0., 560.), (0., 452.), (22., 392.), (40., 442.), (60., 368.), (84., 448.), (100., 408.), (122., 470.), (142., 442.), (166., 502.), (206., 522.), (266., 560.)];
    const RIGHT: &[(f32, f32)] = &[(430., 560.), (430., 470.), (410., 418.), (394., 462.), (372., 404.), (352., 478.), (326., 494.), (286., 560.)];
    let inside = |of: &[(f32, f32)], x: f32, y: f32| (0..of.len()).filter(|&i| {
        let ((ax, ay), (bx, by)) = (of[i], of[(i + 1) % of.len()]);
        (ay > y) != (by > y) && x < (bx - ax) * (y - ay) / (by - ay) + ax
    }).count() % 2 == 1;
    let mixed = |a: u32, b: u32, t: f32| guild_core::chat_style::ink::mix(a, b, t as f64);
    let scale = (w as f32 / 430.).max(h as f32 / 560.);
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for row in 0..h {
        for col in 0..w {
            let (x, y) = ((col as f32 - w as f32 / 2.) / scale + 215., (row as f32 - h as f32 / 2.) / scale + 280.);
            let c = if inside(LEFT, x, y) || inside(RIGHT, x, y) {
                0x1c2742
            } else if y >= 380. {
                let lit = [(270., 392., 60.), (262., 410., 76.), (278., 430., 46.)].iter().any(|&(l, t, w)| (l..l + w).contains(&x) && (t..t + 3.).contains(&y));
                let water = mixed(0xe8a489, 0x28446f, (y - 380.) / 180.);
                if lit { mixed(water, 0xffe6b8, 0.8) } else { water }
            } else if inside(NEAR, x, y) {
                0x4a4a78
            } else if inside(FAR, x, y) {
                0x7d6a93
            } else if (x - 300.).hypot(y - 292.) < 34. {
                0xfff3cf
            } else {
                let t = y / 560.;
                if t < 0.42 { mixed(0x3b5fa8, 0xe79a8d, t / 0.42) } else { mixed(0xe79a8d, 0xffd59b, ((t - 0.42) / 0.2).min(1.)) }
            };
            px.extend([(c >> 16) as u8, (c >> 8) as u8, c as u8, 255]);
        }
    }
    guild_core::png::encode_rgba(w, h, &px)
}
