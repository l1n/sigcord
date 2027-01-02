//! What the signal, files, calls and engine crates say, in another language:
//! with names of no letters, one that's English is a word of ours still
//! bare (chat_words.rs does the same for a chat's).

use guild_core::backend::{BackendError, CallInfo};
use guild_core::calls::links::{self, KeptLink, LinkChange, LinkFail, LinkView};
use guild_core::calls::{words as call_words, CallPhase, GroupCallPhase};
use guild_core::capture::{self, CameraTrouble, ScreenTrouble, ShareChoice};
use guild_core::chat_style::{self, page::Names as StyleNames, Color, Place, Styles};
use guild_core::desktop_os::DesktopOs;
use guild_core::engine::{in_common, reaction_notes, view_once};
use guild_core::entry::{self, At, Facts, Old, On};
use guild_core::ids::{Aci, GroupId, ServerId};
use guild_core::outbox::{SendStage, SendingView};
use guild_core::video_play::{self, Format, Why};
use guild_core::{at_rest, backup_import, clean_media, forward, lang, linking, my_profile, notify_profiles, own_username, photo_quality, report, search, send_offers, server_folders, share_contact, special, stories, voice_note, voice_play};
use serde_json::{json, Value};

/// A name of no letters.
const N: &str = "★";
const NOW: u64 = 1_765_810_800_000;

/// Every text in `v` but what apps and the system go by.
fn texts(v: &Value, out: &mut Vec<String>) {
    const KEYS: [&str; 22] = ["id", "at", "back", "then", "place", "key", "kind", "act", "icon", "go", "do", "does", "tap", "people", "url", "stage", "drawing", "scene", "moving", "what", "paper", "to"];
    match v {
        Value::String(s) => out.push(s.clone()),
        // A line with something bold in it: cut up elsewhere in another language.
        Value::Array(a) if a.first().is_some_and(|s| !s["bold"].is_null()) => out.push(a.iter().filter_map(|s| s["text"].as_str()).collect()),
        Value::Array(a) => a.iter().for_each(|v| texts(v, out)),
        Value::Object(o) => o.iter().filter(|(k, _)| !KEYS.contains(&k.as_str())).for_each(|(_, v)| texts(v, out)),
        _ => {}
    }
}

/// `all`'s texts in English and in the made-up language.
fn check(least: usize, all: fn() -> Vec<Value>) {
    let said = || {
        let mut out = vec![];
        all().iter().for_each(|v| texts(v, &mut out));
        out
    };
    let (english, made) = (said(), lang::with(lang::MADE_UP, said));
    assert!(english.len() == made.len() && english.len() >= least, "{}", english.len());
    // (Signal's name is put in as a server's is: "Search Signal".)
    let bare: std::collections::BTreeSet<_> = made.iter().filter(|s| s.replace("Signal", "").chars().any(|c| c.is_ascii_alphabetic())).collect();
    assert!(bare.is_empty(), "{bare:#?}");
    assert!(english.iter().all(|s| !s.contains('[')), "{english:#?}");
}

#[test]
fn the_way_in() {
    check(900, || {
        use At::*;
        let mut all = vec![json!([linking::SCAN, linking::SETTING_UP]), json!(entry::arrived())];
        for at in [Welcome, Which, ComputerSend, ComputerPoint, PhotoTake, PhotoPoint, OtherPhone, Only, NoSignal, Window, Hello, Help, NotValid, Lost, RanOut, NoRoom, NoNumber, Offline, Full, NotOpen, Failed] {
            for on in [On::Android, On::Ios, On::Computer] {
                let f = Facts { on, signal: true, tablet: false, demo: true, way: Some(ComputerPoint), name: Some(N.into()), history: true, old: None, stand_in: true };
                all.push(json!(entry::screen(at, &f)));
                all.push(json!(entry::screen(at, &Facts { signal: false, way: Some(Window), name: None, history: false, ..f.clone() })));
                all.extend([Old::Here, Old::Stopped, Old::Behind, Old::Gave, Old::Empty].map(|old| json!(entry::screen(at, &Facts { old: Some(old), ..f.clone() }))));
            }
        }
        for name in entry::moving::Name::ALL {
            let s = entry::moving::scene(name, 0);
            all.push(json!([s.describes, s.phases.iter().map(|p| json!(p.says)).collect::<Vec<_>>()]));
        }
        for left in [0, 9_000, 61_000] {
            let l = entry::countdown::left(NOW + left, NOW);
            all.push(json!([l.line, l.aloud]));
        }
        all
    });
}

