//! Chat colours and wallpapers (docs/design/chat-colours.md): Signal's
//! presets, photos and custom colours, for all chats, for a server and for
//! one chat or channel. This device's alone: only the person who chose
//! them sees them, and nothing tells our other devices, as with Signal's.
//!
//! [`Styles`] is what's chosen, [`ink::look`] what that looks like in the
//! theme that's on, and [`page`] the page where it's chosen.

pub mod custom;
pub mod deep;
pub mod ink;
pub mod oklch;
pub mod page;
pub mod palette;
pub mod photo;
pub mod said;
pub mod skin;

use crate::ids::{GroupId, ServerId};
use ink::{Worn, WornPaper};
use palette::Ramp;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Custom colours at most: each is a swatch on the page.
pub const MOST_CUSTOM: usize = 30;

/// What a choice is for. A chat goes by its own, else its server's, else
/// the one for all chats.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Place {
    #[default]
    All,
    /// Every channel in it.
    Server(ServerId),
    /// A chat, a group or a channel.
    Chat(GroupId),
}

impl Place {
    /// How it's saved, and named to the phone: "", "server:…", "chat:…".
    pub fn key(&self) -> String {
        match self {
            Place::All => String::new(),
            Place::Server(s) => format!("server:{}", s.0),
            Place::Chat(g) => format!("chat:{}", g.to_base64()),
        }
    }

    pub fn parse(key: &str) -> Option<Place> {
        match key.split_once(':') {
            None if key.is_empty() => Some(Place::All),
            Some(("server", id)) if !id.is_empty() => Some(Place::Server(ServerId(id.into()))),
            Some(("chat", g)) => GroupId::from_base64(g).ok().map(Place::Chat),
            _ => None,
        }
    }
}

impl Serialize for Place {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.key())
    }
}

impl<'de> Deserialize<'de> for Place {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let key = String::deserialize(d)?;
        // Not translated: a broken file's, for the log.
        Place::parse(&key).ok_or_else(|| serde::de::Error::custom("not a place a chat's colour is for"))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Color {
    /// The one that goes with the wallpaper, or the strongest in a photo;
    /// the theme's own without one.
    Auto,
    Preset { id: String },
    Custom { id: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Paper {
    /// None here, though there's one for its server or for all chats.
    None,
    Preset { id: String },
    Photo { id: String, blur: bool },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wallpaper {
    pub paper: Paper,
    /// Its colours made deep, for words to lie on, or as it is with the
    /// messages on cards (page.rs's switch). On unless it's switched off,
    /// as Signal's "Dark mode dims wallpaper", which comes in as this.
    #[serde(default = "yes")]
    pub dim: bool,
}

fn yes() -> bool {
    true
}

/// What's chosen for one place: nothing means what's outside it holds.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wallpaper: Option<Wallpaper>,
}

impl Choice {
    pub fn is_empty(&self) -> bool {
        *self == Choice::default()
    }

    pub fn photo(&self) -> Option<&str> {
        match self.wallpaper.as_ref().map(|w| &w.paper) {
            Some(Paper::Photo { id, .. }) => Some(id),
            _ => None,
        }
    }
}

/// A colour of the person's own making.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Custom {
    pub id: String,
    pub ramp: Ramp,
}

/// What a reset takes back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reset {
    /// This place's.
    Color,
    Wallpaper,
    /// Every place's.
    AllColors,
    AllWallpapers,
}

/// What a Signal app chose before this device was linked, out of the
/// archive it's given then or out of a backup (docs/design/chat-colours.md,
/// What Signal tells us).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FromSignal {
    pub all: Choice,
    pub chats: Vec<(GroupId, Choice)>,
    pub custom: Vec<Custom>,
    /// Photos, still to be fetched.
    #[serde(default)]
    pub photos: Vec<SignalPhoto>,
}

/// A wallpaper that's a photo, for a chat or for all of them: a file of
/// the backend's, there for a while.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignalPhoto {
    pub chat: Option<GroupId>,
    /// An attachment's id.
    pub file: String,
    pub dim: bool,
}

impl FromSignal {
    pub fn is_empty(&self) -> bool {
        *self == FromSignal::default()
    }
}

/// Everything chosen here.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Styles {
    #[serde(default, skip_serializing_if = "Choice::is_empty")]
    pub all: Choice,
    /// By [`Place::key`].
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    places: BTreeMap<Place, Choice>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom: Vec<Custom>,
    /// The photos some place uses; their bytes are in the store.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub photos: BTreeMap<String, photo::About>,
}

impl Styles {
    pub fn is_empty(&self) -> bool {
        *self == Styles::default()
    }

    /// A place's own.
    pub fn own(&self, place: &Place) -> Option<&Choice> {
        match place {
            Place::All => Some(&self.all),
            p => self.places.get(p),
        }
    }

    pub fn custom(&self) -> &[Custom] {
        &self.custom
    }

    pub fn photos(&self) -> &BTreeMap<String, photo::About> {
        &self.photos
    }

    /// Every place with something of its own.
    fn choices(&self) -> impl Iterator<Item = &Choice> {
        std::iter::once(&self.all).chain(self.places.values())
    }

