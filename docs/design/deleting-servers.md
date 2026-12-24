## Deleting a server (`delete_server.rs`, `engine/deleted.rs`, `client/delete_server.rs`)

Discord's Delete Server, the owner's alone: the server goes for everyone,
with its messages. Signal can't delete a group, so deleting one of ours
means emptying its groups. In order:

1. The owner's client makes the deletion, an edit like any other
   (`Manifest::deleted`), and forgets the server at once: from then on it
   only finishes the job. The state is saved before anything goes out,
   so a crash at any later point picks up at the next start.
2. The deletion goes to the control group first. Members' sigcord takes
   it while they can still be told, and forgets the server too.
3. Then, group by group, everyone else is taken out (members, the
   invited, those asking through the link) and the link turned off, in
   one change per group, through `group_retry` like any other. Each round
   is planned again from the groups as they are now
   (`delete_server::plan`), so someone let in meanwhile, by another admin
   or a 409 that hid them, goes in the next round; a few rounds, then it
   waits. Someone new in a group it's still emptying sends it back to
   work at once.
4. Once a group holds only the owner, the owner leaves it (channels
   first, the control group last). A group where the owner isn't a Signal
   admin, and so can't empty, is left as it is.

Until every group is done the deletion carries on by itself: at each
start, every minute while it can't, and when Delete Server is asked
again. Failures say so once, in core's words (`group_failed.rs`).
Only the device that deleted it finishes; the owner's other devices just
forget the server, as members do.

People on the official Signal app only see themselves removed from each
group, and keep the messages they have: we can't take those back.

### Making it stick

A deletion is final, and every client has to end there whatever it saw
first. So a deleted snapshot outranks every other (`supersedes`), and
nothing is built on one (`validate_update` refuses any edit whose parent
is deleted). A deletion changes nothing else, so it's checked without
its parent: it counts from whoever owns the server now, as the client
knows it. That shuts out an owner who has handed the server over and
deletes from an older snapshot, and a Signal admin of the control group
can't put one in a catch-up snapshot (`catch_up_ok`). The field is left
out while false, so every other snapshot and delta hashes as before; an
older app can't check a deletion's id, turns it down, and just sees its
groups emptied.

### What members keep

Nothing of its messages, as in Discord: they're erased here and on disk
(`erase_group`). A client keeps a small `DeletedServer`: the name, the
owner, its groups. While we're still in one of those groups (the owner
until it's emptied; anyone the owner couldn't remove), it's hidden like
the app's own groups, nothing from it is taken in, and no snapshot of the
server is accepted again, so a member who missed the deletion can't bring
it back by answering a sync request. Members are told "‹owner› deleted
‹server›." ("You" on the owner's other devices); the device that deleted
it isn't.

### The bridge's own servers (guild-admind `bridge/own.rs`)

The Discord bridge makes a server per guild, and unbridging one leaves
it behind, empty. The dev bot's socket lists the servers the bridge's
account owns (`own-servers`) and deletes one (`delete-own-server`), so
Fletcher can clear them away; nothing else in the daemon deletes. It
deletes only what is plainly the bridge's to delete: a server it owns
and made, which is a guild record not attached to anything (that only
comes from making the server; one it was let into, or handed, stays its
people's even if the bridge owns it), with no channel still bridged, and
nobody else in it unless asked with `force`. The server's guild records
go with it, so bridging that guild again makes a new one. Socket ops take
their turn with Fletcher's requests, since both change what the bridge
remembers.

### Made under our PNI

Before it read its ACI from signal-cli's store, the bridge took its PNI
for itself (contact discovery names our own number by its PNI). A server
it made then names that PNI as owner and only member, while Signal has
the account, by its ACI, alone in the server's groups. Running as its ACI
now, the bridge isn't named in it, so nothing carries it out
(Reconciliation, Who carries out a manifest) and Delete Server's owner
check turns it away.

It's still ours, and `Client::delete_pni_server` deletes it, from the
PNI the backend gives (`Backend::own_pni`; signal-cli's asks discovery
once). No deletion goes out: the PNI can't sign one as the owner, and
nobody is there to read it. The server is forgotten as a deleted one is,
and its groups left as above. Since nobody can be told, only a server
nobody but us could have used goes: the PNI its owner and only member,
and nobody else in any of its groups, invited or asking to join included
(`delete_server::pni_refusal`), judged on the groups read from Signal
just before. The bridge's `own-servers` lists such a server (`pni`), and
`delete-own-server` wants it made by the bridge and unbridged, as any of
its own; `force` doesn't skip the rest.
