//! The way in, from the first screen to a linked account: which steps there
//! are, their words, and which choice comes first, for every app to draw
//! (docs/design/linking.md). An app keeps only where it is ([`At`]) and what
//! it knows ([`Facts`]), and asks [`screen`] what to draw there.

use crate::independence::INDEPENDENT;
use crate::linking::Trouble;
use crate::{tr, tr_n, word};
use crate::lang::Word;
pub use crate::lang::{Line, Span};
use serde::{Deserialize, Serialize};

pub mod countdown;
pub mod drawings;
pub mod moving;

/// Devices an account may link: Signal's server allows 6, the phone counted
/// (AccountsManager.MAX_DEVICES), and its app says 5
/// (RemoteConfig.maxLinkedDevices, 8.40.2).
pub const MAX_LINKED: u32 = 5;

/// What our "Open Signal" opens: Signal's app answers such a link, scanned
/// or not, with "go to Linked devices", and takes the person there. It never
/// links by it, so this isn't a code anyone waits on, only one of the right
/// shape (the iPhone's app checks that).
///
/// Should some version of Signal link by it after all, it would encrypt the
/// account's keys to this one. So it's a key nobody has the other half of,
/// and anyone can check that: 05, then the SHA-256 of "sigcord: nobody has
/// the key to this". Never a simpler one: what's encrypted to the curve's
/// base point (05 09 00…) or to zeros, everybody can read.
pub const OPENS_LINKED_DEVICES: &str = "sgnl://linkdevice?uuid=sigcord&pub_key=BYbzZs1wF0Q1WSemhcqQ27eMoE5rlDIp3WNAsMRxgz52";

/// Where to get Signal's app, for a phone without it.
pub const GET_SIGNAL: &str = "https://signal.org/install";

/// What's said while something's on its way (the app's own files, a code
/// they asked for, one from Signal that takes its time), before what
/// stopped a button, and what a screen reader calls the picture of a code
/// and the place for it.
pub const MOMENT: Word = word!("Just a moment…");
pub const GETTING_CODE: Word = word!("Getting a new code…");
pub const ASKING: Word = word!("Asking Signal for a code…");
pub const NOT_SHARED: Word = word!("It couldn’t be shared.", in "the code that links a phone");
pub const NOT_OPENED: Word = word!("Signal didn’t open.");
pub const CODE: Word = word!("The code, for the other phone’s camera", in "what a screen reader calls the picture of the code that links a phone");
pub const CODE_COMING: Word = word!("The code is on its way", in "what a screen reader says where the code will be");

/// Where in the way in someone is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum At {
    Welcome,
    /// Which other screen is at hand.
    Which,
    /// A computer with sigcord: the code goes to Note to Self.
    ComputerSend,
    ComputerPoint,
    /// Any other screen: it gets a picture of the code.
    PhotoTake,
    PhotoPoint,
    /// Signal is on another phone, which scans this screen.
    OtherPhone,
    /// Only this phone.
    Only,
    NoSignal,
    /// A computer's own first window.
    Window,
    /// The phone said yes.
    Hello,
    /// Something else happened: what did Signal say?
    Help,
    NotValid,
    Lost,
    RanOut,
    NoRoom,
    /// Signal allows an account without a phone number; we can't link it.
    NoNumber,
    Offline,
    /// This device has no room for sigcord's files.
    Full,
    /// Linked, but the account didn't open here.
    NotOpen,
    /// Something else, which only the debug log has.
    Failed,
}

/// The phone we run on, which has its own Signal app with its own words.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum On {
    Android,
    Ios,
    #[default]
    Computer,
}

