# The demo in a browser (`apps/desktop/src/web.rs`, `crates/web-*`, `scripts/web.py`)

`./dev web build` makes the desktop app, with the demo's made-up network
inside it, into static files for any web server. There's no server side: all
of it, core included, runs in the page. Real accounts aren't possible from a
web page (web-extension.md says why, and what an extension could do).

## Which app: the desktop one

Two of our apps could have been the page's. Both were tried far enough to
tell.

- **Flutter web: no.** The phone app has no wide layout, so a computer would
  get drawers and trays or a second UI. Its way into core, guild-ffi, blocks
  on tokio in some 240 places, and a page's thread can't block. 29 of its
  Dart files use `dart:ffi` or `dart:io`.
- **GPUI on the web: yes.** gpui-kit ships a web platform (WebGPU, else
  WebGL 2). The whole desktop app, type-checked for wasm, had 71 errors, all
  in the parts that talk to a device: microphone, speaker, camera, screen,
  video. It's the wide layout already, and it hardly ever blocks.

What that costs: a bigger download than a web app's, no layout for a phone's
browser, and a page that is one canvas, so screen readers, the browser's own
find and text selection see nothing in it.

## The platform layer

wasm32-unknown-unknown has a std whose clocks panic and whose files all
fail, and no tokio runtime. Rather than a `cfg` at each use, a crate says at
its root, for wasm only,

    extern crate web_std as std;
    extern crate web_tokio as tokio;

and its code stays as it is, new code too:

- `web-std`: std, with files in memory, a clock (web-time), a process id
  and a sleep that returns at once.
- `web-tokio`: tokio's channels as they are, with tasks as the page's
  microtasks and timers as its timeouts. It has no `block_on`: code that
  blocks doesn't compile, rather than hanging the page.
- `web-crypto`: verified-garbage's API over RustCrypto. verified-garbage is
  assembly, with proofs; **these have neither its proofs nor its promise of
  constant time**, which matters for real accounts, not for the demo.

One thing can't be replaced this way: `Path::exists`, `is_file` and
`is_dir` are std's own type's, and say no to everything. Ask
`guild_core::files`.

Native builds see none of these crates. The `Backend` trait is untouched, so
another backend goes in where the demo's is made (`web::start`).

## What's different in the page

`DesktopOs::Web` is a fourth desktop build in core, so what's missing is
said in core's words wherever the app already asks.

| Piece | In a browser |
|---|---|
| Voice messages, call tones, the soundboard | the page's own audio element (`sound/web.rs`) |
| Recording, calls, our picture in them | the demo's made-up ones, as on every desktop's demo |
| A real microphone, camera, screen, location | not yet; core says so |
| Videos and video GIFs | don't play, but download: core's player needs threads. The browser's decoder (WebCodecs, or a video element drawn to the canvas) is the way |
| Notifications | none from the system: our own window's toasts |
| Updates, linking, the encrypted store's key | none: there's nothing to update or link |
| Choosing and saving files | the browser's picker, and downloads (`dialogs/web.rs`): GPUI's web platform has neither. Dropping files on it: not yet |
| Fonts | IBM Plex, packed with it; what it lacks (Japanese, say) comes from the browser's |
| Emoji and icons | packed with it (`sigcord.files`), loaded before it starts |

Everything runs on the page's one thread, so long work (a big picture, a
sticker's background) holds the window still. GPUI's threads
(`web-threads`) are off: they need nightly Rust and a server that sends
`Cross-Origin-Opener-Policy: same-origin` and
`Cross-Origin-Embedder-Policy: require-corp`. As it is, no special headers
are needed.

## Size and start

December 2026, `./dev web build`: 17.8 MB to download with gzip, 47.7 MB
without. The wasm is 13.3 MB of the 17.8 and the icons, emoji and fonts
4.5 MB. From the button to a running window took 1.2 to 2.5 s in headless
Chromium on a busy Mac, drawing without a GPU, with the files on the same
computer: the download comes on top. Firefox, Safari and WebGPU: not tried.

## Lasting storage

The demo keeps nothing: `web-std`'s files are in memory and go with the
page. An extension needs them to last. They'd go in the browser's private
file system (OPFS): its synchronous handles read and write at an offset, as
redb asks (`at_rest/web_file.rs` is where), but only work inside a worker,
so core would move to one and the window would talk to it. IndexedDB works
anywhere but only asynchronously: it could hold a copy written after each
change, and losing the last moment's writes is not harmless for Signal's
sessions. One tab at a time either way (Web Locks), as two copies of a
session break it.

## The page round it (`apps/desktop/web`)

A short landing page: what sigcord is, the demo behind a button (nothing big
is fetched before it's pressed), why the desktop app is better for a real
account, and what the relays in web-extension.md would mean. **Keep it true
to web-extension.md**, and don't suggest Signal approves.

- Every address is relative, so it works under any path.
- Its Content-Security-Policy lets it ask only its own site: "talks to no
  one" is held by the browser, not only by us. No cookies, no analytics.
- `DESKTOP_LINK` in `scripts/web.py` is where it sends people for the
  desktop app; empty, it says private testing. `SOURCE_LINK` beside it is
  where the source is; empty, no link. The app's About has its own
  (`about.rs`).
- The build leaves this computer's folders out of the wasm (panics name
  source files by path) and stops if the account's name is in any file.

nginx, for a site that has it at `/sigcord/`:

    location = /sigcord { return 301 /sigcord/; }
    location /sigcord/ {
        alias /var/www/sigcord/;
        index index.html;
        types {
            text/html html;
            text/css css;
            text/javascript js;
            text/plain txt;
            image/svg+xml svg;
            application/wasm wasm;
        }
        default_type application/octet-stream;
        gzip_static on;
        add_header Cache-Control "no-cache";
        add_header X-Content-Type-Options "nosniff";
        add_header Content-Security-Policy "frame-ancestors 'none'";
    }

`gzip_static` sends the `.gz` beside each file, which is the size the page
states; without it the wasm goes out about three times as big. `no-cache`
asks each time whether a file changed, so a new build is never half old.

## Testing

`./dev web test` runs core's demo and web-tokio's tasks and timers in node
(`crates/web-tests`). `web-std` and `web-crypto` are checked natively
against the std and verified-garbage they stand in for, in `./dev test-all`'s
core group.
