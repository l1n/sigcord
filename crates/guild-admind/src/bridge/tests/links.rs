//! Linked accounts (`links.rs`; docs/design/bridges.md, Linking two
//! accounts). Ann on Discord is Ada on Signal, and Bea is Ben.

use super::roles::*;
use super::*;
use guild_core::ids::dm_group;

const VAULT: u64 = 22;
const ANN: u64 = 7;
const BEA: u64 = 8;

impl Hall {
    async fn ben(&self) -> Client {
        Client::start(Arc::new(self.net.account("Ben")), opts()).await
    }

    async fn code(&self, user: u64, name: &str) -> String {
        let r = self.s.call("link", json!({"guild": 1, "guild_name": "Guild", "user": user, "user_name": name})).await;
        assert_eq!(r["name"], "Lantern Hall");
        r["code"].as_str().unwrap().into()
    }

    /// 1:1, to the bridge's account.
    async fn say(&self, who: &Client, text: &str) {
        who.send_text(&dm_group(&self.account.me()).unwrap(), text, None).await.unwrap();
    }

    async fn told(&self, who: &Client, what: &str) {
        let dm = dm_group(&self.account.me()).unwrap();
        until(&format!("the bridge says “{what}”"), || who.messages(&dm, 50, None).iter().any(|m| !m.is_me && m.body.contains(what))).await;
    }

    async fn link(&self, who: &Client, user: u64, name: &str) -> Value {
        let n = self.s.said("linked").len();
        let code = self.code(user, name).await;
        self.say(who, &code).await;
        until("they're linked", || self.s.said("linked").len() > n).await;
        assert!(self.s.lines.lock().unwrap().iter().all(|(_, d)| !d.to_string().contains(&code)), "the code is only in the answer to who asked for it");
        self.s.said("linked")[n].clone()
    }

    /// Discord's picture: who reads #den and #vault by role, and the linked
    /// people.
    async fn people(&self, den: &[u64], vault: &[u64], people: Value) -> Value {
        let mut p = picture(den);
        p["channels"].as_array_mut().unwrap().push(json!({"id": VAULT, "roles": vault}));
        p["people"] = people;
        self.s.call("roles", p).await
    }

    fn roles_of(&self, who: &Aci) -> Vec<String> {
        let m = self.m();
        let has = &m.members[who].roles;
        m.sorted_roles().iter().filter(|r| has.contains(&r.id)).map(|r| r.name.clone()).collect()
    }

    fn vault(&self) -> guild_core::manifest::Channel {
        self.m().channels.iter().find(|c| c.name == "vault").unwrap().clone()
    }

    async fn with_vault(&self) {
        self.s.call("mirror", json!({"guild": {"id": 1, "name": "Guild"}, "attach": "Lantern Hall", "channels": [{"id": GENERAL, "name": "den-talk"}, {"id": DEN, "name": "den", "private": true}, {"id": VAULT, "name": "vault", "private": true}]})).await;
    }
}

fn ann(roles: &[u64], reads: &[u64]) -> Value {
    json!({"id": ANN, "here": true, "roles": roles, "reads": reads})
}

/// Ann sends her code from Ada's account: Ada has Ann's Discord roles from
/// then on and no other of the bridge's, also not one she was given by hand,
/// and loses them as Ann does, before the next post goes in. Ben, who isn't
/// linked, keeps what he was given.
#[tokio::test]
async fn linked_discords_roles_follow() {
    let h = hall(RIGHTS).await;
    h.bridge().await;
    h.roles(&[MODS]).await;
    let (mods, staff) = (h.named("Mods"), h.named("staff (Discord)"));
    let ben = h.ben().await;
    h.owen.invite(&h.sid, &ben.me(), true).await.unwrap();
    until("Ben is in", || h.m().is_member(&ben.me())).await;
    h.give(&ben.me(), &mods, true).await;
    h.give(&h.ada.me(), &staff, true).await;

    let said = h.link(&h.ada, ANN, "ann.b").await;
    assert_eq!(said, json!({"guild": "1", "user": "7", "name": "Ada", "server": "Lantern Hall", "member": true}), "Ann is told who it was");
    h.told(&h.ada, "the Discord account “ann.b” of “Guild”").await;
    assert_eq!(h.s.call("links", json!({"guild": 1})).await, json!({"users": ["7"]}));

    let r = h.people(&[MODS], &[], json!([ann(&[MODS], &[DEN])])).await;
    assert_eq!((h.roles_of(&h.ada.me()), r["linked"].clone(), r["above"].clone()), (vec!["Mods".to_string()], json!(1), json!(0)), "{r}");
    until("Ada is in #den", || h.in_den(&h.ada.me())).await;
    h.posted(100).await;
    let r = h.people(&[MODS], &[], json!([ann(&[], &[])])).await;
    assert_eq!((r["changed"].clone(), h.roles_of(&h.ada.me()).len()), (json!(true), 0));
    h.posted(101).await;
    assert!(!h.in_den(&h.ada.me()), "out before the next post");

    h.people(&[MODS], &[], json!([ann(&[MODS], &[DEN])])).await;
    until("Ada is back", || h.in_den(&h.ada.me())).await;
    // Ann left the Discord server.
    h.people(&[MODS], &[], json!([{"id": ANN, "here": false, "roles": [MODS], "reads": [DEN]}])).await;
    h.posted(102).await;
    assert!(!h.in_den(&h.ada.me()) && h.roles_of(&h.ada.me()).is_empty());
    assert_eq!(h.roles_of(&ben.me()), ["Mods"], "whoever isn't linked is left alone");
    assert!(h.in_den(&ben.me()));
    h.end().await;
}

