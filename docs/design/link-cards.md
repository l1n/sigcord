## Link cards (guild-presage `link_cards.rs`, presage's `previews.rs`)

The card under a link (title, text, picture) is made by the app that sends
it, and travels in the message. Signal's apps fetch nothing for a link they
receive, as that would tell the site who is reading, and nor do we. So a
card the sender left out is missing for everyone, for good.

* **When.** With "Generate link previews" on in Signal's settings on the
  phone (presage keeps it, from the storage service and the phone's sync;
  on until either says otherwise). For the first link in the text, as
  Signal's apps do. The link must be `https://`, typed so, with a public
  name: receivers drop a card for any other.
* **How long.** The text waits at most 8 seconds in all, and the card goes
  with what came by then. It used to be all or nothing: a slow picture, or
  one that couldn't upload on a messaging-only network, cost the title and
  text too.
* **Where from.** `og:` tags, then `twitter:` ones, then `<title>` and the
  description, by `property` or `name`, as sites use both. A page with
  something to show but no title is titled by its site, since receivers drop
  an untitled card. Reading stops at the end of the head if it has a title
  and a picture, and a page over 2 MB counts for what its start says
  (YouTube's are 1.5 MB, their tags in the first 6 KB). A picture must be
  under 2 MB (Signal's limit) and a kind Signal's apps draw; without one,
  the card goes without.
* **A post on X** shared through a site that shows those in full has its
  card made from that site's answer about it, and its video follows
  ([Videos in link cards](card-videos.md)).
* **Once.** presage used to try again inside the send if we had no card.
  That had no limit but the send's own, held every other send up, could fail
  the message, and a card it got wasn't on our own copy. It makes none now
  (`third_party/presage/SIGCORD-PATCH.md`).
* **A new connection each time.** The client kept one per account; its idle
  connections die with a network change or a sleep.
* **Edits.** An edit is the whole message again, so one sent without the card
  took it away for everyone. The card goes again if the text still has its
  link, without asking the site; a new link gets a new card
  (`client/edits.rs`).
* **Not here.** The bridge and admin daemon send through signal-cli, which
  makes no cards. History shared with new members leaves cards out (see
  History for new members); the phone's own transfer brings them.

Why a card or its picture was left out is logged at info ("no link card: the
site answered 404"), without the link, the site or the text.
