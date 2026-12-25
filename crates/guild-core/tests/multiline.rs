//! Messages of several lines, sent and edited, on the mock network (see
//! docs/design/composing.md, Enter and new lines): an edit starts from the
//! message's `source`, and everyone sees each line of what's saved.

use guild_core::backend::*;
use guild_core::client::{Client, ClientOptions};
use guild_core::emoji::Segment;
use guild_core::ids::*;
use guild_core::mock::MockNetwork;
use guild_core::rich::{BodyRange, RangeKind, Style};
use guild_core::views::MessageView;
use std::sync::Arc;

mod support;
use support::*;

fn at(c: &Client, g: &GroupId, sent_at: u64) -> Option<MessageView> {
    c.messages(g, 50, None).into_iter().find(|m| m.sent_at == sent_at)
}

/// What a message shows: its text, and each letter's style and mention
/// (a style that took a line break may have left it).
fn shown(m: &MessageView) -> (String, Vec<(char, Style, Option<String>)>) {
    let mut letters = vec![];
    for s in &m.spans {
        let text = match &s.segment {
            Segment::Text { text } | Segment::Emoji { text, .. } => text,
            other => panic!("{other:?}"),
        };
        letters.extend(text.chars().filter(|c| !c.is_whitespace()).map(|c| (c, s.style, s.mention.clone())));
    }
    (m.body.clone(), letters)
}

#[tokio::test]
async fn an_edit_keeps_every_line() {
    let net = MockNetwork::new();
    let (you_b, ada_b) = (net.account("You"), net.account("Ada"));
    let start = |b| Client::start(Arc::new(b), ClientOptions { data_dir: None, ..Default::default() });
    let (you, ada) = (start(you_b.clone()).await, start(ada_b).await);
    let g = you_b.create_group("Friends", "", &[ada.me()]).await.unwrap().id;
    until("Ada has the group", || ada.channels(guild_core::HOME).categories[0].channels.iter().any(|c| c.name == "Friends")).await;

    // As typed here.
    let typed = format!("  Plan for <@{}>:\n\n- **eggs**\n    - *oat* milk\n:party_blob:\n```\nlet x = a * b;\n\n  y();\n```\nend", ada.me().0);
    let ours = you.send_text(&g, &typed, None).await.unwrap();
    until("Ada gets it", || at(&ada, &g, ours).is_some()).await;
    assert_eq!(at(&you, &g, ours).unwrap().source, typed);

    // As Signal's own app on our phone sends: styles in ranges (one takes
    // the line break before it), and marks that mean nothing there.
    let phone = net.link_device(&you_b);
    let body = "Tips *not bold*\n\none\ntwo ¯\\_(ツ)_/¯\n\u{FFFC} knows";
    let find = |s: &str| body[..body.find(s).unwrap()].encode_utf16().count() as u32;
    let ranges = vec![
        BodyRange { start: find("\ntwo"), length: 4, kind: RangeKind::Bold },
        BodyRange { start: find("one"), length: 5, kind: RangeKind::Italic },
        BodyRange { start: find("\u{FFFC}"), length: 1, kind: RangeKind::Mention { aci: ada.me() } },
    ];
    let signals = phone.send(&g, OutgoingMessage { body: body.into(), ranges, ..Default::default() }).await.unwrap();
    until("both have it", || at(&ada, &g, signals).is_some() && at(&you, &g, signals).is_some()).await;

    for sent in [ours, signals] {
        let before = shown(&at(&ada, &g, sent).unwrap());
        // Two lines more, and then without them: what was there is as it was.
        let source = at(&you, &g, sent).unwrap().source;
        you.edit_message(&g, sent, &format!("{source}\n\nand **more**\n")).await.unwrap();
        until("Ada sees the new lines", || at(&ada, &g, sent).unwrap().body.ends_with("\n\nand more")).await;
        let source = at(&you, &g, sent).unwrap().source;
        you.edit_message(&g, sent, source.strip_suffix("\n\nand **more**").unwrap()).await.unwrap();
        until("Ada sees them go", || !at(&ada, &g, sent).unwrap().body.ends_with("more")).await;
        for c in [&you, &ada] {
            assert_eq!(shown(&at(c, &g, sent).unwrap()), before);
        }
    }
}
