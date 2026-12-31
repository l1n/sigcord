//! Chat colours and wallpapers through the client, on the mock network
//! (docs/design/chat-colours.md).

use guild_core::backend::{Backend, BackendEvent};
use guild_core::chat_style::ink::{Look, Paper as Painted, Theme};
use guild_core::chat_style::page::SwitchId;
use guild_core::chat_style::palette::Ramp;
use guild_core::chat_style::{Choice, Color, FromSignal, Paper, Place, Reset, SignalPhoto, Wallpaper};
use guild_core::client::data_settings::Elsewhere;
use guild_core::client::{Client, ClientError, ClientOptions};
use guild_core::ids::*;
use guild_core::manifest::{ChannelKind, Visibility};
use guild_core::mock::{MockBackend, MockNetwork};
use guild_core::Change;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use crate::support::*;

const DARK: Theme = Theme {
    dark: true,
    high: false,
    chat: 0x1a1a1e,
    hover: 0x29292d,
    mention_bar: 0xf0b232,
    accent: 0x5865f2,
    text: 0xefeff1,
    text_strong: 0xfbfbfb,
    muted: 0x96979e,
    faint: 0x81828a,
    link: 0x4d96ee,
    mention_text: 0xa9baff,
    danger_text: 0xf87e7a,
    green: 0x23a55a,
    warning: 0xf0b232,
    unread: 0xfbfbfb,
    border: 0x29292d,
    spoiler: 0x666770,
};

struct Dir(PathBuf);

