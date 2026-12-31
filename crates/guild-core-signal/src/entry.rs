//! The way in, from the first screen to a linked account: which steps there
//! are, their words, and which choice comes first, for every app to draw
//! (docs/design/linking.md). An app keeps only where it is ([`At`]) and what
//! it knows ([`Facts`]), and asks [`screen`] what to draw there.

use crate::independence::INDEPENDENT;
use crate::linking::Trouble;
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
pub const MOMENT: &str = "Just a moment…";
pub const GETTING_CODE: &str = "Getting a new code…";
pub const ASKING: &str = "Asking Signal for a code…";
pub const NOT_SHARED: &str = "It couldn’t be shared.";
pub const NOT_OPENED: &str = "Signal didn’t open.";
pub const CODE: &str = "The code, for the other phone’s camera";
pub const CODE_COMING: &str = "The code is on its way";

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

/// Words, with some of them bold.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Line(pub Vec<Span>);

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Span {
    pub text: String,
    pub bold: bool,
}

impl Line {
    /// `**bold**`, and nothing else.
    fn of(s: &str) -> Line {
        Line(s.split("**").enumerate().filter(|(_, t)| !t.is_empty()).map(|(i, t)| Span { text: t.into(), bold: i % 2 == 1 }).collect())
    }

    pub fn plain(&self) -> String {
        self.0.iter().map(|s| s.text.as_str()).collect()
    }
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

const TITLE: &str = "A home for your group";
const WHAT: &str = "Channels, calls and events with your friends, over the Signal account you already have.";
const LOOK_AROUND: &str = "Just look around, no account needed";
const SOMETHING_ELSE: &str = "Something else happened";
const FRESH: &str = "Start fresh instead";
/// Both of Signal's apps warn about codes that "don't come directly from
/// Signal" before going on. Better that people hear it from us first.
const WARNS: &str = "Signal opens, and warns about codes that don’t come from Signal. This one is sigcord’s, from the phone in your hand:";
const CHANGES: &str = "It changes by itself now and then. That’s fine.";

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
            let said = line.plain();
            Step { tap, aloud: format!("Step {} of {of}: {}{}", i + 1, said, if said.ends_with(['.', '!']) { "" } else { "." }), line }
        })
        .collect()
}

