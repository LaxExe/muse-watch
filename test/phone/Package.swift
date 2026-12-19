// swift-tools-version: 6.0
// A pretend iPhone for tests: FMC Companion's own request code between the simulator and the local service.
import PackageDescription
let package = Package(name: "phone", platforms: [.macOS(.v14)],
    dependencies: [.package(name: "WireKit", path: "../../.sdk/companion/ios/WireKit")],
    targets: [.executableTarget(name: "phone", dependencies: ["WireKit"], path: "Sources")])
