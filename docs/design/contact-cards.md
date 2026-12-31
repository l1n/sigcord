## Sending a contact card (`share_contact.rs`, `client/share_contact.rs`, guild-presage `contacts.rs`, guild-ffi `share_contact.rs`, `app/share_contact.rs`, `lib/share_contact.dart`, `ContactPicker.kt`, `ContactPicker.swift`)

The attach menu's Contact. Received cards already showed (special.rs) and
were passed on by a forward (forwarding.md); this makes one. Two steps, as
in Signal: whom, then what of theirs goes, with the card as they'll get it.

* **We don't read the address book**, and don't ask to. The list is the
  people Signal knows, less us and anyone we've blocked. Beside it: typing
  someone in, and on the phones the system's own contact picker, which shows
  its list itself and hands over the one picked. That needs no permission
  (Android's `ACTION_PICK`, iOS's `CNContactPickerViewController`). Android's
  gives one number and its name, as reading all of a contact's takes the
  permission; iOS's gives all of that contact's fields to tick from. The
  computer has no such picker.
* **Nothing of someone's is ticked.** Signal ticks the number, and always
  sends the photo and the account. Here each is a row (Signal account,
  profile photo, number, and from the iPhone's picker emails, addresses and
  the organization), all off, and Send waits for one that reaches them. A
  number is theirs, not ours, and in a group a card goes to everyone. The
  name always goes: it's in a box, to change first. What's typed in the
  other two boxes goes as typed, since typing it is choosing it.
* **The name is the one on their profile**, not what we call them: a
  nickname or our address book's name can say things they or the chat
  shouldn't read. Without one (or while it can't be asked for) the box is
  empty. New Message shows a number in the name's place; here that would
  send it unasked.
* **The preview is the card** as the chat draws it, from the same
  `ContactCard` that goes. A field that isn't in it isn't sent.
* **The account** (`aciBinary`) is Signal's own field since 2026, with its
  line ("Anyone you share this with will be able to message Ada"). It lets
  someone be reached with no number at all. Our copy of the protocol hadn't
  it: `third_party/presage/libsignal-service` has it added. It's read too,
  so Message shows on a card that has only that. An older Signal doesn't
  know it, and has only the name to go by.
* **The photo** is their profile photo as we have it, sent as a new file. If
  it can't be read, the card doesn't go without it: that's said.
* **It goes at once**, by the outbox, as a message of its own: the same
  checks as a file (permissions, slowmode, admins only). In a thread it goes
  where the thread's files go, from both apps' attach menus.
* **In reply, if one's being written.** Signal's own apps have no such
  thing: Android sends the card without the quote and leaves the reply in
  the box (`ConversationFragment`'s contact result), and iOS and Desktop
  build one with none (`ThreadUtil`'s `withContactShare`, Desktop's
  `enqueueSharedContactForSend`). But a card may have one, as those in our
  threads do. Android and Desktop show the two together; an iPhone shows
  the card and not what it answers (`CVComponentState` builds the card
  first and stops there), and nothing else is lost. So it goes with it, as
  a sticker does, and not with a warning, as a poll, whose quote Android
  drops ([The attach menu](composing.md)).
* **What isn't here**: Signal's nickname and note, which are ours about them
  and not on our cards, and changing the photo.
