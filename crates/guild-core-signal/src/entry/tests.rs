use super::*;

const ALL: [At; 21] = [
    At::Welcome,
    At::Which,
    At::ComputerSend,
    At::ComputerPoint,
    At::PhotoTake,
    At::PhotoPoint,
    At::OtherPhone,
    At::Only,
    At::NoSignal,
    At::Window,
    At::Hello,
    At::Help,
    At::NotValid,
    At::Lost,
    At::RanOut,
    At::NoRoom,
    At::NoNumber,
    At::Offline,
    At::Full,
    At::NotOpen,
    At::Failed,
];

fn phone() -> Facts {
    Facts { on: On::Android, ..Facts::default() }
}

/// Every set of facts there can be, less names.
fn everyone() -> Vec<Facts> {
    let ways = [At::ComputerPoint, At::PhotoPoint, At::OtherPhone];
    let mut l = vec![Facts { way: Some(At::Window), ..Facts::default() }];
    for on in [On::Android, On::Ios] {
        for (signal, tablet, demo) in [(true, false, false), (true, true, true), (false, false, true), (false, true, false)] {
            l.extend(ways.map(|w| Facts { on, signal, tablet, demo, way: Some(w), ..Facts::default() }));
        }
    }
    l
}

fn leads(s: &Screen) -> Vec<Go> {
    let buttons = [&s.main, &s.other, &s.link].into_iter().flatten().map(|b| b.go.clone());
    buttons.chain(s.choices.iter().map(|c| c.go.clone())).chain(s.back.map(to)).collect()
}

fn next(g: &Go) -> Option<At> {
    match g {
        Go::To { at } | Go::SendCode { at } | Go::SharePicture { at } | Go::NewCode { at } => Some(*at),
        _ => None,
    }
}

/// Nowhere is a dead end: from every screen something can be done, and a
/// code to scan is never far, whatever goes wrong.
#[test]
fn every_screen_has_a_way_on() {
    for f in everyone() {
        for at in ALL {
            if matches!(at, At::Hello | At::NotOpen) || (at == At::Window) != (f.on == On::Computer) && matches!(at, At::Window | At::Welcome) {
                continue;
            }
            let s = screen(at, &f);
            assert!(!s.title.is_empty() && !leads(&s).is_empty(), "{at:?} with {f:?}");
            let (mut seen, mut todo) = (vec![at], vec![at]);
            let mut code = false;
            while let Some(at) = todo.pop() {
                let s = screen(at, &f);
                code |= s.code || s.main.as_ref().is_some_and(|b| matches!(b.go, Go::SendCode { .. }));
                for n in leads(&s).iter().filter_map(next) {
                    if !seen.contains(&n) {
                        seen.push(n);
                        todo.push(n);
                    }
                }
            }
            assert!(code, "no code to be had from {at:?} with {f:?}");
        }
    }
}

/// A computer has no other screens to choose from: it's one itself.
#[test]
fn a_computer_only_ever_shows_a_computers_screens() {
    let f = Facts { way: Some(At::Window), demo: true, ..Facts::default() };
    let (mut seen, mut todo) = (vec![At::Window], vec![At::Window, At::RanOut, At::Offline, At::Full, At::Failed]);
    while let Some(at) = todo.pop() {
        for n in leads(&screen(at, &f)).iter().filter_map(next) {
            if !seen.contains(&n) {
                seen.push(n);
                todo.push(n);
            }
        }
    }
    let phones = [At::Welcome, At::Which, At::ComputerSend, At::ComputerPoint, At::PhotoTake, At::PhotoPoint, At::OtherPhone, At::Only, At::NoSignal];
    assert!(!seen.iter().any(|at| phones.contains(at)), "{seen:?}");
    for at in seen {
        let s = screen(at, &f);
        assert!(!leads(&s).contains(&Go::OpenSignal), "{at:?}: there's no Signal to open on a computer");
    }
}

#[test]
fn the_likeliest_way_comes_first() {
    let order = |f: &Facts| screen(At::Which, f).choices.iter().map(|c| (next(&c.go).unwrap(), c.first)).collect::<Vec<_>>();
    assert_eq!(order(&phone()), [(At::ComputerSend, true), (At::PhotoTake, false), (At::OtherPhone, false), (At::Only, false)]);
    assert_eq!(order(&Facts { tablet: true, ..phone() })[0], (At::OtherPhone, true));
    // Without Signal here, this phone's camera is no help.
    assert_eq!(order(&Facts { signal: false, ..phone() }), [(At::OtherPhone, true), (At::NoSignal, false)]);
}

#[test]
fn the_demo_is_offered_only_where_the_build_does() {
    let has = |at, f: &Facts| leads(&screen(at, f)).contains(&Go::Demo);
    for at in [At::Welcome, At::Only, At::Window] {
        assert!(!has(at, &phone()) && has(at, &Facts { demo: true, ..phone() }), "{at:?}");
    }
}

