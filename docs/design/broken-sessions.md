## Broken sessions and retry receipts (guild-presage `session_lock.rs`, `retry.rs`, `send_log.rs`, `tap.rs`, `sessions_tests.rs`)

Every 1:1 copy of a message is encrypted on a libsignal session per device
pair. If one side's session state goes out of step with the other's, what
it sends can't be decrypted, and on official Signal the friend sees "A
message from you couldn't be delivered". Three things of ours did that.

**One session operation at a time** (`session_lock.rs`). libsignal loads a
session, works on it and stores it back, waiting on the database between.
presage takes no lock, and sigcord's sends (each in a task of its own),
presage's delivery receipts (tasks of its own too) and the receive loop's
decrypts all ran at once. Two of them on one session and the last write
wins: a receipt that loaded the session before an incoming message's
ratchet step and stored it after writes the step away, and from then on
neither side can decrypt the other. That's what the Mac's log showed: two
11-byte sends (a receipt and a typing indicator) waiting 6.5 s on the
database, then "MAC verification failed" both ways. Signal-Android does
every protocol operation under one lock; Signal-Desktop queues them per
address. So now each account has one async lock. Every send takes it around
presage's call (encrypting and posting are one call there). presage's
receive stream takes it to poll, keeps it while an envelope is being opened
(tap.rs sees libsignal-service's `open_envelope` span) and lets go between
envelopes, so waiting for the next message never holds up a send. The
tasks presage spawns while receiving run in a `LocalSet` of ours, between
envelopes and under the lock. The database itself was fine: presage's
SQLite store commits each session write in its own transaction (WAL,
synchronous FULL) and caches nothing, so quitting can't roll a session back.

The lock is the database's, not a thread's (`claim.rs`). It was a
thread-local, so two backends on one database in one process (the app
starting it again while the last one is still stopping, or opening it
twice) would each have had their own, and the race would be back; they
would also displace each other's websocket and keep two send logs. Now a
presage thread claims its database (by canonical path) before opening it,
takes the claim's lock and keeps the claim until the thread has finished.
The lock is a tokio mutex guarding nothing, so it can be shared across
threads while presage's `!Send` types stay on theirs. A second open of a
claimed database waits up to ten seconds for the first to stop, then is
refused. Across processes the desktop already holds `instance.lock`.

presage's stream also writes to the database between envelopes (each
message it saves, new pre-keys), and an open transaction is a second lock.
Whoever holds the session lock must not wait for the database while the
stream, unpolled, has it: SQLite gives up after 30 s and the send or receipt
fails with "database is locked". So the stream keeps the session lock until
it isn't writing. What it hands on doesn't wait for that; its caller works on
it beside `settle`, and presage takes in no new envelope until both are done
(`hold_messages`, in the vendored presage).