#[test]
fn what_signal_says() {
    check(200, || {
        let mut all = vec![json!([special::UNKNOWN_CONTACT, server_folders::NESTED, server_folders::GONE, guild_core::outbox::INTERRUPTED, guild_core::outbox::FILE_GONE])];
        all.push(json!(forward::WORDS));
        all.push(json!([forward::picked_line(0), forward::picked_line(1), forward::picked_line(3), forward::sent(&[])]));
        all.push(json!([share_contact::words()]));
        all.push(json!(share_contact::view(&Default::default())));
        all.push(json!([backup_import::WORDS]));
        {
            use backup_import::Refusal::*;
            for r in [NeedsKey { wrong: false }, NeedsKey { wrong: true }, BadKey { len: None }, BadKey { len: Some(12) }, NotABackup, OneSnapshot, OtherAccount, Unfinished, Newer, Damaged, Unreadable, Busy, NoSpace, Cancelled, Interrupted, Unsupported] {
                all.push(json!([r.title(), r.detail()]));
            }
        }
        for e in [BackendError::Forbidden(N.into()), BackendError::NotFound(N.into()), BackendError::Cancelled, BackendError::Unreachable, BackendError::RateLimited { retry_after: None }, BackendError::Conflict] {
            all.push(json!(e.user_text()));
        }
        for state in ["ringing", "missed", "answered", "unanswered", "started"] {
            for (video, outgoing, group, held) in [(false, false, false, false), (true, false, false, true), (false, true, false, false), (true, true, false, false), (false, false, true, false), (false, false, true, true)] {
                let c = CallInfo { id: 1, video, group, outgoing, state: state.into(), held };
                all.push(json!([c.words(NOW, NOW), c.words(NOW + 86_400_000, NOW)]));
            }
        }
        {
            use my_profile::{Field::*, ProfileError::*};
            all.extend([NameMissing, TooLong { field: FirstName, max: 26 }, TooLong { field: LastName, max: 26 }, TooLong { field: About, max: 1 }, Control { field: FirstName }, Control { field: LastName }, Control { field: About }, NotEmoji, PhotoFormat, PhotoTooBig].map(|e| json!(e.to_string())));
        }
        {
            use notify_profiles::*;
            all.push(json!([NO_NAME, NAME_TAKEN, NO_DAYS, GONE, SIGNALS, TOO_MANY, TOO_MUCH]));
        }
        for o in [None, Some(Default::default()), Some(own_username::OwnUsername { name: "★.42".into(), link: None }), Some(own_username::OwnUsername { name: "★.42".into(), link: Some("★".into()) })] {
            all.push(json!(own_username::view(o.as_ref())));
        }
        all.push(json!([photo_quality::TITLE, photo_quality::NOTE, photo_quality::CHOICE]));
        all.extend(photo_quality::Quality::ALL.map(|q| json!([q.name(), q.note()])));
        all.push(json!([report::MINOR_SAFETY, report::SELF_HARM]));
        all.extend(report::Reason::ALL.map(|r| json!(r.label())));
        all.extend(report::Action::ALL.map(|a| json!([a.verb(), a.done_by(N), a.spoken(N)])));
        for (names, official) in [(0, 0), (1, 0), (2, 1), (5, 2)] {
            let names = vec![N.to_string(); names];
            all.push(json!([report::audience_text(&names, N, official, true), report::audience_text(&names, N, official, false)]));
        }
        all.push(json!([report::spam_text(N, 1, false), report::spam_text(N, 3, false), report::spam_text(N, 3, true), report::spam_text(N, 0, false)]));
        all.extend([0, 30_000, 120_000, 7_200_000, 80_000_000].map(|ago| json!(stories::age_label(NOW - ago, NOW))));
        all.extend([stories::TextBg::None, stories::TextBg::Background, stories::TextBg::Inverse].map(|b| json!(b.label())));
        let base = SendingView { stage: SendStage::Uploading, done: 1 << 20, total: 3 << 20, measured: true, can_cancel: true, error: None, verify: false, file_gone: false, posted: false, video: false };
        for s in [base.clone(), SendingView { stage: SendStage::Failed, verify: true, error: Some(N.into()), ..base.clone() }, SendingView { stage: SendStage::Sending, ..base.clone() }, SendingView { video: true, ..base.clone() }, SendingView { stage: SendStage::Preparing, video: true, ..base.clone() }, SendingView { stage: SendStage::Failed, video: true, ..base.clone() }] {
            all.push(json!([s.label(), s.bytes_label(), send_offers::offers(&s)]));
        }
        all
    });
}

