//! Arabic and Hebrew, and both ways in one line (docs/design/right-to-left.md):
//! in a chat, a thread's narrow pane, and beside our own words in the lists.
//! Every sentence is made up; the phone's pictures have the same
//! (integration_test/right_to_left_test.dart).

use super::*;

/// What's said, `<@ada>` standing for the one who says it.
const SAID: [&str; 7] = [
    "صباح الخير، هل قرأتم عن المرصد القديم فوق التل؟ ما زالوا يفتحون القبة في أول يوم جمعة صافٍ من كل شهر، ويمكن للجميع الحضور قبل أن تُطفأ الأنوار. أحضروا معكم شيئًا دافئًا، فالجو بارد هناك (حوالي 5 درجات) 🦉",
    "היי <@ada>, **חשוב מאוד**: נפגשים בשעה `19:30` ליד הספרייה 🦉 וכל הפרטים כאן: https://example.org/owls?id=2 (שלושה עמודים). הסוף: ||הינשוף חוזר הביתה!||",
    "See https://example.org/notes אחרי הצהריים (2)",
    "the sign said שלום עולם (hello, world), and under it: 3 ינשופים!",
    "רשימה:\n- שמיכות (4)\n- תרמוס *גדול*\n- `let owls = 3;` בקובץ\n\nand one line in English (with brackets).",
    "> מי שמחכה, רואה!\nנכון, <@ada>? כן: 100%",
    "مرحبا <@ada>! **مهم جدًا**: الشفرة `owl_count(3)` في الملف، والرابط https://example.org/ar ثم ||النهاية السعيدة||.",
];

fn said(i: usize, ada: &Client) -> String {
    SAID[i].replace("<@ada>", &format!("<@{}>", ada.me().0))
}