/// sigcord's old Android app (docs/design/updates.md, The move), as the
/// first screen finds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Old {
    /// Here too, and can bring everything over.
    Here,
    /// Here too, stopped by an earlier move.
    Stopped,
    /// Here too, but its version can't bring anything over yet.
    Behind,
    /// It handed over its backup already (a version from before linking
    /// came first).
    Gave,
    /// This is the old one, asked by the new one to move, with no account.
    Empty,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Facts {
    pub on: On,
    /// Signal's app is on this phone.
    pub signal: bool,
    /// A tablet: Signal is more likely on the phone beside it.
    pub tablet: bool,
    /// The demo is offered (guild_core::flavour).
    pub demo: bool,
    /// Which way they chose, where the trouble screens go back to.
    pub way: Option<At>,
    /// The account's name, once Signal has told it.
    pub name: Option<String>,
    /// Message history is on its way.
    pub history: bool,
    pub old: Option<Old>,
    /// A test's build, beside an old app running the demo: this one can
    /// stand for an install linked to its account.
    pub stand_in: bool,
}

impl Default for Facts {
    fn default() -> Self {
        Facts { on: On::Computer, signal: true, tablet: false, demo: false, way: None, name: None, history: false, old: None, stand_in: false }
    }
}

/// What a button does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "do")]
pub enum Go {
    To { at: At },
    Demo,
    /// The code, brand new, as text and a picture, to Signal's own sharing;
    /// then on to `at`.
    SendCode { at: At },
    /// The code, brand new, as a picture to anywhere; then on to `at`.
    SharePicture { at: At },
    /// Signal's app, at its linked devices ([`OPENS_LINKED_DEVICES`]);
    /// without it, on to [`At::NoSignal`].
    OpenSignal,
    /// A brand new code, on `at`.
    NewCode { at: At },
    /// Try to reach Signal now.
    TryNow,
    GetSignal { url: String },
    /// Into the app.
    Enter,
    /// Linked, but not open: open the account once more.
    Reopen,
    /// The old app, to let it update.
    OpenOld,
    /// The first screen as if the old app weren't here.
    WithoutOld,
    /// See [`Facts::stand_in`].
    StandIn,
}

/// One of the little line drawings, by name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Icon {
    Computer,
    Screens,
    Phones,
    Phone,
    NoConnection,
    Clock,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Choice {
    pub icon: Option<Icon>,
    pub title: String,
    pub line: String,
    pub go: Go,
    /// The one to try first.
    pub first: bool,
}

/// What Signal's screen looks like at a step, and where to tap.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Tap {
    Continue,
    Settings,
    LinkNew,
    Point,
    History,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Step {
    /// A drawing beside it.
    pub tap: Option<Tap>,
    pub line: Line,
    /// All of it in one sentence, for a screen reader.
    pub aloud: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Button {
    pub label: String,
    pub go: Go,
}

/// Who's in the speech bubble (the apps' assets/entry/).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum People {
    Friends,
    /// One of them, with others, for who was here before.
    Back,
}

/// The picture that moves ([`moving::scene`]), and where in it they are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Moving {
    pub scene: moving::Name,
    /// It plays from this phase on: the ones before are done.
    pub from: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Screen {
    pub at: At,
    /// Where back goes; none on the first screens, which back leaves.
    pub back: Option<At>,
    /// Where it goes on by itself, once what's in the way is gone.
    pub then: Option<At>,
    /// The drawn people (only the first screen).
    pub people: Option<People>,
    pub moving: Option<Moving>,
    pub icon: Option<Icon>,
    pub title: String,
    pub says: Vec<Line>,
    /// The code to scan, drawn here.
    pub code: bool,
    pub choices: Vec<Choice>,
    pub steps: Vec<Step>,
    pub note: Option<Line>,
    /// How long the code has left, over the buttons ([`countdown`]).
    pub left: bool,
    /// Small, over the buttons.
    pub small: Option<String>,
    pub main: Option<Button>,
    /// As big, but plain.
    pub other: Option<Button>,
    /// Only words.
    pub link: Option<Button>,
    /// Smallest, at the very bottom.
    pub fine: Option<String>,
}