#[test]
fn a_special_message() {
    check(40, || {
        use special::{PaymentKind::*, Special::*};
        let (me, ada) = (Aci("me".into()), Aci("ada".into()));
        // Labels Signal has a kind for, kept in English.
        let field = |label: &str| special::ContactField { value: N.into(), label: label.into() };
        let card = special::ContactCard { name: N.into(), numbers: ["Home", "Mobile", "Work", N].map(field).into(), emails: vec![field("Work")], ..Default::default() };
        let mut all = vec![];
        for mine in [true, false] {
            for peer in [None, Some(N.to_string())] {
                let n = special::Names { mine, author_name: N.into(), peer_name: peer, is_me: &|a| a.0 == "me", name_of: &|_| N.into(), number_owner: &|_| None };
                let mut of = vec![GiftBadge, Unsupported, Contact { cards: vec![Default::default(), card.clone()] }];
                for what in [Payment, ActivationRequest, Activated] {
                    of.extend([String::new(), "0.5".into()].map(|amount| special::Special::Payment { what, amount, note: String::new() }));
                }
                for author in [None, Some(me.clone()), Some(ada.clone())] {
                    of.push(StoryReply { author: author.clone(), sent_at: None });
                    of.push(StoryReaction { author, emoji: "🔥".into(), sent_at: None });
                }
                all.extend(of.iter().map(|s| json!(s.view(&n))));
            }
        }
        all
    });
}

#[test]
fn a_chats_colour() {
    check(300, || {
        let (server, chat) = (Place::Server(ServerId(N.into())), Place::Chat(GroupId([7; 32])));
        let mut s = Styles::default();
        let c = s.save_custom(None, chat_style::custom::Draft::default().ramp()).unwrap();
        s.set_color(&server, Some(Color::Custom { id: c.clone() }));
        s.set_color(&chat, Some(Color::Custom { id: c.clone() }));
        let names = StyleNames { me: N, place: N, server: N, hint: N };
        let mut all: Vec<Value> = [vec![Place::All], vec![server.clone(), Place::All], vec![chat, server, Place::All]].iter().map(|chain| json!(s.page(chain, &Default::default(), &names))).collect();
        let d = chat_style::custom::Draft::default();
        all.push(json!([chat_style::custom::editor(&d), chat_style::custom::editor(&chat_style::custom::Draft { gradient: true, id: Some(c.clone()), ..d })]));
        all.push(json!([s.save_ask(&c), s.delete_ask(&c)]));
        all
    });
}

#[test]
fn a_call() {
    check(150, || {
        let mut all = vec![json!([links::NOT_A_LINK, links::NOT_NOW, call_words::ALREADY_IN_CALL, call_words::LINK_NOT_KEPT, call_words::VIDEO_REACTION_HINT])];
        for why in ["LocalHangup", "RemoteHangup", "Timeout", "RemoteBusy", "RemoteHangupNeedPermission", "ConnectionFailure", "InternalFailure", "ReceivedOfferWithGlare", "★★ ★"] {
            for (incoming, answered) in [(true, true), (true, false), (false, true), (false, false)] {
                all.push(json!(call_words::end_words(&CallPhase::Ended(why.into()), incoming, answered, N)));
            }
        }
        all.extend([CallPhase::Concluded, CallPhase::Rejected("busy".into())].map(|p| json!(call_words::end_words(&p, true, false, N))));
        for why in ["HasMaxDevices", "SfuClientFailedToJoin", "SfuClientFailedToJoin/400", "SfuClientFailedToJoin/403", "SfuClientFailedToJoin/413", "SfuClientFailedToJoin/429", "SfuClientFailedToJoin/503", "IceFailedAfterConnected", "ServerExplicitlyDisconnected", "RemovedFromCall", "DeniedRequestToJoinCall", "CallManagerIsBusy", "ServerChangedDemuxId", "InternalFailure"] {
            all.push(json!([call_words::group_end_words(why), call_words::join_wait_words(N, 8_000)]));
        }
        for p in ["incoming", "outgoing", "ringing", "connecting", "connected"] {
            all.push(json!([call_words::direct_status(p, true, 65_000), call_words::direct_status(p, false, 65_000)]));
        }
        {
            use GroupCallPhase::*;
            all.extend([Connecting, Joining, Waiting, Joined, Reconnecting].map(|p| json!(guild_core::calls::screen::group_status(&p))));
        }
        for f in [LinkFail::Status(400), LinkFail::Status(401), LinkFail::Status(403), LinkFail::Status(404), LinkFail::Status(429), LinkFail::Status(500), LinkFail::Offline, LinkFail::of_status(704)] {
            all.push(json!([f.words(), f.change_words(&LinkChange::Delete), f.change_words(&LinkChange::Rename { name: N.into() })]));
        }
        let l = KeptLink { link: N.into(), added_at: NOW, read_at: NOW, asked_at: NOW, ..Default::default() };
        let kept = [
            l.clone(),
            KeptLink { approval: true, ..l.clone() },
            KeptLink { revoked: true, ..l.clone() },
            KeptLink { gone: true, ..l.clone() },
            KeptLink { expires_at: 1, ..l.clone() },
            KeptLink { expires_at: NOW + 1, unchecked: true, ..l.clone() },
            KeptLink { read_at: 0, ..l },
        ];
        for l in kept {
            all.extend([true, false].map(|admin| {
                let v = LinkView::ours(GroupId([7; 32]), &l, admin, NOW);
                json!([v.title, v.note, v.warning])
            }));
        }
        all.push(json!([links::delete_confirm(N), links::delete_confirm("")]));
        all.push(json!([links::remove_ask(N), call_words::link_title("")]));
        all.extend([1, 2, 3, 5].map(|n| json!(links::requests_line(&vec![N.to_string(); n]))));
        all
    });
}

