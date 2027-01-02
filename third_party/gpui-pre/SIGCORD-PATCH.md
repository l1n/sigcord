# gpui-pre, vendored and patched for sigcord

This is `gpui-pre` 0.3.16 from crates.io (sha256
`1187be100b89c72fde97a3cff45523ea097e8bce74e798d9395f96fdda0ff01c`), the
gpui-pre snapshot of Zed's `gpui` crate, Apache-2.0 (see `LICENSE-APACHE`).
The patch gives the app a zoom: everything in its windows drawn bigger or
smaller (docs/design/zoom.md), and puts Arabic and Hebrew that take more than
one row in their order (docs/design/right-to-left.md). `sigcord.patch` is the
whole diff against the published files.

`apps/desktop/Cargo.toml` swaps it in for the crates.io one:

```toml
[patch.crates-io]
gpui-pre = { path = "../../third_party/gpui-pre" }
```

## What's here

The published crate as Cargo unpacked it: `src/`, `resources/`, `build.rs`,
`README.md` (its docs include it), `LICENSE-APACHE` and its `Cargo.toml`
(crates.io's normalized one), without the `[[example]]`, `[[test]]` and
`[[bench]]` entries. Left out: those targets' folders, `docs/`, its
`Cargo.lock` (ours pins the dependencies), `Cargo.toml.orig` and Cargo's
markers.

## The patch

Every change is marked `sigcord:` or is one of the turns below, by
`from_points` or `to_points`. The zoom is all in `src/window/zoom.rs`, new,
but for the lines that call it.

- **The zoom** (`src/window/zoom.rs`). `App::set_window_zoom` sets it for
  every window, open or opened later, and `App::window_zoom` and
  `Window::window_zoom` read it. A window too small for the least room the
  app asks for with it is zoomed in only as far as it has that, so its own
  can be less than the app's. A window's scale factor is the display's
  times the zoom, and its viewport the content's size over it, from its
  first frame (`Window::new`) and as it changes (`bounds_changed`, which a
  display's own scale changes through too). GPUI already lays out, shapes
  text, rasterises and drops what it cached by the scale factor, so
  everything is drawn at the display's own pixels, and nothing else needed
  to know.
- **What crosses to and from the system** (`src/window.rs`,
  `src/platform.rs`) is in its points, which a zoomed window's pixels
  aren't. In: every event's place, and a wheel's or trackpad's distance (in
  `on_input`, not `dispatch_event`: what GPUI sends itself is in its own
  pixels already), the hit test for native views, the mouse's place, the
  window's bounds, insets and visual viewport. Out: `resize`, the input
  region, the client inset and corners, the traffic lights, the window
  menu's place, and where the text being typed is, for the system's input
  windows (`PlatformInputHandler`, `update_ime_position`). Every kind of
  event is named, so a new one doesn't build until it's decided.
- **On the screen** (`Window::window_bounds_on_screen`). `window_bounds()`
  is in the window's own pixels, as gpui-component's popups take it to be;
  opening a window takes the system's points. This gives those, for keeping
  a frame over a restart and for a new window's place beside the last.

- **Where controls are, for tests** (`src/window/a11y/debug.rs`): the
  accessibility tree a test reads has each one's bounds, which GPUI already
  gives the system. The test that all there is to press stays in reach in
  the smallest window goes by them (`clicks_ui_tests/small_window.rs`).
  Each also has `within`, what cuts it off: the masks it's drawn in, without
  an edge on an axis that scrolls (`push_within` in `src/window/a11y.rs`,
  called where a div, a list and a uniform list put their mask on). With
  `Window::debug_a11y_ask` a window of the app's own has the tree too, so
  the demo looks for controls that are cut off in every state it draws
  (`apps/desktop/src/cut_off.rs`). `within` is kept in debug builds only.

- **Text from right to left, wrapped** (`src/text_system/both_ways.rs`, new;
  called in `line_layout.rs`, `layout_wrapped_line`, and `line.rs`). GPUI
  shapes a whole line and cuts it where its glyphs, from the left, go past
  the width, so an Arabic sentence had its last words on the first row. With
  a letter of those scripts in it, and only if it wraps, it's cut as it's
  read, each row is shaped by itself, and the rows start at the right edge
  if its first letter says so (`WrappedLineLayout::from_right`).
  And `from_the_left`, for every line shaped: Linux's shaper gives the
  glyphs of one that starts at the right from there, where all that reads
  them wants them from the left, as macOS and Windows give them. No width
  was found in such a line, and it never took a second row.

At a zoom of 1 nothing is turned: the values go through as they came.

Not turned: `set_exclusive_zone` and `set_exclusive_edge` (Wayland's layer
shell, which the app has none of), and a display's bounds, which are no
window's. Drawn in the display's pixels already, so right as they were: the
scene, accessibility's bounds, native views.

It can't be done from the app: the scale factor is read in the window's own
code, and a platform of our own around GPUI's would have to pass on every
one of its hundred or so methods, where one left out falls back quietly.

Tested from the app (`apps/desktop/src/app/clicks_ui_tests/zoom.rs`): GPUI's
test platform sends its events through the same `on_input`.

## Updating gpui-pre

1. Check whether upstream GPUI has a zoom for a whole window by now (Zed
   only scales its text), and wraps text from right to left in its order
   (`compute_wrap_boundaries` says what it lacks): then drop that part.
2. Take the new version from crates.io (the one gpui-kit pins):
   `cargo fetch` puts it under `~/.cargo/registry/src/*/gpui-pre-<ver>`.
   Copy the files named above, and take the targets left out from its
   `Cargo.toml`. Don't edit the registry copy.
3. Apply the patch: `patch -p1 < sigcord.patch` in the new copy. Redo any
   rejected hunks by hand. Then look for new crossings: every
   `platform_window.` in `src/window.rs`, and `PlatformInputHandler`.
4. Regenerate `sigcord.patch` against the pristine copy (with the same
   targets taken out of its `Cargo.toml`), leaving out this file and the
   patch itself, and strip the timestamps:

   ```
   diff -ruN a b > sigcord.patch    # a = pristine crate, b = this directory
   ```

5. Update the version and checksum at the top of this file and in
   `apps/desktop/Cargo.toml`, then `./dev shots --only '14*'` and
   `./dev test-all`.
