## Reconciliation (`planner.rs`, `client/reconciling.rs`)

For each managed group, the planner compares what the manifest wants with
the group's actual state:

* who should be a member (and which managers should be admins)
* the title, the description, and announcement-only

From that it emits Signal group changes. The rules:

* Strangers in open channels are reported, not removed.
* Banned or removed people, and anyone in a role-gated group or the control
  group who shouldn't be there, are removed.
* The owner's client acts immediately; other admins wait a few seconds and
  re-plan, so usually only one client does the work. A manager who takes
  someone out themselves doesn't wait: they may close the app right after,
  and the owner's may be off for days.
* Changes still meet (`group_retry.rs`). Signal's group server takes a
  change only if it names the group's next revision, and answers 409 when
  another change took it first. The owner's devices don't wait, so the
  owner's Mac and phone reconciling the same manifest change both build on
  the same revision, and one is refused; so is an admin who waited while
  the owner was offline and came back. As Signal's apps do, the backend
  fetches the group again, rebuilds the change against it and sends what's
  left: nothing left (the other device added them already) is done. Five
  tries at most, a short random pause between them, so two devices don't
  collide in step. Every group change goes through it: presage's in
  `conflict.rs`; signal-cli tries once itself, then we do; the mock refuses
  stale revisions too, so tests can make a change land in between
  (`interpose`, `race_group_changes`). Only a change that kept meeting
  others, or failed some other way, shows a notice, in core's words
  (`client/group_failed.rs`), never the transport's.
* Phones (presage without group admin) edit the manifest; the next admin
  client that sees it carries out the group changes. `guild-admind` is a
  headless admin you can leave running.
* Who carries out a manifest: its owner and managers, whose clients the
  planner makes Signal admins. A member who is a Signal admin without
  being either (an old owner after a handover) only makes the owner and
  managers Signal admins (`planner::promotions_only`): after a handover,
  only the old owner can promote the new one. A server that doesn't name
  us is left alone, admin or not: the bridge's own server, made while it
  took its PNI for itself, names that PNI as owner (it can still delete
  it: Deleting a server, Made under our PNI).
* Invite links: the control group's Signal link, always set to need
  approval, kept on or off to match `Manifest.invites`. Signal's approval
  is the server's join: letting someone in adds them to the manifest, and
  the planner then approves their request (an add of a requesting member).
  With an open link, admin clients do that for everyone who asks, except
  the banned, and someone just taken out whose request is from before (it
  used to let them straight back in; they can ask again). The planner turns down requests from banned people, and from
  members the control group doesn't want (`sync` off). Those members are
  already in through the channels.
* Many invites (`Manifest.invite_codes`, `invite_code.rs`): Signal has one
  link per group, so Discord's invites are codes on it. We add one field
  (number 0x5347) to the link's `GroupInviteLink` protobuf, holding the
  code and its maker's ACI. Signal's apps decode the link with protobuf
  libraries that skip unknown fields, so to them it's the server's link.
  Our app takes the field off, asks to join with the plain link, then
  sends the maker a 1:1 "🎟️ Asking to join with your invite CODE", which
  reads sensibly in Signal's apps too. The maker's app lets them in while
  the code is good (not expired, not used up, not banned), counting a use.
  A claim that arrives before the request to join is kept ten minutes. An
  open link lets everyone in anyway, so there a code only shows who came
  through it. Anyone who may invite makes codes, only for themselves.
  Their maker, or someone who manages the server, deletes them, and only
  the use count may change, upwards. Concurrent edits merge code by code,
  adding up uses. Resetting the link retires every code with it.

### Until they're out (`removals.rs`, `engine/removals.rs`)

Kicking someone changes the manifest first and Signal's groups after. When
the second part failed, nothing tried it again until something else changed
the server, and nothing said so: the person stayed in the control group,
reading along. So:

* A manifest change that puts someone out of a group (kick, ban, leaving, a
  role lost) notes who and which group. The list is saved with the state, and
  a name comes off only when a change of ours to that group went through, or
  they're let back in. Not when our copy of the group shows them gone: it can
  be older than Signal's. So the removal is always sent, and the backend,
  which fetches the group first, drops whoever isn't in it (nothing left is
  done). presage keeps what it fetched then, too, or we'd go on planning from
  the old copy.
* Members, people only invited and people only asking all count.
* Removals go before everything else, the control group's first, each a
  change of its own. An addition Signal won't take (no profile key known for
  someone) or a title used to share the request and fail it. In the backend,
  such an addition is left out and reported, and the others go.
* What failed is tried again by itself: after 10 seconds, then twice as long
  each time, up to 5 minutes while someone is still in, an hour otherwise,
  plus a little at random so our devices don't try in step. The time is the
  clock's, looked at by the save loop, since timers stop while a phone
  sleeps; after a restart, the start does it. Getting the connection back
  shortens the wait, never to nothing. News of the server in between
  doesn't try the same change early. Signal's 429 stops the whole pass for
  as long as it says; a spam check stops it until answered (or an hour).
  When Signal says no (we aren't its admin any more), we stop.
* Meanwhile the member list has "Still Being Removed" on top, for those who
  may kick, ban or manage roles: who, in which groups, how it's going, and
  Try Again. Where this device can't do it, it says who can. Core writes all
  of it (`MemberList.removing`); the apps draw it. Where we aren't a Signal
  admin we only know our copy, so we show only those it shows.
* The log has a line per group change: a short tag for the group, how many
  to add and take out, the result, the revision and how long it took. No
  names or numbers.

Not covered: sending the manifest change itself isn't repeated if that
fails, and deleting a channel or leaving a server ignores what Signal
answers for its groups.
