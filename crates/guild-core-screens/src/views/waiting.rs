//! Who's waiting for us under Signal (Home): the faces on its button, with
//! its count (docs/design/app-badge.md, Who's waiting). `Engine::waiting`
//! says who. The computer has them in a row in its window's title bar, the
//! phones on the rail's round button; where they go on that one is here
//! too, so it's one picture on both.

use super::PersonRef;
use serde::{Deserialize, Serialize};

/// The most faces a row has. The count says how much more there is.
pub const FACES: usize = 5;
/// The round button's side, in points: the [`Spot`]s are measured in it.
pub const BUTTON: f32 = 48.;
/// The most faces on the round button.
pub const STACK: usize = 3;

/// Empty for a server, and for Home with nothing on its count.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Waiting {
    /// Whose newest unread message is newest first; that one is drawn in
    /// front, so last.
    pub faces: Vec<Face>,
    /// Others wait too, with no face here. Only said, never drawn.
    #[serde(default)]
    pub more: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Face {
    #[serde(flatten)]
    pub person: PersonRef,
    /// Their photo may show. Not that of someone whose message request we
    /// haven't answered: their initials, as in its notification.
    pub photo: bool,
    /// None past the third: the round button has no room for them.
    #[serde(default)]
    pub spot: Option<Spot>,
}

/// Where a round face goes on the round button: its left, its top and how wide
/// it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Spot {
    pub x: f32,
    pub y: f32,
    pub size: f32,
}

impl Waiting {
    /// `people`, newest first, each with whether their photo may show.
    pub fn of(people: impl IntoIterator<Item = (PersonRef, bool)>) -> Waiting {
        let mut people: Vec<_> = people.into_iter().collect();
        let more = people.len() > FACES;
        people.truncate(FACES);
        let spots = spots(people.len());
        Waiting { faces: people.into_iter().enumerate().map(|(i, (person, photo))| Face { person, photo, spot: spots.get(i).copied() }).collect(), more }
    }

    /// "Ada", "Ada and Linus", "Ada, Linus, Grace, Bo, Cy and others".
    pub fn names(&self) -> String {
        let others = self.more.then(|| "others".to_string());
        crate::plain_group::names_line(&self.faces.iter().map(|f| f.person.name.clone()).chain(others).collect::<Vec<_>>())
    }
}

/// One face fills the button. More overlap a little, the front one at the
/// top right: the count has the bottom right corner, and grows to the left,
/// so at the bottom left "99+" was over half of who wrote last.
fn spots(n: usize) -> &'static [Spot] {
    const fn at(x: f32, y: f32, size: f32) -> Spot {
        Spot { x, y, size }
    }
    const ONE: [Spot; 1] = [at(0., 0., BUTTON)];
    const TWO: [Spot; 2] = [at(17., 0., 31.), at(0., 17., 31.)];
    const THREE: [Spot; 3] = [at(20., 0., 28.), at(0., 20., 28.), at(0., 0., 24.)];
    match n {
        0 => &[],
        1 => &ONE,
        2 => &TWO,
        _ => &THREE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every face can be told: its middle is under no face in front of it
    /// (their 2-point rings counted), nor under a count of two figures. Of
    /// more, "99+" is over none of the front one's.
    #[test]
    fn no_middle_is_covered() {
        let mid = |s: &Spot| (s.x + s.size / 2., s.y + s.size / 2.);
        for n in 1..=FACES {
            let all = spots(n);
            assert_eq!(all.len(), n.min(STACK));
            for (i, s) in all.iter().enumerate() {
                assert!(s.x >= 0. && s.y >= 0. && s.x + s.size <= BUTTON && s.y + s.size <= BUTTON, "{n}: {i} is on the button");
                let (x, y) = mid(s);
                for front in &all[..i] {
                    let (fx, fy) = mid(front);
                    assert!((x - fx).hypot(y - fy) > front.size / 2. + 2., "{n}: {i} is seen");
                }
                assert!(x < 27. || y < 30., "{n}: {i} is clear of the count");
            }
            // "99+" and its ring, on the emulator: from 17 points in and 26
            // down. An initial is within 5 of the middle.
            let (x, y) = mid(&all[0]);
            assert!(n == 1 || x + 5. < 17. || y + 5. < 26., "{n}: whoever wrote last can be read");
        }
    }
}
