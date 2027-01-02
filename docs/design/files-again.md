## A file Signal has deleted can be had again (`files_again.rs`, `engine/files_again.rs`, `client/files_again.rs`, `store/again.rs`, `client/fetch_new.rs`, guild-presage `same_file.rs`, `phone_files.rs`, guild-signalcli `uploads/`)

Signal's servers keep a file for some 45 days. One nobody had scrolled to by
then never came, and a new member's old photos were dead though others had
them. Now an app asks: first who has it for certain, then who may.

**When a file is gone.** The servers say so (404, or 403 from the oldest of
them, as Signal Desktop reads it: `downloadAttachment.preload.ts`), or its
pointer is older than 90 days, twice what Signal holds a message for. Signal
Desktop draws the line there too (`AttachmentDownloadManager.preload.ts`,
"a generous buffer"): a file may outlive the 45 days a little, and one
question to the file server is cheaper than one to a whole server's members.
It's remembered, so a dead photo isn't asked of the servers each time it's
drawn. (It was, and three in a row stopped every download for a minute, as a
failing network does: slow-networks.md.)

### The same file, or none

Whoever answers mustn't be able to hand over another file. What Signal sends
with a message, the pointer, has the file's key and a **digest**: the SHA-256
of the encrypted file, over its IV, its ciphertext and its MAC. The same file
under the same key and the same IV is the same bytes again, so the digest
that came with the message still proves it.

* **The asker takes only a place.** An answer says where the file is now
  (`3/name/1767225600000`: which file server, under what name, since when)
  and nothing else. One function writes and reads that, for the apps and the
  bridge (`files_again::Place`), and takes only a name on one of Signal's
  two file servers: it goes into a URL. Key,
  digest, size, type and name stay those of our own message. What's
  downloaded is hashed before anything else looks at it, and another file is
  thrown away. So it doesn't matter who answers, or whether they're honest:
  nobody has to be trusted.
* **The answerer needs the IV.** Key and digest are in its own copy of the
  message, the file is on its disk, and the IV was the first 16 bytes of what
  it downloaded, which we threw away. Now it's kept beside the file with the
  length it was padded to (20 bytes; `Backend::attachment_sealed` calls the
  two a file's *seal*). Before it uploads, it makes the encrypted file again and checks
  the digest itself: a file that changed on disk is never offered.
* **Files from before this.** The IV can't be worked out from the file, the
  key and the digest. But while Signal still has the file, its first 16 bytes
  are the IV: they're fetched, those alone, one file each five seconds, the
  ones Signal deletes soonest first, for every file here whose pointer is
  under 45 days old, and for what we send ourselves. A server that sends the
  whole file all the same is hung up on after 16 bytes, and one that fails
  doesn't count as a failed download (slow-networks.md): nobody is waiting
  for it. **A file downloaded longer ago than that can't be proved, so
  it's never offered**, though the person who has it sees it as ever. Nor is one that came
  from a Signal backup or from our phone (below): the phone uploads it under
  a new IV.
* **What we didn't do:** trust several members who say the same (they may be
  one person), or the message's author (they could swap their own photo a
  year later, and nobody would see that it was another).

### Asking the server's members

Two events in the control group (control-group-protocol.md). Older apps skip
them.

```
files_wanted {id, key, at, files: [name…], except: [member…]}
files_again  {id, key, files: [n…], coming: [n…], data}
```

* **A file has no name others can read.** In `files` each is the first 12
  bytes of SHA-256 over the request's id and the file's digest. Who has the
  message can tell which it is; to everybody else it's noise, and the same
  file has another name in the next request. So neither the channel nor the
  message is said.
* **The answer** is sealed as history's is (history-for-new-members.md):
  X25519 between a fresh key and the request's, HKDF-SHA256 bound to the
  request's id, ChaCha20-Poly1305. Inside are the places. Outside is only which of
  the request's files it covers, by number, so that others don't upload them
  too. `coming`: those being uploaded now.
* **Who may.** The asker asks only for a file on a message in a channel it
  can see. The answerer looks up which messages have the file, and answers if
  one of them is in a channel of that server which the asker may see, by the
  manifest and by Signal's own list of the group's members, and which it may
  see itself. Never for a message that's view-once, disappearing, deleted, or
  a bridge's that's held back (bridges.md), nor for a picture that isn't one
  of the message's files. The asker checks the same of whoever answers.
