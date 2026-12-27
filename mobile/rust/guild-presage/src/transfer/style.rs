//! The chat colours and wallpapers in Signal's archive (Backup.proto's
//! ChatStyle): the one place Signal tells another device of them. It's
//! read when this device is linked, or from an on-device backup, and never
//! written (docs/design/chat-colours.md, What Signal tells us).

use super::{attachment, pb, GONE};
use guild_core::chat_style::palette::{self, Ramp};
use guild_core::chat_style::{Choice, Color, Custom, FromSignal, Paper, SignalPhoto, Wallpaper};
use guild_core::ids::GroupId;

pub(super) mod proto {
    #[derive(Clone, PartialEq, prost::Message)]
    pub struct AccountData {
        #[prost(message, optional, tag = "9")]
        pub account_settings: Option<AccountSettings>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct AccountSettings {
        #[prost(message, optional, tag = "18")]
        pub default_chat_style: Option<ChatStyle>,
        #[prost(message, repeated, tag = "19")]
        pub custom_chat_colors: Vec<CustomChatColor>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct ChatStyle {
        #[prost(int32, optional, tag = "1")]
        pub wallpaper_preset: Option<i32>,
        #[prost(message, optional, tag = "2")]
        pub wallpaper_photo: Option<super::pb::FilePointer>,
        // 3, AutomaticBubbleColor, is what no colour is too.
        #[prost(int32, optional, tag = "4")]
        pub bubble_color_preset: Option<i32>,
        #[prost(uint64, optional, tag = "5")]
        pub custom_color_id: Option<u64>,
        #[prost(bool, tag = "7")]
        pub dim_wallpaper_in_dark_mode: bool,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct CustomChatColor {
        #[prost(uint64, tag = "1")]
        pub id: u64,
        #[prost(fixed32, optional, tag = "2")]
        pub solid: Option<u32>,
        #[prost(message, optional, tag = "3")]
        pub gradient: Option<Gradient>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct Gradient {
        #[prost(uint32, tag = "1")]
        pub angle: u32,
        #[prost(fixed32, repeated, tag = "2")]
        pub colors: Vec<u32>,
    }
}

/// A custom colour of Signal's, by our name for it.
fn custom_id(id: u64) -> String {
    format!("signal-{id}")
}

fn custom(c: &proto::CustomChatColor) -> Option<Custom> {
    let plain = |argb: &u32| argb & 0xffffff;
    let ramp = match (&c.solid, &c.gradient) {
        (Some(s), _) => Ramp::solid(plain(s)),
        (None, Some(g)) => Ramp { degrees: (g.angle % 360) as u16, from: g.colors.first().map(plain)?, to: g.colors.last().map(plain)? },
        (None, None) => return None,
    };
    Some(Custom { id: custom_id(c.id), ramp })
}

/// A style as our choice, and the photo it has, if the phone sent one.
fn choice(s: &proto::ChatStyle) -> (Choice, Option<String>) {
    let color = match (s.bubble_color_preset, s.custom_color_id) {
        (Some(n), _) => palette::from_signal(&palette::COLORS, n).map(|p| Color::Preset { id: p.id.into() }),
        (None, Some(id)) => Some(Color::Custom { id: custom_id(id) }),
        (None, None) => Some(Color::Auto),
    };
    let preset = s.wallpaper_preset.and_then(|n| palette::from_signal(&palette::WALLPAPERS, n));
    let wallpaper = preset.map(|(p, _)| Wallpaper { paper: Paper::Preset { id: p.id.into() }, dim: s.dim_wallpaper_in_dark_mode });
    let photo = s.wallpaper_photo.as_ref().map(|p| attachment(Some(p), 0, 0).id).filter(|id| !id.starts_with(GONE));
    (Choice { color, wallpaper }, photo)
}

/// The account's own frame: for all chats, and the custom colours.
pub(super) fn of_account(a: &proto::AccountData, out: &mut FromSignal) {
    let Some(s) = &a.account_settings else { return };
    out.custom.extend(s.custom_chat_colors.iter().filter_map(custom));
    if let Some(style) = &s.default_chat_style {
        let (c, photo) = choice(style);
        out.all = c;
        out.photos.extend(photo.map(|file| SignalPhoto { chat: None, file, dim: style.dim_wallpaper_in_dark_mode }));
    }
}

pub(super) fn of_chat(chat: GroupId, style: &proto::ChatStyle, out: &mut FromSignal) {
    let (c, photo) = choice(style);
    out.chats.push((chat, c));
    out.photos.extend(photo.map(|file| SignalPhoto { chat: Some(chat), file, dim: style.dim_wallpaper_in_dark_mode }));
}

#[cfg(test)]
mod tests {
    use super::super::{import, Frames};
    use super::*;
    use guild_core::backend::BackendEvent;
    use guild_core::ids::{dm_group, Aci};

    /// The fixture's, which protoc made from Signal's own schema: every
    /// field and number is where it says.
    #[test]
    fn the_phones_colours_and_wallpapers() {
        let aci = |n: u8| Aci(format!("00000000-0000-4000-8000-00000000000{n}"));
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        import(Frames::new(&include_bytes!("../../tests/res/transfer-frames.bin")[..]), aci(0), 1_800_000_000_000, &tx).unwrap();
        drop(tx);
        let mut all = vec![];
        while let Ok(ev) = rx.try_recv() {
            if let BackendEvent::ChatStyles { styles } = ev {
                all.push(styles);
            }
        }
        let [s] = &all[..] else { panic!("told once: {all:?}") };
        let paper = |id: &str, dim| Some(Wallpaper { paper: Paper::Preset { id: id.into() }, dim });
        assert_eq!(s.all, Choice { color: Some(Color::Auto), wallpaper: paper("sky", true) });
        assert_eq!(s.custom, [Custom { id: "signal-7".into(), ramp: Ramp::solid(0x112233) }, Custom { id: "signal-8".into(), ramp: Ramp { degrees: 90, from: 0x0000ff, to: 0x00ff00 } }]);
        let ada = dm_group(&aci(1)).unwrap();
        let of = |g: GroupId| s.chats.iter().find(|(c, _)| *c == g).map(|(_, c)| c.clone());
        assert_eq!(s.chats.len(), 3);
        assert_eq!(of(ada), Some(Choice { color: Some(Color::Custom { id: "signal-8".into() }), wallpaper: None }));
        assert_eq!(of(dm_group(&aci(4)).unwrap()), Some(Choice { color: Some(Color::Preset { id: "crimson".into() }), wallpaper: None }));
        assert!(s.chats.iter().any(|(_, c)| *c == Choice { color: Some(Color::Preset { id: "tangerine".into() }), wallpaper: paper("silver", false) }), "a group's");
        // Ada's photo can be fetched; Di's stayed on the phone.
        assert_eq!(s.photos.iter().map(|p| (p.chat, p.dim)).collect::<Vec<_>>(), [(Some(ada), false)]);
        assert!(!s.photos[0].file.is_empty());
    }
}