/// In Signal, from `start`, as the phone's own Signal names things (`on`:
/// Signal's phone; a computer: we can't know).
fn taps(on: On, here: bool, point_at: &str) -> Vec<Step> {
    let link_new = if on == On::Ios { "Link a New Device" } else { "Link a new device" };
    let start = match (here, on) {
        (true, On::Ios) => (Some(Tap::Continue), "Signal asks first: tap **Linked Devices**".to_string()),
        (true, _) => (Some(Tap::Continue), "Signal asks first: tap **Continue**".to_string()),
        (false, _) => (Some(Tap::Settings), "**Settings**, then **Linked devices**".to_string()),
    };
    steps(vec![
        start,
        (Some(Tap::LinkNew), format!("Tap **{link_new}**, then unlock")),
        (Some(Tap::Point), format!("Point it at {point_at}")),
        (Some(Tap::History), "**Transfer** brings your old messages too".into()),
    ])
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
            title(&mut s, TITLE);
            says(&mut s, &[WHAT]);
            s.main = button("Start with Signal", to(At::Which));
            s.link = if f.demo { button(LOOK_AROUND, Go::Demo) } else { None };
            s.fine = Some(INDEPENDENT.into());
            if let Some(old) = f.old {
                moving_in(&mut s, old, f.stand_in);
            }
        }
        At::Window => {
            s.people = Some(People::Friends);
            s.moving = Some(Moving { scene: moving::Name::Desktop, from: 0 });
            title(&mut s, TITLE);
            says(&mut s, &[WHAT, "On your phone, open **Signal**:"]);
            s.code = true;
            s.steps = taps(On::Computer, false, "the code");
            s.small = Some(CHANGES.into());
            s.other = if f.demo { button(LOOK_AROUND, Go::Demo) } else { None };
            s.link = button(SOMETHING_ELSE, to(At::Help));
            s.fine = Some(INDEPENDENT.into());
        }
        At::Which => {
            s.back = Some(At::Welcome);
            title(&mut s, "Which other screen do you have here?");
            says(&mut s, &["Signal adds an app by pointing its camera at a code. Your phone can’t look at its own screen, so the code goes on another one for a minute."]);
            s.choices = choices(f);
        }
        At::ComputerSend => {
            s.back = Some(At::Which);
            s.moving = Some(Moving { scene: moving::Name::Computer, from: 0 });
            title(&mut s, "Send yourself the code");
            s.steps = steps(vec![
                (None, "Tap the button: Signal opens. Pick **Note to Self** and send.".into()),
                (None, "sigcord on your computer shows the code, nice and big.".into()),
                (None, "Come back here for the last step.".into()),
            ]);
            s.small = Some("No sigcord there? Signal on the computer shows it as a picture.".into());
            s.main = button("Send it to Note to Self", Go::SendCode { at: At::ComputerPoint });
        }
        At::ComputerPoint => {
            s.back = Some(At::ComputerSend);
            s.moving = Some(Moving { scene: moving::Name::Computer, from: 1 });
            title(&mut s, "Now show it to Signal");
            says(&mut s, &[WARNS]);
            s.steps = taps(f.on, true, "your computer");
            s.left = true;
            s.main = button("Open Signal", Go::OpenSignal);
            s.link = button(SOMETHING_ELSE, to(At::Help));
        }
        At::PhotoTake => {
            s.back = Some(At::Which);
            title(&mut s, "Take a photo of this code");
            // Scanned with a friend's Signal, it would link their account.
            says(&mut s, &["Use the other phone’s or tablet’s **camera app**, not its Signal, and get all of the code in the picture."]);
            s.code = true;
            s.moving = Some(Moving { scene: moving::Name::Photo, from: 0 });
            s.main = button("I have the photo", to(At::PhotoPoint));
            s.link = button("Send it as a picture instead", Go::SharePicture { at: At::PhotoPoint });
        }
        At::PhotoPoint => {
            s.back = Some(At::PhotoTake);
            s.moving = Some(Moving { scene: moving::Name::Photo, from: 1 });
            title(&mut s, "Now show Signal the picture");
            says(&mut s, &[WARNS]);
            s.steps = taps(f.on, true, "the picture");
            s.left = true;
            s.main = button("Open Signal", Go::OpenSignal);
            s.link = button(SOMETHING_ELSE, to(At::Help));
        }
        At::OtherPhone => {
            s.back = Some(At::Which);
            title(&mut s, "Point the other phone here");
            s.code = true;
            s.moving = Some(Moving { scene: moving::Name::OtherPhone, from: 0 });
            s.small = Some(CHANGES.into());
            says(&mut s, &["There, open **Signal**:"]);
            s.steps = taps(On::Computer, false, "this code");
            s.link = button(SOMETHING_ELSE, to(At::Help));
        }
        At::Only => {
            s.back = Some(At::Which);
            s.icon = Some(Icon::Phone);
            title(&mut s, "You’ll need a second screen, just for a minute");
            says(
                &mut s,
                &[
                    "Signal only adds an app when its own camera sees the code, and a camera can’t see the phone it’s in.",
                    "That rule is there for you: nobody can add their app to your account with a link you tap.",
                ],
            );
            s.note = Some(Line::of(
                "**Good helpers:** a friend’s phone or a tablet takes a photo of the code. A computer can show it too, if you send it the picture. The code stops working by itself after a minute and a half.",
            ));
            s.main = button("Somebody’s here to help", to(At::PhotoTake));
            s.link = if f.demo { button("Look around until then", Go::Demo) } else { None };
        }
        At::NoSignal => {
            s.back = Some(way);
            s.icon = Some(Icon::Phones);
            title(&mut s, "Signal isn’t on this phone");
            says(&mut s, &["sigcord joins the Signal account you have. If Signal is on another phone, that one can scan the code from this screen.", "New to Signal? Get its app and set it up first, then come back."]);
            s.main = button("It’s on another phone", to(At::OtherPhone));
            s.link = button("Get Signal", Go::GetSignal { url: GET_SIGNAL.into() });
        }
        At::Hello => {
            s.title = match f.name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
                Some(n) => format!("Hello, {n}!"),
                None => "You’re in!".into(),
            };
            says(&mut s, &[if f.history { "Your chats and old messages are on their way. Leave Signal open on your phone until they’ve come." } else { "Your chats are on their way. New messages come to Signal and to sigcord." }]);
            s.main = button("Take me in", Go::Enter);
        }
        At::Full => {
            s.back = Some(way);
            s.icon = Some(Icon::Phone);
            title(&mut s, if f.on == On::Computer { "This computer is full" } else { "This phone is full" });
            says(&mut s, &["sigcord had no room to save its files here. Make some, then try again."]);
            s.main = button("Try again", Go::NewCode { at: again(way) });
        }
        At::NotOpen => {
            s.icon = Some(Icon::Clock);
            title(&mut s, "Almost there");
            let (this, end) = if f.on == On::Computer { ("computer", "quit sigcord and open it again") } else { ("phone", "close sigcord and open it again") };
            says(&mut s, &[&format!("Signal has added this {this}, but sigcord couldn’t open your account here. There’s no need to link it again.")]);
            s.note = Some(Line::of(&format!("**If it stays like this:** {end}. The debug log knows what went wrong.")));
            s.main = button("Try again", Go::Reopen);
        }
        At::Help => {
            s.back = Some(way);
            title(&mut s, "What did Signal say?");
            s.choices = vec![
                choice(None, "“Network error”, or “Couldn’t link device”", "Usually the code had run out: get a new one", to(At::RanOut)),
                choice(None, "“Too many devices”, or “You can only have…”", "Make room for one more", to(At::NoRoom)),
                choice(None, "“This QR code is not valid”", "It saw another code, or not all of it", to(At::NotValid)),
                choice(None, "Only a warning, no camera", "The camera is two taps further", to(At::Lost)),
                choice(None, "Nothing: I’m lost in Signal", "Where to tap, with pictures", to(At::Lost)),
            ];
        }
        At::NotValid => {
            s.back = Some(At::Help);
            s.icon = Some(Icon::Screens);
            title(&mut s, "Signal saw something else");
            says(&mut s, &["It wants the whole code, sharp and flat: the three big corners all in the picture, nothing shining on it, and no other code beside it."]);
            s.main = button("Show me the code again", Go::NewCode { at: again(way) });
            s.link = another_way(f);
        }
        At::Lost => {
            s.back = Some(At::Help);
            title(&mut s, "Where to tap in Signal");
            let here = matches!(way, At::ComputerPoint | At::PhotoPoint);
            s.steps = taps(if here { f.on } else { On::Computer }, here, "the code");
            s.note = Some(Line::of("It asks for your phone’s own lock, not a Signal PIN."));
            s.main = if here { button("Open Signal", Go::OpenSignal) } else { button("Back to the code", to(way)) };
        }
        At::RanOut => {
            s.back = Some(way);
            s.icon = Some(Icon::Clock);
            title(&mut s, "That code ran out");
            says(&mut s, &["No harm done. Signal gives each one a minute and a half, and nobody can use it after that. (Signal may call it a “network error”.)"]);
            if way == At::PhotoPoint || way == At::ComputerPoint {
                s.note = Some(Line::of("**To be quicker:** keep the other screen lit and near you, then tap Open Signal as soon as the code is on it."));
            }
            s.main = button("Show me a new one", Go::NewCode { at: again(way) });
            s.link = another_way(f);
        }
        At::NoRoom => {
            s.back = Some(At::Help);
            s.icon = Some(Icon::Screens);
            title(&mut s, "Signal has no room left");
            says(&mut s, &[&format!("An account can have {MAX_LINKED} linked devices, and yours has them all.")]);
            let here = f.on != On::Computer && f.signal && way != At::OtherPhone;
            let first = match (here, f.on) {
                (true, On::Ios) => "Open Signal and tap **Linked Devices**: there they are.",
                (true, _) => "Open Signal and tap **Continue**: there they are.",
                (false, _) => "In Signal on your phone, open **Settings**, then **Linked devices**.",
            };
            s.steps = steps(vec![(None, first.into()), (None, "Remove one you don’t use any more.".into()), (None, "Come back for a new code.".into())]);
            s.main = if here { button("Open Signal", Go::OpenSignal) } else { button("Done, show me a new code", Go::NewCode { at: again(way) }) };
            s.link = if here { button("Done, show me a new code", Go::NewCode { at: again(way) }) } else { None };
        }
        At::Offline => {
            s.back = Some(if way == At::Window { At::Window } else { At::Which });
            s.then = Some(again(way));
            s.icon = Some(Icon::NoConnection);
            title(&mut s, "Can’t reach Signal");
            let this = if f.on == On::Computer { "computer" } else { "phone" };
            says(&mut s, &[&format!("The code comes from Signal, so this {this} has to be online. sigcord keeps trying and goes on by itself.")]);
            s.note = Some(Line::of(if f.on == On::Computer {
                "Is this computer online? Some work and school networks don’t let Signal through: try another one there."
            } else {
                "Is Wi-Fi or mobile data on? Some work and school networks don’t let Signal through: try mobile data there."
            }));
            s.other = button("Try now", Go::TryNow);
        }
        At::Failed => {
            s.back = Some(way);
            s.icon = Some(Icon::Screens);
            title(&mut s, "That didn’t work");
            says(&mut s, &["Nothing was lost. Try once more with a new code."]);
            s.note = Some(Line::of("**If it stays like this:** the debug log knows what went wrong."));
            s.main = button("Show me a new one", Go::NewCode { at: again(way) });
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
            "Welcome back!",
            &["Your old sigcord is on this phone. Add this one to your Signal account first, then the old one brings your servers, settings and history over.", "It keeps working until that’s done."],
            button("Bring everything over", to(At::Which)),
        ),
        Old::Stopped => (
            "Welcome back!",
            &["Your old sigcord stopped when you moved before, and still has your servers, settings and history. Add this one to your Signal account first, then bring them over."],
            button("Bring everything over", to(At::Which)),
        ),
        Old::Behind => (
            "Welcome back!",
            &["Your old sigcord is on this phone, and can bring your servers, settings and history over once it’s up to date. Open it, let it update, then come back here."],
            button("Open the old sigcord", Go::OpenOld),
        ),
        Old::Gave => (
            "Welcome back!",
            &["Your servers, settings and history from the old sigcord are here. Add this one to your Signal account, and they can go in straight after."],
            button("Start with Signal", to(At::Which)),
        ),
        Old::Empty => ("There’s nothing to move here", &["This is the old sigcord, and it has no account. Set the new one up by itself, then uninstall this one."], None),
    };
    s.people = Some(if old == Old::Empty { People::Friends } else { People::Back });
    s.title = title.into();
    s.says = says.iter().map(|l| Line::of(l)).collect();
    s.main = main;
    s.link = if old == Old::Empty { button("Use this one after all", Go::WithoutOld) } else { button(FRESH, Go::WithoutOld) };
    if stand_in {
        s.other = button("Link to its demo account", Go::StandIn);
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
    button("Try another way", to(At::Which))
}

