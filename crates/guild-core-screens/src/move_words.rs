//! What both of Android's sigcords say while people move from the old one
//! to the new (docs/design/updates.md, The move): the old one's offer and
//! its steps, the new one's side of them, what goes wrong, and what's left
//! to do after. Phones only: nothing moved on a computer.

use crate::admin_view::Confirm;
use crate::lang::Word;
use crate::{tr, word};
use serde::Serialize;

/// Named in other phrases too.
// For translators: the old sigcord's button, which the new one names.
const STOP_NOW: Word = word!("Stop this copy now", in "a button: the old sigcord stops for good");
const USE_AGAIN: Word = word!("Use this copy again", in "a button: the old sigcord, which had stopped, starts again");
const OPEN_NEW: Word = word!("Open the new sigcord", in "a button");
const DIDNT_WORK: Word = word!("That didn’t work", in "over what went wrong");

/// The old app's offer and its screen of steps.
#[derive(Serialize)]
pub struct Old {
    // The banner over the chat.
    pub is_here: Word,
    pub is_linked: Word,
    pub show_me: Word,
    // The screen.
    pub title: Word,
    pub intro_here: Word,
    pub update: Word,
    pub update_in_play: Word,
    pub update_itself: Word,
    pub open_play: Word,
    pub open_new: Word,
    pub install: Word,
    pub not_here: Word,
    pub not_here_any_more: Word,
    pub installed_beside: Word,
    pub install_asks: Word,
    pub installed: Word,
    pub installed_from_play: Word,
    pub confirm_install: Word,
    pub do_install: Word,
    pub set_up_already: Word,
    pub start_it_over: Word,
    pub its_app_info: Word,
    pub or_keep_it: Word,
    pub another_account: Word,
    pub link: Word,
    pub how_to_link: Word,
    pub linked: Word,
    pub bring: Word,
    pub about_bringing: Word,
    pub stays_behind: Word,
    pub do_bring: Word,
    pub stops: Word,
    pub about_stopping: Word,
    pub app_lock: Word,
    pub another_way: Word,
    pub stop_now: Word,
    pub not_now: Word,
    // Bringing it over.
    pub bringing: Word,
    pub catching_up: Word,
    pub copying: Word,
    pub carry_on: Word,
    pub about_carrying_on: Word,
    pub didnt_work: Word,
    pub nothing_changed: Word,
    pub not_arrived: Word,
    pub go_back: Word,
    // Once it has stopped.
    pub moved: Word,
    pub still_here: Word,
    pub open_then_uninstall: Word,
    pub new_has_no_account: Word,
    pub new_is_gone: Word,
    pub stopped: Word,
    pub use_again: Word,
    pub app_info: Word,
    pub uninstall_there: Word,
    pub signal_lists_it: Word,
}

