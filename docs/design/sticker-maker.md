## Making sticker packs (`sticker_maker/`, `client/sticker_maker.rs`, guild-ffi `sticker_maker.rs`, `app/sticker_maker.rs`, `lib/sticker_maker.dart`)

Anyone should be able to turn a few pictures into a Signal sticker pack
without another app: pick them, cut the subject out, choose emoji, publish.
The pack is an ordinary Signal pack, so people on official Signal add and
send it like any other.

* **One maker, in core.** Drafts, Signal's rules, the words, the pictures
  and Remove background all live in `guild-core::sticker_maker`. Both apps
  draw a `DraftView` and send back a `Change`; they only pick files and say
  where the model's file is. The same draft makes the same bytes on every
  app (DESIGN.md, Shared logic).
* **Signal's rules** come from Signal Desktop's own sticker creator (its
  `app.asar`, read-only): 1 to 200 stickers, each with an emoji; a still is
  drawn into 512 × 512 and must be at most 300 KiB (307,200 bytes); an
  animation is an APNG, square, 10 to 512 px, at most 300 KiB, looping
  forever; a title and an author are required, and the cover is any
  sticker, the first unless chosen. Signal sets no length for the title or
  author: our 64 characters keep them readable in its pack sheet. A
  sticker takes up to three emoji (the manifest gets them joined). The
  limits are kept once, in `sticker_maker`: emoji uploads, the bridge's
  stickers and guild-presage use the same constants.
* **Drafts are plain files** under the data folder (`sticker_drafts/`): the
  draft's JSON, each picture's working copy, its cut-out mask and its last
  rendered file, made again only after a change. A half-made pack survives
  a restart, and guild-admind could make packs the same way (no client, no
  app types). A published draft is locked: Signal's packs never change.
* **The pictures.** A picture is framed whole, as a chosen square (zoom and
  position, reusing the profile photo's editor on phones), or fitted to the
  cut-out's subject, with optional space around and a white outline (an
  exact distance transform, so it's even all round). Stills go out as
  lossless WebP, else 256 colours (WebP or indexed PNG, whichever is
  smaller); animations as an APNG, 256 shared colours if needed, made
  smaller until they fit. Previews on light and dark are made the same way
  at the size shown.
* **Publishing** uploads through the backend's `upload_sticker_pack` (the
  mock network in tests and the demo), keeps the pack's list and pictures
  as blobs so it shows at once, installs it in our stickers and shows its
  signal.art link to copy. Then the pack opens in the pack view
  (DESIGN.md, Stickers), as everyone will see it; View pack opens it
  again. Servers whose emoji we manage can add it to their sticker
  picker (Manage Emoji, as for their own packs) from the maker's list,
  every such server at once in view. The pack view only knows the open
  server, so when the maker opens it, it opens outside any server and
  offers no Add to server: one list of servers, never two on screen.

### Remove background

One open model, run by core on every app (Mac, Android, iOS), so a
picture cuts out the same everywhere. No Google services and no Apple
Vision: nothing leaves the device and nothing differs by platform.

* **Engine: tract** (`tract-onnx` 0.23.12, pinned; MIT or Apache-2.0),
  pure Rust, so the phones need no native runtime and the same code runs
  everywhere. It's behind core's `cutout` feature, which only the apps
  turn on: guild-admind and the other binaries stay small. Its matrix
  work runs on up to four cores.
* **The model ships as a file,** not inside the library: in the Mac app's
  `Resources/cutout/`, and the phones' Flutter assets (`assets/cutout/`,
  copied to the app's cache folder on first use, as core reads a path;
  copied again if the system clears it). It's loaded on first use, off
  the UI thread, then kept.
* **It isn't in git.** 44 MB in every clone's history for a file that
  never changes isn't worth it: `scripts/cutout-model.sh` fetches it once
  from its pinned URL into a cache every checkout shares
  (`~/Library/Caches/sigcord-build/cutout/`), checks its SHA-256 and
  refuses anything else, and `./dev`, the Mac bundle and
  `mobile/build.sh` copy it from there (APFS clones, so no extra disk).
* **Time and size.** On the Android emulator (arm64, 4 cores, a release
  build): loading the model 1.2 s the first time, then about 2.1 s a
  picture; on this Mac about 1.2 s (release) to 2 s (debug). A phone a few
  years old may take two or three times that, so it says what it's doing
  while it works. The release APK grows from 41 to 76 MB: the model
  (27 MB compressed) and tract's code (`libguild_ffi.so` 51 to 79 MB, 8 MB
  more compressed). The phones copy the model out of their assets into
  the cache on first use (44 MB more on the device), as core opens a
  file. The Mac app grows about 100 MB: the model (44 MB) and tract in
  its unstripped build (59 MB, 33 MB of it code).
* **The mask** is the model's certainty, stretched to the picture's own
  range and made firmer for stickers (under 0.2 gone, over 0.7 kept, a
  soft edge between), then scaled to the picture. Core keeps it beside
  the picture, so Undo and Redo don't run the model again.

#### The model

**U²-Net, 8-bit** (`assets/cutout/silueta.onnx`, 44 MB): Qin et al.'s
general salient-object network, its released weights with onnxruntime's
dynamic 8-bit quantisation, as published by the rembg project under the
name "silueta". Licence Apache-2.0 (U-2-Net's). Source, file URL and
SHA-256 are in `assets/cutout/NOTICE`:
`https://github.com/danielgatis/rembg/releases/download/v0.0.0/silueta.onnx`,
SHA-256 `75da6c8d2f8096ec743d071951be73b4a8bc7b3e51d9a6625d63644f90ffeedb`.
Its weights were checked against U²-Net's own (rembg's fp32 `u2net.onnx`):
all 119 convolutions agree within half a quantisation step (the ignored
test `silueta_is_u2net_quantised`), so it is U²-Net and its licence is
U²-Net's.

Compared, on this Mac with tract, on a drawing (the test owl), a parrot,
a penguin, a guitar, a cactus, a fortune cookie and a gingerbread man,
with Apple's Vision once as a reference:

| Model | Licence | Size | Load | Per picture (4 cores) | Masks |
|---|---|---|---|---|---|
| U²-Net 8-bit (silueta) | Apache-2.0 | 44 MB | 0.8 s | 1.1–1.2 s | Closest to Vision; solid subjects with the firm curve |
| u2netp | Apache-2.0 | 4.6 MB | 0.1 s | 0.2–0.3 s | Loses thin parts (the owl's ears) and half the guitar |
| ISNet general use | Apache-2.0 | 179 MB | 0.7 s | 0.9–1.0 s | Too big; lost the guitar and the penguin's belly |
| U²-Net fp32 | Apache-2.0 | 176 MB | 1.3 s | 1.1–1.3 s | As 8-bit, four times the size |

Every model, Vision too, failed on a close-up of a cactus filling the
frame: there is no subject to find. BRIA's RMBG (non-commercial) and
person-only models were left out. A photo of a person wasn't tried (no
permissively licensed one to hand); U²-Net was trained on DUTS, which has
many.
