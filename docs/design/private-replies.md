## Replying privately (`engine/private_reply.rs`, `Client::quote_of`, `app/reply_privately.rs`, `lib/reply_privately.dart`)

Signal's Reply Privately: a message in a group, answered in your own 1:1
chat with who wrote it. It's in a message's menu on both apps; it opens that
chat with the reply ready in the composer.

* **An ordinary message whose quote names its group** (`Quote.group`, the
  proto's `Quote.groupId`). Nothing else marks it. An app that doesn't know
  the field shows an ordinary reply, its original "not found".
* **Who can be answered**: a person other than you, not blocked, for a
  message not deleted. Not a webhook's, a bridged or a followed post: its
  author only carried it. `can_reply_privately` says, and `quote_of`
  refuses the rest ("That message can't be answered here."), so a reply
  meant for one chat can't be sent to another by a slip of an app. A group
  that has ended, or where you can't post, doesn't matter: it isn't posted
  to.
* **Whom you'd answer privately you have often never written to.** The chat
  opens ready to write in, as Signal's do (message-requests.md). Where
  they wrote first and wait for an answer, that comes first, and the
  reply is kept behind it.
* **What's taken of one that comes in** is what Signal's apps take
  (Signal-Android's `isPrivateReplyAllowed`): in a 1:1 chat, never Note to
  Self, of a message by the other of the two. So nobody can show you words
  as a third person's, out of a group you can't look them up in. Else the
  quote goes and the message stays. The same goes for history that's
  imported.
* **The quote says where it's from** ("Book club", "#general · Night
  Owls"), and a click goes there, into the thread if it's in one. A group
  we don't know isn't named: its id means nothing to read.
* **`replyPrivately`, one of the account's capabilities.** Signal's apps
  offer it only to people whose every device has it, so without ours
  they'd never offer it for your messages. We say so on each connection
  (`declare_capabilities`). Ours is offered whatever theirs is, as the
  older app's ordinary reply loses nothing.
* **A Signal backup's** (`privateReplyGroupRecipientId`) keep their group
  too.