pub const OLD: Old = Old {
    is_here: word!("The new sigcord is on this phone. Move your servers and history to it."),
    is_linked: word!("The new sigcord is linked, and waits for your servers and history."),
    show_me: word!("Show me", in "a button: how to move to the new sigcord"),
    title: word!("sigcord has moved", in "a page's title"),
    intro_here: word!("The new sigcord is on this phone, beside this copy. It’s where updates come from now. Your servers, settings and history go over to it. Then this copy stops."),
    update: word!("Update the new app", in "a step of moving to it"),
    update_in_play: word!("It’s on this phone, but this version of it can’t take anything over yet. Update it in Google Play, then come back here."),
    update_itself: word!("It’s on this phone, but this version of it can’t take anything over yet. Open it and let it update, then come back here."),
    open_play: word!("Open Google Play", in "a button"),
    open_new: OPEN_NEW,
    install: word!("Install the new app", in "a step of moving to it"),
    not_here: word!("It isn’t on this phone. Install it where you got it, or wait for the update group to offer it, then come back here."),
    not_here_any_more: word!("It isn’t on this phone any more. Install it where you got it, or wait for the update group to offer it, then come back here."),
    installed_beside: word!("It’s on this phone, beside this copy.", in "under: Install the new app"),
    install_asks: word!("Android asks you to confirm. Nothing here changes or goes."),
    installed: word!("Installed", in "a step of moving is done: the new app is on this phone"),
    installed_from_play: word!("Installed, from Google Play", in "a step of moving is done: the new app is on this phone"),
    confirm_install: word!("Confirm on Android’s screen.", in "while Android asks whether to install the new app"),
    do_install: word!("Install", in "a button: the new app"),
    set_up_already: word!("The new sigcord is set up already"),
    // For translators: "App info", "Storage" and "Clear storage" as
    // Android calls them in your language.
    start_it_over: word!("What’s here can only go into a sigcord that has just been linked, and that one is in use already. To bring everything over, start it over: in its App info, tap Storage, then Clear storage. That deletes what the new one has, nothing here. Then come back here and go on."),
    its_app_info: word!("App info of the new sigcord", in "a button: opens Android's App info"),
    or_keep_it: word!("Happy with it as it is? Stop this copy instead, below, so only one runs."),
    // For translators: "App info", "Storage" and "Clear storage" as
    // Android calls them in your language.
    another_account: word!("The new sigcord is linked to another Signal account, so nothing from here can go to it. Start it over (its App info, Storage, Clear storage), and link it to this account."),
    link: word!("Link it", in "a step of moving: link the new app to your Signal account"),
    // For translators: Settings › Linked devices as Signal's app calls them
    // in your language.
    how_to_link: word!("Open the new one and link it to your Signal account as you did this one (Signal on your phone: Settings › Linked devices). Nothing changes here yet: this copy keeps working."),
    linked: word!("Linked", in "a step of moving is done: the new app is linked to your Signal account"),
    bring: word!("Bring everything over", in "a step of moving to the new app"),
    about_bringing: word!("Once it’s linked, the new one asks for your servers, settings and message history. You can start that here too. Messages that come meanwhile aren’t missed."),
    stays_behind: STAYS_BEHIND,
    do_bring: BRING,
    stops: word!("This copy stops", in "the last step of moving to the new app"),
    about_stopping: word!("By itself, once the new one has everything. Until then nothing is lost, whatever happens to the new one. Then you can uninstall this one."),
    app_lock: word!("App lock doesn’t come along: turn it on in the new sigcord’s settings too."),
    another_way: word!("Set the new app up another way?"),
    stop_now: STOP_NOW,
    not_now: word!("Not now? This copy keeps working, but gets no more updates."),
    bringing: word!("Bringing everything over…"),
    catching_up: word!("Getting the last of your messages from Signal."),
    copying: word!("Making a copy of your servers, settings and message history. With a long history this takes a while."),
    carry_on: word!("Carry on in the new sigcord"),
    about_carrying_on: word!("It has the copy and is putting everything in place. This one keeps receiving until that’s done, then stops by itself."),
    didnt_work: DIDNT_WORK,
    nothing_changed: word!("Nothing here has changed, and this copy of sigcord works as before."),
    not_arrived: word!("The copy didn’t reach the new sigcord."),
    go_back: word!("Go back to this copy", in "a button: don't move to the new sigcord after all"),
    moved: word!("sigcord moved", in "over what the old sigcord says once it has stopped"),
    still_here: word!("Your servers and history are still here."),
    open_then_uninstall: word!("Open the new app, then uninstall this one."),
    new_has_no_account: word!("The new sigcord on this phone has no account, and this copy has stopped. Use it again, and move once more whenever you like. Don’t uninstall it before that: what it has goes with it."),
    new_is_gone: word!("The new sigcord isn’t on this phone any more, and this copy has stopped. Use it again, and move once more whenever you like. Don’t uninstall it before that: what it has goes with it."),
    stopped: word!("This copy has stopped: it doesn’t send or receive anything, so your account runs in the new sigcord only."),
    use_again: USE_AGAIN,
    app_info: APP_INFO,
    // For translators: "it" is the app, "there" Android's App info.
    uninstall_there: word!("Uninstall it there.", in "under the button: Open App info"),
    // For translators: Settings › Linked devices as Signal's app calls them
    // in your language.
    signal_lists_it: word!("Signal on your phone still lists this copy under Settings › Linked devices: remove the older of the two sigcords there."),
};

/// What "everything" leaves out, said wherever there's a button for it.
/// (Which messages it is about, core asks before the copy is made.)
const STAYS_BEHIND: Word = word!("These don’t come along: messages you’ve scheduled or that haven’t been sent, what you’ve typed and not sent, and App lock.");
// The way in's too (entry.rs).
const BRING: Word = word!("Bring everything over", in "a button: from the old app");
// For translators: "App info" as Android calls it in your language.
const APP_INFO: Word = word!("Open App info", in "a button: this app's page in Android's settings");

