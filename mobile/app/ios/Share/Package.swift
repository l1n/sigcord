// swift-tools-version:5.9

// The share inbox (ShareInbox.swift, which the Share extension and the app
// compile too) and the extension's activation rule (Info.plist), tested on
// the Mac without a simulator:
//
//   cd mobile/app/ios/Share && env -u DEVELOPER_DIR -u SDKROOT swift test
//
// Only ShareInbox.swift is built here; the extension's view controller is
// Xcode's (Runner.xcodeproj's Share target).

import PackageDescription

let package = Package(
    name: "ShareInbox",
    platforms: [.macOS(.v13)],
    targets: [
        .target(
            name: "ShareInbox",
            path: ".",
            exclude: ["Tests", "ShareViewController.swift", "Info.plist", "Share.entitlements", "Share.xcconfig"],
            sources: ["ShareInbox.swift"]
        ),
        .testTarget(name: "ShareInboxTests", dependencies: ["ShareInbox"], path: "Tests"),
    ]
)
