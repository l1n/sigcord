//! A colour of the person's own: one, or two and a direction, each by hue
//! and saturation. How light it is follows from the hue, as in Signal, so
//! that white can lie on it.

use super::palette::Ramp;
use super::{Custom, Styles};
use crate::confirm::Confirm;
use crate::{lang, tr, tr_n};
use serde::{Deserialize, Serialize};

/// The direction goes by this many degrees: near enough to any angle, and
/// few enough steps for a keyboard.
pub const TURN: u16 = 15;

/// A screen reader's steps along the two others, which a finger moves by
/// one: 36 for the hue in place of 359, and 20.
const HUE_STEP: u16 = 10;
const SATURATION_STEP: u16 = 5;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tone {
    /// 0 to 359.
    pub hue: u16,
    /// 0 to 100.
    pub saturation: u8,
}

/// A colour being made or changed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Draft {
    /// The one it changes; none: it's new.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub gradient: bool,
    /// Which way a gradient goes ([`Ramp::degrees`]).
    pub degrees: u16,
    pub first: Tone,
    pub second: Tone,
}

impl Default for Draft {
    /// Signal starts from ultramarine.
    fn default() -> Self {
        let tone = tone_of(0x315FF4);
        Draft { id: None, gradient: false, degrees: 180, first: tone, second: Tone { hue: (tone.hue + 60) % 360, ..tone } }
    }
}

/// Signal's: between these hues, in thousandths.
fn lightness(hue: f64) -> f64 {
    const AT: [(f64, f64); 6] = [(0.0, 0.45), (60.0, 0.3), (180.0, 0.3), (240.0, 0.5), (300.0, 0.4), (360.0, 0.45)];
    let i = AT.iter().rposition(|(h, _)| *h <= hue).unwrap_or(0).min(AT.len() - 2);
    let ((h0, l0), (h1, l1)) = (AT[i], AT[i + 1]);
    l0 + (l1 - l0) * (hue - h0) / (h1 - h0)
}

fn rgb(hue: f64, saturation: f64, light: f64) -> u32 {
    let c = (1.0 - (2.0 * light - 1.0).abs()) * saturation;
    let x = c * (1.0 - ((hue / 60.0) % 2.0 - 1.0).abs());
    let (r, g, b) = match hue as u32 / 60 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = light - c / 2.0;
    [r, g, b].iter().fold(0, |out, v| out << 8 | ((v + m) * 255.0).round().clamp(0.0, 255.0) as u32)
}

impl Tone {
    pub fn color(self) -> u32 {
        let hue = (self.hue % 360) as f64;
        rgb(hue, self.saturation.min(100) as f64 / 100.0, lightness(hue))
    }
}

