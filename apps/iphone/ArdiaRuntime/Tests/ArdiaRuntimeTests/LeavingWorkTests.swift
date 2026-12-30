import ArdiaCoreKit
import ArdiaShell
import Foundation
import Testing
import UIKit
import WebKit
@testable import ArdiaRuntime
@testable import ArdiaWeb

@Suite("A tab another device wants closed is kept when it may hold unsaved work", .serialized, .loadsPages, .timeLimit(.minutes(5)))
struct LeavingWorkTests {
  nonisolated static let form = """
    <title>Form</title><input id=field value=a><input type=checkbox id=box><select id=pick><option>1<option>2</select>
    <select><option disabled>Choose<option>1</select><select><option>1<option selected>2</select><select size=3><option>1<option>2</select>
    <select id=many multiple><option>1<option selected>2<option selected>3</select><select><optgroup disabled><option>1</optgroup><option>2</select>
    """

  nonisolated struct Case: Sendable, CustomTestStringConvertible {
    let what: String
    let html: String
    let type: String
    var stillThere: String?
    var thenGone: [String] = []
    var isWork = true
    var testDescription: String { what }
  }

  nonisolated static let synced = "for (const at of [...document.querySelectorAll('input, textarea')]) at.addEventListener('input', () => { at.defaultValue = at.value; at.defaultChecked = at.checked });"
  nonisolated static let far = "<textarea id=field></textarea><script>\(synced) onmessage = (e) => { field.focus(); document.execCommand(e.data, false, 'x') }</script>"
  nonisolated static func typing(_ into: String, in document: String = "document") -> String { "\(into).focus(); \(document).execCommand('insertText', false, 'x')" }

  nonisolated static let cases: [Case] = [
    Case(
      what: "a field whose default follows its value", html: "<input id=field><script>\(synced)</script>", type: typing("field"),
      thenGone: ["field.value = ''; field.defaultValue = ''", "field.remove()"]),
    Case(
      what: "an editor that lost its focus", html: "<div id=editor contenteditable></div>", type: typing("editor") + "; editor.blur()",
      thenGone: ["editor.innerHTML = '<p>\\u200b<br></p>'", "editor.remove()", "editor.contentEditable = 'false'"]),
    Case(
      what: "an editor that writes what is typed itself",
      html: "<div id=editor contenteditable></div><script>editor.addEventListener('beforeinput', (e) => { e.preventDefault(); editor.append(e.data) })</script>",
      type: typing("editor") + "; editor.blur()", thenGone: ["editor.textContent = ''"]),
    Case(
      what: "a picture in an editor", html: "<div id=editor contenteditable></div>",
      type: typing("editor") + "; editor.innerHTML = '<img>'; editor.blur()", thenGone: ["editor.innerHTML = ''"]),
    Case(
      what: "a password", html: "<input id=field type=password><script>\(synced)</script>", type: typing("field"),
      stillThere: "field.value = field.defaultValue = ''", thenGone: ["field.remove()"]),
    Case(
      what: "a box that was ticked", html: "<input id=field type=checkbox><script>\(synced)</script>", type: "field.click()",
      stillThere: "field.checked = field.defaultChecked = false", thenGone: ["field.remove()"]),
    Case(
      what: "a field in an open shadow root",
      html: "<div id=host></div><script>host.attachShadow({ mode: 'open' }).innerHTML = '<textarea></textarea>'; const field = host.shadowRoot.firstChild; field.addEventListener('input', () => { field.defaultValue = field.value })</script>",
      type: typing("field"), thenGone: ["field.value = ''; field.defaultValue = ''", "host.remove()"]),
    Case(
      what: "a field in an open shadow root that the page filled in", html: "<div id=host></div><script>host.attachShadow({ mode: 'open' }).innerHTML = '<textarea></textarea>'</script>",
      type: "host.shadowRoot.firstChild.value = 'x'", thenGone: ["host.remove()"]),
    Case(
      what: "something behind a closed shadow root",
      html: "<div id=host></div><script>const root = host.attachShadow({ mode: 'closed' }); root.innerHTML = '<textarea></textarea>'</script>",
      type: typing("root.firstChild"), thenGone: ["host.remove()"]),
    Case(
      what: "a field in a frame of the same site", html: "<iframe name=near src='/near'></iframe>", type: typing("near.field", in: "near.document"),
      thenGone: ["near.field.value = ''; near.field.defaultValue = ''", "document.querySelector('iframe').remove()", "near.location = '/empty'"]),
    Case(
      what: "a field in a frame of another site", html: "<iframe name=far src='FAR'></iframe>", type: "far.postMessage('insertText', '*')",
      thenGone: ["far.postMessage('undo', '*')", "document.querySelector('iframe').remove()", "far.location = '/empty'"]),
    Case(
      what: "a field in a frame inside a shadow root",
      html: "<div id=host></div><script>host.attachShadow({ mode: 'open' }).innerHTML = '<iframe src=\"/near\"></iframe>'; const near = () => host.shadowRoot.firstChild.contentWindow</script>",
      type: typing("near().field", in: "near().document"), thenGone: ["host.remove()"]),
    Case(
      what: "an editor written into a frame",
      html: "<iframe name=written></iframe><script>written.document.open(); written.document.write('<body contenteditable>'); written.document.close()</script>",
      type: typing("written.document.body", in: "written.document") + "; written.document.body.blur()", thenGone: ["written.document.body.innerHTML = '<br>'"]),
    Case(
      what: "a frame in design mode", html: "<iframe name=written></iframe><script>written.document.designMode = 'on'</script>",
      type: "written.focus(); " + typing("written.document.body", in: "written.document") + "; document.body.focus()", thenGone: ["written.document.body.innerHTML = ''"]),
    Case(
      what: "an editor in a frame whose own page never came", html: "<iframe name=written src='gaz-unknown:x'></iframe>",
      type: "written.document.body.contentEditable = true; " + typing("written.document.body", in: "written.document") + "; document.body.focus()",
      thenGone: ["written.document.body.innerHTML = ''"]),
    Case(
      what: "a field in a frame without scripts", html: "<iframe name=near src='/near' sandbox='allow-same-origin allow-forms'></iframe>",
      type: typing("near.document.getElementById('field')", in: "near.document"), thenGone: ["near.document.getElementById('field').value = ''"]),
    Case(
      what: "an editor in a frame without scripts", html: "<iframe name=near srcdoc='<div id=editor contenteditable></div>' sandbox='allow-same-origin'></iframe>",
      type: "near.document.getElementById('editor').textContent = 'x'", thenGone: ["near.document.getElementById('editor').textContent = ''"]),
    Case(
      what: "what only the page changed", html: "<input id=field value=a><div id=editor contenteditable></div>",
      type: "field.value = field.defaultValue = 'b'; field.dispatchEvent(new Event('input', { bubbles: true })); editor.textContent = 'x'; editor.dispatchEvent(new Event('input', { bubbles: true }))",
      isWork: false),
  ]