pub(super) async fn shots(handle: AnyWindowHandle, app: &Entity<GuildApp>, paths: [PathBuf; 9], cx: &mut AsyncApp) {
    let [chat, shown, end, narrow, pins, threads, search, home, typed] = paths;
    let Ok((you, rt)) = cx.update_window(handle, |_, _, cx| (app.read(cx).client.clone(), app.read(cx).rt.clone())) else { return };
    let Some((ada, grace)) = BOTS.get().and_then(|b| Some((b.first()?.clone(), b.get(1)?.clone()))) else { return };
    let Ok(Some((sid, memes))) = cx.update_window(handle, |_, _, cx| app.read(cx).server_id().zip(app.read(cx).debug_group_of("memes"))) else { return };
    let Ok(Some(general)) = cx.update_window(handle, |_, _, cx| app.read(cx).debug_group_of("general")) else { return };
    let (a, g, s) = (ada.clone(), grace.clone(), sid.clone());
    let made = rt
        .spawn(async move {
            let (mut first, mut last) = (None, None);
            for i in 0..SAID.len() {
                let who = if i % 4 < 2 { &a } else { &g };
                let sent_at = who.send_text(&memes, &said(i, &a), None).await?;
                let this = guild_core::MessageRef { group: memes, author: who.me(), sent_at };
                if i == 1 {
                    a.react(&this, guild_core::ReactionEmoji::Unicode("👍".into()), true).await?;
                }
                first.get_or_insert(this.clone());
                last = Some(this);
            }
            let first = first.ok_or_else(|| anyhow::anyhow!("nothing said"))?;
            // A reply, by someone whose name is written the other way.
            g.set_nickname(&s, Some("נועה (ינשוף)".into())).await?;
            g.send_text(&memes, "שאלה טובה!", last.as_ref()).await?;
            g.send_poll(&memes, "איזה יום מתאים לכולם לביקור במצפה הכוכבים הישן שעל הגבעה, לפני שמכבים את האורות (בערב)?", &["יום שישי (19:30)".into(), "יום שבת, אחרי הצהריים".into()], false).await?;
            if let Some(last) = &last {
                // "(edited)" goes on after its words.
                g.edit_message(&memes, last.sent_at, &said(SAID.len() - 1, &a)).await?;
            }
            let id = a.create_thread(&first, "المرصد القديم (2)").await?;
            anyhow::Ok((first, id))
        })
        .await;
    let (first, thread) = match made {
        Ok(Ok(made)) => made,
        other => return tracing::error!("right to left: {:?}", other.map(|r| r.map(|_| ()))),
    };
    settle(cx, 800).await;
    let _ = cx.update_window(handle, |_, _, cx| {
        app.update(cx, |a, cx| {
            a.debug_select_channel("memes", cx);
            a.debug_select_member("", cx);
            a.debug_clear_toasts(cx);
        })
    });
    settle(cx, 400).await;
    frames(handle, cx).await;
    let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_scroll_near("Ada", "هل قرأتم", cx)));
    settle(cx, 2500).await;
    frames(handle, cx).await;
    let _ = capture(handle, chat, cx);
    let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_reveal_spoilers(cx)));
    frames(handle, cx).await;
    let _ = capture(handle, shown, cx);
    let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_scroll_near("Ada", "let owls", cx)));
    frames(handle, cx).await;
    let _ = capture(handle, end, cx);

    // The same in the narrow pane.
    let (a, g, s, id) = (ada.clone(), grace.clone(), sid.clone(), thread.clone());
    let _ = rt
        .spawn(async move {
            for i in [1, 2, 4] {
                let who = if i == 2 { &g } else { &a };
                who.send_in_thread(&s, &id, &said(i, &a), None).await?;
            }
            anyhow::Ok(())
        })
        .await;
    settle(cx, 500).await;
    let _ = cx.update_window(handle, |_, w, cx| app.update(cx, |a, cx| a.debug_open_thread(&thread, w, cx)));
    settle(cx, 500).await;
    let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_clear_toasts(cx)));
    frames(handle, cx).await;
    let _ = capture(handle, narrow, cx);
    let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_close_thread(cx)));

    let (y, pinned) = (you.clone(), first.clone());
    let _ = rt.spawn(async move { y.pin(&pinned, true).await }).await;
    settle(cx, 400).await;
    let _ = cx.update_window(handle, |_, _, cx| app.update(cx, |a, cx| a.debug_open_pins(true, cx)));
    frames(handle, cx).await;
    let _ = capture(handle, pins, cx);
    let _ = cx.update_window(handle, |_, _, cx| {
        app.update(cx, |a, cx| {
            a.debug_open_pins(false, cx);
            a.debug_threads_list(cx);
        })
    });
    frames(handle, cx).await;
    let _ = capture(handle, threads, cx);
    let _ = cx.update_window(handle, |_, w, cx| {
        app.update(cx, |a, cx| {
            a.debug_close_menus(cx);
            a.debug_search("ינשופים", w, cx);
        })
    });
    settle(cx, 800).await;
    frames(handle, cx).await;
    let _ = capture(handle, search, cx);

    // Home: who wrote, and a line of what.
    let (a, g) = (ada.clone(), grace.clone());
    if let Some(dm) = guild_core::ids::dm_group(&you.me()) {
        let _ = rt
            .spawn(async move {
                a.send_text(&dm, &said(0, &a), None).await?;
                g.send_text(&dm, "מחר 🦉 אחרי הצהריים (2)!", None).await
            })
            .await;
    }
    settle(cx, 500).await;
    let _ = cx.update_window(handle, |_, w, cx| {
        app.update(cx, |a, cx| {
            a.debug_close_search(w, cx);
            a.select_server(guild_core::HOME.into(), cx);
            a.debug_clear_toasts(cx)
        })
    });
    // And a notification that takes two rows: of the second message, which
    // waits its five seconds, with how many there are after it.
    let g = grace.clone();
    let _ = rt
        .spawn(async move {
            g.send_text(&general, SAID[2], None).await?;
            g.send_text(&general, SAID[0], None).await
        })
        .await;
    settle(cx, 6500).await;
    frames(handle, cx).await;
    let _ = capture(handle, home, cx);

    // What's being typed: GPUI's own box.
    let _ = cx.update_window(handle, |_, _, cx| {
        app.update(cx, |a, cx| {
            a.select_server(sid.to_string(), cx);
            a.debug_select_channel("memes", cx);
            a.debug_clear_toasts(cx);
        })
    });
    settle(cx, 800).await;
    // The draft of the chat we're in is put in the box as it's first drawn.
    frames(handle, cx).await;
    let _ = cx.update_window(handle, |_, w, cx| app.update(cx, |a, cx| a.debug_composer_text(SAID[0], w, cx)));
    settle(cx, 300).await;
    frames(handle, cx).await;
    let _ = capture(handle, typed, cx);
}