const TITLE: Word = word!("A home for your group");
const WHAT: Word = word!("Channels, calls and events with your friends, over the Signal account you already have.");
const LOOK_AROUND: Word = word!("Just look around, no account needed");
const SOMETHING_ELSE: Word = word!("Something else happened", in "a button: what Signal said wasn't what we expect");
const FRESH: Word = word!("Start fresh instead", in "a button: to set sigcord up without the old app's servers and history");
/// Both of Signal's apps warn about codes that "don't come directly from
/// Signal" before going on. Better that people hear it from us first.
const WARNS: Word = word!("Signal opens, and warns about codes that don’t come from Signal. This one is sigcord’s, from the phone in your hand:");
const CHANGES: Word = word!("It changes by itself now and then. That’s fine.", in "the code to scan");

fn button(label: &str, go: Go) -> Option<Button> {
    Some(Button { label: label.into(), go })
}

fn to(at: At) -> Go {
    Go::To { at }
}

fn choice(icon: impl Into<Option<Icon>>, title: &str, line: &str, go: Go) -> Choice {
    Choice { icon: icon.into(), title: title.into(), line: line.into(), go, first: false }
}

/// Numbered for a screen reader, which hears each as one sentence.
fn steps(l: Vec<(Option<Tap>, String)>) -> Vec<Step> {
    let of = l.len();
    l.into_iter()
        .enumerate()
        .map(|(i, (tap, s))| {
            let line = Line::of(&s);
            let said = crate::lang::ended(&line.plain());
            Step { tap, aloud: tr!("Step {step} of {of}: {said}", step = i + 1), line }
        })
        .collect()
}

/// In Signal, from `start`, as the phone's own Signal names things (`on`:
/// Signal's phone; a computer: we can't know). `point_at`: the step that
/// says where the camera goes.
fn taps(on: On, here: bool, point_at: &str) -> Vec<Step> {
    let start = match (here, on) {
        (true, On::Ios) => (Some(Tap::Continue), tr!("Signal asks first: tap **Linked Devices**", in "a step in Signal's own app; in bold, its button as it has it in your language")),
        (true, _) => (Some(Tap::Continue), tr!("Signal asks first: tap **Continue**", in "a step in Signal's own app; in bold, its button as it has it in your language")),
        (false, _) => (Some(Tap::Settings), tr!("**Settings**, then **Linked devices**", in "a step in Signal's own app; in bold, its button as it has it in your language")),
    };
    // Its iPhone app writes English's capitals, and its Android app doesn't.
    let link_new = match on {
        On::Ios => tr!("Tap **Link a New Device**, then unlock", in "a step in Signal's own app; in bold, its button as it has it in your language"),
        _ => tr!("Tap **Link a new device**, then unlock", in "a step in Signal's own app; in bold, its button as it has it in your language"),
    };
    let history = tr!("**Transfer** brings your old messages too", in "a step in Signal's own app; in bold, its button as it has it in your language");
    steps(vec![(start.0, start.1.into()), (Some(Tap::LinkNew), link_new.into()), (Some(Tap::Point), point_at.into()), (Some(Tap::History), history.into())])
}

