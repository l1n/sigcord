use super::*;
use crate::store::Store;

const G: GroupId = GroupId([7; 32]);
const LINK: &str = "https://fixupx.com/owl_county_parks/status/1000000000000000021";
const AT: u64 = 1_000;

fn aci(s: &str) -> Aci {
    Aci(s.into())
}

fn at(sent_at: u64) -> MessageRef {
    MessageRef { group: G, author: aci("ada"), sent_at }
}

fn engine(store: bool) -> Engine {
    let mut e = Engine::new(aci("me"));
    if store {
        e.attach_store(Arc::new(Store::in_memory().unwrap()), Limits { window: 3, budget: 5 });
    }
    e.handle(BackendEvent::GroupUpdated { info: GroupInfo { members: ["me", "ada", "bob"].map(aci).into(), ..group(G) } });
    e.groups.get_mut(&G).unwrap().admins.insert(aci("ada"));
    e
}

fn group(id: GroupId) -> GroupInfo {
    GroupInfo {
        group: GroupRef { id, master_key: None },
        title: "Owls".into(),
        description: String::new(),
        members: Default::default(),
        admins: Default::default(),
        announcement_only: false,
        pending: Default::default(),
        requesting: Default::default(),
        invite_link: None,
        disappearing_timer: None,
        access: Default::default(),
        avatar: String::new(),
        ended: false,
    }
}

fn says(author: &str, sent_at: u64, body: &str) -> BackendEvent {
    BackendEvent::Message { group: G, author: aci(author), sent_at, body: body.into(), quote: None, sticker: None, attachments: vec![], edit_of: None, meta: MessageMeta::default() }
}

fn with(mut ev: BackendEvent, f: impl FnOnce(&mut Option<Quote>, &mut Vec<Attachment>, &mut Option<u64>, &mut MessageMeta)) -> BackendEvent {
    if let BackendEvent::Message { quote, attachments, edit_of, meta, .. } = &mut ev {
        f(quote, attachments, edit_of, meta);
    }
    ev
}

/// Ada's words with a link to a post, and its card.
fn words() -> BackendEvent {
    with(says("ada", AT, &format!("look {LINK}")), |_, _, _, meta| meta.previews = vec![LinkPreview { url: LINK.into(), title: "Owls".into(), ..Default::default() }])
}

/// The card's video, as her app sends it after them.
fn video() -> BackendEvent {
    with(says("ada", AT + 1, ""), |quote, files, _, _| {
        *quote = Some(Quote { author: aci("ada"), sent_at: AT, ..Default::default() });
        *files = vec![Attachment { id: "v".into(), content_type: "video/mp4".into(), file_name: Some(crate::card_video::file_name(LINK, "x", "owl_county_parks")), size: 9, ..Default::default() }];
    })
}

fn with_body(ev: BackendEvent, body: &str) -> BackendEvent {
    match ev {
        BackendEvent::Message { group, author, sent_at, quote, sticker, attachments, edit_of, meta, .. } => BackendEvent::Message { group, author, sent_at, body: body.into(), quote, sticker, attachments, edit_of, meta },
        ev => ev,
    }
}

fn delete(sent_at: u64) -> BackendEvent {
    BackendEvent::Delete { group: G, author: aci("ada"), target_sent_at: sent_at }
}

fn view(e: &mut Engine) -> Vec<MessageView> {
    e.prepare_view(&G, 50, None);
    e.messages_view(&G, 50, None)
}

/// Each row: when it was sent, whether it's deleted, and its card's video.
fn rows(e: &mut Engine) -> Vec<(u64, bool, Option<u64>)> {
    view(e).into_iter().map(|m| (m.sent_at, m.deleted, m.card_video.map(|v| v.sent_at))).collect()
}

fn unread(e: &Engine) -> u32 {
    e.activity.get(&G).map_or(0, |a| a.unread)
}

fn orders<T: Clone>(of: &[T]) -> Vec<Vec<T>> {
    if of.is_empty() {
        return vec![vec![]];
    }
    (0..of.len())
        .flat_map(|i| {
            let mut rest = of.to_vec();
            let one = rest.remove(i);
            orders(&rest).into_iter().map(move |mut o| {
                o.insert(0, one.clone());
                o
            })
        })
        .collect()
}

#[test]
fn the_video_is_in_the_card_and_is_no_news() {
    for store in [false, true] {
        let mut e = engine(store);
        e.handle(words());
        e.handle(video());
        let shown = view(&mut e);
        assert_eq!(rows(&mut e), [(AT, false, Some(AT + 1))]);
        let v = shown[0].card_video.as_ref().unwrap();
        assert_eq!((v.attachments[0].id.as_str(), v.author_name == shown[0].author_name), ("v", true));
        assert!(shown[0].spoken.said.contains("video"), "{}", shown[0].spoken.said);
        assert_eq!(unread(&e), 1);
        assert_eq!(e.take_notifications().len(), 1);
        let marker = e.unread_marker(&G).unwrap();
        assert_eq!((marker.sent_at, marker.count, marker.depth), (AT, 1, 1));
        assert_eq!(e.newer_than(&G, 0), super::unread::Newer { count: 1, before: None, others: 1 });
        // Our other devices, and Signal there, hear that both were read.
        assert_eq!(e.mark_read(&G), [at(AT), at(AT + 1)]);
        assert_eq!(unread(&e), 0);
    }
}

