import ArdiaDesign
import ArdiaShell
import Combine
import SwiftUI

nonisolated enum StartPageEdge {
  static let spaceRow: CGFloat = 28

  static func barHeight(barTop: CGFloat, showsSpaces: Bool) -> CGFloat {
    barTop + Spacing.small + (showsSpaces ? spaceRow + Spacing.small : 0)
  }
}

struct StartPage: View {
  let look: SpaceLook
  let background: NewTabBackground?
  let incognito: Bool
  let isCurrent: Bool
  let screen: CGSize
  let barHeight: CGFloat
  let shadeBelow: CGFloat

  @Environment(AppModel.self) private var model
  @Environment(\.colorScheme) private var scheme
  @Environment(\.displayScale) private var scale
  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  @State private var painter = BackgroundPainter()
  @State private var savesPower = ProcessInfo.processInfo.isLowPowerModeEnabled
  @State private var isOnScreen = false

  private var shown: BackgroundLook? {
    guard let background, screen.width >= 1, screen.height >= 1 else { return nil }
    return BackgroundLook(
      background: background, size: screen, scale: scale, glaze: BackgroundGlaze(look: look, dark: scheme == .dark, shadeBelow: shadeBelow))
  }

  private var motion: BackgroundMotion {
    BackgroundMotion(
      isVisible: isOnScreen && isCurrent && !model.shell.isPresenting, isActive: model.scenePhase == .active, reducesMotion: reduceMotion,
      savesPower: savesPower)
  }

  private struct Drawing: Equatable {
    var look: BackgroundLook?
    var runs: Bool
    var isFront: Bool
  }

  var body: some View {
    ZStack {
      if let background {
        BackgroundPage(painter: painter, background: background, barHeight: barHeight)
          .transition(.opacity)
      } else {
        SpaceGradient(look: look, incognito: incognito, dark: scheme == .dark)
          .transition(.opacity)
      }
    }
    .onChange(of: Drawing(look: shown, runs: motion.runs, isFront: isOnScreen && isCurrent), initial: true) { _, drawing in
      if let look = drawing.look { painter.show(look, running: drawing.runs) } else { painter.stop() }
      if drawing.isFront, drawing.look != nil { model.newTabPicture = painter } else { stepBack() }
    }
    .onReceive(NotificationCenter.default.publisher(for: .NSProcessInfoPowerStateDidChange).receive(on: RunLoop.main)) { _ in
      savesPower = ProcessInfo.processInfo.isLowPowerModeEnabled
    }
    .onAppear { isOnScreen = true }
    .onDisappear {
      isOnScreen = false
      painter.stop()
      stepBack()
    }
  }

  private func stepBack() {
    if model.newTabPicture === painter { model.newTabPicture = nil }
  }
}