    fn choices_mut(&mut self) -> impl Iterator<Item = &mut Choice> {
        std::iter::once(&mut self.all).chain(self.places.values_mut())
    }

    /// Change a place's own. Whether that changed anything.
    fn edit(&mut self, place: &Place, f: impl FnOnce(&mut Choice)) -> bool {
        let c = match place {
            Place::All => &mut self.all,
            p => self.places.entry(p.clone()).or_default(),
        };
        let was = c.clone();
        f(c);
        let changed = *c != was;
        self.places.retain(|_, c| !c.is_empty());
        changed
    }

    /// The nearest wallpaper chosen along `chain` (a chat, its server; all
    /// chats go without saying), with [`Paper::None`] for none.
    pub fn wallpaper(&self, chain: &[Place]) -> Option<&Wallpaper> {
        self.along(chain).find_map(|c| c.wallpaper.as_ref())
    }

    fn along(&self, chain: &[Place]) -> std::vec::IntoIter<&Choice> {
        let own = chain.iter().filter_map(|p| self.places.get(p));
        own.chain(std::iter::once(&self.all)).collect::<Vec<_>>().into_iter()
    }

    fn ramp_of(&self, c: &Color, paper: Option<&Paper>) -> Option<Ramp> {
        match c {
            Color::Auto => match paper {
                Some(Paper::Preset { id }) => palette::goes_with(id).map(|p| p.ramp),
                Some(Paper::Photo { id, .. }) => self.photos.get(id)?.hues?.accent.map(Ramp::solid),
                _ => None,
            },
            Color::Preset { id } => palette::color(id).map(|p| p.ramp),
            Color::Custom { id } => self.custom.iter().find(|c| c.id == *id).map(|c| c.ramp),
        }
    }

    /// What a chat wears: the nearest colour and the nearest wallpaper,
    /// each on its own, as in Signal. Auto, wherever it's chosen, is the
    /// colour of the wallpaper this chat has.
    pub fn worn(&self, chain: &[Place]) -> Worn {
        let wall = self.wallpaper(chain).filter(|w| w.paper != Paper::None);
        let color = self.along(chain).find_map(|c| c.color.as_ref()).unwrap_or(&Color::Auto);
        let paper = wall.and_then(|w| match &w.paper {
            Paper::None => None,
            Paper::Preset { id } => palette::wallpaper(id).map(|p| WornPaper::Colors(p.ramp)),
            Paper::Photo { id, blur } => self.photos.get(id).map(|a| {
                let reach = if *blur { a.blurred } else { a.plain };
                WornPaper::Photo { id: id.clone(), blur: *blur, reach, tint: a.hues.map_or(reach.mean, |h| h.tint) }
            }),
        });
        Worn { color: self.ramp_of(color, wall.map(|w| &w.paper)), dim: wall.is_some_and(|w| w.dim), paper }
    }

    // ------------------------------------------------ choosing

    /// `None` goes back to what's outside this place (for all chats, Auto).
    pub fn set_color(&mut self, place: &Place, color: Option<Color>) -> bool {
        let known = match &color {
            Some(Color::Preset { id }) => palette::color(id).is_some(),
            Some(Color::Custom { id }) => self.custom.iter().any(|c| c.id == *id),
            _ => true,
        };
        // For all chats, Auto is what there is without a choice.
        let color = color.filter(|c| *place != Place::All || *c != Color::Auto);
        known && self.edit(place, |c| c.color = color)
    }

    /// A preset, or [`Paper::None`]; a photo comes by [`Styles::set_photo`].
    /// `outer` is the chain outside `place`: "None" where there's none
    /// anyway is no choice, so that one chosen for all chats later shows
    /// here too.
    pub fn set_paper(&mut self, place: &Place, outer: &[Place], paper: Paper) -> bool {
        match &paper {
            Paper::Photo { .. } => return false,
            Paper::Preset { id } if palette::wallpaper(id).is_none() => return false,
            _ => {}
        }
        let bare = paper == Paper::None && (*place == Place::All || self.wallpaper(outer).is_none_or(|w| w.paper == Paper::None));
        self.edit(place, |c| {
            let dim = c.wallpaper.as_ref().is_none_or(|w| w.dim);
            c.wallpaper = (!bare).then_some(Wallpaper { paper, dim });
        })
    }

    pub fn set_photo(&mut self, place: &Place, id: String, about: photo::About, blur: bool) {
        self.photos.insert(id.clone(), about);
        self.edit(place, |c| {
            let dim = c.wallpaper.as_ref().is_none_or(|w| w.dim);
            c.wallpaper = Some(Wallpaper { paper: Paper::Photo { id, blur }, dim });
        });
    }

    pub fn set_blur(&mut self, place: &Place, on: bool) -> bool {
        self.edit(place, |c| {
            if let Some(Wallpaper { paper: Paper::Photo { blur, .. }, .. }) = &mut c.wallpaper {
                *blur = on;
            }
        })
    }

    pub fn set_dim(&mut self, place: &Place, on: bool) -> bool {
        self.edit(place, |c| {
            if let Some(w) = &mut c.wallpaper {
                w.dim = on;
            }
        })
    }

