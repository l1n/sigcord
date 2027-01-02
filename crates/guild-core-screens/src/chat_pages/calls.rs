//! A call, on its own screen and where it shows beside the rest: the bar or
//! panel that leads back to it, a voice channel, a ring and the activities
//! (`calls::words` has how a call goes and why it ended, `calls::links` the
//! links, `stage_words` a stage and a chat's call button).
//!
//! Where the apps said one thing in two ways, one is left: Share Your
//! Screen, Stop Sharing and Open Chat are the computer's, Leave, Hang Up,
//! React and Camera short enough for a phone's buttons, and what Ring
//! members does is the phone's.

use super::Heading;
use crate::lang::{self, Word};
use crate::{tr, tr_n, word};

words! {
    // Its buttons.
    mute: Word = word!("Mute", in "a button in a call: turns your microphone off"),
    unmute: Word = word!("Unmute", in "a button in a call: your microphone is on again"),
    deafen: Word = word!("Deafen", in "a button in a call: you hear nothing of it, and your microphone is off too"),
    undeafen: Word = word!("Undeafen", in "a button in a call: you hear it again"),
    /// Lit while it's on.
    speaker: Word = word!("Speaker", in "a button in a call: the phone's loudspeaker"),
    camera: Word = word!("Camera", in "a button in a call: turns it on or off"),
    camera_on: Word = word!("Turn On Camera", in "a button in a call"),
    camera_off: Word = word!("Turn Off Camera", in "a button in a call"),
    flip: Word = word!("Flip camera", in "a button: from the phone's front camera to the back one, or back"),
    screen: Word = word!("Screen", in "a button in a call, beside Camera: shares your screen"),
    share: Word = word!("Share Your Screen", in "a button in a call"),
    stop_share: Word = word!("Stop Sharing", in "a button in a call: your screen"),
    react: Word = word!("React", in "a button in a call: opens the emoji and sounds to send"),
    sounds: Word = word!("Soundboard", in "a button in a call, and over its sounds: each plays for everyone"),
    sounds_heading: Heading = Heading(word!("Soundboard", in "a button in a call, and over its sounds: each plays for everyone")),
    decline: Word = word!("Decline", in "a button: turns a ringing call down"),
    accept: Word = word!("Accept", in "a button: answers a ringing call"),
    join: Word = word!("Join", in "a button: joins a group's call that's ringing"),
    leave: Word = word!("Leave", in "a button: leaves a group's call, which goes on without you"),
    hang_up: Word = word!("Hang Up", in "a button: ends a call between two people"),
    open_chat: Word = word!("Open Chat", in "a button: a voice channel's chat, or that of the call you're in"),

    // On its screen.
    encrypted: Word = word!("End-to-end encrypted", in "on a call's screen"),
    ended: Word = word!("Call ended"),
    /// The computer's, where others have Join.
    here: Word = word!("In call", in "beside a group's call in its chat: you're in it"),
    alone: Word = word!("No one else is here yet.", in "a call you're in"),
    /// The red mark on whoever shares their screen.
    live: Heading = Heading(word!("Live", in "a small mark: somebody in a call shares their screen")),
    /// The computer's, under the name of whom you call, where there's no
    /// room for it again ([`is_muted`]).
    muted: Word = word!("muted", in "under the name of whoever you call: their microphone is off"),

    // What a 1:1 or a group's call is told when it can't do something.
    camera_soon: Word = word!("The camera can start once the call is connected."),
    no_deafen: Word = word!("Deafen isn’t available in Signal calls on this phone yet.", in "Deafen is the name of a button"),

    // A group's call, before it starts and while it rings.
    ring: Word = word!("Ring members", in "a switch: whether a group's phones ring when you start its call"),
    rings: Word = word!("Their phones ring, as Signal’s do.", in "what the switch Ring members does while it's on"),
    rings_not: Word = word!("They see the call in the chat.", in "what happens while the switch Ring members is off"),
    group_ring: Word = word!("Signal group voice call", in "what rings"),

    // A voice channel.
    none_here: Word = word!("No one’s here yet.", in "a voice channel"),
    on_stage: Word = word!("On the stage’s call", in "you are in the call of a server's stage channel"),
    in_voice: Word = word!("You’re in voice", in "over a voice channel's chat: you are in its call"),

    // The activities (`bots` has a chat's).
    activities: Word = word!("Activities", in "a button in a call: games and the like to open together"),
    running: Heading = Heading(word!("In this chat", in "a heading: activities that somebody here started")),
    start: Heading = Heading(word!("Start an activity", in "a heading, over those there are")),
    no_activities: Word = word!("No activities here yet. Apps list theirs in Discover → Apps: add one to this server, or install one that works anywhere.", in "Discover and Apps are the names of a page and of a part of it"),

    // What a computer shares of its screens.
    pick_screen: Word = word!("Share your screen", in "a heading over the screens and windows to choose from"),
    main: Word = word!("Main", in "a mark on one of a computer's screens: the one it starts on"),
}

/// The phone in a 1:1 chat.
pub fn call(name: &str) -> String {
    tr!("Call {name}", in "a button: a voice call to them")
}

pub fn is_muted(name: &str) -> String {
    tr!("{name} is muted", in "whoever you call: their microphone is off")
}