/// The nearest tone to a colour that wasn't made here (Signal's).
fn tone_of(c: u32) -> Tone {
    let [r, g, b] = [16, 8, 0].map(|s| (c >> s & 0xff) as f64 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let (d, l) = (max - min, (max + min) / 2.0);
    if d == 0.0 {
        return Tone { hue: 0, saturation: 0 };
    }
    let hue = 60.0
        * if max == r {
            ((g - b) / d).rem_euclid(6.0)
        } else if max == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
    Tone { hue: hue.round() as u16 % 360, saturation: (d / (1.0 - (2.0 * l - 1.0).abs()) * 100.0).round() as u8 }
}

impl Draft {
    /// To change `c`.
    pub fn of(c: &Custom) -> Draft {
        let (first, second) = (tone_of(c.ramp.from), tone_of(c.ramp.to));
        match c.ramp.is_solid() {
            true => Draft { id: Some(c.id.clone()), first, ..Draft { second: Tone { hue: (first.hue + 60) % 360, ..first }, ..Draft::default() } },
            false => Draft { id: Some(c.id.clone()), gradient: true, degrees: c.ramp.degrees, first, second },
        }
    }

    pub fn ramp(&self) -> Ramp {
        match self.gradient {
            true => Ramp { degrees: self.degrees % 360, from: self.first.color(), to: self.second.color() },
            false => Ramp::solid(self.first.color()),
        }
    }
}

/// The editor, for a draft as it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Editor {
    pub title: &'static str,
    /// Solid and Gradient.
    pub kinds: [&'static str; 2],
    /// Names a gradient's two colours.
    pub ends: [&'static str; 2],
    pub hue: &'static str,
    pub saturation: &'static str,
    pub direction: &'static str,
    /// The direction's step.
    pub turn: u16,
    pub save: &'static str,
    pub ramp: Ramp,
    /// The colours along each slider, for each end.
    pub tracks: [Tracks; 2],
    pub spoken: Spoken,
}

/// What a screen reader says of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Spoken {
    /// The colour as it is: "blue", "blue to dark pink".
    pub color: String,
    /// For each end.
    pub hue: [Slide; 2],
    pub saturation: [Slide; 2],
    pub direction: Slide,
}

/// Where a slider is, and a step either way, unless that's the end of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Slide {
    pub said: String,
    pub up: Option<Step>,
    pub down: Option<Step>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Step {
    pub to: u16,
    pub said: String,
}

fn slide(at: u16, most: u16, by: u16, said: impl Fn(u16) -> String) -> Slide {
    let step = |to: u16| (to != at).then(|| Step { to, said: said(to) });
    Slide { said: said(at), up: step(at.saturating_add(by).min(most).max(at)), down: step(at.saturating_sub(by)) }
}

fn spoken(d: &Draft) -> Spoken {
    let ends = [d.first, d.second];
    Spoken {
        color: super::said::ramp(d.ramp()),
        // Its number too: some steps have one name.
        hue: ends.map(|t| slide(t.hue, 359, HUE_STEP, |hue| lang::said([hue.to_string(), super::said::color(Tone { hue, saturation: 100 }.color())]))),
        saturation: ends.map(|t| slide(t.saturation.into(), 100, SATURATION_STEP, |s| format!("{s}%"))),
        direction: slide(d.degrees, 360 - TURN, TURN, |n| tr_n!(n, "1 degree", "{n} degrees")),
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Tracks {
    pub hues: Vec<u32>,
    pub saturations: [u32; 2],
}

fn tracks(t: Tone) -> Tracks {
    Tracks {
        hues: (0..=12).map(|i| Tone { hue: i * 30 % 360, saturation: 100 }.color()).collect(),
        saturations: [0, 100].map(|saturation| Tone { saturation, ..t }.color()),
    }
}

pub fn editor(d: &Draft) -> Editor {
    Editor {
        title: if d.id.is_some() { tr!("Edit color", in "a heading: one of your own chat colors") } else { tr!("New color", in "a heading: one of your own chat colors") },
        kinds: [tr!("Solid", in "a chat color of one color"), tr!("Gradient", in "a chat color that runs from one color into another")],
        ends: [tr!("First color", in "of the two a chat color runs between"), tr!("Second color", in "of the two a chat color runs between")],
        hue: tr!("Hue", in "a slider for a color"),
        saturation: tr!("Saturation", in "a slider for a color"),
        direction: tr!("Direction", in "a slider: which way a color runs into another"),
        turn: TURN,
        save: tr!("Save", in "a button: saves one of your own chat colors"),
        ramp: d.ramp(),
        tracks: [tracks(d.first), tracks(d.second)],
        spoken: spoken(d),
    }
}

impl Styles {
    /// Before a changed colour is saved, when more than one place has it.
    pub fn save_ask(&self, id: &str) -> Option<Confirm> {
        let n = self.used(id);
        (n > 1).then(|| Confirm { title: tr!("Save changes?").into(), body: tr_n!(n, "This color is used in 1 chat. It changes in all of them.", "This color is used in {n} chats. It changes in all of them."), action: tr!("Save", in "a button: saves one of your own chat colors").into(), ..Default::default() })
    }

    /// Before a colour some place has is deleted.
    pub fn delete_ask(&self, id: &str) -> Option<Confirm> {
        let n = self.used(id);
        (n > 0).then(|| Confirm {
            title: tr!("Delete chat color?").into(),
            body: tr_n!(
                n,
                "This custom color is used in 1 chat. Without it, it goes back to the color that's chosen for all chats, or Auto.",
                "This custom color is used in {n} chats. Without it, they go back to the color that's chosen for all chats, or Auto."
            ),
            action: tr!("Delete", in "a button: deletes one of your own chat colors").into(),
            danger: true,
            ..Default::default()
        })
    }
}