/// The new app's side: what it says just linked, and with an account open
/// while the old one is still on the phone.
#[derive(Serialize)]
pub struct New {
    // Just linked: the page that asks what to start with.
    pub title: Word,
    pub bring_title: Word,
    pub about_bringing: Word,
    pub stays_behind: Word,
    pub bring: Word,
    pub carry_on_there: Word,
    pub only_now: Word,
    pub another_account: Word,
    pub restore_file: Word,
    pub bring_instead: Word,
    pub putting: Word,
    pub about_putting: Word,
    pub didnt_work: Word,
    pub old_has_it: Word,
    pub ask_again: Word,
    pub early: Word,
    pub came_early: Word,
    pub the_copy: Word,
    pub cant_open: Word,
    // The line over the chat.
    pub lock_was_on: Word,
    pub lock: Word,
    pub no_lock: Word,
    pub you_moved: Word,
    pub uninstall_it: Word,
    pub still_running: Word,
    pub what_to_do: Word,
    // The old one's page.
    pub old: Word,
    pub has_stopped: Word,
    pub uninstall_old: Word,
    pub gone: Word,
    pub cant_go_in: Word,
    pub both_run: Word,
    pub keep: Word,
    pub open_old: Word,
    pub bring_after_all: Word,
    pub start_over: Word,
    pub app_info: Word,
    pub old_needs_update: Word,
    pub signal_lists_both: Word,
}

pub const NEW: New = New {
    title: word!("Moving from the old sigcord", in "a page's title"),
    bring_title: word!("Bring everything over?"),
    about_bringing: word!("This one is linked. Your servers, settings and message history are still in the old sigcord on this phone: it opens, makes a copy and hands it over. What comes for you meanwhile waits here, so nothing is missed."),
    stays_behind: STAYS_BEHIND,
    bring: BRING,
    carry_on_there: word!("Carry on in the old sigcord. If nothing happens there, tap the button again."),
    only_now: word!("You can only do this now, before this one starts."),
    another_account: ANOTHER_ACCOUNT,
    restore_file: word!("Restore a backup file instead", in "a button: not what the old sigcord has"),
    bring_instead: word!("Bring it over from the old sigcord", in "a button: instead of a backup file"),
    putting: word!("Putting everything in place…"),
    about_putting: word!("Your servers, settings and message history from the old sigcord. Then this one starts, and gets what came for you meanwhile."),
    didnt_work: DIDNT_WORK,
    old_has_it: word!("The old sigcord still has everything, and works as before."),
    ask_again: word!("Ask the old sigcord again", in "a button: for another copy of everything"),
    early: word!("Your backup from the old sigcord is here, with its key. It was made before this one was linked: what came since isn’t in it. Hand it over from there once more to have that too, or restore it as it is."),
    came_early: word!("Your backup from the old sigcord is here. You can restore it once this one is linked."),
    the_copy: word!("Your backup from the old sigcord", in "in place of a backup file's name"),
    cant_open: word!("It can’t be opened.", in "after: The old sigcord"),
    lock_was_on: word!("App lock was on in the old sigcord. It’s off here: anyone who has this phone unlocked can read your messages."),
    lock: word!("Turn it on", in "a button: App lock"),
    no_lock: word!("Leave it off", in "a button: App lock"),
    you_moved: word!("You’ve moved. The old sigcord has stopped, so you can uninstall it."),
    uninstall_it: word!("Uninstall it", in "a button: the old sigcord"),
    still_running: word!("The old sigcord is on this phone too, still running beside this one."),
    what_to_do: word!("What to do", in "a button: about the old sigcord still running beside this one"),
    old: word!("The old sigcord"),
    // For translators: "App info" as Android calls it in your language.
    has_stopped: word!("It has stopped, so your account runs only here. Uninstall it: Android’s App info opens, tap Uninstall there."),
    uninstall_old: word!("Uninstall the old sigcord"),
    gone: word!("It isn’t on this phone any more.", in "about the old sigcord"),
    cant_go_in: word!("What the old one has can’t go in here: only into a sigcord that has just been linked, and this one is in use already. Nothing here has changed. You can:"),
    both_run: word!("It still runs beside this one, as a linked device of its own, and has what you had before. You can:"),
    keep: word!("Keep this one as it is", in "what you can do about the old sigcord beside this one"),
    open_old: word!("Open the old sigcord"),
    bring_after_all: word!("Bring everything over instead", in "what you can do about the old sigcord beside this one"),
    // For translators: "App info", "Storage" and "Clear storage" as
    // Android calls them in your language.
    start_over: word!("Start this one over: in Android’s App info, tap Storage, then Clear storage. That deletes this copy’s account, messages and settings, not the old one’s. Then open sigcord again: it offers the move."),
    app_info: APP_INFO,
    old_needs_update: word!("The old one needs an update first: this version of it can’t hand anything over."),
    // For translators: Settings › Linked devices as Signal's app calls them
    // in your language.
    signal_lists_both: word!("Signal on your phone lists both under Settings › Linked devices. Remove the one you stop using there."),
};

const ANOTHER_ACCOUNT: Word = word!("The old sigcord has another Signal account than the one you linked here, so nothing from it can come over.");

