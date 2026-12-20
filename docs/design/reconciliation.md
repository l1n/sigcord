## Reconciliation (`planner.rs`, `client.rs::reconcile`)

For each managed group, the planner compares what the manifest wants with
the group's actual state:

* who should be a member (and which managers should be admins)
* the title, the description, and announcement-only

From that it emits Signal group changes. The rules:

* Strangers in open channels are reported, not removed.
* Banned or removed people, and anyone in a role-gated group or the control
  group who shouldn't be there, are removed.
* The owner's client acts immediately; other admins wait a few seconds and
  re-plan, so usually only one client does the work.
* Phones (presage without group admin) edit the manifest; the next admin
  client that sees it carries out the group changes. `guild-admind` is a
  headless admin you can leave running.
* Invite links: the control group's Signal link, always set to need
  approval, kept on or off to match `Manifest.invites`. Signal's approval
  is the server's join: letting someone in adds them to the manifest, and
  the planner then approves their request (an add of a requesting member).
  With an open link, admin clients do that for everyone who asks, except
  the banned. The planner turns down requests from banned people, and from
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
