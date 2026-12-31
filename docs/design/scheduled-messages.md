## Scheduled messages (`scheduled.rs`, `client/scheduled.rs`)

Signal on Android can hold a message until a time you pick; so can we, on
every app, wherever a message can be written. The words, the times on offer
and the order of a scheduled message's menu are Signal's.

* **The device it was written on sends it**, as with Signal's: nothing
  leaves it before then, and it isn't told to our other devices (they'd need
  to agree on who sends, and one asleep can't). So that device has to be
  running and connected, and each app says so in its own terms
  (`device_note`).
* **Late** (`GRACE_MS`, an hour). Signal sends an overdue message the
  moment it can. A "good morning" at three in the afternoon, or the answer
  to a question settled since, isn't what anyone asked for, so past the hour
  it stays in the list, marked, and the person decides. Within the hour it
  goes as soon as we're connected and caught up. A wait that ends by itself
  (slowmode, a timeout) is waited out within that hour.
* **Never twice** (`Store::hand_over`). It leaves the schedule and enters
  the outbox in one write to the disk, before anything is sent. From there
  it's an ordinary message: one cut short comes back as failed after a
  restart, and Try Again keeps its time, by which Signal's apps drop a
  second copy.
* **Never lost without a word.** One that hasn't gone is in the list, or
  failed in its chat, whatever happened (`tests/it/scheduled.rs`,
  `once_or_there_to_see_whatever_comes`). If the app dies while it copies
  the files picked, what was typed is kept and the person hears that the
  files weren't. Deleting a 1:1 chat takes what's scheduled in it along, and
  its question says so (`delete_chat_ask`); a chat deleted on another device
  of ours (`Scheduled::asked`) keeps it, unsent, and that's told. A record
  that can't be read back is notified once, with the chat if that much is
  left, and then put aside in a table of its own rather than deleted
  (`put_unreadable_aside`): not before an app has taken the news, or a crash
  at the start would lose it. Home's line counts it too, for whoever has
  notifications off, until its list has been opened and closed
  (`unreadable_seen`).
* **Clocks.** Its time is a moment (UTC), so a time zone change or daylight
  saving doesn't move it. Set by hand, the clock is taken at its word: put on
  past the time, it goes; past the hour as well, it's too late, and the
  person is told, though it's put right after. An alarm that fires early or
  twice only has core look. After the machine slept, nothing goes until the
  backend has connected and caught up again: we may have been removed
  meanwhile.
  The desktop's time box, as an event's and a profile's, is filled and
  exampled on the person's own clock (12- or 24-hour), and takes either.
* **What it may do is judged when it goes**: membership, permissions,
  slowmode, the channel's and thread's existence, disappearing messages. What
  can't go stays in the list with why, and a notification says that a
  scheduled message wasn't sent and where, never what it said.
* **Files** are cleaned as they're scheduled, and kept in the outbox's
  folder under the message's id, which `follow_the_folder` knows not to
  clear.
* **Being changed.** While one is open for editing it doesn't go in its old
  words. If its time passes, it waits, marked late, and the person is told
  on saving or cancelling. One left open when the app died says so.
* **What can't be scheduled**: commands and typed shortcuts, polls,
  stickers, GIFs, voice messages and new forum posts. Signal's takes text
  and files; the rest is made at the moment it's sent.
* **Not in backups.** Restored later, or on two devices, one could go
  twice or long after it made sense. Making a backup, moving to the new app
  and linking again say how many are left behind (`leaving_confirm`).
* **Where it's done.** Holding Send on the phone, a right-click on it on
  the computer, whose composer had none: it takes the microphone's place
  while there's something to send, as on the phone. A line over the box
  opens the list, Signal's "See all"; what couldn't go is said on Home too.
* **Phones** (`scheduled_reminders`; `scheduled_alarms.dart`). Core sends
  only while it runs, and a phone in a pocket sleeps, so the phone's own
  clock is told when each is due. No permission is added for it. Over an app
  in front no reminder shows, as core sends then; left with one that's due
  and still waiting (no connection, slowmode), the phone is given another for
  a minute later (`remind_at`). With notifications off there's none, and the
  sheet says so (`Runs::Unreminded`).
  * *Android* (`Later.kt`) sets an alarm for each. With Stay connected on
    it wakes the phone, and keeps it awake a few minutes at most, for core
    to send. Android lets only apps spared battery optimisation set an exact
    one with no more permissions, which Stay connected asks to be. It puts
    any other off by three quarters of the wait, up to an hour, so
    tomorrow's would come just past core's hour. So the wait it's given ends
    at the time instead, and one that rings early is set again: about right
    then, though Doze or battery saving may still hold one up, and core's
    hour decides. With Stay connected off nothing of ours may be running, so
    the alarm is a reminder instead; so it is with it on, if the account
    hasn't opened two minutes on. A restart drops alarms: only the times are
    kept to set them again (in the clear, so not the chats), and a reminder
    after one names no chat until the app has been opened.
  * *iPhones* give an app no way to run at a set time, so there it's always
    the reminder (`Later.swift`), which iOS shows itself: open sigcord
    within the hour and it goes.
* **App lock** ([its note](app-lock.md)) is about what's shown: core runs
  behind it, so a message goes at its time, locked or not. Our notifications
  name the chat and never say what's in the message, locked or not, and one
  tapped waits for the unlock, as every other.