/// A role that opens something Ann can't read on Discord isn't given; what
/// she can read by none of her roles is opened to her alone, by a role that
/// doesn't say which channel that is, gone once nobody needs it.
#[tokio::test]
async fn nobody_linked_reads_more_than_on_discord() {
    let h = hall(RIGHTS).await;
    h.with_vault().await;
    h.link(&h.ada, ANN, "ann").await;
    let ben = h.ben().await;
    h.owen.invite(&h.sid, &ben.me(), true).await.unwrap();
    until("Ben is in", || h.m().is_member(&ben.me())).await;
    h.link(&ben, BEA, "bea").await;

    // Mods read both, but the vault isn't for Ann; Bea reads only that.
    let bea = json!({"id": BEA, "here": true, "roles": [], "reads": [VAULT]});
    h.people(&[MODS], &[MODS], json!([ann(&[MODS, STAFF], &[DEN]), bea])).await;
    assert_eq!((h.roles_of(&h.ada.me()), h.roles_of(&ben.me())), (vec!["staff (Discord)".to_string(), "Discord access 1".into()], vec!["Discord access 2".to_string()]));
    let m = h.m();
    let reads = |who: &Aci| (m.can_view(who, &h.den()), m.can_view(who, &h.vault()));
    assert_eq!((reads(&h.ada.me()), reads(&ben.me())), ((true, false), (false, true)));
    assert!(m.roles.iter().filter(|r| r.name.starts_with("Discord access")).all(|r| r.permissions == Permissions::NONE));

    // Let into the vault: the role itself, and the other one goes.
    h.people(&[MODS], &[MODS], json!([ann(&[MODS], &[DEN, VAULT]), {"id": BEA, "here": true}])).await;
    assert_eq!(h.roles_of(&h.ada.me()), ["Mods"]);
    assert!(h.roles_of(&ben.me()).is_empty() && h.m().roles.iter().all(|r| !r.name.starts_with("Discord access")));
    h.end().await;
}

/// A code is good once, and links whoever sends it: an account that was
/// linked with somebody else loses what it had from them, at once. All four
/// are told, and "unlink" on Signal ends it.
#[tokio::test]
async fn a_code_links_whoever_sends_it_and_everybody_is_told() {
    let h = hall(RIGHTS).await;
    h.bridge().await;
    let ben = h.ben().await;
    h.owen.invite(&h.sid, &ben.me(), true).await.unwrap();
    until("Ben is in", || h.m().is_member(&ben.me())).await;
    h.link(&h.ada, ANN, "ann").await;
    h.link(&ben, BEA, "bea").await;
    let all = json!([ann(&[MODS], &[DEN]), {"id": BEA, "here": true, "roles": [STAFF], "reads": []}]);
    h.people(&[MODS], &[], all.clone()).await;
    assert_eq!((h.roles_of(&h.ada.me()), h.roles_of(&ben.me())), (vec!["Mods".to_string()], vec!["staff (Discord)".to_string()]));

    // Ben has got hold of a code for Ann.
    let code = h.code(ANN, "ann").await;
    assert_eq!(h.s.call("link", json!({"guild": 1, "guild_name": "Guild", "user": BEA, "user_name": "bea"})).await["linked"], json!(true));
    h.say(&ben, &format!(" {} ", code.to_lowercase())).await;
    until("they're linked", || h.s.said("linked").len() == 3).await;
    assert_eq!((h.s.said("linked")[2]["user"].clone(), h.s.said("linked")[2]["name"].clone()), (json!("7"), json!("Ben")), "Ann can see it isn't her");
    h.told(&h.ada, "another Signal account took its place").await;
    assert_eq!(h.s.said("unlinked"), [json!({"guild": "1", "user": "8", "by": "other"})], "and so is Bea");
    assert!(h.roles_of(&h.ada.me()).is_empty() && h.roles_of(&ben.me()).is_empty(), "no picture needed for it");
    h.say(&h.ada, &code).await;
    h.told(&h.ada, "no code I'm waiting for").await;
    h.people(&[MODS], &[], all.clone()).await;
    assert_eq!(h.roles_of(&ben.me()), ["Mods"]);

    // Ann ends it from Discord, and Ben, linked again, from Signal.
    assert_eq!(h.s.call("unlink", json!({"guild": 1, "user": ANN})).await, json!({"linked": true}));
    assert!(h.roles_of(&ben.me()).is_empty());
    h.told(&ben, "ended on Discord").await;
    assert_eq!(h.s.call("unlink", json!({"guild": 1, "user": ANN})).await, json!({"linked": false}));
    let void = h.code(ANN, "ann").await;
    h.s.call("unlink", json!({"guild": 1, "user": ANN})).await;
    h.say(&h.ada, &void).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(h.s.said("linked").len(), 3, "the code she had out went with it");
    h.link(&ben, BEA, "bea").await;
    h.people(&[MODS], &[], all).await;
    assert_eq!(h.roles_of(&ben.me()), ["staff (Discord)"]);
    h.say(&ben, "Unlink").await;
    h.told(&ben, "isn't linked with a Discord account any more. The roles").await;
    assert_eq!(h.s.said("unlinked").last(), Some(&json!({"guild": "1", "user": "8", "by": "signal"})));
    assert!(h.roles_of(&ben.me()).is_empty());
    h.end().await;
}

