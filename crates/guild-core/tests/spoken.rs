//! What a screen reader says (guild_core::spoken; docs/design/
//! screen-readers.md) of everything the demo shows: the whole of it, since
//! a kind of message nobody thought of is read as nothing.

use guild_core::client::{group_id, Client};
use guild_core::views::MessageView;
use guild_core::{MessageRef, HOME};

mod support;
use support::*;

/// Every message in every chat, and in every thread.
fn messages(c: &Client) -> Vec<(String, MessageView)> {
    c.servers()
        .iter()
        .flat_map(|s| c.channels(&s.id).categories.into_iter().flat_map(|k| k.channels))
        .flat_map(|ch| c.messages(&group_id(&ch.group).unwrap(), 500, None).into_iter().map(move |m| (ch.name.clone(), m)))
        .collect()
}

#[tokio::test]
async fn all_of_the_demo_has_its_words() {
    let demo = guild_core::demo::start(None, false).await.unwrap();
    let you = &demo.you;
    until("the demo's unread messages", || you.servers().iter().any(|s| s.id == HOME && s.unread > 0)).await;

    for s in you.servers() {
        assert!(!s.spoken.is_empty() && !s.spoken.contains('·'), "{s:?}");
        assert_eq!(s.spoken.contains("muted"), s.muted, "{}", s.spoken);
        for c in you.channels(&s.id).categories.into_iter().flat_map(|k| k.channels) {
            assert!(c.spoken.starts_with(&c.name), "{}", c.spoken);
            assert_eq!(c.spoken.contains("unread") || c.spoken.contains("mention"), c.unread > 0 || c.mentions > 0 || c.marked_unread, "{}: {}", c.name, c.spoken);
            assert_eq!(c.spoken.contains("muted"), c.muted, "{}", c.spoken);
        }
        if s.id != HOME {
            for m in you.members(&s.id).sections.into_iter().flat_map(|x| x.members) {
                assert!(m.spoken.starts_with(&m.name) && !m.spoken.contains('·'), "{}", m.spoken);
            }
        }
    }

    let all = messages(you);
    assert!(all.len() > 20, "the demo's messages: {}", all.len());
    for (chat, m) in &all {
        assert!(!m.spoken.who.is_empty(), "{chat}: {m:?}");
        assert!(!m.spoken.said.trim().is_empty(), "nothing to say of {m:?}");
        // "·" is read out as "middle dot", two spaces as nothing, but they
        // say a part of it came out empty.
        assert!(!m.spoken.said.contains(" · ") && !m.spoken.said.contains("  "), "{}", m.spoken.said);
        if m.reactions.is_empty() {
            assert!(!m.spoken.said.contains("reaction"), "{}", m.spoken.said);
        }
    }
    let some = |what: &str, f: &dyn Fn(&MessageView) -> bool| {
        let hit = all.iter().map(|(_, m)| m).find(|m| f(m)).unwrap_or_else(|| panic!("no {what} in the demo"));
        hit.spoken.said.clone()
    };
    assert!(some("reactions", &|m| !m.reactions.is_empty()).contains("reaction"));
    assert!(some("reply", &|m| m.quote.is_some()).contains("replying to "));
    assert!(some("photo", &|m| m.attachments.iter().any(|a| guild_core::media::kind(a) == guild_core::media::Kind::Picture)).contains("photo"));
}

/// Changed after it was first shown: said with its words, not the old ones.
#[tokio::test]
async fn an_edit_a_reaction_and_a_delete_are_said() {
    let demo = guild_core::demo::start(None, false).await.unwrap();
    let you = &demo.you;
    // Somewhere with no slowmode to wait out.
    let open = |c: &&guild_core::views::ChannelView| c.kind == "text" && c.can_send && c.joined && c.slowmode == 0;
    let trees: Vec<_> = you.servers().iter().filter(|s| s.id != HOME).map(|s| you.channels(&s.id)).collect();
    let g = group_id(&trees.iter().flat_map(|t| &t.categories).flat_map(|k| &k.channels).find(open).unwrap().group).unwrap();
    let at = you.send_text(&g, "first words", None).await.unwrap();
    let r = MessageRef { group: g, author: you.me(), sent_at: at };
    let said = || you.messages(&g, 50, None).into_iter().find(|m| m.sent_at == at).map(|m| m.spoken.said).unwrap_or_default();
    until("it's there", || said() == "first words").await;
    you.react(&r, guild_core::ReactionEmoji::Unicode("👍".into()), true).await.unwrap();
    until("its reaction", || said() == "first words, 1 reaction, 👍").await;
    you.edit_message(&g, at, "second words").await.unwrap();
    until("its edit", || said() == "second words, 1 reaction, 👍, edited").await;
    you.delete_message(&g, at).await.unwrap();
    until("gone", || said() == "This message was deleted.").await;
}

/// What the screen hides, the reader does too, until it's shown.
#[tokio::test]
async fn a_spoiler_and_a_poll() {
    let demo = guild_core::demo::start(None, false).await.unwrap();
    let you = &demo.you;
    let open = |c: &&guild_core::views::ChannelView| c.kind == "text" && c.can_send && c.joined && c.slowmode == 0;
    let trees: Vec<_> = you.servers().iter().filter(|s| s.id != HOME).map(|s| you.channels(&s.id)).collect();
    let g = group_id(&trees.iter().flat_map(|t| &t.categories).flat_map(|k| &k.channels).find(open).unwrap().group).unwrap();
    let said = |at: u64| you.messages(&g, 50, None).into_iter().find(|m| m.sent_at == at).map(|m| m.spoken).unwrap_or_default();

    let at = you.send_text(&g, "it was ||the butler|| all along", None).await.unwrap();
    until("it's there", || !said(at).said.is_empty()).await;
    assert_eq!(said(at).said, "it was spoiler all along");
    assert_eq!(said(at).shown.as_deref(), Some("it was the butler all along"));

    let at = you.send_poll(&g, "Lunch?", &["Soup".into(), "Pie".into()], false).await.unwrap();
    until("the poll", || said(at).said == "poll, Lunch?").await;
    you.end_poll(&g, at).await.unwrap();
    until("it's ended", || said(at).said == "poll, Lunch?, ended").await;
}
