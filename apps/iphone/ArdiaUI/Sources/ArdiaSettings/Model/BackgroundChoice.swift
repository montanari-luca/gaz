import ArdiaDesign
import ArdiaShell
import Foundation
import Observation

nonisolated struct MatchedTheme: Hashable, Sendable {
  var background: NewTabBackground
  var colorBefore: SettingsValue
  var customBefore: SettingsValue
  var theme: String
}

nonisolated enum BackgroundSuggestion: Hashable, Sendable {
  case match(NewTabBackground, theme: String)
  case undo(MatchedTheme)
}

@Observable
public final class BackgroundChoice {
  static let shared = BackgroundChoice()

  private var offered: (background: NewTabBackground, space: String?)?
  private var matched: MatchedTheme?

  public init() {}

  func choose(_ background: NewTabBackground?, space: String?, in services: any SettingsServices) {
    guard let choices = NewTabBackgrounds.source?.choosing(background?.id, for: space, in: services.text(.newTabBackgrounds)) else { return }
    services.set(.newTabBackgrounds, to: .text(choices))
    offered = background.map { ($0, space) }
  }

  func keepMine() {
    offered = nil
  }

  func suggestion(space: String?, shown look: SpaceLook, in services: any SettingsServices) -> BackgroundSuggestion? {
    if let offered, offered.space == space,
      NewTabBackgrounds.chosen(in: services.text(.newTabBackgrounds), space: space) == offered.background,
      let theme = NewTabBackgrounds.source?.theme(matching: offered.background.id, from: Self.theme(shown: look, in: services), swatch: look.swatch) {
      return .match(offered.background, theme: theme)
    }
    if let matched, isStillMatched(matched, in: services) { return .undo(matched) }
    return nil
  }

  func match(_ background: NewTabBackground, theme: String, in services: any SettingsServices) {
    let earlier = matched.flatMap { isStillMatched($0, in: services) ? $0 : nil }
    let colorBefore = earlier?.colorBefore ?? services.value(.color)
    let customBefore = earlier?.customBefore ?? services.value(.customTheme)
    services.set(.customTheme, to: .text(theme))
    services.set(.color, to: .text(ThemeChoice.custom))
    offered = nil
    matched = MatchedTheme(
      background: background, colorBefore: colorBefore, customBefore: customBefore, theme: services.text(.customTheme) ?? theme)
  }

  func undo(_ match: MatchedTheme, in services: any SettingsServices) {
    services.set(.color, to: match.colorBefore)
    services.set(.customTheme, to: match.customBefore)
    matched = nil
    offered = nil
  }

  private func isStillMatched(_ match: MatchedTheme, in services: any SettingsServices) -> Bool {
    services.text(.color) == ThemeChoice.custom && services.text(.customTheme) == match.theme
  }

  private static func theme(shown look: SpaceLook, in services: any SettingsServices) -> String? {
    services.ownTheme(dark: false)?.json ?? look.themeJSON
  }
}
