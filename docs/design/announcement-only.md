## Announcement-only groups (`engine/announce_only.rs`, `client/send_rules.rs`, guild-presage `stored_group.rs`, `third_party/presage`, guild-signalcli `revisions.rs`)

Signal's "Only admins can send messages". Signal's servers can't enforce
it: messages go sealed sender, so the server doesn't know who sent one.
Signal's apps enforce it, at both ends. So do we, from the same group
state, so that someone on sigcord can neither post where official Signal
would stop them nor see a post official Signal hides. An announcement
channel is a Signal group with the flag on (the planner sets it), so all
of this holds there too.

* **Sending.** Core refuses a non-admin's post up front, in core's words
  (DESIGN.md, What we type). Reactions, votes and pins aren't posts.
* **Receiving: dropped as Signal-Android drops it.** Decision: core drops
  what Signal-Android drops, by its rule. Source: Signal-Android
  `MessageContentProcessor.handleGv2PreProcessing` (commit `c05596c6`,
  2026-12-18). After updating the group to the message's revision, in an
  announcement group, from someone not among its admins, it ignores:
  * a data message or an edit with `hasDisallowedAnnouncementOnlyContent`
    (`SignalServiceProtoUtil.kt`: a body, attachments, a quote, a link
    preview, body ranges, a sticker or a new poll);
  * typing (also in `shouldIgnore`).

  Reactions, deletes, votes, pins, payments and shared contacts are kept.
  So are our own messages from another device: Android doesn't check sent
  transcripts. Signal-Desktop (`handleDataMessage.preload.ts`, commit
  `2ad75a9d`) drops every data message that reaches it from a non-admin
  there; its reactions and deletes come another way. We follow Android
  because its list is explicit. Server control traffic is kept too: it
  isn't shown, and it keeps everyone's view of a server in step. History
  copied in isn't filtered, because those posts may be from before the
  group was closed. `Engine::not_for_announcements` decides; `handle`
  drops what it says, as it drops what blocked people send.
* **The group's state first.** The check is only right against the group
  as of the message's revision, so both backends pass a group's new state
  on before the message's events. A post from the moment the group
  reopens isn't dropped against the old state. presage has already fetched
  and stored the group. signal-cli has stored it, and we read it with
  listGroups.
* **Where the flag comes from.**
  * presage's stored group keeps it (`third_party/presage`, its
    SIGCORD-PATCH.md). presage fetches the whole group whenever a message
    names a newer revision, and our own changes save the group they fetch,
    so the flag is right in the same update as the rest of the group, and
    from disk at start. Before this patch, presage dropped it. We kept it
    in memory, fetched it again in the background after every change and
    on every start, and took the group as open until that came back, or
    for good if the fetch failed. A group stored before the patch reads as
    unknown, is shown as open as before, and is fetched once a run until
    one fetch has saved it.
  * signal-cli reports it in listGroups (`permissionSendMessage`). We read
    a group again when a message is marked "UPDATE", and now also at any
    revision new to us. presage attaches no signed group change, so a
    change made from sigcord's phones or desktop arrives as "DELIVER", and
    the admin daemon didn't see it until it restarted.
  * Not from the signed group change some messages carry: presage doesn't
    apply those (it fetches), and libsignal-service's
    `decrypt_group_change` doesn't check the server's signature, so any
    member could forge one that opens or closes the group.
* **The other access fields** (who may edit details and add people, and
  the photo) were always in presage's stored group and come with every
  fetch. listGroups gives signal-cli the access fields but no photo.
* **The phone catches up after a refusal.** A send refused as "not_joined"
  or "admins_only" reloads the channel list, as a timeout's already did,
  so a stale chat's box closes.
