## Forwarding a message (`forward.rs`, `engine/forward.rs`, `client/forward.rs`, guild-ffi `forward.rs`, `app/forward.rs`, `lib/forward.dart`)

Signal's Forward: a message, to up to five other chats, with one of your
own after it if you like. In a message's menu on both apps, and on the bar
over one on the computer.

* **It's a message of ours, made anew.** Each chat gets an ordinary Signal
  message by the normal way out (`queue_send`), so that chat's permissions,
  slowmode, AutoMod and disappearing timer hold, and one that fails stays
  there to retry. People on official Signal see nothing unusual.
* **Nothing in it says where it's from.** Not the server, the chat, who
  wrote it, its id or its time: the parts are copied out one by one
  (`engine/forward.rs`), so something new on a message isn't passed on
  until someone decides it should be. That goes for the files too. A
  file on Signal's servers has a name, a key and an upload time, and one
  used again would show it's the same file, so everything is sent as a new
  one: attachments, a link card's picture, a shared contact's photo.
  Photos, videos and voice messages get plain names ("photo.jpg"), as
  theirs are often the time they were saved; other files keep theirs,
  which people read. An older sigcord left the place in a photo, so what's
  forwarded is cleaned as our own is (clean-media.md).
* **No "Forwarded" label.** Signal has none on the wire, and neither has
  any message of ours: it would take a field of our own that says more
  than the person sending may want to.
* **What goes**: text with its formatting, photos, files and voice
  messages with their captions, stickers, the link card, shared contacts.
  A mention becomes the name as we show it ("@Ada"), as the person may be
  a stranger there; someone we've no name for is "@someone", never their
  id, and a nickname from a server isn't used. A server's custom emoji go
  as the text they are in a message, which is what sending one there does.
  A webhook's or a followed post goes without the name it was posted
  under. A quote, a thread and the story a reply answers stay behind.
* **What doesn't**: view-once media, deleted and unsent messages, polls,
  events, calls and notices, as in Signal; nor anything behind an age gate
  we haven't passed. `can_forward` says, and the send holds to it.
* **It pings nobody and runs nothing.** `@everyone`, a role or a
  command, in a server where you may use them, would act in your name
  because someone else once typed it. An invisible character after the @
  or before the / stops that, and only where it would have counted.
* **All or nothing, before anything goes.** Every chat picked is asked
  first (may we post, slowmode, AutoMod on the text and on what's typed
  with it), then the files are fetched, then every chat is asked again and
  the message looked at once more, as it may have been deleted meanwhile.
  A refusal names the chat and nothing has gone anywhere. The message and
  what's typed with it count as one for slowmode, as several files do.
* **Files not here are fetched first**, and the picker says how far that
  has got (`Change::Forwarding`). One Signal's servers no longer have, and
  that this device never fetched, says so. Closing the picker stops it,
  by the picker's own key, so a cancel that overtakes its call still counts.
  They're written straight to the outbox, one copy linked for each chat.
* **What's typed comes second** and waits for the forwarded message to go,
  as Signal sends them. Should that one fail, it goes on its own, as the
  next text in any chat does.
* **The chats offered** are Share's (`share_targets`): ones we can post in
  now, threads not among them. The search is the same too.
