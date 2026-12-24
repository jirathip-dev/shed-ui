// swift-tools-version: 6.2
import PackageDescription

let package = Package(
    name: "Voice",
    platforms: [.iOS("26.0"), .macOS("26.0")],
    products: [.library(name: "Voice", targets: ["Voice"])],
    targets: [
        .target(name: "Voice"),
        .executableTarget(name: "shed-ui-voice", dependencies: ["Voice"]),
    ]
)