* **Who answers first.** The owner and our own other devices at once, if the
  request is under a minute old. Everyone else gives them 3 seconds, and then
  waits a random time of up to 30 more, picked so that the first comes early where many have the file
  and few others come near it, however many there are (the timers of
  multicast's "NACK suppression", RFC 5740). Then whoever is first says what
  is `coming`, if it's over 1 MB or more than five files, and the others hold back for 3 minutes. If
  no file has come by then (the app was closed), the next one takes over.
* **A place that's still good is given as it is**: a file uploaded for one
  member in the last 30 days isn't uploaded for the next.
* **The new place goes on our disk**, asker's and answerer's both, so later
  answers and the history we give new members have it.
* **A cheat** can send a wrong file, or say it's coming and send nothing. The
  asker then asks again, once, with them in `except`, and for a day heeds
  nothing they say of files. Those who have the file don't heed them for that
  request either.

### How much, and why

| | | Why |
|---|---|---|
| Files in a request | 50 | A screen of a chat's photo grid, in one control message |
| Before it's sent | 3 s | So that a screenful is one request |
| Between two, for a server | 30 s | Scrolling past 500 dead photos is a handful of requests |
| Waiting to be asked for | the last 200 | What was scrolled past longest ago is dropped: it's asked for when it's seen again |
| Requests a day, for a server | 20 | 1000 files; a button press isn't counted, but waits out the 30 s |
| Nobody had it: again after | 24 h | Or by the button |
| An answer is waited for | 3 min, or 10 from the last "coming" | Then the box says that nobody has it. One that comes later still counts, for 7 days and for our last 40 requests: whoever has it may have been away |
| Requests answered | up to 7 days old, 100 a day from one member | The same 7 days; five times what an app of ours asks in a server by itself |
| Uploaded for others | 250 MB a day, 100 of it for one member | 3 minutes of a 10 Mbit/s line. Signal allows an account 1 GB at once and 1 MB a second after (Signal-Server, `RateLimiters.java`, ATTACHMENT_BYTES) |
| Between two uploads | 3 s, one at a time | Signal allows one each 1.2 s, and 50 in hand (ATTACHMENT): those are for what the person sends |

An answerer uploads only on Wi-Fi or a cable, and waits while something of its
own is going out. A phone that's on mobile data stays silent.

### What a stranger in the group could learn

Everyone in the server's control group sees that Ada asks for twelve files,
when, and that Bo has nine of them. They don't see which, of which channel, or
from whom. One who can see the channel, or once could, can tell which files
she means: they have the message too, and learn that she looked at it. Bo's
answer shows that his app is open, on Wi-Fi, and keeps files. That's what his
switch is for.

Nobody outside the group sees any of it; Signal sees an upload and a download
as it always does.

### Opting out

*Share files when a member asks*, in Data and storage, on every device and on
at first. Off: this device uploads nothing for anyone and says nothing, which
is what an asker hears from someone who hasn't the file. It can still ask.
It's the device's own, like the rest of that page, and a server's admins have
no say in it. The page says what it costs: your connection, Wi-Fi or a cable
only, up to 250 MB a day.

### Our own phone

Signal has this for linked devices: a sync message that names one message
(`AttachmentBackfillRequest`, 24 in SignalService.proto), and the phone uploads
its files again and answers (25) with a pointer for each, in the message's
order, or that one is PENDING, or gone for good (TERMINAL_ERROR), or that it
hasn't the message. It works in every chat, and official Signal on the phone
answers.

* **We ask as Signal Desktop does**
  (`ts/jobs/helpers/attachmentBackfill.preload.ts` at 2ad75a9d): the chat (the
  group's id, or the person's ACI), the author's ACI and the sent time.
* **Only when the person presses the button.** Desktop too waits for a person
  (`AttachmentDownloadManager`, `isManualDownload`), and it has a reason: the
  phone uploads all the message's files, on whatever connection it has, and
  an iPhone puts up a notification for each message it's asked about
  (`AttachmentBackfillManager.swift` at 8bbac786,
  `notifyUserOfAttachmentBackfill`). Scrolling must not do that. So what's
  asked by itself is asked of the members.
* **The waits** are Signal-Android's (`AttachmentBackfill.kt` at c05596c6):
  30 seconds for a first word, and 2 minutes more while it says PENDING. In a
  server the members are asked after 10 seconds without a word, which is
  Desktop's whole wait: the phone may be off.
* **Its pointer is taken whole**, key and digest too, as it's from our own
  account. Android uploads under the same key and a new IV
  (`AttachmentUploadJob.kt`), so the digest is another, and the file can't be
  proved to others by the old one: this device doesn't offer it to those who
  have the message from Signal. New members get the phone's pointer with
  the history we give them, as honest as the rest of it.
* **We never answer one.** Only the phone does, and we're never it.

Plain groups and 1:1 chats have only this. Our own other sigcord devices could
help there, but there's no place to ask them that official Signal wouldn't
show as a message to ourselves.

### The bridge

What came from Discord, the bridge can fetch from Discord again. It's a member
like any other, so it's asked like any other, and core does all but fetching
the file:

* Its backend says what a file's pointer proves and uploads the same again:
  `Backend::file_mark`, `put_again`, `file_at` (`backend.rs`), as
  guild-presage's do (`same_file.rs`).
  Tested against each other: guild-presage opens what the bridge put up again.
* For each file it puts on a copied message it hands over the seal, once the
  message is in core's store: `Client::keep_seals`. The store needs no file
  for it. `bridge.redb` has it too, so what was copied before core took them
  went to it at the first start after, all at once, and a mark there says
  so.
* It gives `Client::files_from(source)` a `FileSource`: `file(message, index,
  attachment)` → the file's bytes, or nothing. `message` is group, author and
  time, which `bridge.redb` knows the Discord message by; `index` is which of its
  files. Core asks it only for a file that's wanted, allowed, and not on the
  disk, one at a time, inside the day's allowance, and waits up to 2 minutes.
* **The bytes must be those that were uploaded**, after the place and dates
  were taken out and the photo made smaller. Core makes the encrypted file
  from them and checks the digest; if a new version cleans a photo another
  way, the file isn't the same any more and isn't offered. So: the same steps, in the
  same order, and a change to them costs the old files.
* As the server's owner it answers at once. Where it only joined, it waits its
  turn like everyone.
* While a channel's past is being copied nobody is given anything in it, as
  nobody sees it yet (bridges.md).
* The day's allowance is a person's. The bridge's is 2 GB (800 MB of it for
  one member): a whole server's old photos may be asked of it alone.
