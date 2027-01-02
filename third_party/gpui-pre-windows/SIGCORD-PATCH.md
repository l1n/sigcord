# gpui-pre-windows, vendored and patched for sigcord

This is `gpui-pre-windows` 0.3.16 from crates.io (sha256
`04e1ede9f667cf0963cd268c308f547e66a23b66f756ef55bf638c097b516504`), the
gpui-pre snapshot of Zed's `gpui_windows` crate (zed@344bcda),
Apache-2.0 (see `LICENSE-APACHE`). It is GPUI's Windows platform: windows,
input, and text through DirectWrite. The patch lets our Windows build open
its window and lay out text under Wine, so `./dev windows run` and
`./dev windows shots` can show it on the Linux build server; on Windows
itself nothing it changes runs differently, except that a copied secret
stays out of the clipboard history and the cloud clipboard (Copied
secrets, below). `sigcord.patch` is the whole diff against the published
files.

`apps/desktop/Cargo.toml` swaps it in for the crates.io one:

```toml
[patch.crates-io]
gpui-pre-windows = { path = "../../third_party/gpui-pre-windows" }
```

The `screenshot` feature also names it (`gpui-pre-windows/test-support`),
for GPUI's off-screen Direct3D drawing, as the Mac's names
`gpui-pre-macos`.

## What's here

The published crate as Cargo unpacked it: its `Cargo.toml` (crates.io's
normalized one), `src/` and `LICENSE-APACHE`. Left out: its `Cargo.lock`
(ours pins the dependencies), `Cargo.toml.orig` and Cargo's markers.

## The patch

Every change is marked `sigcord:`. Each is about something Wine 11.23 (the
build server's) doesn't implement; the Wine source files named are under
`dlls/` in Wine's tree.

- **Finding fonts** (`src/direct_write.rs`, `MatchingFonts`). GPUI looks a
  font up by family in a font set (`IDWriteFontSet::GetMatchingFonts` with a
  family name, weight, stretch and style). Wine's is a stub returning
  E_NOTIMPL (`dwrite/font.c`, `dwritefontset_GetMatchingFonts_1`), so every
  family failed, the fallbacks too, and GPUI panicked on its first text
  ("failed to resolve font 'Consolas' or any of the fallbacks",
  `gpui-pre` `text_system.rs:623`, from gpui-kit's monospace check in
  `gpui_component::init`), before any window. Where that call returns
  E_NOTIMPL, the fonts now come from the collection's own family list
  (`FindFamilyName`, then the family's `GetMatchingFonts`), which
  DirectWrite has had since Windows 7 and Wine implements. Font fallbacks
  (`generate_font_fallbacks`) go the same way. On Windows the first call
  works and nothing else runs.
- **A line's width** (`src/direct_write.rs`, `layout_line_without_separators`).
  GPUI adds up the glyph runs DirectWrite draws. Wine's text layout leaves
  a line's trailing spaces out of those runs (`dwrite/layout.c`,
  `layout_add_line`, "Ignore trailing whitespaces"), so "word " measured as
  "word", and text laid out a word at a time (gpui-kit's inline flow, our
  messages) ran together. The width is now the larger of that sum and the
  layout's `widthIncludingTrailingWhitespace`. GPUI's own Windows tests in
  the same file assert the two are equal there, so on Windows it's the
  same number.
- **DirectComposition** (`src/platform.rs`, `running_under_wine`). Wine has
  none: `DCompositionCreateDevice` returns E_NOTIMPL (`dcomp/device.c`) and
  DXGI's `CreateSwapChainForComposition` is a stub, so the renderer failed
  ("Creating DirectX renderer") and no window opened. Under Wine (its
  ntdll alone exports `wine_get_version`) GPUI draws through a swap chain
  on the window itself, as `GPUI_DISABLE_DIRECT_COMPOSITION=1` asks for
  anywhere.
- **Direct Manipulation** (`src/window.rs`, `src/events.rs`). Wine's is
  mostly stubs: the manager's `Activate`, the viewport's `Enable` and
  `AddEventHandler`, and the update manager's `Update` return E_NOTIMPL
  (`directmanipulation/directmanipulation.c`), and GPUI refused to open a
  window without it ("initializing Direct Manipulation"). It only turns touchpad gestures into smooth scrolling
  and pinches, so a window now opens without it (logged once) and
  touchpads scroll by wheel messages. On Windows it starts as before.

And two that aren't about Wine:

- **Asked to close from outside** (`src/platform.rs`, `handle_msg`).
  `taskkill` without `/F`, and installers that close what's running, send
  WM_CLOSE to each of a program's windows, GPUI's hidden one too. Windows'
  own answer to it destroys the window, and the main thread is woken by
  messages to that window: the app stayed, frozen. It ignores WM_CLOSE now;
  the app's own windows close as they do by their X, and the app ends with
  the last.

- **Copied secrets** (`src/clipboard.rs`, `write_string`). The app copies
  a secret (a backup's recovery key, a webhook's address;
  `apps/desktop/src/copied.rs`, docs/design/navigation.md, Secrets on the
  clipboard) with the metadata `sigcord:secret`, the only thing GPUI's
  `ClipboardItem` can carry besides the text. For that item the text goes
  with the registered formats Windows reads as "leave this out"
  (Microsoft's Clipboard Formats, "Cloud Clipboard and Clipboard History
  Formats"): `ExcludeClipboardContentFromMonitorProcessing`, and
  `CanIncludeInClipboardHistory` and `CanUploadToCloudClipboard` as a
  DWORD of zero, in the same opening of the clipboard, in place of GPUI's
  own metadata formats. Every other copy is written as before.
  `./dev windows shots --only '95*'` reads the formats back under Wine;
  that Windows' history and cloud clipboard then skip it is Microsoft's
  word, untried on Windows itself.

There are no tests here: the crate isn't a member of our workspaces and
builds only for Windows. `./dev windows shots` and `./dev windows run`
are how to see it work, under Wine; the Windows-only paths (the first
font call working, DirectComposition, Direct Manipulation) are untouched.

## Updating gpui-pre-windows

1. Check whether Wine now implements those calls, or upstream GPUI falls
   back by itself, or lets a copy carry other formats; drop what's no
   longer needed.
2. Take the new version from crates.io (the one gpui-kit pins):
   `cargo fetch` puts it under `~/.cargo/registry/src/*/gpui-pre-windows-<ver>`.
   Copy it here without `Cargo.lock`, `Cargo.toml.orig`, `.cargo-ok` or
   `.cargo_vcs_info.json`. Don't edit the registry copy.
3. Apply the patch: `patch -p1 < sigcord.patch` in the new copy. Redo any
   rejected hunks by hand, keeping the `sigcord:` markers.
4. Regenerate `sigcord.patch` against the pristine copy, leaving out this
   file and the patch itself, and strip the timestamps:

   ```
   diff -ruN a b > sigcord.patch    # a = pristine crate, b = this directory
   ```

5. Update the version and checksum at the top of this file and the
   version in `apps/desktop/Cargo.toml`, then `./dev windows shots` and
   `./dev test-all`.
