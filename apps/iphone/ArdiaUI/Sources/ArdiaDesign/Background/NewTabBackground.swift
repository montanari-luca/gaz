import CoreGraphics
import Foundation
import SwiftUI

nonisolated public struct NewTabBackground: Identifiable, Hashable, Sendable {
  public enum Kind: Hashable, Sendable {
    case animated, still
  }

  public struct Star: Hashable, Sendable {
    public var across: Double
    public var down: Double
    public var size: Double
    public var glow: Double

    public init(across: Double, down: Double, size: Double, glow: Double) {
      self.across = across
      self.down = down
      self.size = size
      self.glow = glow
    }
  }

  public var id: String
  public var name: String
  public var kind: Kind
  public var isDark: Bool
  public var stars: [Star]

  public init(id: String, name: String, kind: Kind, isDark: Bool, stars: [Star] = []) {
    self.id = id
    self.name = name
    self.kind = kind
    self.isDark = isDark
    self.stars = stars
  }
}

nonisolated public struct BackgroundFrame: Hashable, Sendable {
  public var size: CGSize
  public var scale: Double
  public var seconds: Double
  public var longestSide: Int?

  public init(size: CGSize, scale: Double, seconds: Double, longestSide: Int? = nil) {
    self.size = size
    self.scale = scale
    self.seconds = seconds
    self.longestSide = longestSide
  }
}

nonisolated public struct BackgroundGlaze: Hashable, Sendable {
  public var dark: Bool
  public var panel: RGB
  public var ground: [RGB]
  public var shadeBelow: Double

  public init(dark: Bool, panel: RGB, ground: [RGB], shadeBelow: Double) {
    self.dark = dark
    self.panel = panel
    self.ground = ground
    self.shadeBelow = shadeBelow
  }

  public init(look: SpaceLook, dark: Bool, shadeBelow: Double) {
    self.init(
      dark: dark, panel: SemanticColor.panel.scheme.resolved(for: dark ? .dark : .light).rgb,
      ground: SpaceInk.groundTint(for: look, dark: dark), shadeBelow: shadeBelow)
  }
}

nonisolated public struct BackgroundPixels: Hashable, Sendable {
  public var width: Int
  public var height: Int
  public var bytes: Data

  public init(width: Int, height: Int, bytes: Data) {
    self.width = width
    self.height = height
    self.bytes = bytes
  }

  var image: CGImage? {
    guard width > 0, height > 0, bytes.count == width * height * 4,
      let provider = CGDataProvider(data: bytes as CFData), let space = CGColorSpace(name: CGColorSpace.sRGB)
    else { return nil }
    return CGImage(
      width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: width * 4, space: space,
      bitmapInfo: CGBitmapInfo(rawValue: CGBitmapInfo.byteOrder32Little.rawValue | CGImageAlphaInfo.premultipliedFirst.rawValue),
      provider: provider, decode: nil, shouldInterpolate: true, intent: .defaultIntent)
  }
}

nonisolated public struct BackgroundScene: Hashable, Sendable {
  public var picture: BackgroundPixels
  public var panel: BackgroundPixels?
  public var ground: BackgroundPixels?
  public var shade: BackgroundPixels?

  public init(picture: BackgroundPixels, panel: BackgroundPixels? = nil, ground: BackgroundPixels? = nil, shade: BackgroundPixels? = nil) {
    self.picture = picture
    self.panel = panel
    self.ground = ground
    self.shade = shade
  }
}

nonisolated public protocol BackgroundSource: Sendable {
  func all() -> [NewTabBackground]
  func scene(_ id: String, _ frame: BackgroundFrame, _ glaze: BackgroundGlaze?) -> BackgroundScene?
  func chosen(in choices: String?, space: String?) -> String?
  func choosing(_ id: String?, for space: String?, in choices: String?) -> String?
  func theme(matching id: String, from theme: String?, swatch: RGB) -> String?
}

public enum NewTabBackgrounds {
  public static let star = RGB(hex: 0xEAF3FF)
  public nonisolated static let still = 24.0
  public private(set) static var source: (any BackgroundSource)?
  public private(set) static var all: [NewTabBackground] = []

  public static func install(_ source: any BackgroundSource) {
    self.source = source
    all = source.all()
  }

  public static func chosen(in choices: String?, space: String?) -> NewTabBackground? {
    guard let id = source?.chosen(in: choices, space: space) else { return nil }
    return all.first { $0.id == id }
  }
}

nonisolated extension SpaceInk {
  public static func groundTint(for look: SpaceLook, dark: Bool) -> [RGB] {
    guard let theme = look.theme(dark: dark), let first = theme.ramp.first, let last = theme.ramp.last else {
      let colors = startGradient(for: look, dark: dark, incognito: false)
      return [colors.first ?? look.swatch, colors.last ?? look.swatch]
    }
    return [first, last].map { theme.under.mixed(with: $0, amount: theme.layerAlpha).clamped }
  }
}

nonisolated public struct BackgroundMotion: Hashable, Sendable {
  public var isVisible: Bool
  public var isActive: Bool
  public var reducesMotion: Bool
  public var savesPower: Bool

  public init(isVisible: Bool, isActive: Bool, reducesMotion: Bool, savesPower: Bool) {
    self.isVisible = isVisible
    self.isActive = isActive
    self.reducesMotion = reducesMotion
    self.savesPower = savesPower
  }

  public var runs: Bool { isVisible && isActive && !reducesMotion && !savesPower }
}

extension EnvironmentValues {
  @Entry public var newTabBackgroundChoices: String?
}