* They go up by the same uploader as the files being copied, one at a time in
  the order they came, and behind live messages' (bridges.md, No room on
  Signal's servers). Signal takes one each 7.5 s or so, so a screenful may take
  minutes: that's why more than five files are announced, however small.

### Computers fetch new files as they arrive

So that somebody has them. On a computer, at first, every file that comes in a
message is fetched, by the rules for what comes by itself
(storage-and-downloads.md): up to 25 MB, the kinds chosen there, not from
message requests or people we've blocked, not what was deleted here by hand.
Phones fetch what's shown, as before.

* **One at a time**, newest first, and it waits while anything on the screen
  is loading, and while something of ours is going out.
* **After a start** it goes through what came while the app was closed, back
  to where it had got to. That's one time kept in the state: no list to keep
  right. A message's file that's here is skipped.
* **From when it's first on**, not before: nobody wants 45 days of every group
  at once after an update. Nor what comes with a phone's history or a
  member's.
* **It stops when the disk has less than 10 GB free**, and goes on when
  there's more. Below that a Mac starts to clear its own caches, and Windows
  warns. The page says so.
* **It never asks anybody** for a file that's gone: it's for new ones.
* *Keep new files on this computer* turns it off. It stands right under the
  ticks for what downloads by itself, so its name says what it's for, keeping
  them, and its text begins with what happens without it.

### What people see

The box the picture will have says "Signal no longer has this. Asking members
for it…", then the picture comes into the same box. If nobody has it: "Nobody
we asked still has this.", and **Ask Again**, short enough for one line of a
file's row. In a chat with nobody to ask but the phone it says "Signal no
longer has this." and **Ask My Phone**; one that wasn't asked for because too
much was today has **Ask for It**. A strip of a picture has the words beside
the button, and the computer's viewer and the phone's say the same over the
dark. The words are core's (`files_again::words`), the same on phone and
computer, and a voice message and a file have them on their own lines.
