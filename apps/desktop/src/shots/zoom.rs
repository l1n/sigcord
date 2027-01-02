//! The app zoomed (docs/design/zoom.md), at 50, 150 and 200%: a chat with
//! its note, Settings, a dialog, a menu by the window's edge, a thread, a
//! picture in the viewer and the friend map.

use super::*;
use gpui_kit::component::WindowExt as _;

pub(super) const WHAT: usize = 7;

pub(super) async fn shots(handle: AnyWindowHandle, app: &Entity<GuildApp>, at: [(u16, [PathBuf; WHAT]); 3], cx: &mut AsyncApp) {
    let sky = std::env::temp_dir().join(format!("sigcord-zoom-{}.png", std::process::id()));
    let _ = std::fs::write(&sky, picture(1440, 900, 0x27_4690, 0xf6_ae2d, 0xff_f3c4, true));
    let picture = sky.clone();
    let _ = cx.update_window(handle, |_, window, cx| {
        app.update(cx, |a, cx| {
            a.debug_select_channel("general", cx);
            let Some((sid, root)) = a.server_id().zip(a.debug_ref_containing("evening owls")) else { return };
            a.run(cx, move |c| async move {
                let id = c.create_thread(&root, "Owl watch").await?;
                c.send_in_thread(&sid, &id, "the big one is back on the chimney", None).await
            });
            a.debug_stage_file(picture, cx);
            a.debug_send(window, cx);
        })
    });
    // Sent and drawn, however busy the machine is.
    for _ in 0..200 {
        settle(cx, 150).await;
        let _ = cx.update_window(handle, |_, w, cx| w.draw(cx).clear(cx));
        if cx.update(|cx| app.read(cx).debug_last_image_in()) {
            break;
        }
    }
    let _ = std::fs::remove_file(&sky);
    for (percent, [chat, settings, dialog, menu, thread, viewer, map]) in at {
        let _ = cx.update(|cx| crate::zoom::choose(percent, cx));
        frames(handle, cx).await;
        let _ = capture(handle, chat, cx);

        // Once the chat's note has gone.
        settle(cx, 1600).await;
        let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_appearance(window, cx)));
        settle(cx, 400).await;
        frames(handle, cx).await;
        let _ = capture(handle, settings, cx);
        let _ = cx.update_window(handle, |_, window, cx| window.close_all_dialogs(cx));

        let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| crate::forms::open_create_channel(cx.entity(), a, window, cx)));
        settle(cx, 400).await;
        frames(handle, cx).await;
        let _ = capture(handle, dialog, cx);
        let _ = cx.update_window(handle, |_, window, cx| window.close_all_dialogs(cx));

        settle(cx, 400).await;
        let _ = cx.update_window(handle, |_, window, cx| {
            // A person near the bottom right: the menu turns back inside.
            let far = point(window.viewport_size().width - px(40.), window.viewport_size().height - px(90.));
            app.update(cx, |a, cx| a.debug_message_menu(far, cx));
        });
        frames(handle, cx).await;
        let _ = capture(handle, menu, cx);
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_close_menus(cx)));

        let _ = cx.update_window(handle, |_, window, cx| {
            app.update(cx, |a, cx| {
                let id = a.debug_ref_containing("evening owls").and_then(|r| a.client.threads(&r.group).into_iter().find(|t| t.name == "Owl watch")).map(|t| t.id);
                if let Some(id) = id {
                    a.debug_open_thread(&id, window, cx);
                }
            })
        });
        settle(cx, 400).await;
        frames(handle, cx).await;
        let _ = capture(handle, thread, cx);
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_close_thread(cx)));

        let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_view_last_image(window, cx)));
        frames(handle, cx).await;
        let _ = capture(handle, viewer, cx);
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_close_viewer(cx)));

        let open = cx.update_window(handle, |_, window, cx| crate::friend_map::open(app.clone(), window, cx)).ok();
        if let Some(open) = open {
            for _ in 0..20 {
                settle(cx, 150).await;
                let _ = cx.update_window(handle, |_, w, cx| w.draw(cx).clear(cx));
                if !super::clock::held() && cx.update(|cx| open.read(cx).debug_loaded() >= 4) {
                    break;
                }
            }
        }
        frames(handle, cx).await;
        let _ = capture(handle, map, cx);
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.leave_map(cx)));
    }
    let _ = cx.update(|cx| crate::zoom::choose(guild_core::zoom::ACTUAL_SIZE, cx));
}