  final class Page {
    let session: WebSession
    let tab: WebTab
    let view: WKWebView
    let site: SiteServer
    let id: String
    private let model: AppModel
    private let runtime: CoreRuntime
    private let window: PageWindow
    private let scratch: Scratch

    init() async throws {
      site = try await SiteServer()
      scratch = try Scratch()
      (runtime, _) = await scratch.openRuntime()
      model = AppModel(core: runtime)
      session = ClearOnLeavingTests.session(in: nil)
      session.pageWork = PageWorkScripts(unsavedWorkScripts())
      session.attach(model)
      let opened = try runtime.apply(.open(url: site.address("/empty").absoluteString, isPrivate: false, fromAnotherApp: false), nowMs: 1)
      site.pages["/empty"] = "<title>Empty</title>"
      let core = try #require(opened.selected)
      id = core.id
      tab = session.tab(for: core)
      #expect(await session.reasonToKeep(tab: core.id) == nil, "a tab that isn’t loaded holds nothing")
      #expect(await session.reasonToKeep(tab: "unknown") == nil)
      tab.makeLive()
      view = try #require(tab.webView)
      window = try PageWindow()
      try window.show(tab)
    }

    func reason() async -> TabStay? { await session.reasonToKeep(tab: id) }

    func open(_ path: String, _ html: String) async throws {
      site.pages[path] = "<!doctype html><title>Page</title>\(html)<script>onload = () => { window.isReady = true }</script>"
      view.load(URLRequest(url: try site.address(path)))
      try await waitForPage(path) { await PageTitleCommitTests.answers(view, "location.pathname === '\(path)' && window.isReady === true") }
    }

    func run(_ script: String) async throws {
      _ = try await view.evaluateJavaScript("(() => { \(script) })(); 1")
      try await Task.sleep(for: .milliseconds(150))
    }

    func close() async {
      withExtendedLifetime(model) { tab.discard() }
      window.close()
      site.stop()
      await runtime.close()
      scratch.remove()
    }
  }

  static func withPage(_ body: (Page) async throws -> Void) async throws {
    let page = try await Page()
    do { try await body(page) } catch {
      await page.close()
      throw error
    }
    await page.close()
  }

  @Test("Only a page with changed fields, or one that doesn’t answer in time, keeps its tab")
  func looksAtTheLivePage() async throws {
    try await Self.withPage { page in
      for (at, change) in ["", "field.value = 'b'", "box.checked = true", "pick.selectedIndex = 1", "many.options[2].selected = false"].enumerated() {
        try await page.open("/\(at)", Self.form)
        try await page.run(change)
        #expect(await page.reason() == (change.isEmpty ? nil : .unsaved), "\(change)")
      }
      try await page.open("/busy", Self.form)
      _ = try await page.view.evaluateJavaScript("setTimeout(() => { const from = Date.now(); while (Date.now() - from < 5000) {} }, 0); 1")
      #expect(await page.reason() == .unsaved, "a page that doesn’t answer is never taken for an empty one")
    }
  }

