# gpui-component, vendored and patched for sigcord

This is `gpui-component` 0.13.0 from crates.io (sha256
`e2e4f712c3556b092e2865b46ad21f24f991161420ecdba3ca86ad065c3e9406`),
Apache-2.0 (see `LICENSE-APACHE`): the buttons, text fields, dialogs and
menus gpui-kit gives the app. The patch is two small changes for the app's
zoom (docs/design/zoom.md) and one for what an empty field says.
`sigcord.patch` is the whole diff against the published files.

`apps/desktop/Cargo.toml` swaps it in for the crates.io one:

```toml
[patch.crates-io]
gpui-component = { path = "../../third_party/gpui-component" }
```

## What's here

The published crate as Cargo unpacked it: `src/`, `locales/`, `build.rs`,
`README.md`, `LICENSE-APACHE` and its `Cargo.toml` (crates.io's normalized
one), without the `[[test]]` entries. Left out: `tests/`, its `Cargo.lock`
(ours pins the dependencies), `Cargo.toml.orig` and Cargo's markers.

## The patch

- **The native menu's place** (`src/native_menu/mod.rs`, `NativeMenu::show`,
  marked `sigcord:`). A text field's menu (Cut, Copy, Paste) is macOS's own,
  put at the pointer's place in the window. That's in the window's pixels,
  and AppKit takes points: with our zoom (third_party/gpui-pre) those
  differ, and at 200% it opened half way to the window's corner. Windows'
  native menu multiplies by the window's scale factor, which has the zoom
  in it, and Linux draws the menu itself, so both are right as they were.
  The app has about ninety text fields that open it, none through code of
  ours.

- **A list in a low dialog** (`src/dialog/dialog.rs` and
  `src/scroll/scrollable.rs`, a line each, marked `sigcord:`). What's in a
  dialog scrolls when the window is lower than it, which zoomed in is often.
  The scroll area then takes the wheel before what's in it, for the bounce,
  also where there's none: a list of ours inside it (the emoji to pick a
  reaction from) stood still. So under 800 of the window's pixels a dialog
  has no bounce, and a scroll area without one leaves the scrolling to GPUI.

- **An empty field's words end with "…"** (`src/input/input.rs`,
  `Input::hint`, marked `sigcord:`). The text engine (gpui-base) draws a
  placeholder itself and cuts one too long for the field in the middle of a
  letter: "Message Owl watc" in a narrow thread. Now it draws it unseen, and
  the field lays the same words over it, cut by GPUI as any line is. Unseen
  is a colour that's all but transparent (`UNSEEN`): a fully transparent one
  means "not set" there, and it drew its own in the theme's, under ours. The
  text engine still has them for a screen reader.

The second is tested from the app (`apps/desktop/src/app/clicks_ui_tests/small_window.rs`
scrolls every dialog), and the third (`little_room.rs` beside it); no test can
open the first, a menu of macOS's own.

## Updating gpui-component

1. Check whether `NativeMenu::show` still hands macOS the position as it
   is (drop that change if not, or once GPUI has a zoom of its own),
   whether a list in a dialog too tall for its window scrolls, and whether
   gpui-base cuts a placeholder with "…" by now.
2. Take the new version from crates.io (the one gpui-kit pins):
   `cargo fetch` puts it under
   `~/.cargo/registry/src/*/gpui-component-<ver>`. Copy the files named
   above, and take the tests from its `Cargo.toml`. Don't edit the registry
   copy.
3. Apply the patch: `patch -p1 < sigcord.patch` in the new copy.
4. Regenerate `sigcord.patch` against the pristine copy (with the same
   entries taken out of its `Cargo.toml`), leaving out this file and the
   patch itself, and strip the timestamps:

   ```
   diff -ruN a b > sigcord.patch    # a = pristine crate, b = this directory
   ```

5. Update the version and checksum at the top of this file, then
   `./dev test-all`.
