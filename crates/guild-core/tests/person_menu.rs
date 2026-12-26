//! A person's menu on the mock network (see `guild_core::person_menu`):
//! who sees which rows, in a server and outside one, and Invite to Server.

use guild_core::backend::Backend as _;
use guild_core::client::{Client, ClientOptions};
use guild_core::friend_map::person::TickFor;
use guild_core::ids::*;
use guild_core::manifest::Permissions;
use guild_core::mock::{MockBackend, MockNetwork};
use guild_core::template::Template;
use guild_core::HOME;
use std::sync::Arc;
use std::time::Duration;

mod support;
use support::*;

async fn client(b: &MockBackend) -> Client {
    Client::start(Arc::new(b.clone()), ClientOptions { data_dir: None, admin_reconcile_delay: Duration::from_millis(50), ..Default::default() }).await
}

fn keys(c: &Client, server: &ServerId, who: &Aci) -> Vec<String> {
    c.member_actions(server, who).rows.into_iter().map(|r| r.key).collect()
}

fn servers(c: &Client, who: &Aci) -> Vec<String> {
    c.member_actions(&ServerId(HOME.into()), who).invite_to.into_iter().map(|s| s.name).collect()
}

/// You run Night Owls (Ada and Cy in it) and an empty Moths. Bo is in
/// neither.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn whose_menu_has_what_and_who_can_be_invited_where() {
    let net = MockNetwork::new();
    let you = client(&net.account("You")).await;
    let ada = client(&net.account("Ada")).await;
    let cy = client(&net.account("Cy")).await;
    let bo = client(&net.account("Bo")).await;
    let home = ServerId(HOME.into());
    let moths = you.create_server("moths", None).await.unwrap();
    // Members may invite unless @everyone can't: not in Night Owls.
    let mut t = Template::parse(&you.export_template(&moths).unwrap()).unwrap();
    t.everyone_permissions = Permissions::NONE;
    let owls = you.create_server_from_template(&serde_json::to_string(&t).unwrap(), Some("Night Owls")).await.unwrap();
    for c in [&ada, &cy] {
        you.invite(&owls, &c.me(), true).await.unwrap();
    }
    until("Ada and Cy see the server", || [&ada, &cy].iter().all(|c| c.manifest(&owls).is_some_and(|m| m.members.len() == 3))).await;

    // The owner, on a member; outside a server, no moderating.
    assert_eq!(
        keys(&you, &owls, &ada.me()),
        ["profile", "message", "introduce", "invite", "apps", "nickname", "transfer", "timeout", "kick", "ban", "report", "block"]
    );
    assert_eq!(keys(&you, &home, &ada.me()), ["profile", "message", "introduce", "invite", "block"]);
    // Ourselves: nothing to invite, introduce or block.
    assert_eq!(keys(&you, &owls, &you.me()), ["profile", "apps", "nickname"]);
    assert_eq!(keys(&you, &home, &you.me()), ["profile"]);
    // A member with no powers, on another.
    assert_eq!(keys(&ada, &owls, &cy.me()), ["profile", "message", "introduce", "apps", "report", "block"]);

    // Where they could be invited, A to Z: not where they are already, nor
    // where they're banned, nor by someone who may not invite.
    assert_eq!(servers(&you, &bo.me()), ["moths", "Night Owls"]);
    assert_eq!(servers(&you, &ada.me()), ["moths"]);
    assert!(servers(&ada, &bo.me()).is_empty());
    let hosts = you.create_role(&owls, "Host", 0, Permissions::INVITE_MEMBERS, false).await.unwrap();
    you.set_role(&owls, &ada.me(), &hosts, true).await.unwrap();
    until("Ada may invite", || servers(&ada, &bo.me()) == ["Night Owls"]).await;
    you.ban(&owls, &bo.me()).await.unwrap();
    until("Ada knows of the ban", || servers(&ada, &bo.me()).is_empty()).await;
    assert_eq!(servers(&you, &bo.me()), ["moths"]);

    // Invited once, they're no longer offered, and are in.
    assert_eq!(you.invite_told(&moths, &bo.me(), true).await.unwrap(), "Invited Bo to moths.");
    assert!(servers(&you, &bo.me()).is_empty());
    until("Bo is in", || bo.manifest(&moths).is_some()).await;

    // Blocked: Unblock, and neither introducing nor inviting.
    you.set_blocked(&ada.me(), true).await.unwrap();
    let a = you.member_actions(&home, &ada.me());
    assert_eq!(a.rows.iter().map(|r| r.label.as_str()).collect::<Vec<_>>(), ["Profile", "Message", "Unblock"]);
    assert!(a.invite_to.is_empty());
}