/// On their screen, as they share it.
pub fn their_screen(name: &str) -> String {
    tr!("{name}’s screen", in "in a call: what they share")
}

/// The phones of `n` others in the group ring now.
pub fn ringing(n: usize) -> String {
    tr_n!(n, "Ringing 1 member", "Ringing {n} members", in "a group's call you started")
}

/// A group's call before it starts: how many are in the group.
pub fn starting(members: usize) -> String {
    lang::facts([tr!("Start a voice call", in "over a group's name, before how many are in it").to_string(), tr_n!(n = members, "1 member", "{n} members")])
}

/// How many are in the group call we're in, us too.
pub fn in_call(n: usize) -> String {
    tr_n!(n, "{n} in call", "{n} in call", in "how many people are in the call you're in, you too")
}

/// Who's in a voice channel, whose call we aren't in; the phone's sheet
/// says "people".
pub fn in_voice(n: usize) -> String {
    tr_n!(n, "1 person in voice", "{n} people in voice", in "in a voice channel")
}

pub fn in_voice_short(n: usize) -> String {
    tr_n!(n, "{n} in voice", "{n} in voice", in "how many people are in a voice channel, where there's little room")
}

/// Who's in a stage, whose call we aren't in.
pub fn on_stage(speaking: usize, listening: usize) -> String {
    lang::facts([
        tr_n!(n = speaking, "{n} speaking", "{n} speaking", in "how many people speak in a stage"),
        tr_n!(n = listening, "{n} listening", "{n} listening", in "how many people are in a stage's audience"),
    ])
}

/// Over the chat of a voice channel, or a stage's, that nobody is in.
pub fn empty(stage: bool) -> String {
    if stage {
        lang::facts([tr!("Stage", in "a kind of channel"), tr!("no one’s here", in "a stage, after the word Stage")])
    } else {
        lang::facts([tr!("Voice channel"), tr!("no one’s in voice", in "after the words Voice channel")])
    }
}

/// The phone's bar over everything else while a call is on, as a screen
/// reader says it: where, and how it's going.
pub fn back_to_it(call: &str, status: &str) -> String {
    tr!("In a call: {call}, {status}. Tap to return to it.", in "{call} is a person's or a channel's name, {status} how the call goes: Connected, 0:42")
}

/// Under a running activity: who started it, and its site.
pub fn started_by(name: &str, site: &str) -> String {
    lang::facts([tr!("Started by {name}", in "an activity, before the site it's on"), site.to_string()])
}

pub fn not_joined(why: &str) -> String {
    lang::because(tr!("Couldn't join the call"), why)
}

/// The phone's own settings have turned the microphone off for us.
pub fn needs_mic(ios: bool) -> &'static str {
    match ios {
        true => tr!("Calls need the microphone: allow it for sigcord in Settings.", in "Settings is the iPhone's own app"),
        false => tr!("Calls need the microphone: allow it for sigcord in Android settings."),
    }
}

/// The same of the camera.
pub fn needs_camera(ios: bool) -> &'static str {
    match ios {
        true => tr!("Video needs the camera: allow it for sigcord in Settings.", in "Settings is the iPhone's own app"),
        false => tr!("Video needs the camera: allow it for sigcord in Android settings."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::all_whole::all_whole;
    use serde_json::json;

    #[test]
    fn its_lines() {
        assert_eq!((ringing(1), ringing(4)), ("Ringing 1 member".into(), "Ringing 4 members".into()));
        assert_eq!((starting(1), starting(5)), ("Start a voice call · 1 member".into(), "Start a voice call · 5 members".into()));
        assert_eq!((in_call(1), in_call(3), in_voice_short(1), in_voice_short(3)), ("1 in call".into(), "3 in call".into(), "1 in voice".into(), "3 in voice".into()));
        assert_eq!((in_voice(1), in_voice(3)), ("1 person in voice".into(), "3 people in voice".into()));
        assert_eq!(on_stage(2, 5), "2 speaking · 5 listening");
        assert_eq!((empty(true), empty(false)), ("Stage · no one’s here".into(), "Voice channel · no one’s in voice".into()));
        assert_eq!(started_by("Ada", "example.org"), "Started by Ada · example.org");
        assert_eq!(not_joined("The call is full"), "Couldn't join the call: The call is full");
        assert_eq!((WORDS.sounds_heading.text(), WORDS.live.text()), ("SOUNDBOARD".into(), "LIVE".into()));
    }

    #[test]
    fn made_up() {
        let n = all_whole(|| json!([call("Ada"), is_muted("Ada"), their_screen("Ada"), ringing(1), ringing(4), in_call(3), in_voice(3), in_voice_short(3), back_to_it("Ada", "Connected, 0:42"), needs_mic(true), needs_mic(false), needs_camera(true), needs_camera(false)]));
        assert_eq!(n, 13);
        // Facts in a row, each whole.
        let n = all_whole(|| [starting(5), on_stage(2, 5), empty(true), empty(false)].iter().flat_map(|row| row.split(" · ")).collect());
        assert_eq!(n, 8);
        // Then a site, or why: not our words.
        let n = all_whole(|| json!([started_by("Ada", "example.org").split(" · ").next(), not_joined("The call is full").split(": ").next()]));
        assert_eq!(n, 2);
    }
}
