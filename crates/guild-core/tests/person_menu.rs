//! A person's menu on the mock network (see `guild_core::person_menu`):
//! who sees which rows, in a server and outside one, and Invite to Server.

use guild_core::backend::Backend as _;
use guild_core::client::{Client, ClientOptions};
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
