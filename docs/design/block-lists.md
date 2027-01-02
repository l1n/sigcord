## The phone's block list (guild-presage `block_list.rs`, libsignal-service `block_list.rs`, presage `manager/block_list.rs`)

Someone blocked or unblocked on the phone reaches us three ways: as an
answer about that one person, in the account's storage, and as the whole
list, which replaces ours. This is the last. It empties ours when it's
empty, so what we take for an empty one matters: read wrongly, everybody
the user has blocked can write to them again.

* **Two formats.** In late 2026 Signal gave the list new fields
  (`blockedAcis`, `blockedE164s`, `blockedGroups`, each with the time of the
  block), and says it'll remove the old ones. Its phones send both for now.
* **Where the new field has anything, the old one doesn't count**, as on
  Android, iOS and Desktop. Added up, somebody whom only a stale field still
  names would stay blocked. Android and iOS choose for each kind by itself,
  Desktop for the whole list; we do as the phones, so that a list with its
  groups in the new field and its people in the old one doesn't read as
  nobody.
* **An empty list unblocks everybody.** That's what a phone sends after its
  last unblock: there's no other way to write it. So does a list with groups
  alone.
* **A list with only things we don't know isn't an empty one.** It means
  that Signal changed the format again and that whoever is blocked is named
  where we don't look. protobuf drops fields it doesn't know without a word,
  so by what's left such a list looks just like an empty one.
  libsignal-service compares the list's own bytes with what we read of them:
  if nobody is named and there was more, the list is left out, with a line in
  the log ("a block list in a format we don't know"). Ours stays as it was,
  and the answers about one person and the storage still come. Seeing that
  line means: get Signal's new `SignalService.proto`, and read the new field
  in `named`.
* **A list we can read only in part unblocks nobody.** Signal's apps skip an
  entry they can't read and unblock whoever isn't among the rest; that could
  be the one they skipped. We block those it names and leave the others.
* **Numbers** block the contact who has that number, as in Signal's apps.
  **Groups** are left alone: a group blocked on the phone comes with the
  storage (Android doesn't take them from a list either).
* **We never send one.** Blocking here tells our other devices of that one
  person (`answer_request`). presage also answered any device that asked for
  the list, in the old fields, and with an empty one if it couldn't read its
  own, which would have unblocked everybody on the phone too. Only the
  account's primary device answers in Signal's apps, so now only that does
  in presage: in both formats, and not at all if it can't read its list.
  Nothing of ours waited for that answer: we ask the phone for its settings
  and keys, never for the list. A second linked sigcord gets the phone's
  blocks with the storage as it's linked, and every later list and answer
  from the phone itself. Signal Desktop does ask; the phone answers it.