/// While roles of a link that's over are still to be taken, nothing private
/// goes in; the next picture takes them, whatever it knows of people.
#[tokio::test]
async fn posts_wait_for_a_link_thats_over() {
    let h = hall(RIGHTS).await;
    h.bridge().await;
    h.link(&h.ada, ANN, "ann").await;
    h.people(&[MODS], &[], json!([ann(&[MODS], &[DEN])])).await;
    h.posted(100).await;
    // As if taking them had failed, and the bridge stopped there.
    h.s.bridge.with_links(|all| all.get_mut(&1).unwrap().unlink(ANN)).unwrap();
    let h = h.restart().await;
    assert_eq!(h.roles_of(&h.ada.me()), ["Mods"]);
    h.s.bridge.compared.lock().unwrap().insert(DEN);
    let r = h.post(101).await;
    assert!(r["later"].is_u64() && r["why"].as_str().unwrap().contains("isn't linked"), "{r}");
    h.roles(&[MODS]).await;
    assert!(h.roles_of(&h.ada.me()).is_empty());
    h.posted(101).await;
    assert!(!h.in_den(&h.ada.me()));
    h.end().await;
}

/// Links outlast a restart and a detaching, but hold for the server they were
/// made for alone. Whoever's linked comes to the server later, or is given
/// other roles there: Fletcher is asked for the picture.
#[tokio::test]
async fn links_hold_for_their_server() {
    let h = hall(RIGHTS).await;
    h.bridge().await;
    let ben = h.ben().await;
    let said = h.link(&ben, BEA, "bea").await;
    assert_eq!(said["member"], json!(false));
    h.told(&ben, "roles once you're in it").await;
    let bea = json!([{"id": BEA, "here": true, "roles": [MODS], "reads": [DEN]}]);
    assert_eq!(h.people(&[MODS], &[], bea.clone()).await["linked"], json!(0));
    let asked = || h.s.said("compare").len();
    let before = asked();
    h.owen.invite(&h.sid, &ben.me(), true).await.unwrap();
    until("the picture is asked for", || asked() > before).await;
    until("Ben is in", || h.m().is_member(&ben.me())).await;
    assert_eq!(h.people(&[MODS], &[], bea.clone()).await["linked"], json!(1));
    assert_eq!(h.roles_of(&ben.me()), ["Mods"]);
    tokio::time::sleep(Duration::from_millis(200)).await;
    let before = asked();
    h.give(&ben.me(), &h.named("staff (Discord)"), true).await;
    until("and when Owen gives him another", || asked() > before).await;

    let h = h.restart().await;
    let links = || async { h.s.call("links", json!({"guild": 1})).await["users"].clone() };
    assert_eq!(links().await, json!(["8"]));
    h.s.call("unmirror", json!({"guild": 1})).await;
    h.s.bridge.attach_ok.lock().unwrap().insert(1, h.sid.clone());
    h.bridge().await;
    assert_eq!(links().await, json!(["8"]));
    h.people(&[MODS], &[], bea).await;
    assert_eq!(h.roles_of(&ben.me()), ["Mods"]);
    // Detached: he can still end it, and has nothing from it then.
    h.s.call("unmirror", json!({"guild": 1})).await;
    h.say(&ben, "unlink").await;
    h.told(&ben, "any more. The roles").await;
    assert!(h.roles_of(&ben.me()).is_empty());

    // Into another server: nobody agreed to that.
    h.s.bridge.attach_ok.lock().unwrap().insert(1, h.sid.clone());
    h.bridge().await;
    h.link(&ben, BEA, "bea").await;
    h.s.call("unmirror", json!({"guild": 1})).await;
    h.s.call("mirror", json!({"guild": {"id": 1, "name": "Guild"}, "channels": [{"id": GENERAL, "name": "den-talk"}]})).await;
    assert_eq!(links().await, json!([]));
    h.end().await;
}

