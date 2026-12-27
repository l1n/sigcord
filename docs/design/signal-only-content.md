## What official Signal sends (`special.rs`, guild-presage `mapping/special.rs`)

Some of what people send from Signal's own apps is neither text, files, a
sticker nor a poll: a shared contact, a payment, a gift badge, a reply or a
reaction to a story, or a message from a newer Signal. guild-presage's
`map_data` once took anything without text, sticker, files or a poll for a
control message (a group update, a timer, a profile key) and dropped it,
so the sender saw "delivered" and we showed nothing. Now each becomes a
message with `MessageMeta::special`, shown as Signal Desktop shows it, and
only true control messages are dropped.

* **Shared contacts.** A card: photo, name (Signal Desktop's: the full
  name, else the organisation), numbers, emails and addresses with their
  labels. Message opens a 1:1 chat when the card has their account
  (contact-cards.md) or one of its numbers is a contact our phone shares
  (typed numbers match E.164 by their digits, a national one by its ending);
  Signal Desktop offers Message only for a known account too. We never look a number up on Signal's servers: that would tell them
  whose number we were sent. Copy number copies the first. Search finds a
  card by its name, numbers and emails.
* **Payments and gift badges.** MobileCoin and badge redemption live on the
  phone, so these are notices: who sent what (and a payment's note), and
  that Signal on the phone has the rest. No payment is touched here.
* **Story replies.** A reply keeps its text under "Replied to your story"
  (or "a story from Ada"); a reaction becomes a line, "Reacted 🔥 to your
  story". Both link to the story while it's still here (see DESIGN.md,
  Stories). Taking one back does nothing. A group's story replies show in
  the group, where Signal would keep them under the story.
* **A newer Signal.** A message that says it needs a later protocol
  version than we read (`requiredProtocolVersion`, past polls) shows only
  "This message can't be shown in sigcord yet", as Signal's apps show an
  unsupported message, and no part of it that might mean something else.
  Content the libraries can't decode at all (a new kind of `Content`) never
  reaches us: libsignal-service refuses it before presage hands it on.

Core works out every line (`SpecialView`: title, text, note, detail, a
one-line summary) with the names it knows, so the desktop and the phones
say the same, and notifications, search results, the inbox and quotes of
these use the summary ("👤 Contact: Ada Lovelace", "🎁 Gift badge"). Signal
sends no quote text for them; a quote shows the summary while we still hold
the original. History transferred from the phone when linking brings the
same ones (`transfer.rs`).
