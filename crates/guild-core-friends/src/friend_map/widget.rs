//! What the home screen's widgets show: friends with their line, how far,
//! and how old that is. A widget draws from a copy the app leaves it, long
//! after the app is gone, so the copy carries the words for every age.

use super::{geo, words, Aci, FriendMap, FriendView, MapView};
use crate::tr;
use serde::Serialize;

/// Friends in the copy.
pub const FRIENDS: usize = 12;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WidgetFriend {
    pub aci: Aci,
    pub name: String,
    /// What they're up to, in a line.
    pub line: String,
    /// The same where there's little room.
    pub short: String,
    /// What they're listening to, for a widget with room.
    pub aside: Option<String>,
    /// "1.2 km away".
    pub distance: Option<String>,
    /// When that was so (ms): [`Widget::ages`] has the words.
    pub at: u64,
    pub can_buzz: bool,
    /// Where to draw the map, and how near: coarse for a rough location.
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub zoom: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Widget {
    /// "off" (the map is), "empty" (nobody shares with us) or "friends".
    pub state: &'static str,
    /// Instead of friends: what to say, and what a tap is for.
    pub title: &'static str,
    pub body: &'static str,
    pub friends: Vec<WidgetFriend>,
    /// From so many ms on, that's how to say it: "as of 10 min ago".
    pub ages: Vec<(u64, String)>,
    pub words: Words,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Words {
    pub one: &'static str,
    pub one_about: &'static str,
    pub several: &'static str,
    pub several_about: &'static str,
    pub buzz: &'static str,
    pub buzzing: &'static str,
    /// The friend a widget was for has gone from the map.
    pub gone: &'static str,
    /// On a locked screen, unless chosen.
    pub locked: &'static str,
    pub choose: &'static str,
    /// Under a map (their licence asks).
    pub credit: &'static str,
    pub settings: &'static str,
    pub intro: &'static str,
    pub add: &'static str,
    pub add_ios: &'static str,
    pub on_locked: &'static str,
    pub on_locked_about: &'static str,
}

pub const WORDS: Words = Words {
    one: "Friend",
    one_about: "One friend: where they are and what they're up to",
    several: "Friends",
    several_about: "Your friends on the map, closest first",
    buzz: "Buzz",
    buzzing: "Buzzing…",
    gone: "Not on your map now",
    locked: "Unlock to see your friends",
    choose: "Whose widget is it?",
    credit: "© OpenStreetMap",
    settings: "Home screen widgets",
    intro: "Your friends on the home screen. A widget shows what this phone last heard and says how old that is; it never wakes your phone, or theirs, to look.",
    add: "Add to home screen",
    add_ios: "Hold down on your home screen, tap Edit, then Add Widget, and look for sigcord.",
    on_locked: "Show on the locked screen",
    on_locked_about: "Off, a widget where the phone is locked shows no names or places.",
};

/// The words for each age, once, so no app counts its own minutes.
fn ages() -> Vec<(u64, String)> {
    const MIN: u64 = 60_000;
    let marks = [0, words::JUST_NOW_MS].into_iter().chain((2..60).map(|m| m * MIN - MIN / 2)).chain((1..24).map(|h| h * 60 * MIN)).chain((1..8).map(|d| d * 24 * 60 * MIN));
    let mut out: Vec<(u64, String)> = vec![];
    for ms in marks {
        let said = if ms < words::JUST_NOW_MS { tr!("just now").into() } else { tr!("as of {ago}", ago = words::ago(0, ms)) };
        if out.last().is_none_or(|(_, w)| *w != said) {
            out.push((ms, said));
        }
    }
    if let Some(last) = out.last_mut() {
        last.1 = tr!("as of over a week ago").into();
    }
    out
}

/// What a friend is up to, in a line: their status, else where they are.
/// Never for how long: a widget's copy is read long after, and has its age.
fn line(f: &FriendView) -> String {
    if let Some(s) = f.status.as_ref().filter(|s| !s.line.is_empty()) {
        // Out of reach: where they were last says more, beside how old it is.
        // There's no room to doubt a bicycle.
        let said = match s.icon {
            "offline" => s.aside.as_ref(),
            "cycling" => s.short.as_ref(),
            _ => None,
        };
        return said.unwrap_or(&s.line).clone();
    }
    if let Some(tr) = &f.trip {
        return if tr.you { "On the way to you".into() } else { format!("On the way to {}", tr.n) };
    }
    if f.together {
        return "With you".into();
    }
    f.place.as_ref().map(|p| format!("At {p}")).unwrap_or_else(|| match f.mode.as_str() {
        "ghost" => "Location hidden".into(),
        "frozen" => "Frozen in place".into(),
        "approximate" => "Somewhere around here".into(),
        _ if f.speed.is_some_and(|s| s > 0.5) => "On the move".into(),
        _ => "On the map".into(),
    })
}

impl FriendMap {
    /// `view`: the map's own, its friends already in the order wanted.
    pub fn widget(&self, view: &MapView, now: u64) -> Widget {
        let friends: Vec<WidgetFriend> = view
            .friends
            .iter()
            .take(FRIENDS)
            .map(|f| WidgetFriend {
                aci: f.aci.clone(),
                name: f.name.clone(),
                line: line(f),
                short: f.status.as_ref().filter(|s| s.icon != "offline").and_then(|s| s.short.clone()).unwrap_or_else(|| line(f)),
                aside: f.facts.iter().find(|x| x.icon == "listening").map(|x| x.text.clone()),
                distance: f.distance_m.map(|d| format!("{} away", words::distance(d))),
                at: f.at.min(now),
                can_buzz: self.can_buzz(&f.aci, now),
                // As exact as the picture needs, and no more.
                lat: f.lat.map(|v| geo::round_to(v, 4)),
                lon: f.lon.map(|v| geo::round_to(v, 4)),
                zoom: if f.mode == "approximate" { 11.5 } else { 14.5 },
            })
            .collect();
        let (state, title, body) = if !view.enabled {
            ("off", "The friend map is off", "Tap to turn it on")
        } else if friends.is_empty() {
            ("empty", "Nobody on your map yet", "Tap to share with a friend")
        } else {
            ("friends", "", "")
        };
        Widget { state, title, body, friends: if view.enabled { friends } else { vec![] }, ages: ages(), words: WORDS }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_age_for_every_moment() {
        let a = ages();
        let said = |ms: u64| a.iter().rev().find(|(from, _)| *from <= ms).unwrap().1.as_str();
        assert_eq!(said(0), "just now");
        assert_eq!(said(10 * 60_000), "as of 10 min ago");
        assert_eq!(said(3 * 3_600_000 + 5), "as of 3 h ago");
        assert_eq!(said(2 * 86_400_000), "as of 2 d ago");
        assert_eq!(said(60 * 86_400_000), "as of over a week ago");
        for ms in (0..86_400_000).step_by(17_000) {
            let want = words::ago(0, ms);
            assert_eq!(said(ms).trim_start_matches("as of "), want, "{ms}");
        }
    }
}