/// Somebody the bridge's account can't change, as they rank above it: left
/// alone, and counted.
#[tokio::test]
async fn whoever_ranks_above_the_bridge_is_counted() {
    let h = hall(RIGHTS).await;
    h.bridge().await;
    let high = h.owen.create_role(&h.sid, "Keepers", 0, Permissions::NONE, false).await.unwrap();
    until("the bridge knows", || h.m().role(&high).is_some()).await;
    h.give(&h.ada.me(), &high, true).await;
    h.link(&h.ada, ANN, "ann").await;
    let r = h.people(&[MODS], &[], json!([ann(&[MODS], &[DEN])])).await;
    assert_eq!((r["linked"].clone(), r["above"].clone(), h.roles_of(&h.ada.me())), (json!(0), json!(1), vec!["Keepers".to_string()]), "{r}");
    h.end().await;
}

/// On signal-cli's JSON: the code comes 1:1, the answer goes 1:1, and the
/// roles are a change of the Signal group.
#[tokio::test]
async fn signal_cli_links_too() {
    use guild_signalcli::{SignalCliBackend, SignalCliOptions};
    let dir = tmp();
    std::fs::create_dir_all(&dir).unwrap();
    let sent = dir.join("sent.jsonl");
    let fake = format!("{}/../guild-signalcli/tests/fake_signal_cli.py", env!("CARGO_MANIFEST_DIR"));
    let o = SignalCliOptions {
        binary: "env".into(),
        prefix_args: vec![format!("FAKE_SIGNAL_SENT={}", sent.display()), "python3".into(), "-I".into(), fake],
        timeout: support::WAIT,
        direct: true,
        ..Default::default()
    };
    let cli = Arc::new(SignalCliBackend::start(o).await.unwrap());
    let s = start_on(cli.clone(), &dir).await;
    let bob = Aci("00000000-0000-4000-8000-00000000000b".into());
    let r = s.call("mirror", json!({"guild": {"id": 1, "name": "Guild"}, "channels": [{"id": GENERAL, "name": "general"}, {"id": DEN, "name": "den", "private": true}]})).await;
    let (sid, den) = (ServerId(r["server"].as_str().unwrap().into()), group_of(&r, "21"));
    s.bridge.client.invite(&sid, &bob, true).await.unwrap();
    let say = |at: u64, text: String| {
        let env = json!({"sourceUuid": bob.0, "sourceDevice": 1, "timestamp": at, "dataMessage": {"timestamp": at, "message": text, "expiresInSeconds": 0, "viewOnce": false}});
        cli.call("fakeReceive", json!({"envelopes": [env]}), support::WAIT)
    };
    let told = |what: &str| {
        let all = std::fs::read_to_string(&sent).unwrap_or_default();
        all.lines().map(|l| serde_json::from_str::<Value>(l).unwrap()).any(|m| m["to"] == bob.0.as_str() && m["message"].as_str().is_some_and(|t| t.contains(what)))
    };
    let code = s.call("link", json!({"guild": 1, "guild_name": "Guild", "user": ANN, "user_name": "ann"})).await["code"].as_str().unwrap().to_string();
    say(5, code).await.unwrap();
    until("Bob is told", || told("the Discord account “ann”")).await;
    let mut p = picture(&[MODS]);
    p["people"] = json!([ann(&[MODS], &[DEN])]);
    s.call("roles", p).await;
    let inside = || s.bridge.client.group_info(&den).is_some_and(|g| g.members.contains(&bob));
    until("Bob is in #den", inside).await;
    say(6, "unlink".into()).await.unwrap();
    until("Bob is told so", || told("isn't linked with a Discord account any more")).await;
    until("and out of #den", || !inside()).await;
    s.stop().await;
    let _ = std::fs::remove_dir_all(&dir);
}