impl Dir {
    fn new() -> Dir {
        let d = std::env::temp_dir().join(format!("sg-chat-style-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

async fn client(b: &MockBackend, data_dir: Option<&Path>) -> Client {
    let o = ClientOptions { data_dir: data_dir.map(Into::into), save_interval: Duration::from_millis(50), ..Default::default() };
    Client::start(Arc::new(b.clone()), o).await
}

/// A plain picture of one colour, as a PNG.
fn picture(rgb: [u8; 3]) -> Vec<u8> {
    let mut out = std::io::Cursor::new(vec![]);
    image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(400, 300, image::Rgb(rgb))).write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

fn photo(l: &Look) -> Option<(String, bool)> {
    match &l.paper {
        Some(Painted::Photo { id, blur, .. }) => Some((id.clone(), *blur)),
        _ => None,
    }
}

fn preset(id: &str) -> Paper {
    Paper::Preset { id: id.into() }
}

const SCREEN: (u32, u32) = (1080, 2400);

#[tokio::test]
async fn a_photo_is_our_own_copy_and_goes_when_its_changed() {
    let d = Dir::new();
    let net = MockNetwork::new();
    let (you_b, ada) = (net.account("You"), net.account("Ada"));
    let you = client(&you_b, Some(&d.0.join("data"))).await;
    let dm = dm_group(&ada.me()).unwrap();
    let place = Place::Chat(dm);
    let file = d.0.join("IMG_1.png");
    std::fs::write(&file, picture([200, 30, 40])).unwrap();

    let mut heard = you.subscribe();
    you.set_wallpaper_file(&place, &file, SCREEN).await.unwrap();
    within("word of it", async { while !matches!(heard.recv().await, Ok(Change::ChatStyle)) {} }).await;
    let (id, blur) = photo(&you.chat_look(&dm, &DARK)).unwrap();
    assert!(!blur);
    let (plain, blurred) = (you.wallpaper(&id, false, None).unwrap(), you.wallpaper(&id, true, None).unwrap());
    assert!(plain.starts_with(&[0xff, 0xd8]) && blurred.starts_with(&[0xff, 0xd8]) && plain != blurred);
    assert!(file.exists(), "the person's own stays where it is");
    assert!(photo(&you.chat_look(&dm_group(&you.me()).unwrap(), &DARK)).is_none(), "for this chat alone");

    // As deep as its look says, the same one every time.
    let Some(Painted::Photo { depth: Some(depth), .. }) = you.chat_look(&dm, &DARK).paper else { panic!("deep") };
    let deep = you.wallpaper(&id, false, Some(depth)).unwrap();
    assert_eq!(depth.over(&image::load_from_memory(&deep).unwrap().to_rgb8()), 0);
    assert!(deep != plain && you.wallpaper(&id, false, Some(depth)) == Some(deep.clone()));

    // In Manage storage, and nothing went out.
    let c = you.clone();
    until("it's in the store", || c.storage_use(&Elsewhere::default()).is_ok_and(|u| u.kinds.iter().any(|k| k.label == "Other" && k.bytes >= (plain.len() + blurred.len()) as u64))).await;
    assert!(net.fetch_log().is_empty());

    you.set_wallpaper_switch(&place, SwitchId::Blur, true);
    assert_eq!(photo(&you.chat_look(&dm, &DARK)), Some((id.clone(), true)));

    // Another start has it; another wallpaper takes it away.
    you.shutdown();
    let you = client(&net.link_device(&you_b), Some(&d.0.join("data"))).await;
    assert_eq!((you.wallpaper(&id, false, None), photo(&you.chat_look(&dm, &DARK)).unwrap().1), (Some(plain), true));
    you.set_wallpaper(&place, preset("navy"));
    until("its bytes are gone", || you.wallpaper(&id, false, None).is_none() && you.wallpaper(&id, true, None).is_none() && you.wallpaper(&id, false, Some(depth)).is_none()).await;
    you.shutdown();
}

#[tokio::test]
async fn what_isnt_a_photo_is_refused_in_words() {
    let net = MockNetwork::new();
    let you = client(&net.account("You"), None).await;
    let e = you.set_wallpaper_photo(&Place::All, b"%PDF-1.7".to_vec(), SCREEN).await.unwrap_err();
    assert!(matches!(&e, ClientError::Invalid(s) if s.contains("JPEG, PNG, WebP or GIF")), "{e:?}");
    assert!(you.set_wallpaper_file(&Place::All, Path::new("/nowhere/a.jpg"), SCREEN).await.is_err());
    assert_eq!(you.chat_look(&dm_group(&you.me()).unwrap(), &DARK), Look::default());
}

/// A server's holds in its channels, a channel's own wins, and all of it
/// goes when the channel, the server or our place in it does.
#[tokio::test]
async fn a_server_has_one_for_its_channels_until_were_out() {
    let net = MockNetwork::new();
    let (you_b, ada_b) = (net.account("You"), net.account("Ada"));
    let (you, ada) = (client(&you_b, None).await, client(&ada_b, None).await);
    let sid = you.create_server("Night Owls", None).await.unwrap();
    let den = you.create_channel(&sid, "den", None, ChannelKind::Text, Visibility::Everyone).await.unwrap();
    you.invite(&sid, &ada.me(), true).await.unwrap();
    until("Ada is in", || ada.manifest(&sid).is_some_and(|m| m.channels.len() > 1)).await;
    let of = |c: &Client, name: &str| c.manifest(&sid).unwrap().channels.iter().find(|x| x.name == name).map(|x| (x.id.clone(), x.group.id)).unwrap();
    let (den_id, den_g) = of(&you, "den");
    assert_eq!(den, den_id);
    let general = you.manifest(&sid).unwrap().channels[0].group.id;
    for c in [&you, &ada] {
        c.set_wallpaper(&Place::Server(sid.clone()), preset("navy"));
        c.set_wallpaper(&Place::Chat(den_g), preset("frost"));
        c.set_chat_color(&Place::Chat(general), Color::Preset { id: "teal".into() });
        let (g, d) = (c.chat_look(&general, &DARK), c.chat_look(&den_g, &DARK));
        assert!(g.paper.is_some() && d.paper.is_some() && g.paper != d.paper);
        assert_eq!((g.mine.unwrap().send.from, d.mine.unwrap().send), (0x148297, Ramp::solid(0x4078b1)), "Auto is the wallpaper's");
    }
    let page = you.chat_style_page(&Place::Chat(den_g), &DARK);
    assert_eq!((page.whom.as_str(), page.wallpaper.value.as_str()), ("For #den", "Frost"));
    assert_eq!(you.chat_style_page(&Place::Server(sid.clone()), &DARK).whom, "For every channel in Night Owls");
    assert_eq!(you.chat_style_page(&Place::Chat(general), &DARK).wallpaper.value, "Same as Night Owls");

    // The channel goes: what was chosen for it does, at everyone's.
    you.delete_channel(&sid, &den_id).await.unwrap();
    until("Ada has heard", || ada.manifest(&sid).is_some_and(|m| m.channels.len() == 1)).await;
    for c in [&you, &ada] {
        let left = c.chat_style_page(&Place::All, &DARK);
        assert!(left.resets.iter().any(|r| r.what == Reset::AllWallpapers && r.confirm.body.contains("The one with")), "{:?}", left.resets);
    }
    // Ada leaves; for her nothing is left.
    ada.leave_server(&sid).await.unwrap();
    until("nothing's left", || ada.chat_style_page(&Place::All, &DARK).resets.is_empty()).await;
    you.delete_server(&sid).await.unwrap();
    until("nor here", || you.chat_style_page(&Place::All, &DARK).resets.is_empty()).await;
}

/// A backup has the choices and the photos.
#[tokio::test]
async fn a_backup_has_them() {
    let d = Dir::new();
    let net = MockNetwork::new();
    let you_b = net.account("You");
    let you = client(&you_b, Some(&d.0.join("old"))).await;
    let note = dm_group(&you.me()).unwrap();
    you.set_wallpaper_photo(&Place::All, picture([10, 200, 90]), SCREEN).await.unwrap();
    let mut draft = you.color_draft(None);
    draft.gradient = true;
    you.save_color(&Place::Chat(note), &draft);
    let was = you.chat_look(&note, &DARK);
    assert!(photo(&was).is_some() && was.mine.is_some());
    let file = d.0.join("b.sgbackup");
    let key = you.export_backup(&file).await.unwrap();
    let bytes = you.wallpaper(&photo(&was).unwrap().0, false, None);
    you.shutdown();
    Client::restore_backup(&file, &key, &d.0.join("new"), &you_b.me(), &guild_core::at_rest::Vault::plain()).unwrap();
    let back = client(&net.link_device(&you_b), Some(&d.0.join("new"))).await;
    assert_eq!(back.chat_look(&note, &DARK), was);
    assert!(bytes.is_some() && back.wallpaper(&photo(&was).unwrap().0, false, None) == bytes);
    assert!(back.wallpaper(&photo(&was).unwrap().0, true, None).is_some());
    back.shutdown();
}

/// What the phone had when we were linked: its presets, and a photo it
/// sent with its history, where nothing's chosen here.
#[tokio::test]
async fn signals_own_are_taken_where_nothings_chosen() {
    let net = MockNetwork::new();
    let (you_b, ada, bo) = (net.account("You"), net.account("Ada"), net.account("Bo"));
    let you = client(&you_b, None).await;
    let (ada, bo) = (dm_group(&ada.me()).unwrap(), dm_group(&bo.me()).unwrap());
    you.set_wallpaper(&Place::Chat(bo), preset("pink"));
    let bos = you.chat_look(&bo, &DARK);
    let sent = net.put_attachment(picture([250, 250, 250]), "image/png");
    let photo_of = |g: GroupId, file: &str| SignalPhoto { chat: Some(g), file: file.into(), dim: false };
    let styles = FromSignal {
        all: Choice { color: Some(Color::Preset { id: "teal".into() }), wallpaper: Some(Wallpaper { paper: preset("navy"), dim: true }) },
        photos: vec![photo_of(ada, "not there"), photo_of(ada, &sent.id), photo_of(bo, &sent.id)],
        ..Default::default()
    };
    you.apply(BackendEvent::ChatStyles { styles }).await;
    until("Ada's photo", || photo(&you.chat_look(&ada, &DARK)).is_some()).await;
    assert_eq!(you.chat_look(&ada, &DARK).mine.unwrap().send.from, 0x148297);
    let page = you.chat_style_page(&Place::Chat(ada), &DARK);
    assert!(page.switches.iter().any(|s| s.id == SwitchId::Dim && !s.on));
    until("each was asked for", || net.fetch_log().len() >= 3).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(you.chat_look(&bo, &DARK).paper, bos.paper, "what was chosen here stays");
}