/// The words on Signal's own buttons, as its two apps have them.
#[test]
fn the_steps_name_signals_buttons() {
    let bold = |f: &Facts| {
        let s = screen(At::ComputerPoint, f).steps;
        s.iter().flat_map(|s| s.line.0.iter().filter(|p| p.bold).map(|p| p.text.clone())).collect::<Vec<_>>()
    };
    assert_eq!(bold(&phone()), ["Continue", "Link a new device", "Transfer"]);
    assert_eq!(bold(&Facts { on: On::Ios, ..phone() }), ["Linked Devices", "Link a New Device", "Transfer"]);
}

/// Each step is one sentence to a screen reader, in order.
#[test]
fn steps_are_said_as_sentences() {
    for f in everyone() {
        for at in ALL {
            let l = screen(at, &f).steps;
            for (i, s) in l.iter().enumerate() {
                assert!(s.aloud.starts_with(&format!("Step {} of {}: ", i + 1, l.len())), "{}", s.aloud);
                assert!(s.aloud.ends_with('.') && !s.aloud.ends_with("..") && !s.aloud.contains("**"), "{}", s.aloud);
            }
        }
    }
}

/// A friend who scans the code with their own Signal links their account.
#[test]
fn a_helper_is_told_to_use_the_camera_app() {
    let s = screen(At::PhotoTake, &phone());
    let said = s.says[0].plain();
    assert!(said.contains("camera app") && said.contains("not its Signal"), "{said}");
}

#[test]
fn a_new_code_needs_a_new_photo() {
    let f = |way| Facts { way: Some(way), ..phone() };
    let fresh = |at, way| screen(at, &f(way)).main.unwrap().go;
    assert_eq!(fresh(At::RanOut, At::PhotoPoint), Go::NewCode { at: At::PhotoTake });
    assert_eq!(fresh(At::RanOut, At::ComputerPoint), Go::NewCode { at: At::ComputerSend });
    assert_eq!(fresh(At::RanOut, At::OtherPhone), Go::NewCode { at: At::OtherPhone });
    assert_eq!(fresh(At::RanOut, At::Window), Go::NewCode { at: At::Window });
}

#[test]
fn hello_by_name_once_its_known() {
    let hello = |name: Option<&str>| screen(At::Hello, &Facts { name: name.map(Into::into), ..phone() }).title;
    assert_eq!((hello(None), hello(Some(" ")), hello(Some("Robin"))), ("You’re in!".into(), "You’re in!".into(), "Hello, Robin!".into()));
}

#[test]
fn every_trouble_has_a_screen() {
    let all = [
        (Trouble::RanOut, At::RanOut),
        (Trouble::Offline, At::Offline),
        (Trouble::NoRoom, At::NoRoom),
        (Trouble::NoNumber, At::NoNumber),
        (Trouble::Full, At::Full),
        (Trouble::NotOpen, At::NotOpen),
        (Trouble::Other, At::Failed),
    ];
    assert!(all.iter().all(|(t, at)| after(t) == *at));
    // Linked already: another code would only add a second one.
    let s = screen(At::NotOpen, &phone());
    assert_eq!((leads(&s), s.code), (vec![Go::Reopen], false));
    let s = screen(At::NoRoom, &phone());
    assert!(s.says[0].plain().contains(&format!(" {MAX_LINKED} ")));
}

/// What "Open Signal" opens is no code of ours, but looks like one.
#[test]
fn opening_signal_gives_no_code_away() {
    assert_eq!(crate::link_code::find(OPENS_LINKED_DEVICES), Some(OPENS_LINKED_DEVICES));
    let key = OPENS_LINKED_DEVICES.split("pub_key=").nth(1).unwrap();
    use base64::Engine as _;
    let key = base64::engine::general_purpose::STANDARD.decode(key).unwrap();
    // Not a simpler one: to the base point (05 09 00…), everybody can read.
    let nobodys = verified_garbage::hashes::sha256::Sha256::digest(b"sigcord: nobody has the key to this");
    assert_eq!((key[0], &key[1..]), (5, &nobodys[..]), "nobody may have the other half of this key");
}

#[test]
fn a_code_that_came_says_to_be_careful() {
    let a = arrived();
    assert!(a.careful.contains("don’t scan it"));
}

/// Beside the old app the way in is the same, after its own first screen.
#[test]
fn the_old_app_brings_its_things_after_linking() {
    let first = |old, f: Facts| screen(At::Welcome, &Facts { old: Some(old), demo: true, ..f });
    for old in [Old::Here, Old::Stopped, Old::Gave] {
        let s = first(old, phone());
        assert_eq!((s.title.as_str(), leads(&s)), ("Welcome back!", vec![to(At::Which), Go::WithoutOld]), "{old:?}");
        assert_eq!(s.people, Some(People::Back));
    }
    // It has to be updated first, and only it can do that.
    assert_eq!(leads(&first(Old::Behind, phone())), [Go::OpenOld, Go::WithoutOld]);
    // The old one itself, with no account: the other one is where to go.
    let s = first(Old::Empty, phone());
    assert!(s.main.is_none() && s.says[0].plain().contains("the new one"), "{s:?}");
    assert!(leads(&first(Old::Here, Facts { stand_in: true, ..phone() })).contains(&Go::StandIn));
    assert!(!leads(&screen(At::Welcome, &phone())).contains(&Go::WithoutOld));
}