/// Which other screen: what's likeliest to work first. Without Signal on
/// this phone only one of them can.
fn choices(f: &Facts) -> Vec<Choice> {
    let computer = choice(Icon::Computer, "A computer with sigcord", "Easiest: the code pops up there", to(At::ComputerSend));
    let photo = choice(Icon::Screens, "Any other phone or screen", "Yours or a friend’s: it takes a photo of the code", to(At::PhotoTake));
    let other = choice(Icon::Phones, "My Signal is on another phone", "Then that one can scan this screen", to(At::OtherPhone));
    let only = choice(Icon::Phone, "Only this phone", "What you can do", to(At::Only));
    let mut l = if !f.signal {
        vec![other, choice(Icon::Phone, "I don’t have Signal yet", "Where to get it", to(At::NoSignal))]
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
        title: "Here’s your code".into(),
        says: "You just sent it to yourself, to add sigcord on your phone.".into(),
        steps: steps(vec![(None, "On the phone, tap **Open Signal** in sigcord, and go on to your linked devices.".into()), (None, "Tap **Link a new device** and point it here.".into())]),
        careful: "Didn’t just do this? Then don’t scan it: close this.".into(),
        close: "Close".into(),
        notice: "Your code is here, ready for Signal’s camera.".into(),
    }
}

#[cfg(test)]
mod tests;
