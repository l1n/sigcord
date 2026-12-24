//! A share on a Mac from a stand-in's picker and screens.

use super::stand_in::{corners, Answer, Mac};
use super::*;
use crate::test_wait::until_blocking as until;
use core::prelude::v1::test;
use std::sync::Mutex;

#[derive(Clone, Default)]
struct Heard(Arc<Mutex<(Vec<Pixels>, Vec<Said>)>>);

impl Heard {
    fn ear(&self) -> Ear {
        let (f, s) = (self.0.clone(), self.0.clone());
        Ear { on_frame: Box::new(move |p| f.lock().unwrap().0.push(p)), said: Box::new(move |x| s.lock().unwrap().1.push(x)), lively: Box::new(|| false) }
    }
    fn frames(&self) -> usize {
        self.0.lock().unwrap().0.len()
    }
    fn said(&self) -> Vec<Said> {
        self.0.lock().unwrap().1.clone()
    }
}

fn way(m: &Mac) -> Way {
    let way = Sharing::on(Arc::new(m.clone())).way();
    let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
    rt.block_on(way).unwrap_or_else(|t| panic!("{t:?}"))
}

fn ask(m: &Mac, h: &Heard) -> Share {
    let Way::Dialog(d) = way(m) else { panic!("macOS has a picker") };
    through_dialog(d, String::new(), h.ear())
}

#[test]
fn macos_asks_and_what_is_picked_is_shared() {
    let (m, h) = (Mac::new(), Heard::default());
    let share = ask(&m, &h);
    assert!(m.asking() && h.frames() == 0 && m.log() == ["asks"], "nothing is read while it asks");
    assert!(m.answers(Answer::Picks(8, 6)));
    // Still, so its one picture goes again and again.
    until("its picture, twice", || h.frames() >= 2);
    assert!(h.0.lock().unwrap().0.iter().all(|p| *p == corners(8, 6)));
    assert_eq!(h.said(), [Said::Started]);
    drop(share);
    until("it closes", || m.log().contains(&"closed".to_string()));
    assert_eq!(h.said(), [Said::Started], "our own stop is no news");
}

#[test]
fn macos_ends_it() {
    let (m, h) = (Mac::new(), Heard::default());
    let _share = ask(&m, &h);
    m.answers(Answer::Picks(8, 6));
    until("it's on", || h.frames() > 0);
    m.ends(ScreenTrouble::Ended);
    until("it says so", || h.said().len() == 2);
    assert_eq!(h.said(), [Said::Started, Said::Over(ScreenTrouble::Ended)]);
}

#[test]
fn no_picker_no_share() {
    let (m, h) = (Mac::new(), Heard::default());
    let share = ask(&m, &h);
    m.answers(Answer::Cancels);
    assert_eq!(h.said(), [Said::Over(ScreenTrouble::Cancelled)]);
    drop(share);
    // Dropped while it asks (the call ended): the picker goes.
    let h = Heard::default();
    m.log();
    drop(ask(&m, &h));
    assert_eq!(m.log(), ["asks", "picker away"]);
    assert!(!m.answers(Answer::Picks(8, 6)) && h.said().is_empty());
    // A failure's words.
    let _share = ask(&m, &h);
    m.answers(Answer::Fails(ScreenTrouble::Failed("no.".into())));
    assert_eq!(h.said(), [Said::Over(ScreenTrouble::Failed("no.".into()))]);
}

#[test]
fn before_macos_14_the_screens_are_listed() {
    let (m, h) = (Mac::old(&[("Built-in", 8, 6), ("Side", 4, 4)]), Heard::default());
    let Way::List(there) = way(&m) else { panic!("no picker there") };
    assert_eq!(there.iter().map(|s| (s.choice.name.as_str(), s.choice.is_main())).collect::<Vec<_>>(), [("Built-in", true), ("Side", false)]);
    let share = share_listed(&there[1], h.ear());
    until("the one chosen", || h.frames() > 0);
    assert!(h.0.lock().unwrap().0[0] == corners(4, 4));
    drop(share);
    until("it closes", || m.log().contains(&"closed".to_string()));
}

/// Where a test forgets its stand-in, there's no screen.
#[test]
fn the_tests_own_default_has_none() {
    let way = Sharing::default().way();
    let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
    assert!(matches!(rt.block_on(way), Err(ScreenTrouble::Failed(_))));
}
