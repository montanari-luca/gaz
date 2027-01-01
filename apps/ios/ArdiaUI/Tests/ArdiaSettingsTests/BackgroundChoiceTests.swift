import ArdiaDesign
import ArdiaShell
import Foundation
import Testing
@testable import ArdiaSettings

private struct TwoBackgrounds: BackgroundSource {
  static let aurora = NewTabBackground(id: "aurora", name: "Aurora", kind: .animated, isDark: true)
  static let dune = NewTabBackground(id: "dune", name: "Dune", kind: .still, isDark: false)

  func all() -> [NewTabBackground] { [Self.aurora, Self.dune] }
  func scene(_ id: String, _ frame: BackgroundFrame, _ glaze: BackgroundGlaze?) -> BackgroundScene? { nil }

  private func map(_ choices: String?) -> [String: String] {
    (try? JSONDecoder().decode([String: String].self, from: Data((choices ?? "{}").utf8))) ?? [:]
  }

  func chosen(in choices: String?, space: String?) -> String? {
    map(choices)[space ?? "default"].flatMap { $0.isEmpty ? nil : $0 }
  }

  func choosing(_ id: String?, for space: String?, in choices: String?) -> String? {
    var next = map(choices)
    next[space ?? "default"] = id ?? ""
    return (try? JSONEncoder().encode(next)).map { String(decoding: $0, as: UTF8.self) }
  }

  func theme(matching id: String, from theme: String?, swatch: RGB) -> String? {
    theme == id ? nil : id
  }
}

@Suite(.serialized) struct BackgroundChoiceTests {
  let services = DemoSettingsServices()
  let choice = BackgroundChoice()
  let look = SpaceLook(preset: .plum)

  init() {
    NewTabBackgrounds.install(TwoBackgrounds())
  }

  private func chosen(_ space: String?) -> NewTabBackground? {
    NewTabBackgrounds.chosen(in: services.text(.newTabBackgrounds), space: space)
  }

  private func suggestion(_ space: String? = nil) -> BackgroundSuggestion? {
    choice.suggestion(space: space, shown: look, in: services)
  }

  @Test func `a new install has no background`() {
    #expect(chosen(nil) == nil)
    #expect(suggestion() == nil)
  }

  @Test func `each Space keeps its own background`() {
    choice.choose(TwoBackgrounds.aurora, space: "work", in: services)
    choice.choose(TwoBackgrounds.dune, space: "home", in: services)
    #expect(chosen("work") == TwoBackgrounds.aurora)
    #expect(chosen("home") == TwoBackgrounds.dune)
    choice.choose(nil, space: "work", in: services)
    #expect(chosen("work") == nil)
    #expect(chosen("home") == TwoBackgrounds.dune)
  }

  @Test func `choosing a background never changes the theme by itself`() {
    choice.choose(TwoBackgrounds.aurora, space: nil, in: services)
    #expect(suggestion() == .match(TwoBackgrounds.aurora, theme: "aurora"))
    #expect(services.value(.color) == .unset)
    #expect(services.value(.customTheme) == .unset)
    choice.keepMine()
    #expect(suggestion() == nil)
    #expect(services.value(.color) == .unset)
  }

  @Test func `matching offers an undo that restores the theme from before`() throws {
    services.set(.color, to: .text("teal"))
    choice.choose(TwoBackgrounds.aurora, space: nil, in: services)
    choice.match(TwoBackgrounds.aurora, theme: "aurora", in: services)
    #expect(services.text(.color) == ThemeChoice.custom)
    #expect(services.text(.customTheme) == "aurora")
    choice.choose(TwoBackgrounds.dune, space: nil, in: services)
    choice.match(TwoBackgrounds.dune, theme: "dune", in: services)
    guard case .undo(let match) = suggestion() else { Issue.record("no undo"); return }
    #expect(match.background == TwoBackgrounds.dune)
    choice.undo(match, in: services)
    #expect(services.text(.color) == "teal")
    #expect(services.value(.customTheme) == .unset)
    #expect(suggestion() == nil)
    #expect(chosen(nil) == TwoBackgrounds.dune)
  }

  @Test func `changing the theme by hand withdraws the undo`() {
    choice.choose(TwoBackgrounds.aurora, space: nil, in: services)
    choice.match(TwoBackgrounds.aurora, theme: "aurora", in: services)
    services.set(.color, to: .text("teal"))
    #expect(suggestion() == nil)
  }
}
