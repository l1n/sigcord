//! "Chat color & wallpaper", for all chats, a server or one chat: what
//! there is to choose, what's chosen, and the words, which are Signal's
//! where it has them. Both apps draw [`Page`].

use super::ink::{look, Look, Theme};
use super::palette::{self, Ramp};
use super::{Color, Paper, Place, Reset, Styles, MOST_CUSTOM};
use crate::admin_view::Confirm;
use crate::spoken::swatch;
use serde::{Deserialize, Serialize};

pub const TITLE: &str = "Chat color & wallpaper";
/// In a menu, written as its other rows are.
pub const MENU: &str = "Chat Color & Wallpaper";
/// Under it, in Settings.
pub const NOTE: &str = "Your name and the Send button in a chat, and what's behind its messages. Only you see it, on this device.";

/// What says the page is there: in Settings (`title`, with `note` under
/// it), and in the menus of a chat, a channel and a server.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Words {
    pub title: &'static str,
    pub note: &'static str,
    pub menu: &'static str,
}

pub fn words() -> Words {
    Words { title: TITLE, note: NOTE, menu: MENU }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Page {
    pub place: Place,
    pub title: &'static str,
    /// Whom it's for: "For all chats", "For Ada".
    pub whom: String,
    pub note: &'static str,
    pub look: Look,
    pub preview: [Line; 2],
    pub color: Section,
    pub colors: Vec<ColorSwatch>,
    /// The swatch that makes a new one, while there's room for one.
    pub add: Option<&'static str>,
    /// What a custom colour's menu says: Edit, Duplicate, Delete.
    pub custom_menu: [&'static str; 3],
    pub wallpaper: Section,
    pub papers: Vec<PaperSwatch>,
    pub photo: PhotoRow,
    pub switches: Vec<Switch>,
    pub resets: Vec<ResetRow>,
}

/// A message in the preview.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Line {
    pub name: String,
    pub text: &'static str,
    pub when: &'static str,
    pub mine: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Section {
    pub title: &'static str,
    /// What's chosen, in words: a swatch says it with colour alone.
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ColorSwatch {
    pub pick: Color,
    pub name: String,
    /// "Ember, orange to dark red" (`spoken::swatch`).
    pub spoken: String,
    /// None: the theme's accent (Auto, without a wallpaper it goes with).
    pub ramp: Option<Ramp>,
    pub on: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PaperSwatch {
    pub pick: Paper,
    pub name: &'static str,
    /// As a colour's.
    pub spoken: String,
    /// None: the theme's own pane.
    pub ramp: Option<Ramp>,
    pub on: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PhotoRow {
    pub label: &'static str,
    /// The one that's chosen here (`Client::wallpaper`).
    pub id: Option<String>,
    pub blur: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SwitchId {
    Blur,
    Dim,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Switch {
    pub id: SwitchId,
    pub label: &'static str,
    pub on: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ResetRow {
    pub what: Reset,
    pub label: &'static str,
    pub confirm: Confirm,
}

/// The names the page needs.
pub struct Names<'a> {
    pub me: &'a str,
    /// The chat's, or the server's.
    pub place: &'a str,
    /// The server's, for a channel in one.
    pub server: &'a str,
}

fn whom(place: &Place, names: &Names) -> String {
    match place {
        Place::All => "For all chats".into(),
        Place::Server(_) => format!("For every channel in {}", names.place),
        Place::Chat(_) => format!("For {}", names.place),
    }
}

impl Styles {
    /// `chain` is the place's own and what's outside it, nearest first.
    pub fn page(&self, chain: &[Place], theme: &Theme, names: &Names) -> Page {
        let place = chain.first().cloned().unwrap_or_default();
        let empty = super::Choice::default();
        let own = self.own(&place).unwrap_or(&empty);
        let worn = self.worn(chain);
        let wall = self.wallpaper(chain).map(|w| &w.paper).filter(|p| **p != Paper::None);
        // Where a place with nothing of its own gets it from.
        let from = |has: fn(&super::Choice) -> bool| {
            let server = chain.iter().skip(1).any(|p| matches!(p, Place::Server(_)) && self.places.get(p).is_some_and(has));
            format!("Same as {}", if server { names.server } else { "all chats" })
        };
        let auto = Color::Auto;
        let chosen = own.color.as_ref().or((place == Place::All).then_some(&auto));
        let mut colors = vec![ColorSwatch { pick: Color::Auto, name: "Auto".into(), spoken: String::new(), ramp: self.ramp_of(&Color::Auto, wall), on: false }];
        colors.extend(palette::COLORS.iter().map(|p| ColorSwatch { pick: Color::Preset { id: p.id.into() }, name: p.name.into(), spoken: String::new(), ramp: Some(p.ramp), on: false }));
        let many = self.custom.len() > 1;
        colors.extend(self.custom.iter().enumerate().map(|(i, c)| ColorSwatch {
            pick: Color::Custom { id: c.id.clone() },
            name: if many { format!("Custom color {}", i + 1) } else { "Custom color".into() },
            spoken: String::new(),
            ramp: Some(c.ramp),
            on: false,
        }));
        for s in &mut colors {
            s.on = Some(&s.pick) == chosen;
            s.spoken = swatch(&s.name, s.ramp);
        }
        let bare = wall.is_none();
        let none_on = bare && (place == Place::All || own.wallpaper.is_some() || self.wallpaper(&chain[chain.len().min(1)..]).is_none_or(|w| w.paper == Paper::None));
        let mut papers = vec![PaperSwatch { pick: Paper::None, name: "None", spoken: "None".into(), ramp: None, on: none_on }];
        papers.extend(palette::WALLPAPERS.iter().map(|(p, _)| {
            let pick = Paper::Preset { id: p.id.into() };
            PaperSwatch { on: own.wallpaper.as_ref().is_some_and(|w| w.paper == pick), pick, name: p.name, spoken: swatch(p.name, Some(p.ramp)), ramp: Some(p.ramp) }
        }));
        let photo = match own.wallpaper.as_ref().map(|w| &w.paper) {
            Some(Paper::Photo { id, blur }) => Some((id.clone(), *blur)),
            _ => None,
        };
        let mut switches = vec![];
        if let Some((_, on)) = photo {
            switches.push(Switch { id: SwitchId::Blur, label: "Blur photo", on });
        }
        if let Some(w) = own.wallpaper.as_ref().filter(|w| w.paper != Paper::None) {
            switches.push(Switch { id: SwitchId::Dim, label: "Dark mode dims wallpaper", on: w.dim });
        }
        let color_value = match colors.iter().find(|s| s.on) {
            Some(s) => s.name.clone(),
            None => from(|c| c.color.is_some()),
        };
        let paper_value = match (papers.iter().find(|s| s.on), &photo) {
            (Some(s), _) => s.name.to_string(),
            (None, Some(_)) => "Photo".into(),
            (None, None) => from(|c| c.wallpaper.is_some()),
        };
        Page {
            title: TITLE,
            whom: whom(&place, names),
            note: "Only you see it, on this device. Auto matches the color to the wallpaper.",
            look: look(&worn, theme),
            preview: [
                Line { name: "A friend".into(), text: "Here's how messages look.", when: "9:41", mine: false },
                Line { name: names.me.into(), text: "Your name and the Send button take the chat's color.", when: "9:42", mine: true },
            ],
            color: Section { title: "Chat color", value: color_value },
            colors,
            add: (self.custom.len() < MOST_CUSTOM).then_some("New color"),
            custom_menu: ["Edit", "Duplicate", "Delete"],
            wallpaper: Section { title: "Wallpaper", value: paper_value },
            papers,
            photo: PhotoRow { label: "Choose from photos", blur: photo.as_ref().is_some_and(|p| p.1), id: photo.map(|p| p.0) },
            switches,
            resets: self.resets(&place, own, names),
            place,
        }
    }

    /// Only those that would change something.
    fn resets(&self, place: &Place, own: &super::Choice, names: &Names) -> Vec<ResetRow> {
        let ask = |title: &str, body: String| Confirm { title: title.into(), body, action: "Reset".into(), ..Default::default() };
        let mut out = vec![];
        if *place != Place::All {
            if own.color.is_some() {
                let body = format!("{} goes back to the color that's chosen for all chats.", names.place);
                out.push(ResetRow { what: Reset::Color, label: "Reset chat color", confirm: ask("Reset chat color?", body) });
            }
            if own.wallpaper.is_some() {
                let body = format!("{} goes back to the wallpaper that's chosen for all chats.", names.place);
                out.push(ResetRow { what: Reset::Wallpaper, label: "Reset wallpaper", confirm: ask("Reset wallpaper?", body) });
            }
            return out;
        }
        let n = |has: fn(&super::Choice) -> bool| self.places.values().filter(|c| has(c)).count();
        let (colors, papers) = (n(|c| c.color.is_some()), n(|c| c.wallpaper.is_some()));
        let own_too = |n: usize, what: &str| if n == 1 { format!("The one with {what} of its own too.") } else { format!("The {n} with {what} of their own too.") };
        if own.color.is_some() {
            out.push(ResetRow { what: Reset::Color, label: "Reset default color", confirm: ask("Reset default color?", "Chats without a color of their own go back to Auto.".into()) });
        }
        if colors > 0 {
            out.push(ResetRow { what: Reset::AllColors, label: "Reset all colors", confirm: ask("Reset all colors?", format!("Every chat goes back to Auto. {}", own_too(colors, "a color"))) });
        }
        if own.wallpaper.is_some() {
            let body = "Chats without a wallpaper of their own have none.".into();
            out.push(ResetRow { what: Reset::Wallpaper, label: "Reset default wallpaper", confirm: ask("Reset default wallpaper?", body) });
        }
        if papers > 0 {
            out.push(ResetRow { what: Reset::AllWallpapers, label: "Reset all wallpapers", confirm: ask("Reset all wallpapers?", format!("No chat has a wallpaper any more. {}", own_too(papers, "a wallpaper"))) });
        }
        out
    }
}
