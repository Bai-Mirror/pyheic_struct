// swift-tools-version: 6.0
// 引擎：扫描、转换、账本、删除。不依赖 UIKit，iPhone 和 Mac 共用。
// 先跑 ../scripts/build-core.sh 生成 Frameworks/StillMovesCore.xcframework。
import PackageDescription

let package = Package(
    name: "StillMovesEngine",
    platforms: [.iOS(.v18), .macOS(.v15)],
    products: [.library(name: "StillMovesEngine", targets: ["StillMovesEngine"])],
    targets: [
        .binaryTarget(name: "CStillMoves", path: "Frameworks/StillMovesCore.xcframework"),
        .target(name: "StillMovesEngine", dependencies: ["CStillMoves"], linkerSettings: [.linkedLibrary("sqlite3")]),
        .testTarget(name: "StillMovesEngineTests", dependencies: ["StillMovesEngine"], resources: [.copy("Fixtures")]),
    ],
    swiftLanguageModes: [.v6]
)
