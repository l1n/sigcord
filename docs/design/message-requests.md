## Message requests, and a chat we open ourselves (`engine/opened.rs`)

A 1:1 chat with somebody we've never accepted is a message request: Accept,
Block or Delete stand where the composer would (`dm_words::request_gate`).
The rules are Signal's, read in Signal-Android (`RecipientUtil`,
`IndividualSendJob`) and Signal Desktop (`isConversationAccepted`,
`enqueueMessageForSend`).

* **An empty one asks nothing.** Message on somebody's profile, or Reply
  Privately, opens a chat with a composer. We used to show "Message request
  from Ada" there too, though Ada had asked for nothing. `ChannelView.request`
  says whether to ask; `Engine::is_request` whether they're accepted, and
  calls, typing, receipts, timers, stories and the friend map go by that.
* **Opening it does nothing else.** Nothing is sent, to them or to our own
  devices, and nobody is accepted by it.
* **Writing accepts them, as the message sets out**, not once it has gone.
  Both of Signal's apps share our profile before they send, so a message
  that fails for good has accepted them too. Our other devices hear of it
  with the first message that goes, and not before; Signal Desktop tells
  them by the account's storage, which we don't write.
* **Their first message makes it a request**, also while ours is being
  typed: the answers take the composer's place, and what was typed is there
  again after Accept, with the message it answers.
* **A deleted request leaves nothing**, so that chat opened again is an
  empty one. They're still not accepted: their next message is a request.
* **Somebody blocked** has Unblock there instead, in an empty chat as well.
  Core refuses what's sent to them, so nothing but Unblock undoes it.
