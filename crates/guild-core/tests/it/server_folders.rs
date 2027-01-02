//! The order and folders of our servers (see DESIGN.md, Server folders):
//! ours alone, the same on all our devices whatever each did meanwhile,
//! and kept by backups.

use guild_core::backend::Carry;
use guild_core::client::{Client, ClientOptions};
use guild_core::ids::*;
use guild_core::mock::{MockBackend, MockNetwork};
use guild_core::server_folders::{is_folders, FolderView, Item, Op, RailItem, RowKind, Side, MARK_READ};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use crate::support::*;

fn opts(dir: Option<&Path>) -> ClientOptions {
    ClientOptions { data_dir: dir.map(Path::to_path_buf), admin_reconcile_delay: Duration::from_millis(50), save_interval: Duration::from_millis(40), ..Default::default() }
}

/// A folder of its own, gone after the test.
struct Dir(PathBuf);

impl Dir {
    fn new() -> Dir {
        let d = std::env::temp_dir().join(format!("sg-folders-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Two devices of ours, in four servers: Ada's Cooks, and our own Dunes,
/// Night Owls and Outpost.
struct World {
    net: MockNetwork,
    you_b: MockBackend,
    mac: Client,
    phone: Client,
    ada: Client,
    ids: Vec<ServerId>,
}

const NAMES: [&str; 4] = ["Cooks", "Dunes", "Night Owls", "Outpost"];

async fn world(mac_dir: Option<&Path>) -> World {
    let net = MockNetwork::new();
    let (you_b, ada_b) = (net.account("You"), net.account("Ada"));
    let phone_b = net.link_device(&you_b);
    let mac = Client::start(Arc::new(you_b.clone()), opts(mac_dir)).await;
    let phone = Client::start(Arc::new(phone_b), opts(None)).await;
    let ada = Client::start(Arc::new(ada_b), opts(None)).await;
    let mut ids = vec![];
    for n in NAMES {
        let owner = if n == "Cooks" { &ada } else { &mac };
        ids.push(owner.create_server(n, None).await.unwrap());
    }
    ada.invite(&ids[0], &mac.me(), true).await.unwrap();
    let w = World { net, you_b, mac, phone, ada, ids };
    for c in [&w.mac, &w.phone] {
        until("both are in all four", || drawn(c) == "Cooks, Dunes, Night Owls, Outpost").await;
    }
    // What a new device asks, out of the way.
    until("both have asked", || w.told().len() >= 2).await;
    w.quiet().await;
    w
}

/// "Cooks, [Dunes, Outpost]".
fn drawn(c: &Client) -> String {
    let names: std::collections::HashMap<String, String> = c.servers().into_iter().map(|s| (s.id, s.name)).collect();
    let of = |ids: &[String]| ids.iter().map(|i| names[i].clone()).collect::<Vec<_>>().join(", ");
    c.rail()
        .iter()
        .map(|r| match r {
            RailItem::Server { id } => of(std::slice::from_ref(id)),
            RailItem::Folder(f) => format!("[{}]", of(&f.servers)),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn folder(c: &Client) -> FolderView {
    c.rail().into_iter().find_map(|r| match r { RailItem::Folder(f) => Some(f), _ => None }).expect("a folder")
}

impl World {
    fn item(&self, name: &str) -> Item {
        Item::Server(self.id(name).0.clone())
    }

    fn id(&self, name: &str) -> &ServerId {
        &self.ids[NAMES.iter().position(|n| *n == name).unwrap()]
    }

    fn drops(&self, c: &Client, item: &str, side: Side, target: &str) -> Option<String> {
        c.arrange(&Op::Drop { item: self.item(item), side, target: self.item(target) }).unwrap()
    }

    /// Every message about folders so far.
    fn told(&self) -> Vec<(Vec<u8>, Carry)> {
        self.net.app_carries().into_iter().filter(|(b, _)| is_folders(b)).collect()
    }

    /// Till no more of them come (some ten looks without one).
    async fn quiet(&self) {
        loop {
            let n = self.told().len();
            tokio::time::sleep(Duration::from_millis(500)).await;
            if self.told().len() == n {
                return;
            }
        }
    }

    async fn both(&self, want: &str) {
        for (what, c) in [("the Mac", &self.mac), ("the phone", &self.phone)] {
            until(&format!("{what} has {want}"), || drawn(c) == want).await;
        }
    }
}

#[tokio::test]
async fn our_devices_agree_and_nobody_else_hears() {
    let w = world(None).await;
    let f = w.drops(&w.mac, "Outpost", Side::On, "Dunes").expect("a folder");
    assert_eq!(drawn(&w.mac), "Cooks, [Dunes, Outpost], Night Owls", "at once");
    w.both("Cooks, [Dunes, Outpost], Night Owls").await;
    // The list everything else goes by is in the same order.
    let order: Vec<String> = w.phone.servers().into_iter().map(|s| s.name).collect();
    assert_eq!(order[1..], ["Cooks", "Dunes", "Outpost", "Night Owls"]);
    // Its name and colour from the phone; open only where it was opened.
    assert_eq!(folder(&w.phone).title, "Dunes, Outpost");
    w.phone.arrange(&Op::Style { folder: f.clone(), name: "Sand".into(), color: Some(0x2ECC71) }).unwrap();
    w.phone.open_folder(&f, true);
    until("the Mac has its name", || folder(&w.mac).title == "Sand" && folder(&w.mac).color == 0x2ECC71).await;
    assert!(folder(&w.phone).open && !folder(&w.mac).open);
    assert_eq!(w.mac.folder_settings(&f).unwrap().hint, "Dunes, Outpost");
    // Only to ourselves, and waking nothing.
    assert!(w.net.app_log().iter().all(|(from, to, _)| from == to), "to our own devices only");
    assert!(w.told().iter().all(|(_, c)| *c == Carry::Quiet));
    assert_eq!(drawn(&w.ada), "Cooks");
    // Removed: its servers are where it was.
    w.mac.arrange(&Op::Remove { folder: f.clone() }).unwrap();
    w.both("Cooks, Dunes, Outpost, Night Owls").await;
    assert!(w.mac.folder_settings(&f).is_none());
}

/// Dragging is one drop, and quick changes go as one message, not one each.
#[tokio::test]
async fn many_quick_changes_are_one_message() {
    let w = world(None).await;
    let before = w.told().len();
    let f = w.drops(&w.mac, "Outpost", Side::On, "Dunes").unwrap();
    for _ in 0..10 {
        w.mac.arrange(&Op::Step { item: Item::Folder(f.clone()), up: false }).unwrap();
        w.mac.arrange(&Op::Step { item: Item::Folder(f.clone()), up: true }).unwrap();
    }
    w.drops(&w.mac, "Cooks", Side::After, "Night Owls");
    w.both("[Dunes, Outpost], Night Owls, Cooks").await;
    w.quiet().await;
    assert_eq!(w.told().len(), before + 1, "and the phone, knowing no more, says nothing back");
    // Dropped where it was, opened and closed: nothing to say.
    w.drops(&w.mac, "Cooks", Side::After, "Night Owls");
    w.mac.open_folder(&f, true);
    w.quiet().await;
    assert_eq!(w.told().len(), before + 1);
}

/// Both changed while neither could hear the other.
#[tokio::test]
async fn both_at_once_end_up_the_same() {
    let w = world(None).await;
    w.net.set_payloads_fail(&w.mac.me(), true);
    w.drops(&w.mac, "Outpost", Side::On, "Dunes").unwrap();
    w.drops(&w.phone, "Night Owls", Side::Before, "Cooks");
    w.quiet().await;
    assert_ne!(drawn(&w.mac), drawn(&w.phone));
    w.net.set_payloads_fail(&w.mac.me(), false);
    w.both("Night Owls, Cooks, [Dunes, Outpost]").await;
    w.quiet().await;
    // The same server into two folders: into one of them, the same on both.
    w.net.set_payloads_fail(&w.mac.me(), true);
    w.drops(&w.mac, "Night Owls", Side::On, "Cooks").unwrap();
    w.phone.arrange(&Op::Put { server: w.id("Night Owls").0.clone(), folder: folder(&w.phone).id }).unwrap();
    w.net.set_payloads_fail(&w.mac.me(), false);
    until("they agree", || drawn(&w.mac) == drawn(&w.phone)).await;
    w.quiet().await;
    assert_eq!(drawn(&w.mac), drawn(&w.phone));
    assert_eq!(drawn(&w.mac).matches("Night Owls").count(), 1);
}

#[tokio::test]
async fn a_device_linked_later_asks() {
    let w = world(None).await;
    w.drops(&w.mac, "Outpost", Side::On, "Dunes").unwrap();
    w.both("Cooks, [Dunes, Outpost], Night Owls").await;
    let tablet = Client::start(Arc::new(w.net.link_device(&w.you_b)), opts(None)).await;
    until("the tablet has it", || drawn(&tablet) == "Cooks, [Dunes, Outpost], Night Owls").await;
    w.quiet().await;
    let n = w.told().len();
    w.quiet().await;
    assert_eq!(w.told().len(), n, "and then all is said");
}

#[tokio::test]
async fn left_and_deleted_servers_leave_their_folder() {
    let w = world(None).await;
    let f = w.drops(&w.mac, "Dunes", Side::On, "Cooks").unwrap();
    w.both("[Cooks, Dunes], Night Owls, Outpost").await;
    w.mac.leave_server(w.id("Cooks")).await.unwrap();
    w.both("[Dunes], Night Owls, Outpost").await;
    assert_eq!(folder(&w.phone).id, f);
    w.mac.delete_server(w.id("Dunes")).await.unwrap();
    w.both("Night Owls, Outpost").await;
    // Asked back in: a new server, first of all, and in no folder.
    w.ada.invite(w.id("Cooks"), &w.mac.me(), true).await.unwrap();
    w.both("Cooks, Night Owls, Outpost").await;
}

#[tokio::test]
async fn a_folder_adds_up_whats_in_it() {
    let w = world(None).await;
    let f = w.drops(&w.mac, "Dunes", Side::On, "Cooks").unwrap();
    assert!(!folder(&w.mac).unread && folder(&w.mac).badge.is_none());
    let ch = w.ada.manifest(w.id("Cooks")).unwrap().channels[0].group.id;
    w.ada.send_text(&ch, "soup's on", None).await.unwrap();
    until("unread", || folder(&w.mac).unread).await;
    assert!(folder(&w.mac).badge.is_none() && folder(&w.mac).spoken.ends_with("closed, unread"));
    w.ada.send_text(&ch, &format!("<@{}> it's getting cold", w.mac.me().0), None).await.unwrap();
    until("a mention", || folder(&w.mac).badge.is_some_and(|b| b.text == "1")).await;
    let menu = w.mac.rail_menu(&Item::Folder(f.clone()));
    assert_eq!((menu[0].kind, menu[0].label.as_str()), (RowKind::MarkRead, MARK_READ.text()));
    assert_eq!(w.mac.mark_folder_read(&f), 1);
    until("read", || !folder(&w.mac).unread && folder(&w.mac).badge.is_none()).await;
    assert_ne!(w.mac.rail_menu(&Item::Folder(f))[0].kind, RowKind::MarkRead);
}

/// A backup has it, each part with its own time: put back alone, all of it
/// is there; beside a device that changed something since, that stays.
#[tokio::test]
async fn an_old_backup_brings_it_back_and_undoes_nothing_newer() {
    let dir = Dir::new();
    let w = world(Some(&dir.0.join("mac"))).await;
    let f = w.drops(&w.mac, "Outpost", Side::On, "Dunes").unwrap();
    w.mac.arrange(&Op::Style { folder: f.clone(), name: "Sand".into(), color: None }).unwrap();
    w.both("Cooks, [Dunes, Outpost], Night Owls").await;
    let file = dir.0.join("b.sgbackup");
    let key = w.mac.export_backup(&file).await.unwrap();
    // Since then: the folder has another name, and one more in it.
    w.mac.arrange(&Op::Style { folder: f.clone(), name: "Desert".into(), color: None }).unwrap();
    w.mac.arrange(&Op::Put { server: w.id("Cooks").0.clone(), folder: f.clone() }).unwrap();
    w.both("[Dunes, Outpost, Cooks], Night Owls").await;
    until("the phone has its name", || folder(&w.phone).title == "Desert").await;
    w.quiet().await;
    w.mac.shutdown();

    let new = dir.0.join("new");
    std::fs::create_dir_all(&new).unwrap();
    Client::restore_backup(&file, &key, &new, &w.mac.me(), &guild_core::at_rest::Vault::plain()).unwrap();
    // Nobody to ask: as the backup has it.
    w.net.set_payloads_fail(&w.mac.me(), true);
    let mac = Client::start(Arc::new(w.net.link_device(&w.you_b)), opts(Some(&new))).await;
    assert_eq!((drawn(&mac).as_str(), folder(&mac).title.as_str()), ("Cooks, [Dunes, Outpost], Night Owls", "Sand"));
    // It hears from the phone, which keeps what it had.
    w.net.set_payloads_fail(&w.mac.me(), false);
    until("the new one caught up", || drawn(&mac) == "[Dunes, Outpost, Cooks], Night Owls" && folder(&mac).title == "Desert").await;
    w.quiet().await;
    assert_eq!((drawn(&w.phone).as_str(), folder(&w.phone).title.as_str()), ("[Dunes, Outpost, Cooks], Night Owls", "Desert"));
}

/// What couldn't be sent goes after a restart, and nothing is lost.
#[tokio::test]
async fn it_outlives_a_restart() {
    let dir = Dir::new();
    let w = world(Some(&dir.0)).await;
    w.net.set_payloads_fail(&w.mac.me(), true);
    let f = w.drops(&w.mac, "Outpost", Side::On, "Dunes").unwrap();
    w.mac.open_folder(&f, true);
    w.mac.shutdown();
    w.net.set_payloads_fail(&w.mac.me(), false);
    let mac = Client::start(Arc::new(w.net.link_device(&w.you_b)), opts(Some(&dir.0))).await;
    assert!(folder(&mac).open);
    until("the phone hears", || drawn(&w.phone) == "Cooks, [Dunes, Outpost], Night Owls").await;
}