/// One from a bridge that loops says so by its name alone.
#[test]
fn a_bridges_gif_loops() {
    for site in ["x", "link", "gif"] {
        let mut e = engine(false);
        e.handle(words());
        e.handle(with(video(), |_, files, _, _| files[0].file_name = Some(crate::card_video::file_name(LINK, site, "example.org"))));
        assert_eq!(view(&mut e)[0].card_video.as_ref().unwrap().attachments[0].gif, site == "gif");
    }
}

/// A video on its own, one with words, and one after another message are
/// rows as any other, unread and notified.
#[test]
fn anything_else_is_a_message() {
    for (why, ev) in [
        ("no card", vec![video()]),
        ("words", vec![words(), with_body(video(), "psst")]),
        ("another's", vec![words(), match video() {
            BackendEvent::Message { group, sent_at, body, quote, sticker, attachments, edit_of, meta, .. } => BackendEvent::Message { group, author: aci("bob"), sent_at, body, quote, sticker, attachments, edit_of, meta },
            _ => unreachable!(),
        }]),
        ("two", vec![words(), with(video(), |_, files, _, _| files.push(files[0].clone()))]),
    ] {
        let mut e = engine(true);
        let n = ev.len();
        ev.into_iter().for_each(|x| drop(e.handle(x)));
        assert_eq!((rows(&mut e).len(), unread(&e) as usize, e.take_notifications().len()), (n, n, n), "{why}");
        assert!(view(&mut e).iter().all(|m| m.card_video.is_none()), "{why}");
    }
}

/// What's shown, and what's unread, doesn't depend on which came first
/// (but that a delete or an edit comes after what it's of).
#[test]
fn any_order_settles_the_same() {
    let edit = |previews: Vec<LinkPreview>| with(says("ada", AT + 9, "never mind"), move |_, _, edit_of, meta| (*edit_of, meta.previews) = (Some(AT), previews));
    let same = vec![LinkPreview { url: LINK.into(), ..Default::default() }];
    for (of, want, count) in [
        (vec![(0, words()), (1, video())], vec![(AT, false, Some(AT + 1))], 1),
        (vec![(0, words()), (0, delete(AT)), (1, video())], vec![(AT, true, None), (AT + 1, false, None)], 2),
        (vec![(0, words()), (0, edit(vec![])), (1, video())], vec![(AT, false, None), (AT + 1, false, None)], 2),
        (vec![(0, words()), (0, edit(same)), (1, video())], vec![(AT, false, Some(AT + 1))], 1),
        (vec![(0, words()), (0, edit(vec![])), (0, delete(AT)), (1, video())], vec![(AT, true, None), (AT + 1, false, None)], 2),
    ] {
        let places: Vec<usize> = (0..of.len()).collect();
        // Of one message: first it, then what became of it.
        let in_order = |o: &Vec<usize>| [0, 1].iter().all(|m| o.iter().filter(|i| of[**i].0 == *m).is_sorted());
        for order in orders(&places).into_iter().filter(in_order) {
            for store in [false, true] {
                let mut e = engine(store);
                order.iter().for_each(|i| drop(e.handle(of[*i].1.clone())));
                assert_eq!((rows(&mut e), unread(&e)), (want.clone(), count), "{order:?}, store: {store}");
            }
        }
    }
}

/// A video deleted out of its card had no row, and leaves no line. One
/// deleted where it was a message of its own leaves the line every message
/// does: nobody can post something, have it read, and take it away unseen.
#[test]
fn only_a_video_deleted_out_of_its_card_leaves_no_line() {
    let (video_gone, words_gone) = (vec![(AT, false, None)], vec![(AT, true, None)]);
    let both_lines = |w: bool| vec![(AT, w, None), (AT + 1, true, None)];
    for (why, of, want, count) in [
        ("out of its card", vec![words(), video(), delete(AT + 1)], video_gone, 1),
        ("then the card's own", vec![words(), video(), delete(AT + 1), delete(AT)], words_gone, 1),
        ("the card's first", vec![words(), video(), delete(AT), delete(AT + 1)], both_lines(true), 2),
        ("before its card came", vec![video(), delete(AT + 1), words()], both_lines(false), 2),
        ("words", vec![words(), with_body(video(), "psst"), delete(AT + 1)], both_lines(false), 2),
    ] {
        for store in [false, true] {
            let mut e = engine(store);
            of.iter().for_each(|ev| drop(e.handle(ev.clone())));
            assert_eq!((rows(&mut e), unread(&e)), (want.clone(), count), "{why}, store: {store}");
        }
    }
}