**Known gap: closed between presage and core.** presage decrypts a message,
saves its own copy, tells Signal it has it, and only then hands it on. If
the app is closed or killed before core has saved it, it's lost: Signal
won't send it again, its key is used up, and nobody reads presage's copy,
which goes at the next start (`purge_presage_messages`). The window is as
long as our handling and core's queue, usually milliseconds. (It was as long
as someone looked at "Restore from a backup?" just after linking, before core
starts: nothing is received now until someone asks for events, `Cmd::Listen`.)
To close it, read presage's copies at start, before the purge, and hand them on as if
they had just come. To settle first: a copy goes when it's handed on, not
when core has saved it, so that has to move to after core's save; presage
keeps what we sent in the same place; core must drop what it has already (by
author and time); and presage's store doesn't keep all kinds (not
receipts or call signals, nor our apps' own payloads between our own devices;
a friend's come in NullMessages, which it keeps).

**Retry receipts instead of starting over** (`retry.rs`). presage neither
sends nor answers Signal's retry requests (DecryptionErrorMessage), and
reports "we couldn't decrypt theirs" and "they couldn't decrypt ours" as one
event with no device or timestamp. We used to answer either by deleting
every session with that person, archived states included, and sending a
NullMessage. That broke whatever was in flight on any of their devices (and
did it for requests meant for our other devices, and for duplicates), so
one failure made more. Now we do what Signal's apps do:

- They couldn't decrypt ours. Each of our devices gets every request sent to
  us; one naming another device is that device's to answer (as
  Signal-Desktop's `onRetryRequest`). If the message came on our current
  session with the asking device (its ratchet key is that session's), that
  one session is archived, not deleted: archived states still decrypt what's
  in flight. Then the message goes again from the send log, with its first
  timestamp, or a NullMessage starts the new session if it's no longer
  there. The server takes a message only for every device of a person, so a
  resend reaches their other devices too, as Signal's own does; they drop it
  as a duplicate. A sealed request doesn't say which device sent it; the
  ratchet key finds it.
- We couldn't decrypt theirs. We send its device a retry request (its
  timestamp, ratchet key and device, as a plaintext message to all their
  devices, as Signal does), archive our session with that device and start
  a new one from its prekeys with a NullMessage. Their
  next message then comes on the new session even when we couldn't name the
  ratchet key, which libsignal logs only for some failures. A duplicate
  ("old counter") is ignored: we have it.
- What went to our other devices goes again as a sync to them, and a story
  (or a story's delete) only by the story endpoint, sealed with no access
  key, as Signal-Desktop's `onRetryRequest` does, so it arrives the way it
  first went. Signal-Android resends a story as a normal message; we follow
  Desktop.
- Rate limits: a device's session is archived at most once a minute, the
  same message is resent or asked for at most once in ten minutes, and at
  most 30 resends or requests per device in that time.

We post these ourselves (as stories.rs does) rather than through presage's
send, which would bump a resent message's disappearing-timer version. sigcord
sends group messages one copy per member (no sender keys), so a group
message goes again to the one who asked, alone, and needs no sender key
distribution message.

**Devices that changed.** When the server says a person has a device we
didn't send to (missing), one that's gone (extra) or one registered again
(stale), we fix our sessions and go again, in retry.rs and stories.rs alike
(`devices_changed`). A stale or gone device's session is archived, as
Signal's apps do, so what it sent before still decrypts.

**Sessions set aside** (`third_party/presage/libsignal-service`,
`sessions_tests.rs`). A session record can hold archived sessions and no
active one: we archive one ourselves (above), and libsignal does when the
two sides keep missing each other. If both start a session at once and
their messages keep crossing, then after more than five changes of
direction it sets ours aside, and goes on reading theirs with an archived
one. libsignal-service lost messages in that state, in two ways, found by a
test that has sixty waiting when we link:

- Reading. It opened an unsealed message on the archived session, then
  asked the record for its active session's version, to strip the padding
  by, and dropped the message as "session not found". The ratchet had
  moved, so it never opened again. Signal's apps just strip the padding
  (Signal-Android's `SignalServiceCipher`, Signal-Desktop's
  `MessageReceiver`), as libsignal-service did for sealed ones. So do we.
- Writing. With no active session it deleted the record ("potential session
  corruption") to start again, and with it what opens the messages on their
  way. Signal-Android (`SignalServiceMessageSender`) starts a new session in
  the same record. So do we. And it deleted a stale or gone device's record,
  where Signal's apps archive it.

The deletion did two things we still need. A damaged session, which
libsignal reads but can't write with, was gone after one send: now the new
session takes its place at once, and the damaged one is among the archived,
of which libsignal keeps the last three. (Should the new one be no use either,
the deletion is still there.) And a device that's been unlinked was
forgotten: libsignal-service writes to every device with a record, fetched
keys for one that has none, and failed the whole send. Signal's apps write
only to devices with an active session, and the server names any that are
missing. So do we, in libsignal-service, retry.rs and stories.rs
(`get_usable_sub_devices`).

A record libsignal can't read at all failed every send to that device and
every message from it. presage-store-sqlite's `load_session` now takes it for
no session, as Signal's apps do (`SessionTable.load`, `loadSession`), and logs
"unreadable session, taken for none". The next session takes its place.

**The send log** (`send_log.rs`). What we sent in the last day, as it went
out (presage hands back the text a long message was cut from; it's cut
again the same way), with its timestamp and the devices each person had
then (for a group, just the members: a database read per member for every
typing indicator would hold up the session lock). It's a file beside
presage's database (0600, as readable as the database is), holds at most
5000 entries, and nothing in it is logged. NullMessages aren't kept: they
may carry a friend-map location.

Our other devices' copies are kept too, as Signal-Desktop keeps them
(Signal-Android doesn't keep sent transcripts): the syncs we send them, and
the sent transcript libsignal-service sends them after each message to
someone else (or instead of it, for Note to Self). presage doesn't hand
that transcript back, so it's made again the way libsignal-service makes
it; whether each person got it sealed is read from whether we have their
profile key, which is what presage goes by. A message now takes two
entries, so the 5000 cover fewer messages. Stories are kept from
stories.rs, marked as stories, so they go again the same way.

**What presage drops** (`tap.rs`). The retry request's fields, the
envelope's device and timestamp and libsignal's failure line (which names
the device and ratchet key) only reach presage's log. A tracing subscriber
wrapped around each poll of the receive stream reads them, then hands every
line on to the app's own subscriber, turning these few on if the app's
filter wouldn't. An upstream presage change exposing them would make this
unnecessary.
