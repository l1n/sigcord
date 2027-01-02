//! Files that Signal has deleted, had again from a server's members, on
//! the mock network (docs/design/files-again.md): who's asked and who
//! answers, that it's the same file or none, and how little is said.

use guild_core::backend::*;
use guild_core::client::files_again::FileSource;
use guild_core::client::{Client, ClientError, ClientOptions};
use guild_core::control::{self, ControlEvent};
use guild_core::files_again::{self as again, Found, Limits};
use guild_core::ids::*;
use guild_core::manifest::{ChannelKind, Visibility};
use guild_core::mock::{MockBackend, MockNetwork};
use guild_core::Change;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use crate::support::*;

/// A folder of its own, gone after the test.
struct Dir(PathBuf);

impl Dir {
    fn new() -> Dir {
        let d = std::env::temp_dir().join(format!("sg-files-again-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }

    fn file(&self, name: &str, b: &[u8]) -> String {
        let p = self.0.join(name);
        std::fs::write(&p, b).unwrap();
        p.to_string_lossy().into_owned()
    }

    fn of(&self, who: &str) -> PathBuf {
        self.0.join(who)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Everything soon, but for what would end a wait on a slow machine.
fn quick() -> Limits {
    Limits { gather: 50, between: 50, nobody: 120_000, coming: 120_000, head: 20, spread: 50, hold: 120_000, rest: 1, tell: 1, look: 1, phone: 120_000, phone_busy: 120_000, phone_first: 120_000, ..Default::default() }
}

async fn client(b: &MockBackend, dir: PathBuf, files_again: Limits) -> Client {
    client_with(b, ClientOptions { data_dir: Some(dir), save_interval: Duration::from_millis(50), files_again, ..Default::default() }).await
}

async fn client_with(b: &MockBackend, o: ClientOptions) -> Client {
    Client::start(Arc::new(b.clone()), o).await
}

/// Our server, with Ada and Ben in it.
struct World {
    d: Dir,
    net: MockNetwork,
    you_b: MockBackend,
    ada_b: MockBackend,
    ben_b: MockBackend,
    you: Client,
    ada: Client,
    ben: Client,
    sid: ServerId,
    control: GroupId,
    general: GroupId,
}

async fn world() -> World {
    world_with([quick(), quick(), quick()]).await
}

async fn world_with([ours, adas, bens]: [Limits; 3]) -> World {
    let d = Dir::new();
    let net = MockNetwork::new();
    let (you_b, ada_b, ben_b) = (net.account("You"), net.account("Ada").sending_as_is(), net.account("Ben"));
    let you = client(&you_b, d.of("you"), ours).await;
    let ada = client(&ada_b, d.of("ada"), adas).await;
    let ben = client(&ben_b, d.of("ben"), bens).await;
    let sid = you.create_server("Night Owls", None).await.unwrap();
    for c in [&ada, &ben] {
        you.invite(&sid, &c.me(), true).await.unwrap();
    }
    let m = you.manifest(&sid).unwrap();
    let (control, general) = (m.control_group.id, m.channels[0].group.id);
    let w = World { d, net, you_b, ada_b, ben_b, you, ada, ben, sid, control, general };
    for c in [&w.you, &w.ada, &w.ben] {
        w.joined(c).await;
    }
    w
}

impl World {
    async fn joined(&self, c: &Client) {
        let all = [&self.you, &self.ada, &self.ben].map(|c| c.me());
        let full = |g: &GroupId| c.group_info(g).is_some_and(|i| i.members.len() == 3);
        until("they're in, and know who else is", || c.manifest(&self.sid).is_some_and(|m| all.iter().all(|a| m.members.contains_key(a))) && full(&self.general) && full(&self.control)).await;
    }

    /// A photo of Ada's in `g`, as each of `cs` has the message.
    async fn photo(&self, g: &GroupId, name: &str, bytes: &[u8], cs: &[&Client]) -> Attachment {
        let at = self.ada.send_attachment(g, &self.d.file(name, bytes), "").await.unwrap();
        self.file_at(g, at, cs).await
    }

    async fn file_at(&self, g: &GroupId, at: u64, cs: &[&Client]) -> Attachment {
        let find = |c: &Client| c.messages(g, 100, None).into_iter().find(|m| m.sent_at == at && m.sending.is_none()).and_then(|m| m.attachments.first().cloned());
        for c in cs {
            until("the photo's message", || find(c).is_some()).await;
        }
        find(cs[0]).unwrap()
    }

    /// Who has it downloads it, and then Signal deletes it.
    async fn had_by(&self, a: &Attachment, cs: &[&Client]) {
        for c in cs {
            self.have(c, a).await;
        }
        self.net.forget_attachment(&a.id);
    }

    /// Downloaded, and how it was sealed is noted: once its message is
    /// stored.
    async fn have(&self, c: &Client, a: &Attachment) {
        c.attachment(&a.id).await.unwrap();
        until("the message is stored, and the seal kept", || c.may_give(&a.id)).await;
    }

    /// Each control event that went out, and who sent it.
    fn said(&self) -> Vec<(Aci, ControlEvent)> {
        let mut r = control::Reassembler::default();
        let log = self.net.log().into_iter().filter(|(g, ..)| *g == self.control);
        log.filter_map(|(_, who, body)| Some((who.clone(), r.push(&who, &body, now_ms()).ok()??))).collect()
    }

    fn requests(&self) -> Vec<(Aci, String, Vec<String>, Vec<Aci>)> {
        self.said()
            .into_iter()
            .filter_map(|(who, e)| match e {
                ControlEvent::FilesWanted { id, files, except, .. } => Some((who, id, files, except)),
                _ => None,
            })
            .collect()
    }

    /// Say something in the control group as `b`, whatever its app would.
    async fn say(&self, b: &MockBackend, e: ControlEvent) {
        for body in control::encode(&e) {
            b.send(&self.control, OutgoingMessage { body, ..Default::default() }).await.unwrap();
        }
    }
}

fn gone<T: std::fmt::Debug>(r: Result<T, ClientError>) {
    let e = r.unwrap_err();
    assert!(matches!(e, ClientError::Gone) && e.code() == Some("gone"), "{e:?}");
}

/// Asked for and not here: until it is.
async fn comes(c: &Client, a: &Attachment, bytes: &[u8]) {
    let mut news = c.subscribe();
    gone(c.attachment(&a.id).await);
    within("the file", async {
        while !c.is_here(&a.id) {
            let _ = news.recv().await;
        }
    })
    .await;
    assert_eq!(c.attachment(&a.id).await.unwrap(), bytes);
    until("nothing more to say of it", || c.file_again(&a.id).is_none()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_deleted_photo_comes_from_a_member() {
    let w = world().await;
    let a = w.photo(&w.general, "owl.png", &[7; 5_000], &[&w.you, &w.ada, &w.ben]).await;
    w.had_by(&a, &[&w.you, &w.ada]).await;

    gone(w.ben.attachment(&a.id).await);
    let box_says = w.ben.file_again(&a.id).unwrap();
    assert!(box_says.asking && box_says.button.is_none(), "{box_says:?}");
    comes(&w.ben, &a, &[7; 5_000]).await;
    // We're the owner: we had it up before Ada's turn came, or it was up
    // twice; either way Ben has the one that was sent.
    assert!(!w.net.uploads_again().is_empty());

    // Nobody is told what he asked for, or where it is.
    let text: String = w.said().iter().map(|(_, e)| serde_json::to_string(e).unwrap()).filter(|e| e.contains("files_wanted") || e.contains("files_again")).collect();
    assert!(!text.contains(&w.general.to_base64()) && !text.contains(&a.id) && text.contains("files_again"));
    for at in w.net.uploads_again() {
        assert!(!text.contains(&at.1), "its place");
    }
}

/// A place that's known is given to the next who asks, and to new members
/// with the chat's history.
#[tokio::test(flavor = "multi_thread")]
async fn one_upload_serves_everyone_after() {
    let w = world().await;
    w.ada.set_share_files(false);
    let at = w.you.send_attachment(&w.general, &w.d.file("owl.png", &[7; 5_000]), "").await.unwrap();
    let a = w.file_at(&w.general, at, &[&w.you, &w.ada, &w.ben]).await;
    w.had_by(&a, &[&w.you]).await;
    comes(&w.ben, &a, &[7; 5_000]).await;
    assert_eq!(w.net.uploads_again(), [(w.you.me(), a.id.clone())]);
    comes(&w.ada, &a, &[7; 5_000]).await;
    assert_eq!(w.net.uploads_again().len(), 1, "it was up already");

    let cat_b = w.net.account("Cat");
    let cat = client(&cat_b, w.d.of("cat"), quick()).await;
    w.you.invite(&w.sid, &cat.me(), true).await.unwrap();
    let theirs = || cat.messages(&w.general, 100, None).into_iter().find_map(|m| m.attachments.first().cloned());
    until("the history", || theirs().is_some()).await;
    let b = theirs().unwrap();
    assert_ne!(a.id, b.id, "where it is now");
    assert_eq!(cat.attachment(&b.id).await.unwrap(), [7; 5_000], "nobody asked");
}

/// Whoever answers, it's the file that was sent or none: a cheat's is
/// thrown away, and someone else is asked.
#[tokio::test(flavor = "multi_thread")]
async fn a_cheat_gives_nobody_another_file() {
    let w = world().await;
    let a = w.photo(&w.general, "owl.png", &[7; 5_000], &[&w.you, &w.ada, &w.ben]).await;
    // Only Ada has it, and she's away; we (owner and cheat) run another app.
    w.had_by(&a, &[&w.ada]).await;
    w.ada.set_share_files(false);
    w.you.shutdown();
    gone(w.ben.attachment(&a.id).await);
    until("the request", || !w.requests().is_empty()).await;
    let (_, id, _, _) = w.requests().remove(0);
    let key = w.said().into_iter().find_map(|(_, e)| if let ControlEvent::FilesWanted { key, .. } = e { Some(key) } else { None }).unwrap();
    w.net.put_at(&a.id, "evil", vec![6; 5_000]);
    let (ours, data) = again::seal(&key, &id, &[Found { n: 0, place: "evil".into() }]).unwrap();
    w.ada.set_share_files(true);
    w.say(&w.you_b, ControlEvent::FilesAgain { id, key: ours, files: vec![0], coming: vec![], data }).await;

    until("the real one", || w.ben.is_here(&a.id)).await;
    assert_eq!(w.ben.attachment(&a.id).await.unwrap(), [7; 5_000]);
    let asked = w.requests();
    assert_eq!(asked.len(), 2, "once more");
    assert_eq!(asked[1].3, [w.you.me()], "and not of them");
    assert!(w.net.fetch_log().iter().any(|(who, at)| *who == w.ben.me() && at.ends_with("@evil")), "it was looked at");
}

/// One who says it's coming, and nothing does: others held back for them,
/// and are asked again.
#[tokio::test(flavor = "multi_thread")]
async fn a_promise_that_isnt_kept_only_delays_it() {
    let w = world_with([quick(), Limits { head: 1_500, ..quick() }, Limits { coming: 300, ..quick() }]).await;
    let a = w.photo(&w.general, "owl.png", &[7; 5_000], &[&w.you, &w.ada, &w.ben]).await;
    w.had_by(&a, &[&w.ada]).await;
    w.you.shutdown();
    gone(w.ben.attachment(&a.id).await);
    until("the request", || !w.requests().is_empty()).await;
    let (_, id, ..) = w.requests().remove(0);
    w.say(&w.you_b, ControlEvent::FilesAgain { id, key: String::new(), files: vec![], coming: vec![0], data: String::new() }).await;
    until("it", || w.ben.is_here(&a.id)).await;
    let asked = w.requests();
    assert!(asked.len() <= 2 && asked.last().unwrap().3.iter().all(|who| *who == w.you.me()), "{asked:?}");
}

/// A channel that Ben can't see: he may know a file's digest, and still
/// gets nothing; nor is he heeded when he says he has one of its files.
#[tokio::test(flavor = "multi_thread")]
async fn only_who_sees_the_channel_asks_or_answers() {
    let w = world_with([Limits { nobody: 1_000, ..quick() }, quick(), quick()]).await;
    let role = w.you.create_role(&w.sid, "Roof", 0, Default::default(), false).await.unwrap();
    w.you.set_role(&w.sid, &w.ada.me(), &role, true).await.unwrap();
    let ch = w.you.create_channel(&w.sid, "roof", None, ChannelKind::Text, Visibility::Roles([role].into())).await.unwrap();
    let roof = w.you.manifest(&w.sid).unwrap().channel(&ch).unwrap().group.id;
    until("Ada is in, and it's known that Ben isn't", || w.ada.group_info(&roof).is_some() && w.ada.manifest(&w.sid).unwrap().channel_by_group(&roof).is_some() && w.ben.manifest(&w.sid).unwrap().channel_by_group(&roof).is_some()).await;
    let secret = w.photo(&roof, "roof.png", &[8; 4_000], &[&w.you, &w.ada]).await;
    let open = w.photo(&w.general, "owl.png", &[7; 5_000], &[&w.you, &w.ada, &w.ben]).await;
    w.had_by(&secret, &[&w.ada]).await;
    w.had_by(&open, &[&w.ada]).await;

    // By hand, as his app wouldn't.
    let (_, key) = guild_core::history::new_key().unwrap();
    let names = [&secret, &open].map(|a| again::name("r1", &w.ben_b.file_mark(&a.id).unwrap()));
    w.say(&w.ben_b, ControlEvent::FilesWanted { id: "r1".into(), key, at: now_ms(), files: names.into(), except: vec![] }).await;
    until("the one he may see", || !w.net.uploads_again().is_empty()).await;
    until("the answer", || w.said().iter().any(|(_, e)| matches!(e, ControlEvent::FilesAgain { id, files, .. } if id == "r1" && *files == [1]))).await;
    assert_eq!(w.net.uploads_again(), [(w.ada.me(), open.id.clone())]);

    // We ask for it; Ben says he has it, and nobody holds back for him, nor
    // do we wait for him.
    w.ada.set_share_files(false);
    gone(w.you.attachment(&secret.id).await);
    until("our request", || w.requests().iter().any(|r| r.0 == w.you.me())).await;
    let (_, id, ..) = w.requests().into_iter().find(|r| r.0 == w.you.me()).unwrap();
    w.say(&w.ben_b, ControlEvent::FilesAgain { id, key: String::new(), files: vec![0], coming: vec![], data: String::new() }).await;
    until("nobody", || w.you.file_again(&secret.id).is_some_and(|v| !v.asking)).await;
    w.ada.set_share_files(true);
    w.you.ask_for_file(&secret.id);
    until("our phone is asked", || !w.net.phone_asked().is_empty()).await;
    w.net.phone_says(&w.you.me(), &w.net.phone_asked()[0].1, PhoneAnswer::NoMessage);
    until("Ada's", || w.you.is_here(&secret.id)).await;
}

/// Two who have it at the same moment: a big one goes up once.
#[tokio::test(flavor = "multi_thread")]
async fn two_who_have_it_dont_both_upload() {
    // Ada is slower than we are to start, and not by as long as it takes.
    let w = world_with([quick(), Limits { head: 1_000, ..quick() }, quick()]).await;
    let big = vec![7; 1_500_000];
    let a = w.photo(&w.general, "owl.png", &big, &[&w.you, &w.ada, &w.ben]).await;
    w.had_by(&a, &[&w.you, &w.ada]).await;
    w.net.set_upload_delay(Duration::from_secs(3));
    comes(&w.ben, &a, &big).await;
    assert_eq!(w.net.uploads_again(), [(w.you.me(), a.id.clone())]);
    let coming = w.said().iter().filter(|(_, e)| matches!(e, ControlEvent::FilesAgain { coming, .. } if *coming == [0])).count();
    assert_eq!(coming, 1, "said first, as it takes a while");
}

/// Many small ones take as long as a big one: they're said to be coming
/// too, or who asked would give up before the last is up.
#[tokio::test(flavor = "multi_thread")]
async fn many_small_ones_are_said_to_be_coming() {
    let w = world().await;
    let mut marks = vec![];
    for i in 0..6u8 {
        let a = w.photo(&w.general, &format!("owl{i}.png"), &[i + 1; 500], &[&w.you, &w.ada, &w.ben]).await;
        w.had_by(&a, &[&w.ada]).await;
        marks.push(w.ben_b.file_mark(&a.id).unwrap());
    }
    // Ben's app asks for five of them, and then for all, in one request each.
    let ask = |id: &str, n: usize| ControlEvent::FilesWanted { id: id.into(), key: guild_core::history::new_key().unwrap().1, at: now_ms(), files: marks[..n].iter().map(|m| again::name(id, m)).collect(), except: vec![] };
    let said = |of: &str| {
        let all = w.said().into_iter().filter_map(|(_, e)| match e {
            ControlEvent::FilesAgain { id, files, coming, .. } if id == of => Some((files, coming)),
            _ => None,
        });
        all.collect::<Vec<_>>()
    };
    let up = |of: &str| said(of).iter().map(|(files, _)| files.len()).sum::<usize>();
    w.say(&w.ben_b, ask("all", 6)).await;
    until("all are up", || up("all") == 6).await;
    assert_eq!(said("all")[0], (vec![], vec![0, 1, 2, 3, 4, 5]), "said first");
    // They're up already now: nothing to wait for.
    w.say(&w.ben_b, ask("few", 5)).await;
    until("the five are up", || up("few") == 5).await;
    assert!(said("few").iter().all(|(_, coming)| coming.is_empty()));
}

/// Asked, closed and opened again before the answer: it still counts, and
/// nothing is asked twice.
#[tokio::test(flavor = "multi_thread")]
async fn a_restart_in_the_middle_loses_nothing() {
    let w = world().await;
    let a = w.photo(&w.general, "owl.png", &[7; 5_000], &[&w.you, &w.ada, &w.ben]).await;
    w.had_by(&a, &[&w.ada]).await;
    w.ada.set_share_files(false);
    gone(w.ben.attachment(&a.id).await);
    until("the request", || !w.requests().is_empty()).await;
    w.ben.shutdown();
    let ben = client(&w.net.link_device(&w.ben_b), w.d.of("ben"), quick()).await;
    assert!(ben.file_again(&a.id).unwrap().asking, "still asked for");
    gone(ben.attachment(&a.id).await);
    // Ada's app, by hand: hers had the switch off.
    let (_, id, ..) = w.requests().remove(0);
    let key = w.said().into_iter().find_map(|(_, e)| if let ControlEvent::FilesWanted { key, .. } = e { Some(key) } else { None }).unwrap();
    w.net.put_at(&a.id, "roof", vec![7; 5_000]);
    let (hers, data) = again::seal(&key, &id, &[Found { n: 0, place: "roof".into() }]).unwrap();
    w.say(&w.ada_b, ControlEvent::FilesAgain { id, key: hers, files: vec![0], coming: vec![], data }).await;
    until("the file", || ben.is_here(&a.id)).await;
    assert_eq!(ben.attachment(&a.id).await.unwrap(), [7; 5_000]);
    assert_eq!(w.requests().len(), 1);
}

/// Scrolling past five hundred dead photos: a few requests, and no second
/// question to the file servers.
#[tokio::test(flavor = "multi_thread")]
async fn five_hundred_dead_photos_are_a_few_requests() {
    let w = world_with([quick(), quick(), Limits { gather: 1_500, between: 1_500, nobody: 1_000, ..quick() }]).await;
    let mut all = vec![];
    for i in 0..500u64 {
        let a = w.net.put_attachment(vec![(i % 251) as u8; 50], "image/png");
        w.net.forget_attachment(&a.id);
        let ev = BackendEvent::Message { group: w.general, author: w.ada.me(), sent_at: 1_000 + i, body: String::new(), quote: None, sticker: None, attachments: vec![a.clone()], edit_of: None, meta: Default::default() };
        w.net.unchecked(&w.ada_b, &w.general, ev);
        all.push(a);
    }
    until("the last one", || w.ben.messages(&w.general, 5, None).iter().any(|m| m.sent_at == 1_499)).await;
    for a in &all {
        gone(w.ben.attachment(&a.id).await);
    }
    until("nobody has the last ones", || w.ben.file_again(&all[499].id).is_some_and(|v| !v.asking)).await;
    until("nor any", || all.iter().all(|a| w.ben.file_again(&a.id).is_some_and(|v| !v.asking))).await;
    // Scrolled back up: what wasn't asked for yet may be, and nothing else.
    for a in all.iter().rev() {
        gone(w.ben.attachment(&a.id).await);
    }
    until("nor those", || all.iter().all(|a| w.ben.file_again(&a.id).is_some_and(|v| !v.asking))).await;
    let asked = w.requests();
    let files: usize = asked.iter().map(|r| r.2.len()).sum();
    assert!(files <= 500 && asked.iter().all(|r| r.2.len() <= again::MOST_FILES), "{files}: each once at most");
    assert!(asked.len() <= 20, "never more than a day's: {}", asked.len());
    // (A server's history can come as a file too, when it's answered late.)
    let fetched = w.net.fetch_log();
    let not_once: Vec<_> = all.iter().enumerate().map(|(i, a)| (i, fetched.iter().filter(|(_, id)| *id == a.id).count())).filter(|(_, n)| *n != 1).collect();
    assert!(not_once.is_empty(), "the file servers weren't asked once of each, but (which, how often): {not_once:?}");
}

/// Nobody has it: said so, and Ask Again asks again.
#[tokio::test(flavor = "multi_thread")]
async fn nobody_has_it_until_someone_does() {
    let w = world_with([quick(), quick(), Limits { nobody: 300, phone_first: 50, ..quick() }]).await;
    let a = w.photo(&w.general, "owl.png", &[7; 5_000], &[&w.you, &w.ada, &w.ben]).await;
    w.had_by(&a, &[&w.ada]).await;
    w.ada.set_share_files(false);
    gone(w.ben.attachment(&a.id).await);
    until("nobody has it", || w.ben.file_again(&a.id).is_some_and(|v| !v.asking)).await;
    let v = w.ben.file_again(&a.id).unwrap();
    assert_eq!((v.text.as_str(), v.button.as_deref()), ("Nobody we asked still has this.", Some("Ask Again")));
    w.ada.set_share_files(true);
    gone(w.ben.attachment(&a.id).await);
    assert!(!w.ben.file_again(&a.id).unwrap().asking, "not by itself");
    w.ben.ask_for_file(&a.id);
    assert!(w.ben.file_again(&a.id).unwrap().asking);
    until("it", || w.ben.is_here(&a.id)).await;
    assert_eq!(w.net.phone_asked().len(), 1, "his phone was asked first");
}

/// Drawn again just as it turns out that nobody has it: that's said all
/// the same, and it's asked for once.
#[tokio::test(flavor = "multi_thread")]
async fn drawn_again_as_the_asking_ends_it_still_ends() {
    const FILES: u8 = 60;
    let w = world_with([quick(), quick(), Limits { gather: 1, between: 1, nobody: 1, a_day: FILES.into(), ..quick() }]).await;
    for i in 0..FILES {
        let (a, at) = (w.net.put_attachment(vec![i; 64], "image/png"), now_ms());
        w.net.post_deleted(&w.ada.me(), &w.general, at, "", a.clone());
        w.file_at(&w.general, at, &[&w.ben]).await;
        let drawn = [(); 4].map(|()| {
            let (c, id) = (w.ben.clone(), a.id.clone());
            tokio::spawn(async move {
                for _ in 0..20 {
                    gone(c.attachment(&id).await);
                }
            })
        });
        for d in drawn {
            d.await.unwrap();
        }
        until("nobody has it", || w.ben.file_again(&a.id).is_some_and(|v| !v.asking)).await;
    }
    assert_eq!(w.requests().len(), FILES as usize);
}

/// Files whose message keeps them here: none is asked for, or given.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_that_keeps_its_files_keeps_them() {
    let w = world().await;
    let a = w.photo(&w.general, "owl.png", &[7; 5_000], &[&w.you, &w.ada, &w.ben]).await;
    let b = w.photo(&w.general, "bat.png", &[8; 5_000], &[&w.you, &w.ada, &w.ben]).await;
    w.had_by(&a, &[&w.ada]).await;
    w.had_by(&b, &[&w.ada]).await;
    // A disappearing one.
    let c = w.net.put_attachment(vec![9; 5_000], "image/png");
    let ev = BackendEvent::Message { group: w.general, author: w.you.me(), sent_at: now_ms(), body: "moth".into(), quote: None, sticker: None, attachments: vec![c.clone()], edit_of: None, meta: MessageMeta { expire_timer: Some(3600), ..Default::default() } };
    w.net.unchecked(&w.you_b, &w.general, ev);
    for x in [&w.ada, &w.ben] {
        until("the disappearing one", || x.messages(&w.general, 100, None).iter().any(|m| m.body == "moth")).await;
    }
    w.ada.attachment(&c.id).await.unwrap();
    w.net.forget_attachment(&c.id);
    // Deleted for everyone at Ada's, which Ben hasn't heard.
    let at = w.ada.messages(&w.general, 100, None).iter().find(|m| m.attachments.first().is_some_and(|x| x.id == a.id)).unwrap().sent_at;
    let mark = w.ben_b.file_mark(&a.id).unwrap();
    w.ada.delete_message(&w.general, at).await.unwrap();
    let (_, key) = guild_core::history::new_key().unwrap();
    let names = [mark, w.ben_b.file_mark(&c.id).unwrap(), w.ben_b.file_mark(&b.id).unwrap()].map(|m| again::name("r2", &m));
    w.say(&w.ben_b, ControlEvent::FilesWanted { id: "r2".into(), key, at: now_ms(), files: names.into(), except: vec![] }).await;
    until("the one that may be given", || w.said().iter().any(|(_, e)| matches!(e, ControlEvent::FilesAgain { files, .. } if *files == [2]))).await;
    assert_eq!(w.net.uploads_again(), [(w.ada.me(), b.id.clone())]);

    // And Ben's own app asks for neither.
    let before = w.requests().len();
    gone(w.ben.attachment(&c.id).await);
    assert!(!w.ben.file_again(&c.id).unwrap().asking);
    assert_eq!(w.requests().len(), before);
}

/// A phone on mobile data gives nothing, nor does a device whose allowance
/// for the day is spent.
#[tokio::test(flavor = "multi_thread")]
async fn what_a_device_gives_has_its_limits() {
    use guild_core::auto_download::Connection;
    let w = world_with([quick(), quick(), Limits { nobody: 400, phone_first: 1, ..quick() }]).await;
    w.you.set_share_files(false);
    let a = w.photo(&w.general, "owl.png", &[7; 5_000], &[&w.you, &w.ada, &w.ben]).await;
    w.had_by(&a, &[&w.ada]).await;
    w.ada.set_connection(Connection::Mobile);
    gone(w.ben.attachment(&a.id).await);
    until("nobody", || w.ben.file_again(&a.id).is_some_and(|v| !v.asking)).await;
    assert!(w.net.uploads_again().is_empty());

    // 250 bytes a day, of which 100 for one member.
    w.ada.shutdown();
    let o = ClientOptions { data_dir: Some(w.d.of("ada")), save_interval: Duration::from_millis(50), files_again: quick(), share_a_day: 250, ..Default::default() };
    let ada = client_with(&w.net.link_device(&w.ada_b), o).await;
    let small = |n: u8| {
        let (p, ada, w) = (w.d.file(&format!("{n}.png"), &[n; 60]), &ada, &w);
        async move {
            let at = ada.send_attachment(&w.general, &p, "").await.unwrap();
            let a = w.file_at(&w.general, at, &[ada, &w.ben]).await;
            w.had_by(&a, &[ada]).await;
            a
        }
    };
    let (one, two) = (small(1).await, small(2).await);
    comes(&w.ben, &one, &[1; 60]).await;
    gone(w.ben.attachment(&two.id).await);
    until("no more for him today", || w.ben.file_again(&two.id).is_some_and(|v| !v.asking)).await;
    assert_eq!(w.net.uploads_again().len(), 1);
}

/// A file from before seals were kept can be given if Signal still had it
/// when this version came; not one that was gone by then.
#[tokio::test(flavor = "multi_thread")]
async fn files_from_before_are_looked_at_while_signal_has_them() {
    let w = world_with([quick(), Limits { look: 600_000, ..quick() }, Limits { nobody: 400, phone_first: 1, ..quick() }]).await;
    w.you.set_share_files(false);
    w.net.unsealed_downloads(true);
    let mut all = vec![];
    for (i, days) in [(1u8, 60u64), (2, 20), (3, 40)] {
        let a = w.photo(&w.general, &format!("{i}.png"), &[i; 3_000], &[&w.you, &w.ada, &w.ben]).await;
        w.net.age_attachment(&a.id, days);
        all.push(a);
    }
    w.ada.shutdown();
    let n = w.net.seal_looks().len();
    let ada = client(&w.net.link_device(&w.ada_b), w.d.of("ada"), quick()).await;
    until("both that Signal still has", || ada.may_give(&all[1].id) && ada.may_give(&all[2].id)).await;
    let looks: Vec<String> = w.net.seal_looks().split_off(n).into_iter().map(|(_, id)| id).collect();
    assert_eq!(looks, [all[2].id.clone(), all[1].id.clone()], "what goes first is looked at first");
    assert!(!ada.may_give(&all[0].id));
    for a in &all {
        w.net.forget_attachment(&a.id);
    }
    comes(&w.ben, &all[1], &[2; 3_000]).await;
    gone(w.ben.attachment(&all[0].id).await);
    until("nobody can show it's the same", || w.ben.file_again(&all[0].id).is_some_and(|v| !v.asking)).await;
}

/// The bridge's half: files it can get again and doesn't keep.
#[tokio::test(flavor = "multi_thread")]
async fn a_source_gives_what_isnt_on_the_disk() {
    struct Discord(Vec<u8>);
    #[async_trait::async_trait]
    impl FileSource for Discord {
        async fn file(&self, m: &MessageRef, index: usize, _: &Attachment) -> Option<Vec<u8>> {
            (index == 0 && m.sent_at > 0).then(|| self.0.clone())
        }
    }
    let w = world_with([quick(), quick(), Limits { nobody: 400, phone_first: 1, ..quick() }]).await;
    w.ada.set_share_files(false);
    let a = w.photo(&w.general, "owl.png", &[7; 5_000], &[&w.you, &w.ada, &w.ben]).await;
    let b = w.photo(&w.general, "bat.png", &[7; 4_000], &[&w.you, &w.ada, &w.ben]).await;
    for x in [&a, &b] {
        let seal = w.you_b.find_seal(&x.id, vec![7; x.size as usize]).await.unwrap().unwrap();
        assert!(w.you.keep_seals([(x.id.clone(), seal)]));
        w.net.forget_attachment(&x.id);
    }
    w.you.files_from(Arc::new(Discord(vec![7; 5_000])));
    // A channel whose past the bridge is still copying: what's in it is
    // given to nobody until that's done.
    w.you.set_history_hold(&w.general, Some(now_ms()));
    gone(w.ben.attachment(&a.id).await);
    until("nobody gives it", || w.ben.file_again(&a.id).is_some_and(|v| v.button.as_deref() == Some("Ask Again"))).await;
    w.you.set_history_hold(&w.general, None);
    w.ben.ask_for_file(&a.id);
    until("it comes", || w.ben.is_here(&a.id)).await;
    assert!(w.ben.attachment(&a.id).await.unwrap() == [7; 5_000]);
    assert!(!w.you.is_here(&a.id));
    // Other bytes than were sent: nobody gets them.
    gone(w.ben.attachment(&b.id).await);
    until("not that one", || w.ben.file_again(&b.id).is_some_and(|v| !v.asking)).await;
    assert_eq!(w.net.uploads_again().len(), 1);
}

/// The phone: asked when someone presses, in a chat with nobody else to
/// ask; its own pointer is taken, and answers that ours didn't ask for are
/// noted.
#[tokio::test(flavor = "multi_thread")]
async fn our_phone_sends_it_again() {
    let w = world_with([quick(), quick(), Limits { phone: 400, ..quick() }]).await;
    let chat = dm_group(&w.ada.me()).unwrap();
    let at = w.ada.send_attachment(&dm_group(&w.ben.me()).unwrap(), &w.d.file("owl.png", &[7; 5_000]), "").await.unwrap();
    let a = w.file_at(&chat, at, &[&w.ben]).await;
    w.net.forget_attachment(&a.id);
    gone(w.ben.attachment(&a.id).await);
    let v = w.ben.file_again(&a.id).unwrap();
    assert_eq!((v.text.as_str(), v.button.as_deref()), ("Signal no longer has this.", Some("Ask My Phone")));
    assert!(w.net.phone_asked().is_empty(), "never by itself");

    w.ben.ask_for_file(&a.id);
    let target = MessageRef { group: chat, author: w.ada.me(), sent_at: at };
    until("the phone is asked", || w.net.phone_asked() == [(w.ben.me(), target.clone())]).await;
    until("it's off", || w.ben.file_again(&a.id).is_some_and(|v| !v.asking)).await;
    assert_eq!(w.ben.file_again(&a.id).unwrap().text, "Signal no longer has this, and your phone didn't send it.");

    w.ben.ask_for_file(&a.id);
    until("asked again", || w.net.phone_asked().len() == 2).await;
    w.net.phone_says(&w.ben.me(), &target, PhoneAnswer::Files(vec![PhoneFile::Coming]));
    // Under an IV of its own, so another digest.
    let up = w.net.put_attachment(vec![7; 5_000], "image/png");
    w.net.phone_says(&w.ben.me(), &target, PhoneAnswer::Files(vec![PhoneFile::At(up.id.clone())]));
    until("it", || w.ben.is_here(&a.id)).await;
    assert_eq!(w.ben.attachment(&a.id).await.unwrap(), [7; 5_000]);
    assert!(w.requests().is_empty(), "nobody else was asked");
}

/// Someone who was asked for nothing says things about files all the same.
#[tokio::test(flavor = "multi_thread")]
async fn nonsense_changes_nothing() {
    let w = world().await;
    let a = w.photo(&w.general, "owl.png", &[7; 5_000], &[&w.you, &w.ada, &w.ben]).await;
    w.had_by(&a, &[&w.ada]).await;
    for e in [
        ControlEvent::FilesAgain { id: "x".repeat(10_000), key: "k".into(), files: (0..2_000).collect(), coming: (0..2_000).collect(), data: "?".into() },
        ControlEvent::FilesWanted { id: "r".into(), key: "short".into(), at: now_ms(), files: vec!["a".into()], except: vec![] },
        ControlEvent::FilesWanted { id: "r".repeat(65), key: "0".repeat(64), at: now_ms(), files: vec!["a".into()], except: vec![] },
        ControlEvent::FilesWanted { id: "s".into(), key: "0".repeat(64), at: u64::MAX, files: vec!["a".into(); 51], except: vec![] },
    ] {
        w.say(&w.you_b, e).await;
    }
    comes(&w.ben, &a, &[7; 5_000]).await;
    let n = w.said().iter().filter(|(who, e)| *who == w.ada.me() && matches!(e, ControlEvent::FilesAgain { .. })).count();
    assert_eq!(n, 1);
}

/// Every file's news names the file, for the app to draw it again.
#[tokio::test(flavor = "multi_thread")]
async fn the_apps_hear_of_each_step() {
    let w = world().await;
    let a = w.photo(&w.general, "owl.png", &[7; 5_000], &[&w.you, &w.ada, &w.ben]).await;
    w.had_by(&a, &[&w.ada]).await;
    let mut news = w.ben.subscribe();
    let mut asked = false;
    gone(w.ben.attachment(&a.id).await);
    within("word of it", async {
        loop {
            match news.recv().await {
                Ok(Change::File { id }) if id == a.id => match w.ben.file_again(&a.id) {
                    Some(v) => asked |= v.asking,
                    None if w.ben.is_here(&a.id) => break,
                    None => {}
                },
                _ => {}
            }
        }
    })
    .await;
    assert!(asked, "its box is drawn from the news alone");
}