#[test]
fn pictures_sound_and_files() {
    check(330, || {
        let oses = [DesktopOs::Mac, DesktopOs::Linux, DesktopOs::Windows, DesktopOs::Web];
        let mut all = vec![];
        for os in oses {
            use CameraTrouble::*;
            all.extend([None, Busy, NotAllowed, Unplugged, NoPicture, Unreadable, NoMedia, Failed(N.into())].map(|t| json!(t.words(os))));
            all.push(json!([capture::check_note(os), video_play::elsewhere(os), video_play::elsewhere_button(os), voice_play::plays_elsewhere(os)]));
        }
        {
            use ScreenTrouble::*;
            all.extend([Cancelled, Ended, NoPortal, NoPipeWire, Failed(N.into())].map(|t| json!(t.words())));
        }
        let list = [ShareChoice::screen(N, 1920, 1080, true), ShareChoice::screen(N, 800, 600, false), ShareChoice::window(N, N, 800, 600)];
        all.push(json!([capture::share_note(&list), capture::share_note(&list[..1]), capture::share_heading(&list, 0), capture::share_heading(&list, 2)]));
        all.extend(list.iter().map(|c| json!(c.detail())));
        for w in [Why::TooBig, Why::TooLong, Why::TooLarge(9000, 9000), Why::Format(Format::Named("★")), Why::Format(Format::Uncommon("★", N.into())), Why::Format(Format::Protected), Why::Format(Format::Unknown), Why::Damaged, Why::Unreadable] {
            all.push(json!(w.say()));
        }
        all.extend([Format::Named("★"), Format::Uncommon("★", String::new()), Format::Mp3OrOldAac, Format::Uncompressed, Format::Unknown].map(|f| json!(video_play::no_sound(&f))));
        all.push(json!([video_play::NO_OUTPUT, voice_play::UNAVAILABLE, clean_media::DAMAGED, clean_media::RAW, clean_media::NO_COPY]));
        {
            use voice_note::*;
            all.push(json!([TOO_SHORT, AT_LIMIT, ALONE, NO_MIC, record_failed(""), record_failed(N)]));
            all.extend([System::Mac, System::Windows, System::Linux, System::Phone].map(|s| json!([mic_off(s), mic_busy(s)])));
        }
        use at_rest::words::{moving, status, stopped, Os};
        use at_rest::{State, Stopped, Trouble::*};
        for os in [Os::Mac, Os::Linux, Os::Windows, Os::Android, Os::Ios] {
            for trouble in [NoKeyStore, Locked, Refused, Missing, WrongKey, Busy, Full, Failed(N.into())] {
                for (fresh, stuck) in [(true, false), (false, false), (false, true)] {
                    let s = stopped(&Stopped { trouble: trouble.clone(), fresh, stuck }, os);
                    all.push(json!([s.title, s.text, s.over_ask, s.buttons.iter().map(|b| b.label.to_string()).collect::<Vec<_>>()]));
                }
                all.push(json!(status(&State::Trouble(trouble), os)));
            }
            all.extend([State::Encrypted, State::Waiting, State::Chosen, State::NoRoom(3 << 29), State::NoRoom(5 << 20), State::Failed(N.into())].map(|s| json!(status(&s, os))));
            all.push(json!(moving(1, 3, os)));
        }
        all
    });
}

#[test]
fn what_the_engine_says() {
    check(27, || {
        let mut all = vec![json!([search::count_label(0), search::count_label(1), search::count_label(30), search::placeholder(None), search::placeholder(Some(N)), search::scope_note(None), search::scope_note(Some(N))])];
        all.push(json!([reaction_notes::TITLE, reaction_notes::NOTE]));
        all.extend(reaction_notes::ReactionNotify::ALL.map(|r| json!(r.label())));
        {
            use view_once::{OnceRefusal::*, *};
            all.push(json!([CANT_SHOW, once_text(None), open_failed(None, N)]));
            all.extend([NotFound, Ours, Viewed, Opening].map(|r| json!(r.text())));
        }
        all.push(json!([in_common::REVIEW_REQUESTS, in_common::summary(1, 0), in_common::summary(0, 1), in_common::summary(2, 3)]));
        all.extend([1, 2, 3, 5].map(|n| json!(in_common::member_of(&vec![N; n]))));
        all
    });
}
