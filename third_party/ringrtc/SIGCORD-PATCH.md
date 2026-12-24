# RingRTC, vendored and patched for sigcord

This is Signal's RingRTC **v2.78.1** (tag `v2.78.1`, commit
`d58429cacea3707714a996cb540d783a2ffa8bd3`, from
https://github.com/signalapp/ringrtc), AGPL-3.0-only (see `LICENSE`), with
one small patch: every app can **Deafen** in real Signal calls, an iPhone's
**screen share** says it's one, and its build script serves our Windows
build. `sigcord.patch` is the whole diff against the upstream files.

`apps/desktop/Cargo.toml` swaps it in for the git dependency that
`crates/guild-calls` names:

```toml
[patch."https://github.com/signalapp/ringrtc"]
ringrtc = { path = "../../third_party/ringrtc/src/rust" }
```

Only the desktop workspace builds guild-calls. Android builds RingRTC from
this copy too: `third_party/ringrtc-android/build.sh` takes `src/rust`,
`mrp`, `protobuf` and `src/android` from here (see its
`BUILDING-SIGCORD.md`). So does iOS: `third_party/ringrtc-ios/build.sh`
builds the Rust, and the app's Swift package
(`mobile/app/ios/SignalRingRTC`) links to `src/ios/SignalRingRTC` here. One
patch serves all three.

## What's here

Only what the `ringrtc` crate needs to build, in upstream's layout:

- `src/rust/` is the crate itself, with `regex-aot` and its tests.
- `src/android/` is the Android Java API (`org.signal.ringrtc`), which the
  Android AAR is built from. The desktop doesn't use it.
- `src/ios/SignalRingRTC/` is the iOS Swift API (`SignalRingRTC`) and the C
  header it calls the Rust through (`RingRTCFfi/ringrtc.h`), without its
  tests and Xcode project. Only iOS uses it.
- `mrp/` and `protobuf/` are path dependencies of the crate.
- `config/` holds the WebRTC version and the prebuilt archives' checksums.
  `build.rs` watches it.
- `bin/env.sh`, `bin/fetch-artifact` and `bin/fetch-artifact.py` are what
  `build.rs` runs to get the prebuilt WebRTC. `bin/virtual_audio.sh` is
  included by the `virtual_audio` feature.
- `LICENSE` is upstream's, and `Cargo.toml` is the workspace root, so the
  crates can inherit `version` and `authors`.

Left out: `call_sim`, `webrtc-sys`, the Node wrapper,
`rust-toolchain` (it would make rustup want 1.97.1 here) and upstream's
`Cargo.lock`. The desktop's lock pins the dependencies.

The repo's root `Cargo.toml` excludes `third_party`. Otherwise Cargo
treats the root workspace as these crates' workspace and fails to find
`workspace.package.authors`.

## The patch

Every change is marked `sigcord:`. In production code, it adds about 80
lines to the core and changes 3, about 115 (comments included) to
Android's Java API and JNI, and about 260 to iOS's Swift API, header and
C functions. The rest is tests.

**Why Deafen.** Upstream has no public way to stop what a call plays.
`PeerConnection::set_audio_playout_enabled` exists, but only RingRTC
calls it:

- A 1:1 call turns playout on when media starts (`Connection::enable_media`).
- A group call turns it off while you're alone and back on as soon as
  anyone joins (`group_call::Client::set_send_rates_inner`). That would undo
  any deafen.

**What changed.**

- `core/call.rs`: `Call` gets a `deafened` flag (each call starts heard),
  `Call::set_deafened(bool) -> Result<()>` and `Call::deafened()`.
  `set_deafened` can be called at any time. Before the call is accepted, it
  only sets the flag.
- `core/connection.rs`: `enable_media` turns playout on only if the call
  isn't deafened. `WebRtcData::media_enabled` records that media has
  started. The new `Connection::update_audio_playout()` applies the flag
  once media has started. Both read the flag under the connection's
  `webrtc` lock, so a deafen racing an accept can't be lost.
  Undeafening before accept doesn't start playout early.
- `core/group_call.rs`: `State` gets `deafened`, plus `playout_wanted`
  (what `set_send_rates_inner` last chose).
  - `set_send_rates_inner` turns playout on only if not deafened.
  - The new `Client::set_deafened(bool)` turns playout off. When undeafened,
    it turns playout back on, but only if there's someone to hear.
  - `leave` clears the flag, so the next join starts heard.
- `core/call_manager.rs`: `CallManager::set_deafened(client_id, bool)`
  forwards to the group client, like `set_outgoing_audio_muted`.
