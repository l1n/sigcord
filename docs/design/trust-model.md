## Trust model (`manifest.rs`, `engine.rs::accept`)

* **First snapshot** of a server is accepted only from a Signal admin of the
  control group (or its owner), and only if that sender is a manager in the
  snapshot itself. Signal's server enforces who is a group admin, so a plain
  member can't forge one.
* **Later snapshots** name their parent exactly: `(version, author, digest)`,
  where the digest is SHA-256 of the canonical JSON. Each change is checked
  against the sender's permissions in *that parent*, so every client judges a
  snapshot the same way even when two admins edit at once. Valid snapshots
  are remembered even when they lose a conflict, because later edits may build
  on them. A snapshot whose parent hasn't arrived yet waits until it does.
  The current manifest is the highest valid snapshot by (version, then lower
  author ACI, then lower digest). The property test
  `snapshot_acceptance_is_order_independent` checks that any delivery order
  ends in the same place.
* **Losing an edit race.** When a snapshot that isn't built on our last
  edit replaces it, our client redoes the edit on the winner
  (`delta::rebase`) and publishes again. What we changed takes our value
  and the rest keeps the winner's. Roles, channels and members merge field
  by field, and a member's role, follow and interest sets item by item: a
  permission just taken from a role isn't put back by somebody who recoloured
  one, nor a channel just closed opened by a rename. The redo is validated like
  any edit, and gives up after losing many times in a row. Without it, two members
  following channels or starting threads at the same moment would silently
  lose one of the changes (`concurrent_edits_both_stick`).

The permission rules:
  * server settings need `manage_server`
  * channels need `manage_channels`
  * emoji need `manage_emoji`
  * roles need `manage_roles` and must sit strictly below the sender's top
    role, and can't grant permissions the sender lacks. That includes
    @everyone's permissions, and assigning a lower role that carries
    permissions the sender doesn't hold (both found by the property tests)
  * invites need `invite_members`, kicks `kick_members`, bans `ban_members`,
    all with hierarchy checks
  * anyone may change their own nickname or sync flag
  * ownership and the control group can only be changed by the owner
* **Catch-up:** a client that missed intermediate versions may not be able
  to validate the diff. It still accepts a newer snapshot from a sender who is
  a Signal admin of the control group and a manager in the new snapshot, as
  long as ownership is intact. Such a person could already remove anyone at
  the Signal level, so this grants nothing new.
* Signal authenticates every sender, so `updated_by` must equal the sender.
* **Copies sent on** are refused by that rule: a full snapshot counts only
  from its last editor, though any manager answers a sync request. The id is
  a hash of the edits that led to it, not of what the snapshot says, so
  nothing in a full snapshot shows that it is what that editor published. If
  we took them, a manager could put anything under someone else's name, and
  under the id of a real edit: the apps that took it would hold a different
  server from the rest and never notice, as the ids agree. The cost: a new
  device whose server was last edited by someone who's away waits until they
  are back, or until any manager edits (`tests/it/relayed.rs`).
