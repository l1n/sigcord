# RingRTC for iOS, built from source

The iPhone app gets RingRTC (calls) from our patched copy
(`third_party/ringrtc`, see its `SIGCORD-PATCH.md`) instead of Signal's
prebuilt `LibRingRTCFfi`, so it has what the patch adds: marking a screen
share as one, which upstream's iOS API can't, and Deafen.

- `build.sh` builds RingRTC's Rust as a static library for iPhones and for
  the arm64 simulator, and puts them in
  `mobile/app/ios/SignalRingRTC/Frameworks/LibRingRTCFfi.xcframework`. It does
  nothing when they're already there from the same sources (by content), and
  clones them from another checkout that has them (`scripts/from-another.sh`), so
  `mobile/build.sh ringrtc-ios`, `./dev ios-sim` and `./dev itest ios` run it
  every time.
- RingRTC's Swift API is in the same patched copy
  (`src/ios/SignalRingRTC`); the app's `SignalRingRTC` package links to it and
  Xcode compiles it.
- WebRTC stays Signal's prebuilt `WebRTC.xcframework`
  (`mobile/fetch-ringrtc-ios.sh`, pinned by SHA-256), for the same WebRTC
  version. It's by far the biggest part of a RingRTC build, and we change
  nothing in it.
- `out/` is all build output (git-ignored). Deleting it is safe.

Once, for the Rust that RingRTC pins:

```sh
rustup toolchain install 1.97.1 --profile minimal \
  --target aarch64-apple-ios --target aarch64-apple-ios-sim
```

What it takes, on an M-series Mac: under a minute from nothing (both targets,
crates already downloaded) and about 1 GB in `out/`. The libraries are 27 MB
each. Signal's prebuilt device library was the same size, so the app doesn't
grow.

The workspace around the crates (`Cargo.lock`, `rust-toolchain`) is the
release as Signal made it, `third_party/ringrtc-android/src`, as for Android.
Android's build has the notes on updating both.
