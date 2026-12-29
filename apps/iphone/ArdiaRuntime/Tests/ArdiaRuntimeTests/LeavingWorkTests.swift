import ArdiaCoreKit
import ArdiaShell
import Foundation
import Testing
import WebKit
@testable import ArdiaRuntime
@testable import ArdiaWeb

@Suite("A tab another device wants closed is kept when it may hold unsaved work", .serialized, .loadsPages, .timeLimit(.minutes(3)))
struct LeavingWorkTests {
  static let form = """
    <title>Form</title><input id=field value=a><input type=checkbox id=box><select id=pick><option>1<option>2</select>
    <select><option disabled>Choose<option>1</select><select><option>1<option selected>2</select><select size=3><option>1<option>2</select>
    <select id=many multiple><option>1<option selected>2<option selected>3</select><select><optgroup disabled><option>1</optgroup><option>2</select>
    """

  @Test("Only a page with changed fields, or one that doesn’t answer in time, keeps its tab")
  func looksAtTheLivePage() async throws {
    let scratch = try Scratch()
    defer { scratch.remove() }
    let (runtime, _) = await scratch.openRuntime()
    let model = AppModel(core: runtime)
    let session = ClearOnLeavingTests.session(in: nil)
    session.attach(model)
    let opened = try runtime.apply(.open(url: "https://start.example/", isPrivate: false, fromAnotherApp: false), nowMs: 1)
    let core = try #require(opened.selected)
    let tab = session.tab(for: core)
    let reason = { await session.reasonToKeep(tab: core.id, unsavedWork: unsavedWorkScript()) }
    #expect(await reason() == nil, "a tab that isn’t loaded holds nothing")
    #expect(await session.reasonToKeep(tab: "unknown", unsavedWork: unsavedWorkScript()) == nil)

    tab.makeLive()
    defer { withExtendedLifetime((model, session)) { tab.discard() } }
    let view = try #require(tab.webView)
    let window = try PageWindow()
    defer { window.close() }
    try window.show(tab)
    for change in ["", "field.value = 'b'", "box.checked = true", "pick.selectedIndex = 1", "many.options[2].selected = false"] {
      try PageTitleCommitTests.show("https://form.example/\(change.count)", Self.form, in: view)
      try await waitForPage("the form") { await PageTitleCommitTests.answers(view, "location.pathname === '/\(change.count)' && !!window.pick") }
      _ = try await view.evaluateJavaScript(change + "; 1")
      #expect(await reason() == (change.isEmpty ? nil : .unsaved), "\(change)")
    }
    try PageTitleCommitTests.show("https://form.example/busy", Self.form, in: view)
    try await waitForPage("the busy page") { await PageTitleCommitTests.answers(view, "location.pathname === '/busy' && !!window.pick") }
    _ = try await view.evaluateJavaScript("setTimeout(() => { const from = Date.now(); while (Date.now() - from < 5000) {} }, 0); 1")
    #expect(await reason() == .unsaved, "a page that doesn’t answer is never taken for an empty one")
    await runtime.close()
  }
}