  @Test("What someone typed keeps the tab in every frame, until it’s gone", arguments: cases)
  func findsWhatWasTyped(_ one: Case) async throws {
    try await Self.withPage { page in
      page.site.pages["/near"] = "<textarea id=field></textarea><script>\(Self.synced)</script>"
      page.site.pages["/far"] = Self.far
      let html = one.html.replacing("FAR", with: try page.site.address("/far", host: "localhost").absoluteString)
      for (at, gone) in ([nil] + one.thenGone.map(Optional.some)).enumerated() {
        try await page.open("/\(at)", html)
        #expect(await page.reason() == nil, "before anything was typed")
        try await page.run(one.type)
        #expect(await page.reason() == (one.isWork ? .unsaved : nil))
        if let still = one.stillThere {
          try await page.run(still)
          #expect(await page.reason() == .unsaved, "nobody looks at what it holds")
        }
        guard let gone else { continue }
        try await page.run(gone)
        #expect(await page.reason() == nil, "after \(gone)")
      }
    }
  }

  @Test("What comes from the keyboard counts, also after going away and back")
  func followsThePage() async throws {
    try await Self.withPage { page in
      page.site.pages["/near"] = "<textarea id=field></textarea><script>\(Self.synced)</script>"
      let keys = try #require(page.view.scrollView.subviews.lazy.compactMap { $0 as? any UIView & UIKeyInput }.first)
      let typed: [(into: String, then: String)] = [("field", ""), ("near.field", "near.document")]
      for (at, one) in typed.enumerated() {
        try await page.open(
          "/typed\(at)", "<iframe name=near src='/near'></iframe><input id=field><script>\(Self.synced) onpageshow = (e) => { window.isBack = e.persisted }</script>")
        if one.then.isEmpty {
          try await page.run("field.focus()")
          keys.becomeFirstResponder()
          keys.insertText("x")
        } else {
          try await page.run(Self.typing(one.into, in: one.then))
        }
        try await waitForPage("the typed text") { await PageTitleCommitTests.answers(page.view, "\(one.into).value === 'x'") }
        #expect(await page.reason() == .unsaved)
        try await page.open("/other", "<p>Other")
        #expect(await page.reason() == nil, "another page starts anew")
        page.view.goBack()
        try await waitForPage("the first page again") { await PageTitleCommitTests.answers(page.view, "location.pathname === '/typed\(at)' && window.isBack === true") }
        #expect(await page.reason() == .unsaved)
      }
    }
  }

  @Test("Typing in the page itself doesn’t hide what a frame still holds")
  func remembersEveryFrame() async throws {
    try await Self.withPage { page in
      page.site.pages["/near"] = "<textarea id=field></textarea><script>\(Self.synced)</script>"
      try await page.open("/both", "<iframe name=near src='/near'></iframe><input id=field><script>\(Self.synced)</script>")
      try await page.run(Self.typing("near.field", in: "near.document"))
      try await page.run(Self.typing("field"))
      try await page.run("field.value = field.defaultValue = ''")
      #expect(await page.reason() == .unsaved)
      try await page.run("near.field.value = near.field.defaultValue = ''")
      #expect(await page.reason() == nil)
    }
  }

  @Test("Frames of every kind answer, so a page full of them can be closed")
  func hearsFromEveryFrame() async throws {
    try await Self.withPage { page in
      page.site.pages["/near"] = "<p>Near"
      let sources = [
        "", "about:blank", "/near", "FAR", "data:text/plain,text", "data:application/json,{}", "data:application/xml,<a/>",
        "data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg'/>", "data:image/gif;base64,R0lGODlhAQABAAAAACwAAAAAAQABAAA=",
        "http://127.0.0.1:1/", "javascript:''", "gaz-unknown:x",
      ]
      let far = try page.site.address("/near", host: "localhost").absoluteString
      for source in sources {
        let frame = "<iframe src=\"\(source.replacing("FAR", with: far))\"></iframe><iframe sandbox src=\"\(source.replacing("FAR", with: far))\"></iframe>"
        try await page.open("/" + UUID().uuidString, frame + "<p>")
        #expect(await page.reason() == nil, "\(source)")
      }
    }
  }

  @Test("One frame that holds something or stays silent keeps the tab")
  func waitsForEveryAnswer() {
    let isLost = { (waiting: Int, given: [Bool]) -> Bool? in
      var ends: [Bool] = []
      let answers = PageWork.Answers(waiting: waiting) { ends.append($0) }
      for one in given { answers.add(mayBeLost: one) }
      let end = ends.first
      answers.finish(mayBeLost: true)
      #expect(ends.count == 1)
      return end
    }
    #expect(isLost(1, [false]) == false && isLost(1, [true]) == true)
    #expect(isLost(3, [false, false]) == nil, "the time limit ends it")
    #expect(isLost(3, [false, false, false]) == false)
    #expect(isLost(3, [false, true, false]) == true)
  }
}
