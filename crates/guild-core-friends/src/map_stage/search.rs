//! The map's search: friends on it, then our saved places. Nothing is
//! asked of anyone (docs/design/friend-map.md, Search).

use super::look;
use crate::friend_map::places::PlaceKind;
use crate::friend_map::MapView;
use crate::matching::{finds, score};
use crate::tr;
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Found {
    /// "friend" or "place".
    pub kind: &'static str,
    /// A friend's ACI, or a place's id.
    pub id: String,
    pub name: String,
    pub line: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub place: Option<PlaceKind>,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
}

/// Friends first, the best name first; then places. An empty search
/// lists them all.
pub fn search(v: &MapView, query: &str, now: u64) -> Vec<Found> {
    let q = &query.trim().to_lowercase();
    let score = |name: &str| if q.is_empty() { Some(0) } else { score(q, name) };
    let mut friends: Vec<(i64, Found)> = v
        .friends
        .iter()
        .map(|f| (f, look::friend(f, now)))
        // By name, or by where they say they are.
        .filter(|(f, l)| score(&f.name).is_some() || finds(q, &[&l.line, f.place.as_deref().unwrap_or("")]))
        .map(|(f, l)| (score(&f.name).unwrap_or(i64::MIN), Found { kind: "friend", id: f.aci.0.clone(), name: f.name.clone(), line: l.line, place: None, lat: f.lat, lon: f.lon }))
        .collect();
    let mut places: Vec<(i64, Found)> = v
        .places
        .iter()
        .filter_map(|p| {
            let line = match p.kind {
                PlaceKind::Home => tr!("Home", in "a place on the friend map: where somebody lives"),
                PlaceKind::Work => tr!("Work", in "a place on the friend map: where somebody works"),
                PlaceKind::Custom => tr!("Saved place", in "what a place found on the friend map is"),
            };
            Some((score(&p.said).or_else(|| score(&p.name))?, Found { kind: "place", id: p.id.clone(), name: p.said.clone(), line: line.into(), place: Some(p.kind), lat: Some(p.lat), lon: Some(p.lon) }))
        })
        .collect();
    // Stable: an empty search keeps the lists' own order.
    friends.sort_by_key(|(s, _)| std::cmp::Reverse(*s));
    places.sort_by_key(|(s, _)| std::cmp::Reverse(*s));
    friends.into_iter().chain(places).map(|(_, f)| f).collect()
}