/// What gives way in a narrow window (app/narrow.rs), zoomed to `percent`,
/// or in the smallest one there is.
pub(super) async fn narrow(handle: AnyWindowHandle, app: &Entity<GuildApp>, paths: [PathBuf; 5], percent: Option<u16>, cx: &mut AsyncApp) {
    let _ = cx.update(|cx| crate::zoom::choose(percent.unwrap_or(guild_core::zoom::ACTUAL_SIZE), cx));
    if percent.is_none() {
        let _ = cx.update_window(handle, |_, window, _| window.resize(crate::zoom::LEAST));
    }
    // Once the note has gone.
    settle(cx, 1600).await;
    type Step = fn(&mut GuildApp, &mut Window, &mut Context<GuildApp>);
    let steps: [Step; 5] = [
        |a, _, cx| a.debug_narrow("channels", cx),
        |a, _, cx| {
            a.debug_narrow("chat", cx);
            a.debug_narrow("members", cx);
        },
        |a, w, cx| {
            a.debug_narrow("members", cx);
            crate::settings::open(cx.entity(), a, None, w, cx);
        },
        |a, w, cx| a.debug_switcher("ow", w, cx),
        |a, w, cx| a.debug_search("the", w, cx),
    ];
    for (path, step) in paths.into_iter().zip(steps) {
        let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| step(a, window, cx)));
        settle(cx, 500).await;
        frames(handle, cx).await;
        let _ = capture(handle, path, cx);
        let _ = cx.update_window(handle, |_, window, cx| {
            window.close_all_dialogs(cx);
            app.update(cx, |a, cx| a.debug_close_switcher(window, cx));
        });
    }
    let _ = cx.update_window(handle, |_, window, cx| app.update(cx, |a, cx| a.debug_close_search(window, cx)));
}

/// A photo behind a chat (app/chat_style.rs): in deep colour, and as it is
/// with the messages on cards; the page where it's chosen; and the member
/// list by it, or over it where there's no room.
pub(super) async fn wallpapers(handle: AnyWindowHandle, app: &Entity<GuildApp>, at: [(u16, [PathBuf; 4]); 3], cx: &mut AsyncApp) {
    use guild_core::chat_style::{page::SwitchId, Place, Reset};
    let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_select_channel("general", cx)));
    frames(handle, cx).await;
    let Some((you, chat)) = app.read_with(cx, |a, _| a.debug_ref_containing("evening owls").map(|r| (a.client.clone(), Place::Chat(r.group)))) else { return };
    let place = chat.clone();
    let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.run(cx, move |c| async move { c.set_wallpaper_photo(&place, chat_style::scene(1720, 1120), (1720, 1120)).await.map(|_| ()) })));
    for _ in 0..200 {
        if you.chat_style_page(&chat, &crate::theme::for_looks(false)).look.paper.is_some() {
            break;
        }
        settle(cx, 100).await;
    }
    for (percent, [deep, cards, picker, members]) in at {
        let _ = cx.update(|cx| crate::zoom::choose(percent, cx));
        // Once the note has gone.
        settle(cx, 1600).await;
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_scroll_near("Grace", "2am build", cx)));
        for (path, dim) in [(deep, true), (cards, false)] {
            you.set_wallpaper_switch(&chat, SwitchId::Dim, dim);
            photo_in(handle, cx, |cx| app.read_with(cx, |a, _| a.debug_wallpaper_ready())).await;
            let _ = capture(handle, path, cx);
        }
        let form = cx.update_window(handle, |_, w, cx| app.update(cx, |a, cx| crate::app::chat_style::page::open(cx.entity(), a, chat.clone(), w, cx))).ok();
        if let Some(form) = &form {
            photo_in(handle, cx, |cx| form.read_with(cx, |f, _| f.debug_ready())).await;
        }
        let _ = capture(handle, picker, cx);
        let _ = cx.update_window(handle, |_, window, cx| window.close_all_dialogs(cx));
        settle(cx, 400).await;
        // Beside the chat it's there already.
        let toggle = percent > 100;
        if toggle {
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_narrow("members", cx)));
        }
        frames(handle, cx).await;
        let _ = capture(handle, members, cx);
        if toggle {
            let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_narrow("members", cx)));
        }
    }
    you.reset_chat_style(&chat, Reset::Wallpaper);
    let _ = cx.update(|cx| crate::zoom::choose(guild_core::zoom::ACTUAL_SIZE, cx));
}

/// Core is slow here, unoptimised (dev-loop.toml), and makes a photo's deep
/// copy the first time it's shown.
async fn photo_in(handle: AnyWindowHandle, cx: &mut AsyncApp, ready: impl Fn(&mut AsyncApp) -> bool) {
    settle(cx, 300).await;
    frames(handle, cx).await;
    for _ in 0..600 {
        if ready(cx) {
            break;
        }
        settle(cx, 100).await;
    }
    frames(handle, cx).await;
}
