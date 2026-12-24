// swift-tools-version: 6.2
import PackageDescription

let package = Package(
    name: "ShedFFI",
    platforms: [.iOS(.v26)],
    products: [.library(name: "ShedFFI", targets: ["ShedFFI"])],
    targets: [
        .binaryTarget(name: "ShedFFIRust", path: "ShedFFIRust.xcframework"),
        .target(
            name: "ShedFFI",
            dependencies: ["ShedFFIRust"],
            swiftSettings: [.swiftLanguageMode(.v6)],
            linkerSettings: [
                .linkedFramework("Security"),
                .linkedFramework("SystemConfiguration"),
            ]
        ),
    ]
)
