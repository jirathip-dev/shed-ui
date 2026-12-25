// swift-tools-version: 6.2
import PackageDescription

let package = Package(
    name: "Jar",
    platforms: [.macOS("15.0")],
    targets: [
        .target(name: "Jar"),
        .executableTarget(name: "shed-ui-jar", dependencies: ["Jar"]),
        .testTarget(name: "JarTests", dependencies: ["Jar"]),
    ]
)
