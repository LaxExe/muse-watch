// swift-tools-version: 5.9
// Everything that needs no iPhone, so it can be tested on a Mac without Xcode: `swift test`.
// The iPhone app (MuseWatch.xcodeproj) compiles the Kit folder directly.
import PackageDescription

let package = Package(
    name: "MuseKit",
    platforms: [.macOS(.v14), .iOS(.v17)],
    targets: [
        .target(name: "MuseKit", path: "Kit", exclude: ["Wire/LICENSE.txt"]),
        .executableTarget(name: "probe", dependencies: ["MuseKit"], path: "Probe"),
        .testTarget(name: "MuseKitTests", dependencies: ["MuseKit"], path: "Tests"),
    ]
)
