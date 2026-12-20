// swift-tools-version:5.9

// The screen share's frame logic (ScreenWire.swift, which the ScreenShare
// extension and the app compile too), tested on the Mac without ReplayKit,
// WebRTC or a phone:
//
//   cd mobile/app/ios/ScreenShare && env -u DEVELOPER_DIR -u SDKROOT swift test
//
// Only ScreenWire.swift is built here; the extension's other files are
// Xcode's (Runner.xcodeproj's ScreenShare target).

import PackageDescription

let package = Package(
    name: "ScreenWire",
    platforms: [.macOS(.v13)],
    targets: [
        .target(
            name: "ScreenWire",
            path: ".",
            exclude: ["Tests", "SampleHandler.swift", "Info.plist", "ScreenShare.entitlements", "ScreenShare.xcconfig"],
            sources: ["ScreenWire.swift"]
        ),
        .testTarget(name: "ScreenWireTests", dependencies: ["ScreenWire"], path: "Tests"),
    ]
)
