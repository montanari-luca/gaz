import ArdiaDesign
import CoreGraphics
import SwiftUI
import Testing
@testable import ArdiaRuntime

@Suite struct CoreBackgroundsTests {
  nonisolated static let ids = CoreBackgrounds().all().map(\.id)
  nonisolated static let fieldFill = SchemeColor(light: RGBA(red: 120, green: 120, blue: 128, alpha: 0.16), dark: RGBA(red: 120, green: 120, blue: 128, alpha: 0.32))

  private func scene(_ id: String, dark: Bool, seconds: Double) throws -> ArdiaDesign.BackgroundScene {
    let frame = ArdiaDesign.BackgroundFrame(size: CGSize(width: 402, height: 874), scale: 3, seconds: seconds, longestSide: 32)
    let glaze = ArdiaDesign.BackgroundGlaze(look: SpaceLook(preset: .plum), dark: dark, shadeBelow: 62)
    return try #require(CoreBackgrounds().scene(id, frame, glaze))
  }

  private func colors(_ pixels: ArdiaDesign.BackgroundPixels) -> [RGB] {
    let bytes = [UInt8](pixels.bytes)
    return stride(from: 0, to: bytes.count, by: 4).map { at in
      RGB(red: Double(bytes[at + 2]) / 255, green: Double(bytes[at + 1]) / 255, blue: Double(bytes[at]) / 255)
    }
  }

  private func leastContrast(of ink: RGBA, over grounds: [RGB]) -> Double {
    grounds.map { ink.composited(over: $0).contrast(with: $0) }.min() ?? 0
  }

  @Test func `sixteen backgrounds, half of them animated`() {
    let all = CoreBackgrounds().all()
    #expect(all.count == 16)
    #expect(Set(all.map(\.id)).count == 16)
    #expect(all.filter { $0.kind == .animated }.count == 8)
  }

  @Test(arguments: ids, [true, false])
  func `text stays readable on the glass over every background`(id: String, dark: Bool) throws {
    let scheme: ColorScheme = dark ? .dark : .light
    let moments = CoreBackgrounds().all().first { $0.id == id }?.kind == .animated ? [0, 24, 61, 240] : [NewTabBackgrounds.still]
    for seconds in moments {
      let panel = try #require(try scene(id, dark: dark, seconds: seconds).panel)
      let behind = colors(panel)
      let fields = behind.map { Self.fieldFill.resolved(for: scheme).composited(over: $0) }
      for ink in [SemanticColor.text.scheme, SemanticColor.supporting.scheme] {
        #expect(leastContrast(of: ink.resolved(for: scheme), over: behind) >= 4.5)
      }
      for ink in [SemanticColor.text.scheme, ColorRoles.fieldInkOnPicture] {
        #expect(leastContrast(of: ink.resolved(for: scheme), over: fields) >= 4.5)
      }
    }
  }

  @Test(arguments: ids, [true, false])
  func `the strip under the page is not the picture itself`(id: String, dark: Bool) throws {
    let scene = try scene(id, dark: dark, seconds: NewTabBackgrounds.still)
    let ground = colors(try #require(scene.ground))
    #expect(ground.count == scene.ground.map { $0.width * $0.height })
    #expect(scene.ground != scene.picture)
    #expect(scene.ground != scene.panel)
  }
}
