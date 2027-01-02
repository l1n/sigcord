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

Since January 2027 libsignal-service has a lock of its own (`SessionLock`,
one per account loaded), for as long as it loads, steps and stores a
session, never across the network. We keep ours beside it: retry.rs and
stories.rs work on sessions themselves, two backends may have one database,
and the transaction an envelope is opened in must not begin while a send
waits for the database. Ours is always taken first. Theirs is only ever
taken by who has ours, so nobody waits for it, and the two can't wait for
each other.

**Until core has saved it** (`unsaved.rs`, `unsaved_tests.rs`; presage's
`store/journal.rs` and `manager/again.rs`; core's `client/saving.rs` and
`engine/saving.rs`). Decrypting a message moves its session on, so its
envelope never opens again: from then on the plaintext is all there is.
presage used to save the session, then its own copy, tell Signal we have it
and hand it on, and core saves every 1.5 s. An app closed or killed in
between lost the message for good, and Android kills apps as it likes.

Now each thing we decrypt is written to a journal in presage's database, in
the one transaction that moves its session on, as Signal-Desktop does
(`unprocessed`). It's out again once core says it has saved it. What's still
in it when the app opens goes through presage and our receive loop once
more, before anything new. We considered two smaller ways:

- *Tell Signal later*, once core has saved. It would come again, and not
  open: the session has moved on. Holding the session back too would make
  the next message, and every send to that person, wait for core.
- *Read presage's own copies at start.* They're written after the session,
  so the gap would be shorter and still there, and they leave out what
  presage doesn't store: receipts, call signals, and our apps' payloads
  between our own devices.

The journal has no kinds: it holds Signal's content and envelope details, so
receipts, call signals and our own payloads are kept like messages. Left out
are typing (worth nothing after a restart) and retry requests, which reach
us through `tap.rs` and not as content (one lost so is lost, as before).

- **When core has saved it.** What a message comes to goes to core as one
  event with its id (`BackendEvent::Kept`). Each save says how far it goes
  (`Backend::saved`), and only if all of it got to the disk, the friend map
  included. After a save that failed, core says nothing more that run, and
  everything since comes again.
- **Once each.** The id is saved with what it covers: in the messages'
  transaction, or if the state file is written too, in that, which is last.
  So what comes again after core saved it is known by its id, whatever has
  become of it since (deleted, run out, read). If the app ended between the
  two files, everything comes again and the messages are known by author and
  time. A message read here is saved at once, not at the next tick.
- **One notification.** Core notifies as it takes a message in, long before
  it saves. So the journal notes that one is being handed on first, and
  handed on again it's unread and quiet: no notification, no ringing, no
  buzz, no bot answering or alert a second time. If the app ends in between,
  or while it still holds the notification back (see notifications.md), that
  message is only unread. One never handed on is news as ever; an old call
  is told by its age.
- **One that ends the app.** Whatever wasn't saved goes at once the first
  time. If the app ends again before core saved it, they go one at a time,
  each once core has saved the one before: then it's plain which one it is.
  After two tries alone it's left out, with an error in the log, and the
  rest go on. Its row stays a month, though nothing reads it yet.
- **No longer waits.** Opening an envelope was a transaction for each thing
  libsignal stored (two for most messages), then one for presage's copy and
  one to delete it. It's one for the envelope, one for the copy, and one
  that notes it's handed on and deletes the copy. Should a write fail, the
  session hasn't moved and Signal isn't told, so it comes again.
- **Other versions.** The journal is a table made as the database is opened,
  not a migration, which an older version would refuse the database for.
  Older versions leave it alone: what was in it waits until a newer one
  opens it. Ids go by the clock, so a database made anew by linking again
  doesn't start below what core remembers.

Not covered: a message we couldn't decrypt (if the app ends before we ask
for it again, nobody does); what core does after taking one in and hadn't
finished (a followed post passed on, a control group's answer), as before;
and the parts of a control message in several, which core has only in memory
until the last one comes. (Nothing is received before core starts, either:
`Cmd::Listen`.)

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
  the same record. So do we, and since January 2027 libsignal-service itself.
  It also deletes a stale or gone device's record. Signal's apps archive it,
  and so do we.

The deletion did two things we still need. A damaged session, which
libsignal reads but can't write with, was gone after one send: now the new
session takes its place at once, and the damaged one is among the archived,
of which libsignal keeps the last three. And a device that's been unlinked was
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
