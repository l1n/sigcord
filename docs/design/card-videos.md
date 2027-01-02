## Videos in link cards (`card_video.rs`, `card_video/posts.rs`, `engine/card_video.rs`, `client/card_video.rs`, guild-presage `link_cards/post.rs`, `app/card_video.rs`, `lib/card_video.dart`)

Someone shares a post that has a video, and everyone sees the post's card
with the video in it. Signal's card ([Link cards](link-cards.md)) is a
title, a text and a picture, so the video has to travel some other way.

### How it travels

* **The sender's app sends it along.** As with the card: a receiver's app
  asks no site, or the site would learn who reads what.
* **As a second message**: the sender's reply to their own first one, with
  no text and one MP4. Why not in the first message: Signal's Android app
  hides the file of a message that has a card, its desktop hides the card,
  and its iPhone app drops it; and the words would wait for the upload. In
  Signal's own apps, and in ours from before this, it's a reply with a
  video. It costs them a second notification.
* **Its name says what it is**: `x-owls-1a2b3c4d.mp4`, where from, whose,
  and eight digits of the hash of the card's link. It's the one video that
  keeps a name when it's sent (`file_types::sent_name`).
  A bridge's from other sites begin with `link-` and the site, or `gif-` if
  they loop: its signal-cli can't say that in Signal's own way.
* **Sent one millisecond after the first**, so a card has one video at most
  and nothing comes between the two. Every other message of ours leaves that
  place free (`Outbox::fresh_ts`).

### When it's in the card

* **The rule** (`card_video::belongs`): the same sender's reply to their own
  message a millisecond before it, in the same chat; the name's hash is of
  the link of that message's card; no text, one file, an MP4, and nothing
  else. Anything else is a message like any other, with its row, its
  notification and its count: a row our apps hide is a way to hide things
  from people.
* **In the card it has no row, and no news of its own**: no notification, no
  unread count, no mention. Its reactions are added to the card's.
* **It's still a message everywhere else**: reports have it, the chat's
  media page, Manage storage, a search for videos, and "delete for
  everyone". What leads to it (a search, a quote, a notification) goes to
  the card's row (`Engine::row_of`).
* **Any order settles the same.** The card comes late, is deleted, is
  edited to another link, or never comes: then the video has a row, and
  the counts follow (`cards_changed`).
* **Deleted**, a message leaves "This message was deleted." A video that was
  in a card at that moment has one bit to say so
  (`StoredMessage::was_in_card`) and leaves no line beside its card's.
  Whoever never saw it in the card sees the ordinary line. The app can't
  tell afterwards, and going by the time and the quote alone would let
  anyone take a message back without a trace.
* **Disappearing messages**: the video goes with the card, by the card's
  timer.

### Sending it (`client/card_video.rs`)

* **The words never wait.** The message goes as before, with its card;
  then the post's site is asked whether there's a video, and it's queued in
  the outbox as any message with a file is. The card says "Adding the
  video…" over its still, or "Couldn't add the video" with Retry and
  Delete, also after a restart.
* **After the sender's own photos and files**, in any chat.
* **Which one**: the first video of the post in the message's first link.
  H.264 in MP4, the best that's no bigger than 720p and 16 MB; if that's
  over, the next smaller. All of them over: the card keeps its still, and
  the link leads to the video.
* **What it may cost** (`auto_download::along`): the sender pays for it twice,
  down and up, without having asked for it. So it goes by what they chose
  under [Media auto-download](storage-and-downloads.md#automatic-downloads)
  for the connection they're on. Where Videos is ticked, up to 16 MB. Where
  it isn't, as on mobile data by default, the best file of at most 4 MB.
  Roaming, none, and the post's site isn't asked. Retry asks for it: then
  there's a small one when roaming too. A server says a file's size before
  it sends it, so one that's too big costs nothing.
* **Deleting the message, or editing its link away, takes the video first**,
  on its way or sent. So does an admin's "delete for everyone". A video that
  hangs, too late to stop, is waited for 5 s: then the message goes, and the
  video is taken back once it's through.
* **Not where the sender can't post any more.** Slowmode doesn't hold it:
  it's part of a message that has gone.
* **Not for a forwarded card.** It goes as it came, and asks nobody: link
  previews may be off. Nor for a followed channel's copy.

### Who is asked (`card_video/posts.rs`)

* **Only the site the link goes to.** fixupx.com and fxtwitter.com answer at
  api.fxtwitter.com, fixvx.com and vxtwitter.com at api.vxtwitter.com. X's
  own pages give a title, the words and a still, but no video to anyone who
  isn't signed in, and its address for embedded posts refuses us. So a link
  to x.com has a card as before, without the video.
* **The card of such a link is made from the same answer**, as the page
  doesn't say what X marks as sensitive.
* **A sensitive post goes without its still and its video.** Signal has no
  cover for a card's picture or for a file, so there's nothing to put them
  behind.
* **Only with "Generate link previews" on**: no card, no video.
* **Nothing in an answer is believed.** Files come from X's two media hosts
  over https, redirects aren't followed, reading stops at the limit, and a
  file must start as an MP4 does. It's cleaned as any other file we send
  ([Taking the location out of what we send](clean-media.md)).

### In the apps

The still, in the box the video will have, so that the chat doesn't move;
with "Download · 2.5 MB" on it where videos don't come by themselves
([automatic downloads](storage-and-downloads.md#automatic-downloads)); then
the tile any video in the chat has, which plays in the viewer. Once Signal has
deleted it, the still stays, and over it is what any such file says, with the
button that asks for it ([files-again](files-again.md)). What X calls
a GIF loops in the card, as our GIFs do. A card whose still is missing, or has
another shape, takes the video's own once the file is read: the player fills
its box, and would squeeze it.