/// Over the old app's steps, with the new one not here yet; `version` if
/// the update group offers it.
pub fn intro(version: Option<&str>) -> String {
    match version {
        Some(version) => tr!("sigcord {version} is a new app, signed with sigcord’s own key instead of the old testing one, and it’s where updates come from now. It installs beside this copy, nothing uninstalled first, and your servers, settings and history go over to it. Then this copy stops."),
        None => tr!("The new sigcord is another app, signed with sigcord’s own key instead of the old testing one, and it’s where updates come from now. It installs beside this copy, nothing uninstalled first, and your servers, settings and history go over to it. Then this copy stops.").into(),
    }
}

/// Asked before the old app stops by hand.
pub fn stop_confirm() -> Confirm {
    Confirm {
        title: tr!("Stop this copy?", in "the heading of a question: the old sigcord, for good").into(),
        body: tr!("It stops for good: it won’t send or receive anything more, and only says where sigcord went. Do this once the new app has your account and servers.").into(),
        action: tr!("Stop this copy", in "a button: the old sigcord stops for good").into(),
        danger: false,
        reason: None,
    }
}

/// Asked before starting without what the old app, still here, has.
pub fn without_it_confirm() -> Confirm {
    Confirm {
        title: tr!("Start without it?", in "the heading of a question: without what the old sigcord has").into(),
        body: tr!("Your servers’ settings and your message history stay in the old sigcord. To bring them over later, this one would have to be cleared and linked again.").into(),
        action: tr!("Start fresh", in "a button: without what the old sigcord has").into(),
        danger: false,
        reason: None,
    }
}

/// The new app had no room for the copy, which needs `size` ("1.2 GB"):
/// what the old one says.
pub fn no_room_there(size: &str) -> String {
    tr!("The new sigcord had no room for the copy: it needs about {size} free. Make room, then try again.")
}

/// ... and what the new one says: no room, or it just didn't arrive.
pub fn not_taken(no_room: Option<&str>) -> String {
    match no_room {
        Some(size) => tr!("There’s no room here for what comes from the old sigcord: it needs about {size} free. Make room, then try again."),
        None => tr!("What the old sigcord sent didn’t arrive. Try again.").into(),
    }
}

/// Why the old app won't bring anything over ("account", "nothing"), or
/// that it didn't answer.
pub fn wont_bring(why: Option<&str>) -> &'static str {
    match why {
        Some("account") => ANOTHER_ACCOUNT.text(),
        Some("nothing") => tr!("The old sigcord has no account, so there’s nothing to bring over."),
        _ => tr!("The old sigcord didn’t answer. Open it once, then try again."),
    }
}

/// The new app couldn't open the old one; `why` is a sentence.
pub fn old_not_opened(why: &str) -> String {
    tr!("The old sigcord: {why}", in "why it can't be opened")
}

/// The first of what can be done about the old one, by its button's name.
pub fn how_to_keep() -> String {
    tr!("Open the old one and tap “{button}”, so only one runs. Older messages and settings that only the old one has stay there, and go when you uninstall it.", button = STOP_NOW)
}

/// It stopped once before: which button starts it again.
pub fn use_it_again_first() -> String {
    tr!("It stopped when you moved before: tap “{button}” there first.", button = USE_AGAIN)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::all_whole::all_whole;
    use crate::lang;
    use serde_json::json;

    #[test]
    fn in_english() {
        assert!(intro(Some("1.2")).starts_with("sigcord 1.2 is a new app,"));
        assert!(intro(None).starts_with("The new sigcord is another app,"));
        assert!(how_to_keep().starts_with("Open the old one and tap “Stop this copy now”, so only one runs."));
        assert_eq!(use_it_again_first(), "It stopped when you moved before: tap “Use this copy again” there first.");
        assert_eq!(not_taken(None), "What the old sigcord sent didn’t arrive. Try again.");
        assert!(not_taken(Some("1.2 GB")).contains("needs about 1.2 GB free"));
        assert!(no_room_there("1.2 GB").contains("needs about 1.2 GB free"));
        assert!(wont_bring(Some("nothing")).contains("no account"));
        assert_eq!(wont_bring(None), wont_bring(Some("later")), "an answer we don't know is none");
        assert_eq!(old_not_opened(NEW.cant_open.text()), "The old sigcord: It can’t be opened.");
    }

    #[test]
    fn made_up() {
        let all = || json!([OLD, NEW, intro(Some("1.2")), intro(None), stop_confirm(), without_it_confirm(), no_room_there("1 GB"), not_taken(None), not_taken(Some("1 GB")), wont_bring(None), old_not_opened("why")]);
        assert!(all_whole(all) > 100, "{}", all_whole(all));
        // A button's name is in the words of the button.
        lang::with(lang::MADE_UP, || assert!(how_to_keep().contains(STOP_NOW.text())));
    }
}
