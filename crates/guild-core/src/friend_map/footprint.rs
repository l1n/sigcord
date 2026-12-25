//! Footprint: the map cells (Web Mercator tiles at zoom 15, about a
//! kilometre across) you've been in. Kept on this device only.

use super::geo::{distance_m, tile_area_km2, tile_xy};
use std::collections::BTreeSet;

pub const ZOOM: u8 = 15;
/// "Around here": the zoom-11 tile (about 20 km across) a point is in,
/// which holds 16 × 16 footprint cells.
pub const AREA_ZOOM: u8 = 11;
/// Fixes this close in time and space are joined by the path between
/// them, so a walk with sparse fixes still fills the cells it crossed.
const JOIN_MS: u64 = 10 * 60_000;
const JOIN_M: f64 = 5_000.0;
const STEP_M: f64 = 100.0;
pub const MAX_CELLS: usize = 1_000_000;

pub fn key(x: u32, y: u32) -> u64 {
    (x as u64) << 32 | y as u64
}

pub fn unkey(k: u64) -> (u32, u32) {
    ((k >> 32) as u32, k as u32)
}

pub fn cell_of(lat: f64, lon: f64) -> (u32, u32) {
    let (x, y) = tile_xy(lat, lon, ZOOM);
    (x as u32, y as u32)
}

/// Mark the cells of a new fix (and of the way from the last one).
/// Returns those that were new.
pub fn add(cells: &mut BTreeSet<u64>, prev: Option<(f64, f64, u64)>, lat: f64, lon: f64, at: u64) -> Vec<u64> {
    let mut new = vec![];
    let mut mark = |la: f64, lo: f64| {
        if cells.len() < MAX_CELLS {
            let (x, y) = cell_of(la, lo);
            if cells.insert(key(x, y)) {
                new.push(key(x, y));
            }
        }
    };
    mark(lat, lon);
    if let Some((plat, plon, pat)) = prev {
        let d = distance_m((plat, plon), (lat, lon));
        if at.abs_diff(pat) <= JOIN_MS && d <= JOIN_M {
            let steps = (d / STEP_M).ceil() as usize;
            for i in 1..steps {
                let f = i as f64 / steps as f64;
                mark(plat + (lat - plat) * f, plon + (lon - plon) * f);
            }
        }
    }
    new
}

/// Cells explored and in all, in the area around a point.
pub fn around(cells: &BTreeSet<u64>, lat: f64, lon: f64) -> (u32, u32) {
    let (ax, ay) = tile_xy(lat, lon, AREA_ZOOM);
    let shift = ZOOM - AREA_ZOOM;
    let (x0, y0) = ((ax as u32) << shift, (ay as u32) << shift);
    let side = 1u32 << shift;
    let explored = (x0..x0 + side).map(|x| cells.range(key(x, y0)..key(x, y0 + side)).count() as u32).sum();
    (explored, side * side)
}

/// Explored cells inside a box of cells (inclusive), at most `max`.
pub fn in_box(cells: &BTreeSet<u64>, x0: u32, y0: u32, x1: u32, y1: u32, max: usize) -> Vec<(u32, u32)> {
    let mut out = vec![];
    for x in x0..=x1 {
        for k in cells.range(key(x, y0)..=key(x, y1)) {
            if out.len() >= max {
                return out;
            }
            out.push(unkey(*k));
        }
    }
    out
}

pub fn area_km2(cells: &BTreeSet<u64>) -> f64 {
    cells.iter().map(|k| {
        let (x, y) = unkey(*k);
        tile_area_km2(x, y, ZOOM)
    }).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walking_fills_cells_and_counts_the_area() {
        let mut cells = BTreeSet::new();
        assert_eq!(add(&mut cells, None, 37.7700, -122.4500, 0).len(), 1);
        assert_eq!(add(&mut cells, Some((37.7700, -122.4500, 0)), 37.7701, -122.4501, 10_000).len(), 0, "same cell");
        // Three km east in five minutes: the cells between fill in too.
        let n = add(&mut cells, Some((37.7701, -122.4501, 10_000)), 37.7701, -122.4160, 310_000).len();
        assert!(n >= 3, "{n}");
        let (explored, total) = around(&cells, 37.7700, -122.4500);
        assert_eq!(total, 256);
        assert!(explored >= 3 && explored <= cells.len() as u32);
        // A jump across town an hour later doesn't paint the way.
        let before = cells.len();
        add(&mut cells, Some((37.7701, -122.4160, 310_000)), 37.80, -122.27, 4_000_000);
        assert_eq!(cells.len(), before + 1);
        let km2 = area_km2(&cells);
        // Zoom-15 cells at 37.8° are about 0.97 km on a side.
        assert!(km2 > 0.8 * cells.len() as f64 && km2 < 1.1 * cells.len() as f64, "{km2}");
        let (x, y) = cell_of(37.7700, -122.4500);
        // The walk went east, so west of the start there's only the start.
        assert_eq!(in_box(&cells, x - 2, y - 1, x, y + 1, 100), vec![(x, y)]);
        assert!(in_box(&cells, x, y, x + 1, y, 100).contains(&(x + 1, y)));
    }
}
