## Stories (`stories.rs`, `engine/stories.rs`, `client/stories.rs`, guild-presage `stories.rs` and `mapping/stories.rs`, guild-ffi `stories.rs`, `app/stories/`, `lib/stories/`)

Signal's stories: a photo, a video or a text card that lasts 24 hours,
posted to My Story (all our Signal connections) or to a group, which
people view, reply to and react to. We do what Signal's apps do, read
from Signal-Desktop (`MessageReceiver`, `sendStoryMessage`, `sendStory`,
`onStoryRecipientUpdate`, `deleteStoryForEveryone`, `stories` duck,
`TextAttachment`, `StoryViewer`, `getStoryDuration`), Signal-Android
(`StoryMessageProcessor`, `ExpiringStoriesManager`, `SyncMessageProcessor`,
`RemoteDeleteSendJob`, `StoriesPrivacySettingsRepository`) and the
server's `MessageController`. The core decides everything; the apps draw.

* **Which come in.** A story is kept if stories are on and it's from a
  connection (not a message request, not blocked) or to a group we're in
  (Android's `StoryMessageProcessor`); ours from our phone come as a sent
  transcript (`SyncMessage.Sent.storyMessage`) with who it went to.
  Anything older than 24 hours goes, here and on restart (expiry runs with
  disappearing messages). At most 2000 are kept. Stories never notify.
* **The list.** My Stories on top, then a row per person or group: rows
  with a story not yet viewed first, then newest first; people and groups
  whose stories we hid (`hideStory` on their contact or group record)
  fold away under "Hidden stories" and never count as unviewed. A row
  opens at its oldest story not yet viewed and runs on into the next row.
* **How long.** Text: 5 s, a second more for each 15 characters past the
  first 15, 2 s more with a link, 4 s if empty; a photo with a caption the
  same, without 5 s; a video its own length, at most 30 s (Desktop's
  `getStoryDuration`). A click (a tap) on the left fifth goes back,
  elsewhere on; holding, Space, typing a reply, the views list or a long
  caption (cut at 200 characters with "...Read more") pauses it. The
  time is a timer, not an animation: with animations off (Android's
  "Remove animations", iOS's Reduce Motion) a story still gets all of it,
  where Flutter would run an ordinary animation at 5% and flash it by.
* **A text card** is Signal's 720 × 1280, scaled: 59, 42 or 32 px text by
  length (under 50, under 200, more), long text on the left, its style
  (Regular, Bold, Serif, Script, Condensed; in fonts the platform has, as
  we ship none of Signal's), colour, an optional highlight, and a colour
  or a gradient behind (angle as Signal's: 0 up, 90 right, 180 down).
* **Viewing.** Showing someone's story views it once: our other devices
  hear at once (`SyncMessage.viewed`), the author only if story view
  receipts are on (the account record's `storyViewReceiptsEnabled`, else
  read receipts). A viewed sync from our phone marks it viewed here.
* **Replies and reactions.** Only when the author allows replies
  (`allowsReplies`; a group story always does). A reply or a reaction to a
  person's story goes to their 1:1 chat, to a group story into the group,
  each with `DataMessage.storyContext` naming the story. In chats the line
  links back to the story ("Ada · Story", what it was) while it's still
  here, and opens it in the viewer.
* **Posting.** Each audience gets its own story and time: My Story goes to
  each connection (minus the list's block list, or only its members),
  sealed sender, through the server's story endpoint, then a sent
  transcript to our phone with who got it and whether they may reply; a
  group story to each member the same way. Videos go without a caption
  and must be 30 s or less (Desktop's `isVideoGoodForStories`); Android
  stops text at 700 characters.
* **A picked file goes by its kind.** The composer shows "Photo" or
  "Video · 0:04" (`story_compose::file_label`), never the file's name:
  Android's photo picker hands over a copy named by its media id
  ("1000000078.mp4", MediaProvider's `PickerDbFacade`), and nothing on the
  phone can learn the real one. Signal's apps show the length too.
* **Ours.** Views come from viewed receipts, counted only from people who
  were sent it; with story view receipts off they're dropped, and we say
  "Views off" ("Enable view receipts to see who's viewed your stories.").
  Replies to our My Story story are counted across the repliers' chats.
  Delete for everyone sends Signal's delete: to the group for a group
  story, else to each recipient, then a transcript with no recipients
  left to our phone (`onStoryRecipientUpdate` deletes it there).
* **Off.** "Turn off stories" (the account record's `storiesDisabled`, or
  our own switch, which wins) hides the Stories button and list, drops
  any that come, sends nothing, and deletes ours for everyone, as
  Signal's apps do.

What presage lacks and we add (guild-presage `stories.rs`): it receives
and stores stories, sets the receive header and marks them viewed, but
libsignal-service never sends with the story flag. We seal our own
sealed-sender envelopes (its session store, libsignal's
`sealed_sender_encrypt`) and post them with gRPC `SendStory` (no access
key, not urgent), fetching prekeys for people we have no session with and
retrying on mismatched or stale devices; the sender certificate is the
one presage keeps, else fetched. Limits: group stories go one person at a
time rather than by sender key; group story replies go without the story
flag on the envelope (Desktop takes them); turning stories off here leaves
presage's receive header as it is, so the core drops them instead.
