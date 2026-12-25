// swift-tools-version:5.9

// What the app leaves its widgets (WidgetCopy.swift, which the MapWidget
// extension and the app compile too), tested on the Mac:
//
//   cd mobile/app/ios/MapWidget && env -u DEVELOPER_DIR -u SDKROOT swift test

import PackageDescription

let package = Package(
    name: "WidgetCopy",
    platforms: [.macOS(.v13)],
    targets: [
        .target(
            name: "WidgetCopy",
            path: ".",
            exclude: ["Tests", "MapWidget.swift", "Info.plist", "MapWidget.entitlements", "MapWidget.xcconfig"],
            sources: ["WidgetCopy.swift"]
        ),
        .testTarget(name: "WidgetCopyTests", dependencies: ["WidgetCopy"], path: "Tests"),
    ]
)
