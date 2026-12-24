// swift-tools-version:6.0

// Signal's SignalRingRTC for the iOS app, at the version and with the patch
// every platform has (third_party/ringrtc/SIGCORD-PATCH.md).
//
//   Sources                a link to third_party/ringrtc's
//                          src/ios/SignalRingRTC (AGPL-3.0-only, see
//                          LICENSE): SignalRingRTC, its Swift, and
//                          RingRTCFfi, its module map and ringrtc.h
//   Frameworks/            binaries, not committed (mobile/build.sh
//                          ringrtc-ios, which ios and ./dev run too):
//     WebRTC.xcframework         prebuilt by Signal, pinned
//                                (mobile/fetch-ringrtc-ios.sh)
//     LibRingRTCFfi.xcframework  RingRTC's Rust, built from
//                                third_party/ringrtc
//                                (third_party/ringrtc-ios/build.sh)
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
