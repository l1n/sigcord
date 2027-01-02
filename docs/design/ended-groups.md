## Ended groups (`engine/ended.rs`, guild-presage `ended.rs`, `third_party/presage`)

In official Signal an admin can end a group, for good: "End group", or "End
group and delete messages". Nobody can send or call in it any more, or change
it. We can't end one, but we have to notice: to sigcord such a group looked
alive, and Signal's servers kept taking what people wrote in it (it's sealed
sender, so they can't tell), while every official app threw it away.

* **Nothing goes in.** Core refuses posts, reactions, votes, pins, edits and
  deletes (`Hold::Ended`), its admins' too, and both apps draw core's line in
  the composer's place: "You can't send messages because the group has
  ended.", Signal's own words. There's no call button, and its settings say it
  has ended and offer no change. A text still waiting its turn when the end
  comes isn't handed to Signal (`Client::to_backend`).
* **What was written meanwhile shows as not sent.** Between the end and our
  hearing of it (an app that was closed, a phone without a connection), our
  messages went and looked sent. Once we hear, each that went after the end
  shows as one that couldn't be sent does, with the same line under it and
  only Delete: Retry would do it again. Delete takes it off this device;
  nobody else has it.
  * "After" is by when the message with the end went, by Signal's clock,
    against our message's own time, by this device's. A clock that is minutes
    off gets the messages of those minutes wrong. Only the label is wrong
    then, so we don't correct for it.
  * A message may go long after its own time (Retry, a slow upload), so the
    last of those are remembered with when they went (`Engine::went`), for
    this run: the end is heard moments after the connection is back.
* **What others send into it is dropped**, as Signal-Android does
  (`MessageContentProcessor`, 8.40.2), but only what was sent after the end.
  Android goes by the order of arrival; we may fetch a group's newest state
  before we've read all that was waiting, and that would lose messages from
  before the end. A server's control traffic isn't dropped, as in
  announcement-only groups.
* **Two ways to know.**
  * The group as the server gives it says so (`terminated`), whenever
    presage fetches it. Not since when: then nothing is called unsent or
    dropped.
  * The message that carries the change says when. We take it only as the
    group server signed it, for that group (guild-presage `ended.rs`): anyone
    in a group can send a message with a change in it, and
    libsignal-service reads one without checking who signed it. This is also
    the only word of an "End group and delete messages", which leaves nobody
    in the group for the server to let in.
* **Kept without a migration**, beside the announcement-only flag in
  presage's stored group (`third_party/presage/SIGCORD-PATCH.md`). Groups
  stored before are fetched once after the update, in the background, so
  ones that ended long ago are found too. An older version opens the
  database as before, and forgets the flag.
* **Leaving one** takes it off this device alone: Signal takes no change to
  it. A phone keeps showing it.
* **Servers.** A channel whose Signal group was ended says so in the
  composer's place, and the planner leaves it alone. The channel has to be
  made anew by hand; its old one can be deleted.
* **Not done.** We don't delete anything for "End group and delete messages":
  that's a promise of its own, and we don't say we keep it (our devices don't
  declare the capability, so the admin sees that we can't). Nor do we say who
  ended it. The bridge's signal-cli says a group has ended but not when, so
  there only sending stops.
