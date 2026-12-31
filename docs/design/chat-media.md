## A chat's photos, files and links (`chat_media.rs`, `store/media_index.rs`, `engine/chat_media.rs`, `client/chat_media.rs`, guild-ffi `chat_media.rs`, `app/chat_media.rs`, `lib/chat_media.dart`)

Everything a chat has had, in four lists, newest first: Photos and Videos
(a grid by month), Files, Links and Audio. On the computer it's a button in
the chat's header and a thread's; on the phone a row in the chat's or
channel's sheet, which a tap on the chat's name opens, and a button over a
thread.

* **What's under what** (`tabs_of`) goes by what the chat draws: what it
  shows as a picture, a video or a GIF is in the grid, what it shows as a
  file is a file, and a voice message or other sound is Audio. Links are
  the ones core finds in the text, but not one under a spoiler, which the
  list would give away.
* **What isn't there**: view-once, deleted and expired messages, and
  people we've blocked. A channel's list leaves out its threads' messages,
  as the channel does, and a thread has its own list. A forum's has what
  its posts open with, and Go to Message opens the post.
* **Only this device's history.** Nothing is asked of anyone, and the end
  of a list says so: a device linked late has less than the phone.
* **An index** (`media`, by chat, tab and time). The messages are JSON by
  time, so finding a chat's files meant reading every message it has. It's
  written in the same write as the message, so the two can't disagree, and
  a message that's edited, deleted or runs out changes its entries then.
  It holds only which messages; each is read, and checked against what's
  in memory and not written yet, when its page is drawn.
* **An old store** has no index. It's made in the background from the
  start, 2000 messages a write, and goes on from there if the app closes.
  Until it has got to a chat, that chat's pages read the messages
  themselves, some thousands a call, so it's slower and never wrong.
  Nothing else in the store changes, and an older version of the app still
  opens it. That one doesn't keep the index up, so the store also keeps how
  many messages there were when it was last right, and how far it had saved
  what Signal gave us: another number at the next open, and it's made
  again. A backup doesn't carry it.
* **Measured** on a chat of 100,000 messages (`tests/it/chat_media.rs`,
  `a_hundred_thousand_messages`, run with `--release` and `--ignored`, on a busy
  Mac): a first page takes under 1 ms, all 8199 pictures 21 ms. An old
  store's index takes 0.3 s, its longest write 7 ms; before it's there, a
  tab with one file in it takes 56 ms, over several calls.
* **Pages, and again.** The apps ask for 60 at a time as the list is
  scrolled. When the chat's messages change, an open list is read again as
  far as it had got, at most once a second, so what's deleted goes, and
  what's new comes, without the list moving. One call never holds the
  engine for long: a thread's few files in a long chat, or a store still
  being indexed, come back as a short page with more to ask for.
* **Nothing is fetched by opening it** but what the chat itself fetches
  when it shows a message: a picture, and a video's first frame, if they
  may come by themselves (storage-and-downloads.md). Both draw a row only once it's on
  screen. A square is decoded small and let go with the list: whole
  pictures, as the chat keeps them, are some 8 MB each, and there can be
  thousands.
* **The viewer goes through the list**, in its order (so on is older),
  reads on near its end, and loses what's deleted: the next one shows in
  its place. A forwarded photo is its message, so its caption and the
  others sent with it go too.
* **Go to Message** goes no further than any other jump: 2000 messages
  back (`engine/unread.rs`, `SCAN`). Past that it says so.
