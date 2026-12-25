## Groups in common (`engine/in_common.rs`, `client/in_common.rs`, guild-ffi `in_common.rs`, `app/in_common.rs`, `lib/in_common.dart`)

Selecting someone shows what you share with them, as Discord's profile
shows Mutual Servers and Signal's chat details show "N groups in common"
(and the top of a 1:1 chat, "Member of A, B and C").
`Client::groups_in_common(&Aci)` answers for both apps.

* **Only what we hold.** It's read from the Signal groups we're in and the
  members they list: no network, nothing asked of anyone. A group counts
  when it lists both of us as full members, so it shows nothing those
  groups' own member lists don't. That's Signal's rule too.
* **Active members only.** Invited and not yet in (`pending`), asking to
  join (`requesting`), gone, or banned from the server (the manifest's
  bans count at once, before reconciliation takes them out of the groups)
  don't count. Nothing for ourselves, and a 1:1 chat isn't a group.
* **A server counts once.** However many of its groups we share, it's one
  entry, with the channels we share under it in the sidebar's order. A
  channel shows only if we can open it: hidden channels stay out, and so
  do age-restricted ones until we've said we're 18 or over. A server whose
  channels we don't share still counts when we're both in its control
  group. Discord shows your nickname for them in each mutual server, and
  so do we.
* **Plain groups** are the groups outside any server, as Home lists them.
  "Hide and mute plain Signal chats" hides them here too, and the app's
  own groups (the update group) stay out, as they do from Home (see
  DESIGN.md, One watcher, in core).
* **A few, then all of them.** Someone can share dozens of groups with us
  (one real case has 71), which made a card taller than the window. Core
  says what a card draws: at most five rows, servers first, each kind most
  recently active first (then by name), and past five the last row is
  "Show all 71" (`few_servers`, `few_groups`, `show_all`). A server shows
  six channels at most, the last of them then "+9 more". Either opens the
  whole list, with a search over it by New Message's rule
  (`InCommon::matching`): servers, nicknames, channels and groups. The
  counts, "Member of…" and the caution are about everything we share, never
  just the few.
* **Words.** Core writes the summary ("1 server and 2 groups in common",
  "No servers or groups in common") and Signal's "Member of A, B and C"
  (three names, then "and N more"), so the apps say the same thing. As
  Signal does, a stranger's message request with nothing in common adds
  "Review requests carefully." (`InCommon::caution`, which the phone asks
  for with `request`): at the start of the chat, and on phones in its
  details too, which weren't told the chat was a request before.
* **Where.** The friend map's card, as one line until clicked or tapped.
  Desktop: the profile card and the member panel, and the start of a 1:1
  chat, with each place as a chip. Phones: the profile and member sheets
  (one line until tapped), the start of a 1:1 chat (Signal's line; a tap
  lists them) and its details sheet (listed). Every entry opens its
  server, channel or group, and a server opens its first channel we
  share. From the map, the map closes first; on phones, Back returns.