/// A video that comes once its card was read is unread to nobody, until the
/// card goes.
#[test]
fn a_late_video_of_a_read_card() {
    let mut e = engine(true);
    e.handle(words());
    e.mark_read(&G);
    e.take_notifications();
    e.handle(video());
    assert_eq!((unread(&e), e.take_notifications().len()), (0, 0));
    assert_eq!(e.mark_unread_from(&at(AT)).then(|| unread(&e)), Some(1), "marked unread, it's one message");
    assert_eq!(e.mark_read(&G), [at(AT + 1)], "read still has to be told of it");
    e.handle(delete(AT));
    assert_eq!((rows(&mut e).len(), unread(&e)), (2, 0), "it was seen in the card");
}

#[test]
fn both_disappear_at_once_by_the_first_ones_timer() {
    let timed = |ev: BackendEvent, secs: u32| with(ev, |_, _, _, meta| meta.expire_timer = Some(secs));
    // Read before the video came, after both came, and the video alone first.
    for reads in [[true, false], [false, true]] {
        for swapped in [false, true] {
            for store in [false, true] {
                let mut e = engine(store);
                let mut come = [timed(words(), 60), timed(video(), 3600)];
                if swapped {
                    come.reverse();
                }
                for (ev, read) in come.into_iter().zip(reads) {
                    e.handle(ev);
                    if read {
                        e.mark_read(&G);
                    }
                }
                e.mark_read(&G);
                let goes = |e: &Engine, t: u64| e.lookup(&at(t)).unwrap().expire_at();
                let first = goes(&e, AT).unwrap();
                assert_eq!(goes(&e, AT + 1), Some(first), "{reads:?} {swapped} {store}");
                e.expire(first - 1);
                assert_eq!(rows(&mut e), [(AT, false, Some(AT + 1))]);
                e.expire(first);
                assert!(rows(&mut e).is_empty(), "{reads:?} {swapped} {store}");
            }
        }
    }
}

/// People on Signal's own apps see two messages, and react to either.
#[test]
fn reactions_to_the_video_show_on_the_card() {
    let mut e = engine(false);
    e.handle(words());
    e.handle(video());
    let react = |who: &str, on: u64, emoji: &str| BackendEvent::Reaction { group: G, author: aci(who), target: at(on), emoji: emoji.into(), remove: false, at: AT + 5 };
    e.handle(react("bob", AT, "👍"));
    e.handle(react("cleo", AT + 1, "👍"));
    e.handle(react("bob", AT + 1, "🎉"));
    e.handle(react("me", AT + 1, "🦉"));
    let shown = |e: &mut Engine| -> Vec<(String, u32, bool)> { view(e)[0].reactions.iter().map(|r| (r.label.clone(), r.count, r.me)).collect() };
    assert_eq!(shown(&mut e), [("👍".into(), 2, false), ("🦉".into(), 1, true)], "one each, and the card's first");
    let (_, cmds) = e.react(&at(AT), ReactionEmoji::Unicode("🦉".into()), false).unwrap();
    assert!(matches!(&cmds[..], [Command::React { target, remove: true, .. }] if target.sent_at == AT + 1), "{cmds:?}");
    assert_eq!(shown(&mut e), [("👍".to_string(), 2, false)]);
}

#[test]
fn a_jump_to_the_video_goes_to_its_card() {
    for store in [false, true] {
        let mut e = engine(store);
        e.handle(words());
        e.handle(video());
        (1..=5).for_each(|n| drop(e.handle(says("bob", AT + 10 * n, "hoot"))));
        assert_eq!(e.row_of(&at(AT + 1)), at(AT));
        assert_eq!((e.message_depth(&at(AT + 1)), e.message_depth(&at(AT))), (Some(6), Some(6)));
        assert_eq!(e.row_of(&at(AT)), at(AT));
        assert_eq!((e.goes_with(&at(AT)), e.goes_with(&at(AT + 1))), (Some(at(AT + 1)), None));
        view(&mut e);
        assert_eq!(e.card_videos(&G), 1);
    }
}

/// A card that comes late, or goes, changes no words: nothing says the
/// message was edited. Words that change do.
#[test]
fn an_edit_of_the_card_alone_is_no_edit() {
    let edit = |ev: BackendEvent, n: u64| match ev {
        BackendEvent::Message { group, author, body, quote, sticker, attachments, meta, .. } => BackendEvent::Message { group, author, sent_at: AT + n, body, quote, sticker, attachments, edit_of: Some(AT), meta },
        ev => ev,
    };
    let bare = || says("ada", AT, &format!("look {LINK}"));
    for store in [false, true] {
        let mut e = engine(store);
        let now = |e: &mut Engine| view(e).first().map(|m| (m.previews.len(), m.edited)).unwrap();
        e.handle(bare());
        e.handle(edit(words(), 10));
        assert_eq!(now(&mut e), (1, false), "it came");
        e.handle(edit(bare(), 20));
        assert_eq!(now(&mut e), (0, false), "and went");
        e.handle(edit(with_body(bare(), "never mind"), 30));
        assert_eq!(now(&mut e), (0, true));
        e.handle(edit(with_body(words(), "never mind"), 40));
        assert_eq!(now(&mut e), (1, true), "once edited, always");
    }
}