/// What to draw at `at`.
pub fn screen(at: At, f: &Facts) -> Screen {
    let way = f.way.unwrap_or(if f.on == On::Computer { At::Window } else { At::Which });
    let mut s = Screen {
        at,
        back: None,
        then: None,
        people: None,
        moving: None,
        icon: None,
        title: String::new(),
        says: vec![],
        code: false,
        choices: vec![],
        steps: vec![],
        note: None,
        left: false,
        small: None,
        main: None,
        other: None,
        link: None,
        fine: None,
    };
    let title = |s: &mut Screen, t: &str| s.title = t.into();
    let says = |s: &mut Screen, l: &[&str]| s.says = l.iter().map(|l| Line::of(l)).collect();
    match at {
        At::Welcome => {
            s.people = Some(People::Friends);
            title(&mut s, TITLE.text());
            says(&mut s, &[WHAT.text()]);
            s.main = button(tr!("Start with Signal", in "a button: to link sigcord to a Signal account"), to(At::Which));
            s.link = if f.demo { button(LOOK_AROUND.text(), Go::Demo) } else { None };
            s.fine = Some(INDEPENDENT.text().into());
            if let Some(old) = f.old {
                moving_in(&mut s, old, f.stand_in);
            }
        }
        At::Window => {
            s.people = Some(People::Friends);
            s.moving = Some(Moving { scene: moving::Name::Desktop, from: 0 });
            title(&mut s, TITLE.text());
            says(&mut s, &[WHAT.text(), tr!("On your phone, open **Signal**:", in "over the steps to take")]);
            s.code = true;
            s.steps = taps(On::Computer, false, tr!("Point it at the code", in "a step: where Signal's camera goes"));
            s.small = Some(CHANGES.text().into());
            s.other = if f.demo { button(LOOK_AROUND.text(), Go::Demo) } else { None };
            s.link = button(SOMETHING_ELSE.text(), to(At::Help));
            s.fine = Some(INDEPENDENT.text().into());
        }
        At::Which => {
            s.back = Some(At::Welcome);
            title(&mut s, tr!("Which other screen do you have here?"));
            says(&mut s, &[tr!("Signal adds an app by pointing its camera at a code. Your phone can’t look at its own screen, so the code goes on another one for a minute.")]);
            s.choices = choices(f);
        }
        At::ComputerSend => {
            s.back = Some(At::Which);
            s.moving = Some(Moving { scene: moving::Name::Computer, from: 0 });
            title(&mut s, tr!("Send yourself the code"));
            s.steps = steps(vec![
                (None, tr!("Tap the button: Signal opens. Pick **Note to Self** and send.", in "a step; Note to Self is what Signal calls your chat with yourself").into()),
                (None, tr!("sigcord on your computer shows the code, nice and big.").into()),
                (None, tr!("Come back here for the last step.").into()),
            ]);
            s.small = Some(tr!("No sigcord there? Signal on the computer shows it as a picture.").into());
            s.main = button(tr!("Send it to Note to Self", in "a button: sends the code; Note to Self is what Signal calls your chat with yourself"), Go::SendCode { at: At::ComputerPoint });
        }
        At::ComputerPoint => {
            s.back = Some(At::ComputerSend);
            s.moving = Some(Moving { scene: moving::Name::Computer, from: 1 });
            title(&mut s, tr!("Now show it to Signal", in "a heading: the code, to Signal's camera"));
            says(&mut s, &[WARNS.text()]);
            s.steps = taps(f.on, true, tr!("Point it at your computer", in "a step: where Signal's camera goes"));
            s.left = true;
            s.main = button(tr!("Open Signal", in "a button: opens Signal's app"), Go::OpenSignal);
            s.link = button(SOMETHING_ELSE.text(), to(At::Help));
        }
        At::PhotoTake => {
            s.back = Some(At::Which);
            title(&mut s, tr!("Take a photo of this code"));
            // Scanned with a friend's Signal, it would link their account.
            says(&mut s, &[tr!("Use the other phone’s or tablet’s **camera app**, not its Signal, and get all of the code in the picture.")]);
            s.code = true;
            s.moving = Some(Moving { scene: moving::Name::Photo, from: 0 });
            s.main = button(tr!("I have the photo", in "a button: of the code"), to(At::PhotoPoint));
            s.link = button(tr!("Send it as a picture instead"), Go::SharePicture { at: At::PhotoPoint });
        }
        At::PhotoPoint => {
            s.back = Some(At::PhotoTake);
            s.moving = Some(Moving { scene: moving::Name::Photo, from: 1 });
            title(&mut s, tr!("Now show Signal the picture"));
            says(&mut s, &[WARNS.text()]);
            s.steps = taps(f.on, true, tr!("Point it at the picture", in "a step: where Signal's camera goes"));
            s.left = true;
            s.main = button(tr!("Open Signal", in "a button: opens Signal's app"), Go::OpenSignal);
            s.link = button(SOMETHING_ELSE.text(), to(At::Help));
        }
        At::OtherPhone => {
            s.back = Some(At::Which);
            title(&mut s, tr!("Point the other phone here"));
            s.code = true;
            s.moving = Some(Moving { scene: moving::Name::OtherPhone, from: 0 });
            s.small = Some(CHANGES.text().into());
            says(&mut s, &[tr!("There, open **Signal**:", in "on the other phone: over the steps to take")]);
            s.steps = taps(On::Computer, false, tr!("Point it at this code", in "a step: where Signal's camera goes"));
            s.link = button(SOMETHING_ELSE.text(), to(At::Help));
        }
        At::Only => {
            s.back = Some(At::Which);
            s.icon = Some(Icon::Phone);
            title(&mut s, tr!("You’ll need a second screen, just for a minute"));
            says(
                &mut s,
                &[
                    tr!("Signal only adds an app when its own camera sees the code, and a camera can’t see the phone it’s in."),
                    tr!("That rule is there for you: nobody can add their app to your account with a link you tap."),
                ],
            );
            s.note = Some(Line::of(
                tr!("**Good helpers:** a friend’s phone or a tablet takes a photo of the code. A computer can show it too, if you send it the picture. The code stops working by itself after a minute and a half."),
            ));
            s.main = button(tr!("Somebody’s here to help"), to(At::PhotoTake));
            s.link = if f.demo { button(tr!("Look around until then"), Go::Demo) } else { None };
        }
        At::NoSignal => {
            s.back = Some(way);
            s.icon = Some(Icon::Phones);
            title(&mut s, tr!("Signal isn’t on this phone"));
            says(&mut s, &[tr!("sigcord joins the Signal account you have. If Signal is on another phone, that one can scan the code from this screen."), tr!("New to Signal? Get its app and set it up first, then come back.")]);
            s.main = button(tr!("It’s on another phone", in "a button: Signal is"), to(At::OtherPhone));
            s.link = button(tr!("Get Signal", in "a button: where to get Signal's app"), Go::GetSignal { url: GET_SIGNAL.into() });
        }
        At::Hello => {
            s.title = match f.name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
                Some(n) => tr!("Hello, {name}!", name = n),
                None => tr!("You’re in!", in "a heading: sigcord is linked to their account").into(),
            };
            says(&mut s, &[if f.history { tr!("Your chats and old messages are on their way. Leave Signal open on your phone until they’ve come.") } else { tr!("Your chats are on their way. New messages come to Signal and to sigcord.") }]);
            s.main = button(tr!("Take me in", in "a button: opens the app"), Go::Enter);
        }
        At::Full => {
            s.back = Some(way);
            s.icon = Some(Icon::Phone);
            title(&mut s, if f.on == On::Computer { tr!("This computer is full") } else { tr!("This phone is full") });
            says(&mut s, &[tr!("sigcord had no room to save its files here. Make some, then try again.")]);
            s.main = button(tr!("Try again", in "a button"), Go::NewCode { at: again(way) });
        }
        At::NotOpen => {
            s.icon = Some(Icon::Clock);
            title(&mut s, tr!("Almost there", in "a heading: linked, but not open yet"));
            let (what, again) = if f.on == On::Computer {
                (
                    tr!("Signal has added this computer, but sigcord couldn’t open your account here. There’s no need to link it again."),
                    tr!("**If it stays like this:** quit sigcord and open it again. The debug log knows what went wrong."),
                )
            } else {
                (
                    tr!("Signal has added this phone, but sigcord couldn’t open your account here. There’s no need to link it again."),
                    tr!("**If it stays like this:** close sigcord and open it again. The debug log knows what went wrong."),
                )
            };
            says(&mut s, &[what]);
            s.note = Some(Line::of(again));
            s.main = button(tr!("Try again", in "a button"), Go::Reopen);
        }
        At::Help => {
            s.back = Some(way);
            title(&mut s, tr!("What did Signal say?"));
            s.choices = vec![
                choice(None, tr!("“Network error”, or “Couldn’t link device”", in "what Signal's app says, in quotes: as it says it in your language"), tr!("Usually the code had run out: get a new one"), to(At::RanOut)),
                choice(None, tr!("“Too many devices”, or “You can only have…”", in "what Signal's app says, in quotes: as it says it in your language"), tr!("Make room for one more", in "linked devices"), to(At::NoRoom)),
                choice(None, tr!("“This QR code is not valid”", in "what Signal's app says, in quotes: as it says it in your language"), tr!("It saw another code, or not all of it"), to(At::NotValid)),
                choice(None, tr!("Only a warning, no camera", in "what Signal showed"), tr!("The camera is two taps further"), to(At::Lost)),
                choice(None, tr!("Nothing: I’m lost in Signal"), tr!("Where to tap, with pictures"), to(At::Lost)),
            ];
        }
        At::NotValid => {
            s.back = Some(At::Help);
            s.icon = Some(Icon::Screens);
            title(&mut s, tr!("Signal saw something else"));
            says(&mut s, &[tr!("It wants the whole code, sharp and flat: the three big corners all in the picture, nothing shining on it, and no other code beside it.")]);
            s.main = button(tr!("Show me the code again", in "a button"), Go::NewCode { at: again(way) });
            s.link = another_way(f);
        }
        At::Lost => {
            s.back = Some(At::Help);
            title(&mut s, tr!("Where to tap in Signal"));
            let here = matches!(way, At::ComputerPoint | At::PhotoPoint);
            s.steps = taps(if here { f.on } else { On::Computer }, here, tr!("Point it at the code", in "a step: where Signal's camera goes"));
            s.note = Some(Line::of(tr!("It asks for your phone’s own lock, not a Signal PIN.")));
            s.main = if here { button(tr!("Open Signal", in "a button: opens Signal's app"), Go::OpenSignal) } else { button(tr!("Back to the code", in "a button"), to(way)) };
        }
        At::RanOut => {
            s.back = Some(way);
            s.icon = Some(Icon::Clock);
            title(&mut s, tr!("That code ran out"));
            says(&mut s, &[tr!("No harm done. Signal gives each one a minute and a half, and nobody can use it after that. (Signal may call it a “network error”.)")]);
            if way == At::PhotoPoint || way == At::ComputerPoint {
                s.note = Some(Line::of(tr!("**To be quicker:** keep the other screen lit and near you, then tap Open Signal as soon as the code is on it.")));
            }
            s.main = button(tr!("Show me a new one", in "a button: a new code"), Go::NewCode { at: again(way) });
            s.link = another_way(f);
        }
        At::NoRoom => {
            s.back = Some(At::Help);
            s.icon = Some(Icon::Screens);
            title(&mut s, tr!("Signal has no room left"));
            says(&mut s, &[&tr_n!(most = MAX_LINKED, "An account can have {most} linked devices, and yours has them all.")]);
            let here = f.on != On::Computer && f.signal && way != At::OtherPhone;
            let first = match (here, f.on) {
                (true, On::Ios) => tr!("Open Signal and tap **Linked Devices**: there they are.", in "a step in Signal's own app; in bold, its button as it has it in your language"),
                (true, _) => tr!("Open Signal and tap **Continue**: there they are.", in "a step in Signal's own app; in bold, its button as it has it in your language"),
                (false, _) => tr!("In Signal on your phone, open **Settings**, then **Linked devices**.", in "a step in Signal's own app; in bold, its button as it has it in your language"),
            };
            s.steps = steps(vec![(None, first.into()), (None, tr!("Remove one you don’t use any more.", in "a step: a linked device").into()), (None, tr!("Come back for a new code.").into())]);
            s.main = if here { button(tr!("Open Signal", in "a button: opens Signal's app"), Go::OpenSignal) } else { button(tr!("Done, show me a new code", in "a button"), Go::NewCode { at: again(way) }) };
            s.link = if here { button(tr!("Done, show me a new code", in "a button"), Go::NewCode { at: again(way) }) } else { None };
        }
        At::NoNumber => {
            s.back = Some(way);
            s.icon = Some(Icon::Phone);
            title(&mut s, tr!("This account has no phone number"));
            says(&mut s, &[tr!("sigcord can’t be added to one like that yet. Nothing has changed in your Signal.")]);
            s.note = Some(Line::of(tr!("**With another Signal account:** it works as long as that one has a phone number. Get a new code for it.")));
            s.main = button(tr!("Show me a new one", in "a button: a new code"), Go::NewCode { at: again(way) });
        }
        At::Offline => {
            s.back = Some(if way == At::Window { At::Window } else { At::Which });
            s.then = Some(again(way));
            s.icon = Some(Icon::NoConnection);
            title(&mut s, tr!("Can’t reach Signal"));
            says(
                &mut s,
                &[if f.on == On::Computer {
                    tr!("The code comes from Signal, so this computer has to be online. sigcord keeps trying and goes on by itself.")
                } else {
                    tr!("The code comes from Signal, so this phone has to be online. sigcord keeps trying and goes on by itself.")
                }],
            );
            s.note = Some(Line::of(if f.on == On::Computer {
                tr!("Is this computer online? Some work and school networks don’t let Signal through: try another one there.")
            } else {
                tr!("Is Wi-Fi or mobile data on? Some work and school networks don’t let Signal through: try mobile data there.")
            }));
            s.other = button(tr!("Try now", in "a button: to reach Signal"), Go::TryNow);
        }
        At::Failed => {
            s.back = Some(way);
            s.icon = Some(Icon::Screens);
            title(&mut s, tr!("That didn’t work"));
            says(&mut s, &[tr!("Nothing was lost. Try once more with a new code.")]);
            s.note = Some(Line::of(tr!("**If it stays like this:** the debug log knows what went wrong.")));
            s.main = button(tr!("Show me a new one", in "a button: a new code"), Go::NewCode { at: again(way) });
            s.link = another_way(f);
        }
    }
    s
}

