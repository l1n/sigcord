use super::*;

/// Each lasts long enough to follow and not so long that it bores, its
/// phases follow each other to the end, and it ends as it began: empty.
#[test]
fn every_scene_is_a_whole_loop() {
    for name in Name::ALL {
        let s = scene(name, 0);
        let secs = s.frames as f32 / s.fps as f32;
        assert!((6. ..=10.).contains(&secs), "{name:?} takes {secs} s");
        assert_eq!((s.phases[0].from, s.phases.last().unwrap().to), (0, s.frames));
        assert!(s.phases.windows(2).all(|p| p[0].to == p[1].from), "{name:?}: {:?}", s.phases);
        assert!(s.phases.iter().all(|p| (p.from..p.to).contains(&p.still) && !p.says.is_empty()));
        assert_eq!((s.fade[0], s.fade[s.frames - 1], s.fade.len()), (0., 0., s.frames));
        assert!(s.parts.iter().all(|p| !p.poses.is_empty() && p.poses.len() <= s.frames));
        assert_eq!(s.phase_at(s.frames - 1), s.phases.len() - 1);
    }
}

/// A still has to say what's going on by itself: the device with sigcord,
/// a code (or the tick at the end), and for a camera's step its light.
#[test]
fn a_still_shows_its_step() {
    let shows = |s: &Scene, f: usize, ink: Ink| {
        s.parts.iter().any(|p| {
            let at = p.at(f);
            at.alpha > 0.9 && at.scale > 0.8 && p.paths.iter().any(|q| q.fill == Some(ink) || q.stroke.is_some_and(|(i, _)| i == ink))
        })
    };
    for name in Name::ALL {
        let s = scene(name, 0);
        let (last, before) = s.phases.split_last().unwrap();
        for p in before {
            assert!(shows(&s, p.still, Ink::Ours) && shows(&s, p.still, Ink::Code), "{name:?}: {}", p.says);
            assert!(!shows(&s, p.still, Ink::Good), "{name:?}: a tick too soon");
        }
        assert!(before.last().is_some_and(|p| shows(&s, p.still, Ink::Beam)), "{name:?}: no camera");
        assert!(shows(&s, last.still, Ink::Good), "{name:?}: no tick");
    }
}

/// From a later step on, it's the same picture without what's done.
#[test]
fn it_goes_on_from_the_step_they_are_at() {
    let (all, rest) = (scene(Name::Computer, 0), scene(Name::Computer, 1));
    let start = all.phases[1].from;
    assert_eq!(rest.phases.iter().map(|p| p.says).collect::<Vec<_>>(), [all.phases[1].says, all.phases[2].says]);
    assert_eq!((rest.frames, rest.phases[0].from), (all.frames - start, 0));
    for f in 0..rest.frames {
        for (a, b) in all.parts.iter().zip(&rest.parts) {
            assert_eq!(a.at(start + f), b.at(f));
        }
    }
    assert_eq!(rest.fade[0], 0.);
    assert_eq!(scene(Name::Computer, 9), all, "a phase there isn't");
}

/// Sent to the phone once each, as JSON.
#[test]
fn its_small_enough_to_hand_over() {
    for name in Name::ALL {
        let n = serde_json::to_string(&scene(name, 0)).unwrap().len();
        assert!(n < 160_000, "{name:?}: {n} bytes");
    }
}
