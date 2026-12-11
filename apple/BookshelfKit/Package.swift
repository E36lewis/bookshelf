// swift-tools-version: 5.10
import PackageDescription

let package = Package(
    name: "BookshelfKit",
    platforms: [.macOS(.v14)],
    products: [
        .library(name: "BookshelfKit", targets: ["BookshelfKit"]),
    ],
    targets: [
        .binaryTarget(name: "bookshelf_ffiFFI", path: "Frameworks/bookshelf_ffiFFI.xcframework"),
        .target(
            name: "BookshelfFFI",
            dependencies: ["bookshelf_ffiFFI"],
            linkerSettings: [
                .linkedFramework("SystemConfiguration"),
                .linkedFramework("Security"),
                .linkedFramework("CoreFoundation"),
            ]
        ),
        .target(name: "BookshelfKit", dependencies: ["BookshelfFFI"]),
        .testTarget(name: "BookshelfKitTests", dependencies: ["BookshelfKit"]),
    ]
)