/// The first screen, with something to bring over (or nothing) from the old
/// app. Linking comes first: from then on Signal keeps what comes for this
/// one, so nothing is missed however long the rest takes.
fn moving_in(s: &mut Screen, old: Old, stand_in: bool) {
    let (title, says, main): (_, &[&str], _) = match old {
        Old::Here => (
            tr!("Welcome back!", in "a heading: to somebody who had the old app"),
            &[tr!("Your old sigcord is on this phone. Add this one to your Signal account first, then the old one brings your servers, settings and history over."), tr!("It keeps working until that’s done.")],
            button(tr!("Bring everything over", in "a button: from the old app"), to(At::Which)),
        ),
        Old::Stopped => (
            tr!("Welcome back!", in "a heading: to somebody who had the old app"),
            &[tr!("Your old sigcord stopped when you moved before, and still has your servers, settings and history. Add this one to your Signal account first, then bring them over.")],
            button(tr!("Bring everything over", in "a button: from the old app"), to(At::Which)),
        ),
        Old::Behind => (
            tr!("Welcome back!", in "a heading: to somebody who had the old app"),
            &[tr!("Your old sigcord is on this phone, and can bring your servers, settings and history over once it’s up to date. Open it, let it update, then come back here.")],
            button(tr!("Open the old sigcord"), Go::OpenOld),
        ),
        Old::Gave => (
            tr!("Welcome back!", in "a heading: to somebody who had the old app"),
            &[tr!("Your servers, settings and history from the old sigcord are here. Add this one to your Signal account, and they can go in straight after.")],
            button(tr!("Start with Signal", in "a button: to link sigcord to a Signal account"), to(At::Which)),
        ),
        Old::Empty => (tr!("There’s nothing to move here"), &[tr!("This is the old sigcord, and it has no account. Set the new one up by itself, then uninstall this one.")], None),
    };
    s.people = Some(if old == Old::Empty { People::Friends } else { People::Back });
    s.title = title.into();
    s.says = says.iter().map(|l| Line::of(l)).collect();
    s.main = main;
    s.link = if old == Old::Empty { button(tr!("Use this one after all", in "a button: the old app"), Go::WithoutOld) } else { button(FRESH.text(), Go::WithoutOld) };
    if stand_in {
        s.other = button(tr!("Link to its demo account"), Go::StandIn);
    }
}

