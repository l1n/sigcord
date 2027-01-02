//! The sidebar, the member list, a thread and what a search found at their
//! narrowest, as they usually are and at their widest
//! (docs/design/navigation.md, The sidebar's width).

use super::*;
use guild_core::pane_width::Pane;

pub(super) async fn shots(handle: AnyWindowHandle, app: &Entity<GuildApp>, paths: [PathBuf; 17], cx: &mut AsyncApp) {
    let act = |cx: &mut AsyncApp, f: fn(&mut GuildApp, &mut Window, &mut Context<GuildApp>)| {
        let _ = cx.update_window(handle, |_, w, cx| app.update(cx, |a, cx| f(a, w, cx)));
    };
    let all = |cx: &mut AsyncApp, to: fn(Pane) -> f32, held: Option<Pane>| {
        let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_panes(to, held, cx)));
    };
    let [usual, by_key, held, widest, narrowest, menu, member, voice, thread, wide_thread, home, call, small, pictures, thread_pictures, search, wide_search] = paths;
    act(cx, |a, _, cx| a.debug_select_channel("general", cx));
    let server = app.read_with(cx, |a, _| a.server_id());
    frames(handle, cx).await;
    let _ = capture(handle, usual, cx);
    // The first that Tab comes to, the member list's, has the keyboard.
    for _ in 0..80 {
        let there = cx.update_window(handle, |_, w, cx| {
            let tab = Keystroke { key: "tab".into(), ..Default::default() };
            w.dispatch_keystroke(tab, cx);
            w.draw(cx).clear(cx);
            app.read(cx).debug_on_handle(w)
        });
        if there.unwrap_or(true) {
            break;
        }
    }
    frames(handle, cx).await;
    let _ = capture(handle, by_key, cx);
    act(cx, |a, w, cx| a.debug_focus_composer(w, cx));
    all(cx, |p| p.usual() + 60., Some(Pane::Channels));
    frames(handle, cx).await;
    let _ = capture(handle, held, cx);
    all(cx, Pane::most, None);
    frames(handle, cx).await;
    let _ = capture(handle, widest, cx);
    all(cx, Pane::least, None);
    frames(handle, cx).await;
    let _ = capture(handle, narrowest, cx);
    act(cx, |a, _, cx| a.debug_select_member("Ada", cx));
    frames(handle, cx).await;
    let _ = capture(handle, member, cx);

    act(cx, |a, _, cx| a.debug_join_voice("Lounge", cx));
    settle(cx, 3000).await;
    frames(handle, cx).await;
    let _ = capture(handle, voice, cx);
    act(cx, |a, _, cx| {
        a.debug_leave_voice(cx);
        a.debug_select_channel("general", cx)
    });

    act(cx, |a, _, cx| {
        let Some((sid, root)) = a.server_id().zip(a.debug_ref_containing("evening owls")) else { return };
        a.run(cx, move |c| async move {
            let id = c.create_thread(&root, "Owl watch").await?;
            c.send_in_thread(&sid, &id, "the big one is back on the chimney", None).await
        });
    });
    settle(cx, 1500).await;
    act(cx, |a, window, cx| {
        let id = a.debug_ref_containing("evening owls").and_then(|r| a.client.threads(&r.group).into_iter().find(|t| t.name == "Owl watch")).map(|t| t.id);
        if let Some(id) = id {
            a.debug_open_thread(&id, window, cx);
        }
    });
    settle(cx, 400).await;
    frames(handle, cx).await;
    let _ = capture(handle, thread, cx);
    all(cx, |p| if p == Pane::Thread { p.most() } else { p.least() }, None);
    frames(handle, cx).await;
    let _ = capture(handle, wide_thread, cx);
    all(cx, Pane::least, None);
    act(cx, |a, _, cx| a.debug_close_thread(cx));

    // Home's chats, then a call with one of them, going.
    act(cx, |a, _, cx| a.debug_open_dm_with("Ada", cx));
    settle(cx, 300).await;
    frames(handle, cx).await;
    let _ = capture(handle, home, cx);
    act(cx, |a, _, cx| a.debug_call_here(cx));
    settle(cx, 5700).await;
    act(cx, |a, _, cx| a.debug_call_mute(cx));
    frames(handle, cx).await;
    let _ = capture(handle, call, cx);
    act(cx, |a, _, cx| a.debug_hang_up(cx));

    // What has a width of its own, in a chat and a thread at their least.
    // (From Home: a channel is looked for in the open server.)
    let _ = cx.update_window(handle, |_, _, cx| {
        let Some(sid) = server.clone() else { return };
        app.update(cx, |a, cx| {
            a.select_server(sid.0, cx);
            a.debug_select_channel("general", cx)
        })
    });
    if let (Some(linus), Ok((rt, Some(general)))) = (VANILLA.get().cloned(), cx.update_window(handle, |_, _, cx| (app.read(cx).rt.clone(), app.read(cx).debug_group_of("general")))) {
        let dir = std::env::temp_dir().join(format!("sigcord-shots-panes-{}", std::process::id()));
        let _ = rt
            .spawn(async move {
                let photo = dir.join("roof.jpg");
                std::fs::create_dir_all(&dir)?;
                std::fs::write(&photo, guild_core::demo::photos::jpegs_of(1, (1600, 1200)).remove(0))?;
                let msg = guild_core::backend::OutgoingMessage { body: "from the roof".into(), attachments: vec![photo.to_string_lossy().into_owned()], ..Default::default() };
                let _ = guild_core::backend::Backend::send(&linus, &general, msg).await;
                let _ = guild_core::demo::clips::share_post(&linus, &general, false, &dir).await;
                std::fs::remove_dir_all(&dir)
            })
            .await;
    }
    let _ = cx.update_window(handle, |_, w, _| w.resize(size(px(712.), px(840.))));
    until_there(handle, "the photo and the link's card", cx, |cx| {
        let a = app.read(cx);
        a.debug_ref_containing("from the roof").and(a.debug_ref_containing("look who's up")).is_some()
    })
    .await;
    settle(cx, 2000).await;
    frames(handle, cx).await;
    let _ = capture(handle, pictures, cx);
    act(cx, |a, _, cx| {
        let Some(root) = a.debug_ref_containing("look who's up") else { return };
        a.run(cx, move |c| async move { c.create_thread(&root, "Who's up").await.map(|_| ()) });
    });
    let _ = cx.update_window(handle, |_, w, _| w.resize(size(px(1320.), px(840.))));
    until_there(handle, "the card's thread", cx, |cx| {
        let a = app.read(cx);
        a.debug_ref_containing("look who's up").is_some_and(|r| a.client.threads(&r.group).iter().any(|t| t.name == "Who's up"))
    })
    .await;
    act(cx, |a, window, cx| {
        let id = a.debug_ref_containing("look who's up").and_then(|r| a.client.threads(&r.group).into_iter().find(|t| t.name == "Who's up")).map(|t| t.id);
        if let Some(id) = id {
            a.debug_open_thread(&id, window, cx);
        }
    });
    settle(cx, 1000).await;
    frames(handle, cx).await;
    let _ = capture(handle, thread_pictures, cx);
    act(cx, |a, _, cx| a.debug_close_thread(cx));

    act(cx, |a, w, cx| {
        a.debug_search("owl", w, cx);
        a.debug_blur(w, cx)
    });
    until_there(handle, "what the search found", cx, |cx| app.read(cx).debug_search_count().is_some_and(|n| n > 0)).await;
    frames(handle, cx).await;
    let _ = capture(handle, search, cx);
    all(cx, |p| if p == Pane::Search { p.most() } else { p.least() }, None);
    frames(handle, cx).await;
    let _ = capture(handle, wide_search, cx);
    act(cx, |a, w, cx| a.debug_close_search(w, cx));

    // All of it picked as wide as it goes, in a window without the room.
    all(cx, Pane::most, None);
    let _ = cx.update_window(handle, |_, w, cx| {
        if let Some(sid) = server {
            app.update(cx, |a, cx| a.select_server(sid.0, cx));
        }
        w.resize(size(px(960.), px(700.)))
    });
    settle(cx, 800).await;
    frames(handle, cx).await;
    let _ = capture(handle, small, cx);

    // Its menu is wider than it, and stays open.
    all(cx, Pane::least, None);
    act(cx, |a, _, cx| a.debug_server_menu(cx));
    frames(handle, cx).await;
    let _ = capture(handle, menu, cx);
}