/// Buzz and Share Location, as the friend map has it; and whom the map's
/// picker offers, two of one name told apart.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_friend_map_on_a_person() {
    use guild_core::friend_map::{Share, ShareMode};
    let net = MockNetwork::new();
    let (you_b, ada_b, sam_b, sam2_b) = (net.account("You"), net.account("Ada"), net.account("Sam"), net.account("Sam"));
    net.set_number(&ada_b, "+1 555 010 0101");
    net.set_number(&sam_b, "+1 555 010 0102");
    let (you, ada) = (client(&you_b).await, client(&ada_b).await);
    let bo = net.account("Bo").me();
    let home = ServerId(HOME.into());
    let map_rows = |who: &Aci| {
        let rows = you.member_actions(&home, who).rows;
        rows.into_iter().filter(|r| ["buzz", "share_location"].contains(&r.key.as_str())).map(|r| r.label).collect::<Vec<_>>()
    };
    let share = |mode| Share { mode: Some(mode), ..Default::default() };
    until("their numbers", || !map_rows(&ada.me()).is_empty()).await;

    // The map's off: Share Location is offered (it leads to turning it on),
    // Buzz isn't. Neither for ourselves, or a stranger.
    assert!(!you.map_view().enabled);
    assert_eq!(map_rows(&ada.me()), ["Share Location…"]);
    assert!(map_rows(&you.me()).is_empty() && map_rows(&bo).is_empty());
    assert!(!you.map_view().enabled, "asking turned nothing on");

    you.map_enable(true).await;
    assert_eq!(map_rows(&ada.me()), ["Share Location…"], "not on the map yet");
    assert!(you.map_buzz(&ada.me()).await.is_err());
    you.map_share(&ada.me(), share(ShareMode::Precise)).await.unwrap();
    assert_eq!(map_rows(&ada.me()), ["Buzz", "Sharing Location: Precise…"]);
    assert_eq!(you.map_buzz(&ada.me()).await.unwrap(), "Buzzed Ada");
    assert!(you.map_buzz(&ada.me()).await.is_err(), "the usual gap");
    // Another of our devices sends it: the same rows.
    you.map_set_source(false).await;
    assert_eq!(map_rows(&ada.me()), ["Buzz", "Sharing Location: Precise…"]);
    you.map_set_source(true).await;

    // The picker: a chat we have open first, then contacts; not a stranger.
    you.open_dm(&sam_b.me()).unwrap();
    you.open_dm(&sam2_b.me()).unwrap();
    you.answer_request(&dm_group(&sam2_b.me()).unwrap(), guild_core::backend::RequestAnswer::Accept).await.unwrap();
    you_b.create_group("Family", "", &[sam2_b.me()]).await.unwrap();
    until("the group with Sam", || you.groups_in_common(&sam2_b.me()).count() == 1).await;
    let pick = |q: &str| you.map_pick(q).into_iter().map(|p| (p.aci, p.name, p.line.unwrap_or_default())).collect::<Vec<_>>();
    let all = pick("");
    assert_eq!(all.len(), 3, "{all:?}");
    assert!(all.contains(&(ada.me(), "Ada".into(), "+1 555 010 0101 · Sharing: Precise".into())), "{all:?}");
    assert!(all.contains(&(sam_b.me(), "Sam".into(), "+1 555 010 0102".into())), "{all:?}");
    assert!(all.contains(&(sam2_b.me(), "Sam".into(), "Member of Family".into())), "{all:?}");
    assert_eq!(pick("SAM").len(), 2);
    assert_eq!(pick("0102").len(), 1);
    assert!(pick("bo").is_empty());
    // On My Way's and a sticker's forms: the same search and rows, whoever's
    // ticked staying; a sticker only for friends on our map.
    let tick = |q: &str, form, ticked: &[Aci]| you.map_tick(q, form, &ticked.iter().cloned().collect()).into_iter().map(|p| p.aci).collect::<Vec<_>>();
    assert_eq!(tick("", TickFor::Trip, &[]), all.iter().map(|p| p.0.clone()).collect::<Vec<_>>());
    assert_eq!(tick("0102", TickFor::Trip, &[]), [sam_b.me()]);
    let kept = tick("0102", TickFor::Trip, &[ada.me()]);
    assert!(kept.len() == 2 && kept.contains(&ada.me()), "{kept:?}");
    assert!(tick("sam", TickFor::Trip, &[bo.clone()]).len() == 2, "ticked, but not offered");
    let friends: Vec<Aci> = you.map_view().sticker_friends.into_iter().map(|p| p.aci).collect();
    assert_eq!(tick("", TickFor::Sticker, &[]), friends);
    assert!(tick("sam", TickFor::Sticker, &[]).is_empty());
    let v = you.map_view();
    assert_eq!((v.shares[0].on, v.shares[0].detail.as_deref()), (true, Some("+1 555 010 0101")));

    // Blocked: neither row, and not in the picker.
    you.set_blocked(&ada.me(), true).await.unwrap();
    assert!(map_rows(&ada.me()).is_empty() && pick("ada").is_empty());
}

/// The answer to an invite says what Signal made of it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_invites_answer_is_what_signal_did() {
    let net = MockNetwork::new();
    let you = client(&net.account("You")).await;
    let ada = client(&net.account("Ada")).await;
    let owls = you.create_server("Night Owls", None).await.unwrap();
    let [bo, cy, di] = ["Bo", "Cy", "Di"].map(|n| net.account(n).me());
    // Signal asks them: pending, not in.
    net.invite_only(&bo);
    let said = you.invite_told(&owls, &bo, true).await.unwrap();
    assert!(said.starts_with("Invited Bo to Night Owls.") && said.contains("Signal asks them first"), "{said}");
    let control = you.manifest(&owls).unwrap().control_group.id;
    let g = net.group(&control).unwrap();
    assert!(g.pending.contains(&bo) && !g.members.contains(&bo));
    // No one can add them yet.
    net.refuse_adding(&cy, true);
    let said = you.invite_told(&owls, &cy, true).await.unwrap();
    assert!(said.contains("hasn't let them in yet"), "{said}");
    // Twice is refused, not answered as done.
    assert!(you.invite_told(&owls, &cy, true).await.is_err());
    net.refuse_adding(&cy, false);
    assert_eq!(you.invite_told(&owls, &ada.me(), true).await.unwrap(), "Invited Ada to Night Owls.");
    // A member who may invite, but not change Signal's groups.
    until("Ada sees the server", || ada.manifest(&owls).is_some_and(|m| m.is_member(&ada.me()))).await;
    let said = ada.invite_told(&owls, &di, true).await.unwrap();
    assert!(said.contains("an admin's sigcord"), "{said}");
    until("your client adds Di", || net.group(&control).unwrap().members.contains(&di)).await;
}