/// Where a new code is needed for `way`: a photo of the last one is no good.
fn again(way: At) -> At {
    match way {
        At::ComputerPoint => At::ComputerSend,
        At::PhotoPoint => At::PhotoTake,
        other => other,
    }
}

fn another_way(f: &Facts) -> Option<Button> {
    if f.on == On::Computer {
        return None;
    }
    button(tr!("Try another way", in "a button: to link sigcord"), to(At::Which))
}

/// Which other screen: what's likeliest to work first. Without Signal on
/// this phone only one of them can.
fn choices(f: &Facts) -> Vec<Choice> {
    let computer = choice(Icon::Computer, tr!("A computer with sigcord"), tr!("Easiest: the code pops up there"), to(At::ComputerSend));
    let photo = choice(Icon::Screens, tr!("Any other phone or screen"), tr!("Yours or a friend’s: it takes a photo of the code"), to(At::PhotoTake));
    let other = choice(Icon::Phones, tr!("My Signal is on another phone"), tr!("Then that one can scan this screen"), to(At::OtherPhone));
    let only = choice(Icon::Phone, tr!("Only this phone", in "which other screen they have: none"), tr!("What you can do", in "when this phone is all they have"), to(At::Only));
    let mut l = if !f.signal {
        vec![other, choice(Icon::Phone, tr!("I don’t have Signal yet"), tr!("Where to get it", in "Signal's app"), to(At::NoSignal))]
    } else if f.tablet {
        vec![other, computer, photo, only]
    } else {
        vec![computer, photo, other, only]
    };
    l[0].first = true;
    l
}