- Android, the same Deafen through the Java API (each new call as
  upstream's own: Java, then JNI, then core):
  - `CallManager.setDeafened(boolean)` (`src/android/.../CallManager.java`)
    deafens the active 1:1 call, like `setAudioEnable`. Through
    `ringrtcSetDeafened` and `android/call_manager.rs`'s `set_deafened`, it
    calls `Call::set_deafened` on `CallManager::active_call()`. With no
    active call it does nothing (the app keeps its flag for the next).
  - `GroupCall.setDeafened(boolean)` deafens a group or call link call
    (both are `GroupCall`s), like `setOutgoingAudioMuted`. Through
    `ringrtcSetDeafened` and `set_group_deafened`, it calls
    `CallManager::set_deafened(client_id, …)`.
  - `android/api/jni_call_manager.rs` exports the two JNI functions,
    `Java_org_signal_ringrtc_CallManager_ringrtcSetDeafened` and
    `Java_org_signal_ringrtc_GroupCall_ringrtcSetDeafened`.
- iOS, the same Deafen through the Swift API: `CallManager.setDeafened(_:)`
  and `GroupCall.setDeafened(_:)`, through `ringrtcSetDeafened` and
  `ringrtcSetGroupDeafened` (`ios/api/call_manager_interface.rs`) and
  `ios/call_manager.rs`.
- iOS, what a screen share says (see below).
- `webrtc/sim/peer_connection.rs` (the `sim` feature, used by tests only):
  the simulated peer connection records what `Rust_setAudioPlayoutEnabled`
  was last told, through `audio_playout_enabled()`.
- Tests:
  - `group_call::tests::deafen_keeps_playout_off_until_undeafened`;
  - `tests/incoming.rs`: `inbound_call_deafened` and
    `inbound_call_accepted_plays`;
  - `tests/outgoing.rs`: `outbound_call_deafened_before_accepted` and
    `outbound_call_accepted_plays`.
- `Cargo.toml` (workspace root): lists only the vendored members.
- `src/rust/Cargo.toml` and `mrp/Cargo.toml`: `log`'s
  `release_max_level_info` only on Android,
  where RingRTC is a library of its own. Cargo gives a feature to every
  crate in a build, so on the desktops it left everyone's TRACE lines out
  of release builds, among them the websocket frames guild-presage reads
  Signal's reporting tokens from (`spam_token.rs`, which now won't compile
  into such a build). RingRTC's own extra lines stop at the app's log
  filter.
- `src/rust/build.rs`: which system libraries go with WebRTC follows the
  target, where upstream asks which system the build runs on: ours for
  Windows is made on Linux (docs/design/windows-calls.md), and got Linux's
  `stdc++`. And with the prebuilt WebRTC the C runtime is the release one in
  debug builds too: that WebRTC is a release build, and a program has one C
  runtime.

**Why the share on iOS.** Upstream's core can tell the others that our video
is a screen (`sharing_screen` in 1:1 and group calls, `presenting` in group
calls), and Android's and the desktop's APIs reach it. iOS's doesn't, so
an iPhone's share looked like its camera. The patch gives iOS Android's
calls, by the same names, through functions the core already had:

- `CallManager.setOutgoingVideoIsScreenShare(_:)`: the active 1:1 call.
- `GroupCall.setOutgoingVideoIsScreenShare(_:)` and `setPresenting(_:)`.
- Both `setOutgoingVideoIsScreenShare`s also set the video track's content
  hint (`ringrtcSetVideoTrackIsScreenShare`), so WebRTC encodes it sharp
  rather than smooth. Android marks the video source instead, but iOS's
  WebRTC only lets a source be a screen from its making, and a call has one
  source for the camera and the screen.
- For that, `CallContext` and `GroupCall` keep the pointer to their track's
  native half (`nativeVideoTrack`), which `getOwnedNativeTrack` gives once.

Also, `VideoCaptureController` no longer stops a debug build where there's no
camera: a simulator has none, and a screen share doesn't need one.

`ringrtc.h` is cbindgen's (upstream's `bin/generate-ffi-header`): run it again
if the C functions change.

**Behaviour to know.** Playout is WebRTC's `AudioState`. It covers all of
the peer connection factory's audio output, not only one connection. With
playout off, WebRTC keeps pulling and decoding the incoming audio (its null
audio poller), so audio levels keep coming (the phones' loopback tests check
it: `call_loopback_test.dart`). Others aren't told we're deafened: there's no field for it
in Signal's call protocol. The microphone is the app's business:
guild-core's `MuteState` mutes it as well.

guild-calls drives it like this on desktop (`crates/guild-calls/src/lib.rs`):

- `set_deafened` calls `CallManager::set_deafened` for the current group
  client, and `Call::set_deafened` for the active 1:1 call.
- It also remembers the flag for a call or client RingRTC hasn't made yet.
  The flag is applied at `proceed` for calls we place, and right after a
  group client is created.

The phones' apps do the same (`mobile/app/android/.../RtcEngine.kt`,
`mobile/app/ios/Runner/RtcEngine.swift`):
`deafen` calls `GroupCall.setDeafened` or `CallManager.setDeafened`, and
keeps the flag for a call RingRTC hasn't made yet. It applies it when
RingRTC starts a call we placed (`onStartCall`, `shouldStartCall`) and when we enter a group
or call link call. Each call starts heard: `lib/calls.dart` undeafens
before it asks for a call, and an incoming call or a call's end clears the
flag.

