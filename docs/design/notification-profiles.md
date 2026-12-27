## Notification profiles (`notify_profiles.rs`, `engine/notify_profiles.rs`, `client/notify_profiles.rs`)

As in Signal, a notification profile has a name, an emoji and a colour, and
while it's on only the people and groups in it notify. It can let every call
through, and every mention, and it's turned on by hand (for an hour, until a
time, until it's turned off) or by a schedule. Read from Signal's source in
December 2026: Android and Desktop have them; Signal-iOS has none yet.

* **Two kinds, one list.**
  * *Signal's* are made in Signal and read from its storage service with the
    chat folders ([chat organisation](chat-organisation.md)), its choice made
    by hand too (`NotificationProfile`, and the account record's
    `notificationProfileManualOverride`). They're marked "From Signal" and
    changed there: we never write that storage.
  * *Ours* are made here, and can let a server or one channel through, which
    Signal knows nothing of. They're in the engine's saved state, so in
    backups, and go to our other devices as the server folders do (`sgnpr1`;
    older versions drop it unseen). Signal's own apps don't hear of them, and
    the page says so.
  * With "Sync across devices" off in Signal, its linked devices don't use
    the phone's profiles, so neither do we: they aren't listed, a line says
    why, and its choice by hand counts for nothing here.
* **Which one is on** (`active`), at most one, by Signal-Android's
  `getActiveProfile`, with Signal's and ours in one list:
  1. the one turned on by hand, until its time or until it's turned off;
  2. else, of those whose schedule covers now, the one made last, but not
     one whose schedule had begun when something was last turned on or off by
     hand. So turning Work off at noon keeps it off until it next starts,
     and Sleep "for 1 hour" doesn't bring Work back halfway through.

  Turned on by hand during its own schedule, it ends with that. A profile
  that's gone counts for nothing, though it was the one chosen.
  Signal Desktop differs in two small ways: there one turned on by hand with
  no end stops when its next schedule does, and one with an end gives way to
  whatever schedule is running then. Both write what they do back to
  Signal's storage, and we follow what's there.
* **By hand here, or in Signal: whichever was later.** Either can turn on
  either kind; done here it's in sigcord only. Signal's record has no time
  for "turned on", so ours keeps what Signal's said when it was made, and
  which version of the storage said so (`Choice::over`). A newer reading that
  says something else was made after it, and ends it (`settle`). Its choice
  being cleared doesn't, as Signal's apps do that by themselves when one runs
  out. Everything in that comes from facts all our devices have, so they
  agree whoever reads first.
* **Two devices at once** (`Shared::merge`): small facts, the last word on
  each, as for the folders: a profile's look, each switch, its schedule, and
  each chat in it. Someone added here and someone else there are both in.
  Deleting wins over anything said meanwhile, as in Signal.
* **What it lets through** (`Engine::profile_lets`), after the levels, mutes
  and Do Not Disturb, which hold as ever: a profile only takes away.
  * *A chat in it*: a 1:1 chat, a group, a channel, or any channel of a
    server in it. A person in it is their 1:1 chat, not what they write in a
    group, as in Signal.
  * *Mentions and replies to you*, with "Notify for all mentions": what the
    mention badge counts, @everyone and your roles too. Not in 1:1 chats.
  * *Calls and rings*, with "Allow all calls" (on in a new one, as on
    Android).
  * *Reactions to your messages*: only where the chat is in it.
  * *Event reminders*: the server's or the event's channel is in it.
  * *The friend map's*: the friend is in it. "You've arrived" is ours, and
    comes.
  * *Always*: a scheduled message that wasn't sent and a reply that failed,
    since they're about what you did; without a sound for the first, as under
    Do Not Disturb. A new version of sigcord waits in its banner on a
    computer; Android's own notification of one comes, without a sound, on Do
    Not Disturb too, since installing starts from it.
* **What's held back** still counts as unread and in every badge, as with a
  mute; it makes no sound and no notification, then or when the profile ends
  (Signal marks it as notified too). (Signal Desktop leaves those chats out
  of its icon's number. Ours stays as it is for Do Not Disturb: the number
  says what's unread.) A call it holds back doesn't ring or show, as in
  Signal, and its line says so in Signal's words: "Missed voice call while
  notification profile on". What's already up when one starts stays.
* **Times are the wall clock's where the device is**, as in Signal. A day is
  the day it starts on: Friday 22:00 to 07:00 ends on Saturday. The same
  start and end is a whole day. A run goes from the first moment the clock
  shows its start to the first moment it shows its end after that
  (`moment`), so when the clocks go back a run isn't cut in two (Android's
  is, as it compares the wall clock alone), and a time they skip is when they
  skip it. Core asks the system for the offset at each moment
  (`local_clock.rs`): messages come while no app is there to ask.
* **Nothing has to happen when one starts or ends.** Whether something
  notifies is worked out as it comes, from the clock then, so an app that was
  closed, a phone that slept through the start, a new time zone and a changed
  clock all come out right by themselves, and nothing is set to wake a phone.
  What was sent at night and arrives in the morning is judged in the morning.
  The save loop looks whether another one is on, only for what's drawn
  (`Change::NotifyProfiles`). A choice made "in the future" is from before
  the clock was put back, and holds no schedule off.
* **By system.** Android notifies while Stay connected keeps us running, and
  the rule is asked there like anywhere. iPhones notify only while the app
  runs (we've no push), with a profile or without. Nothing here is Android's
  own Do Not Disturb or iOS's Focus: they hold back what we let through.
* **Where.** Settings has Notification Profiles: the list, one's page (name,
  emoji, colour, who's allowed, the two exceptions, the schedule) and New
  Profile, with Signal's five suggestions. Turning one on is in our own
  status's menu, as Signal has it in the chat list's: a press for on or off,
  and For 1 hour and Until 6:00 PM (8:00 AM at night) under its arrow. While
  one is on, its emoji is by our name, and says till when ("On until 5:00
  PM") under the mouse or to a screen reader; a press goes to where it's
  turned off. The rows, the words and what each press does are core's
  (`page.rs`), so both apps only draw them.
* **A group's ring** comes from the calling engine, not from core's messages,
  so each app asks core about it first (`Client::call_rings`,
  `Around::held`), the phone in the order they came: a ring over before the
  answer isn't left ringing. A 1:1 offer that's held back never reaches the
  engine at all.
* **Checked on Android** by `./dev itest android notify profile`: with one on,
  a chat that's not in it is never posted (Android's event log), one that is
  comes, and with it off the first one's next message comes alone.
* **Limits** are ours: 20 profiles, and what one message to our devices holds
  (some 700 chats over all of them), refused in words past that.
