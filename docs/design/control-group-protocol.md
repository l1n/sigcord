## Control group protocol (`crates/guild-core-base/src/control.rs`)

A control message is a normal Signal text message:

```
🛡sg1 <msgid> <i>/<n> <base64url(deflate(json))>
```

Chunks are ≤1500 characters, so every client keeps them as plain bodies;
they're reassembled per (sender, msgid). Events:

* `manifest`: full snapshot, for a new server or in answer to a sync
  request.
* `delta`: an edit, as the change against a named parent snapshot. Its id
  is a SHA-256 (verified-garbage) of the parent's id and the change, so ids
  form a chain. A role grant on a 100k-channel server is one 454-character
  message.
* `snapshot_ref`: a full snapshot too big for text (more than 16 chunks),
  sent as the Signal attachment of the same message, with its size and
  SHA-256. Receivers fetch it only from a Signal admin of the control group
  and only when it's newer than what they have; it's checked against the
  hash and inflated with a 512 MB cap.
* `sync_request {server_id, have_version}`: new members and newly linked
  devices get no Signal history, so they ask. The owner and managers answer.
* `reaction {target, emoji, add}`: overlay reactions; `target` is Signal's
  own message identity (group, author ACI, sent timestamp).
* `hello`: marks who runs signal-guilds. Said once, on joining, so a
  device that joins or is linked later never hears it. Any other control
  event marks its sender as well (`engine/who_runs.rs`), and until one
  comes the member list says "Hasn’t started sigcord yet", never "Signal
  app", of someone who syncs. Of whoever was in the server before this
  device had it, only "Not seen on sigcord yet": their hello may have come
  and gone.
* `files_wanted`, `files_again`: someone asks for files that Signal has
  deleted, and someone says where they are again (files-again.md). Neither
  names a file, a message or a channel.

Members flagged `sync: false` (official-app-only people) are kept out of the
control group, so they never see this traffic. Tests check this.

### A moderator's reason (`mod_reason.rs`, `ManifestDelta::reason`)

Kick, Ban and Time Out take Discord's optional reason, and the audit log
ends the line with it ("Ada banned Linus: spamming"). It rides on the
change itself, as `reason` on the `delta`, not on the ban list or the
member: the manifest has nowhere to keep it, and shouldn't, since it's
about one edit, not the server's state.

It sits outside the delta's id. Our types have no `deny_unknown_fields`,
so an older app drops a field it doesn't know, then hashes the rest to
check the id; we hash without the reason too, and both agree. Hashing it
would make every older app reject the change (`mod_reason_compat.rs`
checks a change decoded off the mock network with the older type, and
`fixtures/moderation_before_reasons.json` that older changes still
verify). Signal still vouches for it: a delta is only taken from its
author. A full snapshot carries no reason (it's never serialised), so a
member who catches up that way sees none, as they see no audit log from
before they joined.

Core cleans it going out and again coming in: one line, trimmed, at most
512 characters (Discord's limit), read no further than that. At its
longest a kick or ban grows by a couple of the 1500-character chunks,
far below the 16 that go inline. It's no secret: everyone in the server
on sigcord gets the change, the person it's about included, since they're
still in the control group when it's sent; the field says so.
