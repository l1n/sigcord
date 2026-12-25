//! The pointer's speed as it lets go, for a flick. Where the map looks and
//! how it moves are core's (guild_core::map_stage), the phone's too. Free
//! of GPUI so it can be tested.

/// Recent pointer moves (x, y, ms).
#[derive(Default)]
pub struct Track(Vec<(f64, f64, f64)>);

impl Track {
    pub fn push(&mut self, x: f64, y: f64, t: f64) {
        self.0.push((x, y, t));
        self.0.retain(|p| t - p.2 < 100.0);
    }

    /// Pixels a second; none if it was held still before letting go.
    pub fn speed(&self, now: f64) -> (f64, f64) {
        match (self.0.first(), self.0.last()) {
            (Some(a), Some(b)) if b.2 - a.2 > 5.0 && now - b.2 < 50.0 => {
                let s = (b.2 - a.2) / 1000.0;
                ((b.0 - a.0) / s, (b.1 - a.1) / s)
            }
            _ => (0.0, 0.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flicks_speed() {
        let mut t = Track::default();
        assert_eq!(t.speed(0.0), (0.0, 0.0));
        t.push(0.0, 0.0, 0.0);
        t.push(50.0, 10.0, 50.0);
        assert_eq!(t.speed(60.0), (1000.0, 200.0));
        assert_eq!(t.speed(1000.0), (0.0, 0.0), "held still before letting go");
    }
}