    pub fn reset(&mut self, place: &Place, what: Reset) -> bool {
        let was = self.clone();
        match what {
            Reset::Color => drop(self.edit(place, |c| c.color = None)),
            Reset::Wallpaper => drop(self.edit(place, |c| c.wallpaper = None)),
            Reset::AllColors => self.choices_mut().for_each(|c| c.color = None),
            Reset::AllWallpapers => self.choices_mut().for_each(|c| c.wallpaper = None),
        }
        self.places.retain(|_, c| !c.is_empty());
        *self != was
    }

    /// These places are no more.
    pub fn forget(&mut self, gone: &[Place]) -> bool {
        let was = self.places.len();
        self.places.retain(|p, _| !gone.contains(p));
        self.places.len() != was
    }

    /// The photos no place uses any more, forgotten: their bytes go too.
    pub fn take_unused(&mut self) -> Vec<String> {
        let used: BTreeSet<String> = self.choices().filter_map(|c| c.photo().map(String::from)).collect();
        let gone: Vec<String> = self.photos.keys().filter(|id| !used.contains(*id)).cloned().collect();
        self.photos.retain(|id, _| used.contains(id));
        gone
    }

    /// The photos in `have` are the ones there are: a place whose photo
    /// isn't (a backup leaves out what's too much) goes back to what's
    /// outside it. Whether any did.
    pub fn only_photos(&mut self, have: &BTreeSet<String>) -> bool {
        let was = self.photos.len();
        self.photos.retain(|id, _| have.contains(id));
        let photos = std::mem::take(&mut self.photos);
        let mut changed = photos.len() != was;
        for c in self.choices_mut() {
            if c.photo().is_some_and(|id| !photos.contains_key(id)) {
                c.wallpaper = None;
                changed = true;
            }
        }
        self.photos = photos;
        self.places.retain(|_, c| !c.is_empty());
        changed
    }

    /// The colours of those that have none written down, out of their
    /// blurred copies. Whether there were any.
    pub fn look_at_photos(&mut self, blurred: impl Fn(&str) -> Option<Vec<u8>>) -> bool {
        let mut changed = false;
        for (id, about) in self.photos.iter_mut().filter(|(_, a)| a.hues.is_none()) {
            about.hues = blurred(id).and_then(|b| photo::hues(&b));
            changed |= about.hues.is_some();
        }
        changed
    }

    // ------------------------------------------------ colours of our own

    /// How many places have it.
    pub fn used(&self, custom: &str) -> usize {
        self.choices().filter(|c| matches!(&c.color, Some(Color::Custom { id }) if id == custom)).count()
    }

    /// A new one, or `id`'s changed. Its id, if there was room.
    pub fn save_custom(&mut self, id: Option<&str>, ramp: Ramp) -> Option<String> {
        if let Some(c) = id.and_then(|id| self.custom.iter_mut().find(|c| c.id == id)) {
            c.ramp = ramp;
            return Some(c.id.clone());
        }
        if self.custom.len() >= MOST_CUSTOM {
            return None;
        }
        let id = uuid::Uuid::new_v4().simple().to_string();
        self.custom.push(Custom { id: id.clone(), ramp });
        Some(id)
    }

    /// A copy, beside it.
    pub fn duplicate_custom(&mut self, id: &str) -> Option<String> {
        let at = self.custom.iter().position(|c| c.id == id)?;
        let new = self.save_custom(None, self.custom[at].ramp)?;
        let c = self.custom.pop()?;
        self.custom.insert(at + 1, c);
        Some(new)
    }

    /// Where it was chosen goes back to what's outside, as in Signal.
    pub fn delete_custom(&mut self, custom: &str) -> bool {
        let was = self.custom.len();
        self.custom.retain(|c| c.id != custom);
        for c in self.choices_mut() {
            if matches!(&c.color, Some(Color::Custom { id }) if id == custom) {
                c.color = None;
            }
        }
        self.places.retain(|_, c| !c.is_empty());
        self.custom.len() != was
    }

    // ------------------------------------------------ Signal's

    /// Take what a Signal app had chosen, where nothing's chosen here: a
    /// history that comes late never undoes a choice made meanwhile.
    pub fn take_signals(&mut self, s: FromSignal) -> bool {
        let was = self.clone();
        for c in s.custom {
            if self.custom.len() < MOST_CUSTOM && !self.custom.iter().any(|h| h.id == c.id) {
                self.custom.push(c);
            }
        }
        let customs: BTreeSet<String> = self.custom.iter().map(|c| c.id.clone()).collect();
        for (place, theirs) in std::iter::once((Place::All, s.all)).chain(s.chats.into_iter().map(|(g, c)| (Place::Chat(g), c))) {
            let color = theirs.color.filter(|c| !matches!(c, Color::Custom { id } if !customs.contains(id)) && (place != Place::All || *c != Color::Auto));
            self.edit(&place, |c| {
                c.color = c.color.take().or(color);
                c.wallpaper = c.wallpaper.take().or(theirs.wallpaper);
            });
        }
        *self != was
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
