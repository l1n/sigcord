// swift-tools-version:6.0

// Signal's SignalRingRTC for the iOS app, pinned to RingRTC v2.78.0 (the
// version ringrtc-android has on Android).
//
//   Sources/SignalRingRTC  RingRTC v2.78.0's src/ios/SignalRingRTC/SignalRingRTC,
//                          unchanged (AGPL-3.0-only, see LICENSE)
//   Sources/RingRTCFfi     its RingRTCFfi module map and ringrtc.h
//   Frameworks/            Signal's prebuilt binaries, not committed: run
//                          mobile/fetch-ringrtc-ios.sh (mobile/build.sh ios
//                          does), which downloads and checks them:
//     WebRTC.xcframework         webrtc-8127b-ios-release.xcframework.zip
//     LibRingRTCFfi.xcframework  ringrtc-ios-build-v2.78.0.xcframework.zip
//
// RingRTC's own Package.swift, less its tests, with the FFI library as a
// local binary target (Signal-iOS supplies it the same way). A libringrtc
// of another version fails to link (FFIVersion.swift).

import PackageDescription

let package = Package(
    name: "SignalRingRTC",
    platforms: [
        .iOS(.v15)
    ],
    products: [
        .library(name: "SignalRingRTC", targets: ["SignalRingRTC"]),
        .library(name: "WebRTC", targets: ["WebRTC"]),
    ],
    targets: [
        .systemLibrary(name: "RingRTCFfi", path: "Sources/RingRTCFfi"),
        .target(
            name: "SignalRingRTC",
            dependencies: ["RingRTCFfi", "WebRTC", "LibRingRTCFfi"],
            path: "Sources/SignalRingRTC"
        ),
        .binaryTarget(name: "WebRTC", path: "Frameworks/WebRTC.xcframework"),
        .binaryTarget(name: "LibRingRTCFfi", path: "Frameworks/LibRingRTCFfi.xcframework"),
    ],
    swiftLanguageModes: [.v5]
)
