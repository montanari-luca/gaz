// swift-tools-version:6.2
import PackageDescription

let strict: [SwiftSetting] = [
  .swiftLanguageMode(.v6),
  .defaultIsolation(MainActor.self),
  .enableUpcomingFeature("NonisolatedNonsendingByDefault"),
  .enableUpcomingFeature("InferIsolatedConformances"),
  .enableUpcomingFeature("MemberImportVisibility"),
  .enableUpcomingFeature("ExistentialAny"),
  .treatAllWarnings(as: .error),
]

let package = Package(
  name: "ArdiaEnclave",
  platforms: [.iOS("26.0")],
  products: [.library(name: "ArdiaEnclave", targets: ["ArdiaEnclave"])],
  dependencies: [.package(path: "../../../../packages/mobile-core")],
  targets: [
    .target(name: "ArdiaEnclave", dependencies: [.product(name: "ArdiaCoreKit", package: "mobile-core")], swiftSettings: strict)
  ]
)