## The prebuilt WebRTC (no new download)

`build.rs` runs `bin/fetch-artifact --platform <os>-<arch>` with
`OUTPUT_DIR`. The script checks for `webrtc-<version>-<platform>-release.tar.bz2`
in `OUTPUT_DIR` against the checksum in `config/webrtc_artifact_checksums.json`:

- If the checksum matches, it unpacks that archive.
- Only if it's missing or wrong does it download the archive from
  build-artifacts.signal.org.

`PRESAGE=1 apps/desktop/build.sh` (and so `./dev install`) sets
`OUTPUT_DIR=apps/desktop/target-signal/webrtc`. That's the same cache the
git dependency used, so the vendored build reuses the archive already there
(WebRTC 8127b, mac-arm64, sha256 `cb7bf6ad…9db1ac`).

The patch doesn't touch WebRTC itself, the fetch script, or how `build.rs`
runs it. `./dev windows …` sets `OUTPUT_DIR=~/sigcord/desktop-port/webrtc-windows`
on the build server (windows-x64, sha256 `7e6c084d…65b36b2`).
Without `OUTPUT_DIR`, the default would be `third_party/ringrtc/out`, and
that directory would download the archive anew.

## Running its tests

Upstream's way is `cargo test -p mrp -p ringrtc --features ringrtc/sim --
--test-threads=1` in this directory. That needs no WebRTC: `sim` replaces
it. It does need the whole dependency graph, including optional crates the
desktop never builds (neon, jni, tonic, ...), so it needs the network once
to resolve them. It would also write a `Cargo.lock` here.

Offline, it was run from a copy of this directory. The copy's
`src/rust/Cargo.toml` dropped those optional dependencies, the features and
`[[bin]]`s that need them, and set `autobins = false`. The sources were
byte-identical. Results: 125 lib (5 ignored upstream), 52 incoming,
77 outgoing and 14 mrp tests passed. Reverting the fix made the new tests
fail.

The Android side (Java and JNI) has no tests of its own. It compiles with
`third_party/ringrtc-android/build.sh` (the `android` feature, for
`aarch64-linux-android`); `javap` on the AAR's `classes.jar` and `llvm-nm
-D` on its `libringrtc.so` show the two methods and their JNI exports.

On the phones, `./dev itest android|ios call_loopback_test.dart` runs two of
the app's call engines against each other on what these builds made: Deafen,
sound, video and the share, and a group call as far as it goes without
Signal's call server.

guild-calls' loopback tests (`PRESAGE=1 apps/desktop/build.sh test-calls`)
build against this copy with the real prebuilt WebRTC. They pick no
microphone or speaker, so RingRTC opens neither.

## Updating RingRTC

1. Check upstream's changelog and API for a way to deafen or stop playout.
   If it has one, use it and drop this patch.
2. Bump the tag in `crates/guild-calls/Cargo.toml`, then fetch the new
   tag so Cargo checks it out under `~/.cargo/git/checkouts/ringrtc-*/<rev>`.
   Copy from there; don't edit it.
3. Rebuild this directory from the new checkout:
   - copy `src/rust`, `src/android`, `src/ios/SignalRingRTC/SignalRingRTC`,
     `src/ios/SignalRingRTC/RingRTCFfi`, `mrp`, `protobuf`, `config`,
     `LICENSE`, the root `Cargo.toml`, and the four `bin/` files listed
     above;
   - check `build.rs`, the `Cargo.toml` files and any `include_str!` for new
     `../` paths, and copy those too.
4. Apply the patch: `patch -p1 < sigcord.patch` in the new copy.
   - Redo any rejected hunks by hand, keeping the `sigcord:` markers.
   - The workspace `Cargo.toml` hunk may need redoing if upstream's members
     changed.
5. Regenerate `sigcord.patch` against the pristine copy. Leave out this file
   and the patch itself, and strip the timestamps:

   ```
   diff -ruN a b > sigcord.patch    # a = pristine upstream, b = this directory
   ```

6. Update the version and commit at the top of this file.
7. In `apps/desktop`, run `cargo update -p ringrtc --offline` (or without
   `--offline`, if the new version needs new crates). The `[patch]` path
   doesn't change.
8. Run the tests above, then `PRESAGE=1 apps/desktop/build.sh build`. A new
   WebRTC version (in `config/version.properties`) means one fresh download
   of its archive into `target-signal/webrtc`.
9. For Android, update `third_party/ringrtc-android/src` to the same tag
   and run its `build.sh` (see its `BUILDING-SIGCORD.md`).
10. For iOS, after that (its build takes the workspace files from there),
    put the new WebRTC's pin in `mobile/fetch-ringrtc-ios.sh` and run
    `mobile/build.sh ringrtc-ios`.