/// Where linking's end leaves them, or what's in the way.
pub fn after(t: &Trouble) -> At {
    match t {
        Trouble::RanOut => At::RanOut,
        Trouble::Offline => At::Offline,
        Trouble::NoRoom => At::NoRoom,
        Trouble::NoNumber => At::NoNumber,
        Trouble::Full => At::Full,
        Trouble::NotOpen => At::NotOpen,
        Trouble::Other => At::Failed,
    }
}

/// A code someone sent to Note to Self has come, and is drawn large over
/// everything (only what `link_code::drawable` allows).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Arrived {
    pub title: String,
    pub says: String,
    pub steps: Vec<Step>,
    /// A code you didn't ask for is how accounts are taken over.
    pub careful: String,
    pub close: String,
    /// The notification, while the window isn't in front.
    pub notice: String,
}

pub fn arrived() -> Arrived {
    Arrived {
        title: tr!("Here’s your code", in "a heading").into(),
        says: tr!("You just sent it to yourself, to add sigcord on your phone.").into(),
        steps: steps(vec![(None, tr!("On the phone, tap **Open Signal** in sigcord, and go on to your linked devices.").into()), (None, tr!("Tap **Link a new device** and point it here.", in "a step in Signal's own app; in bold, its button as it has it in your language").into())]),
        careful: tr!("Didn’t just do this? Then don’t scan it: close this.", in "a code that links a phone to the account").into(),
        close: tr!("Close", in "a button").into(),
        notice: tr!("Your code is here, ready for Signal’s camera.").into(),
    }
}

#[cfg(test)]
mod tests;
