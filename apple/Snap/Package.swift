// swift-tools-version: 6.2
import PackageDescription

let package = Package(
    name: "Snap",
    platforms: [.macOS("15.0")],
    targets: [.executableTarget(name: "shed-ui-snap")]
)
