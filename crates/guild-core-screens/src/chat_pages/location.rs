//! Asking for the phone's location, before the system does
//! (docs/design/friend-map.md, Asking for the location). Google Play wants
//! [`Words::sentence`] in so many words ("[This app] collects location data
//! to enable [feature] even when the app is closed or not in use"), and its
//! declaration and video quote it: the English stays as it is.

use crate::lang::{self, Word};
use crate::word;

words! {
    title: Word = word!("Location in the background", in "a title"),
    sentence: Word = word!("sigcord collects location data to enable sharing your location with the friends you choose on the friend map, including On My Way arrival notices, even when the app is closed or not in use."),
    who: Word = word!("Who gets it", in "a heading: your location"),
    who_about: Word = word!("Only the friends you pick, each for as long as you chose (an hour, until tomorrow, or until you stop), end-to-end encrypted through Signal. Signal can’t read it, and sigcord has no server of its own."),
    tiles: Word = word!("Weather and map tiles", in "a heading"),
    tiles_about: Word = word!("If you include your weather for a friend, a spot rounded to about 10 km goes to Open-Meteo for the forecast, also in the background. While the map is open, OpenFreeMap serves its tiles and sees the area you look at."),
    see: Word = word!("You’ll see it", in "a heading: while your location is shared"),
    see_about: Word = word!("A notification, “Sharing your location”, shows while sigcord uses your location with the app closed. Stop any time from the map’s Sharing list, or turn the map off."),
    no: Word = word!("If you say no", in "a heading: to sharing your location with the app closed"),
    no_about: Word = word!("Sharing still works while sigcord is open. Once your phone closes it in the background, friends see where you were last, until you open it again."),
    /// Android 9 and older.
    no_one_grant: Word = word!("Nothing is shared: on this version of Android, one permission covers the app open and closed alike."),
    demo: Word = word!("This is the demo", in "a heading"),
    demo_about: Word = word!("Its friends are made up, and your location stays on this phone: nothing is sent anywhere."),
    next_ios: Word = word!("Next, iOS asks: choose “Change to Always Allow”.", in "in quotes, the iPhone's own button, as it has it in your language"),
    next_one_grant: Word = word!("Next, Android asks: choose “Allow”.", in "in quotes, Android's own button, as it has it in your language"),
    next_android: Word = word!("Next, Android asks: choose “Allow all the time”.", in "in quotes, Android's own button, as it has it in your language"),
    go_on: Word = word!("Continue", in "a button: to the phone's own question about your location"),
    not_now: Word = word!("Not now", in "a button: the phone isn't asked for your location"),

    // While the app is open, first.
    open_title: Word = word!("Your location, while you use the app", in "a title"),
}

/// What's said before the first question.
pub fn while_open(demo: bool) -> String {
    const WHY: Word = word!("To share where you are, the app needs your phone’s location. It goes only to the friends you pick, end-to-end encrypted through Signal.");
    const DEMO: Word = word!("In the demo your friends are made up, and it stays on this phone.", in "your location");
    const NEXT: Word = word!("Next, your phone will ask.", in "for your location");
    lang::sentences([Some(WHY), demo.then_some(DEMO), Some(NEXT)].into_iter().flatten().map(Word::text))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As the Play Console's declaration and its video quote it.
    #[test]
    fn plays_sentence() {
        let says = WORDS.sentence.text();
        assert!(says.starts_with("sigcord collects location data to enable ") && says.ends_with(" even when the app is closed or not in use."), "{says}");
    }

    #[test]
    fn before_the_first_question() {
        assert_eq!(while_open(false), "To share where you are, the app needs your phone’s location. It goes only to the friends you pick, end-to-end encrypted through Signal. Next, your phone will ask.");
        assert!(while_open(true).contains(" Signal. In the demo your friends are made up, and it stays on this phone. Next, "));
    }
}
