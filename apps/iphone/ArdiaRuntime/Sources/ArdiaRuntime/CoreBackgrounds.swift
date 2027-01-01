import ArdiaCoreKit
import ArdiaDesign
import CoreGraphics
import Foundation

nonisolated public struct CoreBackgrounds: BackgroundSource {
  public init() {}

  @MainActor public static func install() {
    NewTabBackgrounds.install(CoreBackgrounds())
  }

  public func all() -> [ArdiaDesign.NewTabBackground] {
    newTabBackgrounds().map { background in
      ArdiaDesign.NewTabBackground(
        id: background.id, name: background.name, kind: background.kind == .animated ? .animated : .still, isDark: background.dark,
        stars: background.stars.map { .init(across: Double($0.across), down: Double($0.down), size: Double($0.size), glow: Double($0.glow)) })
    }
  }

  public func scene(_ id: String, _ frame: ArdiaDesign.BackgroundFrame, _ glaze: ArdiaDesign.BackgroundGlaze?) -> ArdiaDesign.BackgroundScene? {
    let asked = ArdiaCoreKit.BackgroundFrame(
      width: Float(frame.size.width), height: Float(frame.size.height), scale: Float(frame.scale), seconds: frame.seconds,
      longestSide: frame.longestSide.map { UInt32(clamping: $0) })
    let worn = glaze.map {
      ArdiaCoreKit.BackgroundGlaze(
        dark: $0.dark, panel: $0.panel.hexString, ground: $0.ground.map(\.hexString), shadeBelow: Float($0.shadeBelow))
    }
    guard let drawn = backgroundScene(id: id, frame: asked, glaze: worn, order: .bgra) else { return nil }
    return ArdiaDesign.BackgroundScene(
      picture: Self.pixels(drawn.picture), panel: drawn.surfaces.map { Self.pixels($0.panel) }, ground: drawn.surfaces.map { Self.pixels($0.ground) },
      shade: drawn.surfaces.map { Self.pixels($0.shade) })
  }

  public func chosen(in choices: String?, space: String?) -> String? {
    backgroundForSpace(choices: choices, space: space)
  }

  public func choosing(_ id: String?, for space: String?, in choices: String?) -> String? {
    withBackgroundForSpace(choices: choices, space: space, background: id)
  }

  public func theme(matching id: String, from theme: String?, swatch: RGB) -> String? {
    backgroundTheme(id: id, theme: theme, swatch: swatch.hexString)
  }

  private static func pixels(_ pixels: ArdiaCoreKit.BackgroundPixels) -> ArdiaDesign.BackgroundPixels {
    ArdiaDesign.BackgroundPixels(width: Int(pixels.width), height: Int(pixels.height), bytes: pixels.bytes)
  }
}
