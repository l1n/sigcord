# gpui-pre-linux, vendored and patched for sigcord

This is `gpui-pre-linux` 0.3.16 from crates.io (sha256
`19d6edadbc622a7421c08ba17b2b75a6dcc8a31947f9ec34dca5aeb96ce8d662`), the
gpui-pre snapshot of Zed's `gpui_linux` crate (zed@344bcda), Apache-2.0
(see `LICENSE-APACHE`). It is GPUI's Linux platform: X11 and Wayland
windows, input and the clipboard. The patch makes files copied in a file
manager paste as files, as they do on a Mac and on Windows, keeps a
copied secret out of clipboard managers' history, and lets a click on a
notification bring the window forward under Wayland. `sigcord.patch` is
the whole diff against the published files.

`apps/desktop/Cargo.toml` swaps it in for the crates.io one:

```toml
[patch.crates-io]
gpui-pre-linux = { path = "../../third_party/gpui-pre-linux" }
```

## What's here

The published crate as Cargo unpacked it: its `Cargo.toml` (crates.io's
normalized one), `src/` and `LICENSE-APACHE`. Left out: its `Cargo.lock`
(ours pins the dependencies), `Cargo.toml.orig` and Cargo's markers.

## The patch

Every change is marked `sigcord:`.

- **Copied files** (`src/linux/x11/clipboard.rs`, `get_any`;
  `src/linux/wayland/clipboard.rs`, `read`; `src/linux/platform.rs`,
  `file_list_item`). A file manager's Copy (GNOME Files, Dolphin, Thunar)
  offers the files as `text/uri-list`, beside their paths as text. GPUI's
  readers asked only for pictures and text (its X11 atom for the list is
  commented out, and Wayland's is used only for drag and drop), so Ctrl+V
  read the paths as text, and the app pasted them into the message instead
  of attaching the files. GPUI's macOS reader gives Finder's copies as
  files (`ExternalPaths`), and its Windows reader Explorer's (`CF_HDROP`).
  Both readers now ask for the list first, and when it names at least one
  `file://` address, give the files and then their paths as text, as the
  macOS reader does. Anything else (a browser's link, no list) reads as
  before.

- **Copied secrets** (`src/linux/platform.rs`, `SECRET_METADATA`;
  `src/linux/x11/client.rs`, `write_to_clipboard`;
  `src/linux/x11/clipboard.rs`, `set_secret_text`;
  `src/linux/wayland/client.rs`, `write_to_clipboard`;
  `src/linux/wayland/clipboard.rs`, `send`). The app copies a secret (a
  backup's recovery key, a webhook's address; `apps/desktop/src/copied.rs`,
  docs/design/navigation.md, Secrets on the clipboard) with the metadata
  `sigcord:secret`, the only thing GPUI's `ClipboardItem` can carry
  besides the text. For that item the clipboard also offers the target
  `x-kde-passwordManagerHint`, whose data is `secret`: password managers'
  hint, which KDE's Klipper checks before keeping a copy in its history
  (plasma-workspace `klipper/historymodel.cpp`:
  `data->data("x-kde-passwordManagerHint") == "secret"`). Every other copy
  is written as before. Tried on X11 by `./dev linux shots --only '95*'`,
  which reads the targets back from another X connection; Wayland's is
  built but untried, as above.

- **A notification's token** (`src/linux.rs`, `set_activation_token`,
  exported by `src/gpui_linux.rs`; `src/linux/wayland/window.rs`,
  `activate`). Under Wayland a window may come forward only with a token
  the compositor gave for something the person did. For a click on a
  notification the server gets one and sends it (`ActivationToken`, in
  the notifications spec since 1.2). The app posts notifications itself
  (`apps/desktop/src/app/notify/linux.rs`) and hands the token here just
  before it activates the window, which uses it once. GPUI's own way asks
  the compositor for a token with our last key press or click, which a
  click on the desktop isn't, and for a window with no app id (ours has
  none) does nothing at all. X11 needs no token. This can't be done from
  the app: a token counts only on the connection that owns the window's
  surface, which is GPUI's.

Found by pasting a file manager's copy into the running app under Xvfb
(`./dev linux shots --only '93*'`, which puts real X selections on the
clipboard from another connection, as another program would): Linux pasted
the paths where the Mac and Windows attached the files.

The clipboard's X11 path is tried that way on every `./dev linux shots`.
Wayland's is untried: the build server has no Wayland compositor. The
notification's token was tried by hand there with an unpacked sway 1.12
(headless) and mako 1.11 (December 2026): a click on the demo's
notification brought its window forward from another workspace.
`file_list_item`'s unit test runs only from this folder on Linux
(`cargo test --lib uri_list`), since the crate isn't a member of our
workspaces.

## Updating gpui-pre-linux

1. Check whether upstream GPUI now reads `text/uri-list` from the
   clipboard itself, lets a copy carry other targets, or takes a token
   for activating a window; drop what's no longer needed.
2. Take the new version from crates.io (the one gpui-kit pins):
   `cargo fetch` puts it under `~/.cargo/registry/src/*/gpui-pre-linux-<ver>`.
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
   version in `apps/desktop/Cargo.toml`, then `./dev linux shots --only
   '93*,95*'` and `./dev test-all`.
