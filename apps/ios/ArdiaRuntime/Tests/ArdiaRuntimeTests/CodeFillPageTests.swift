import ArdiaCoreKit
import ArdiaShell
import Foundation
import Observation
import Testing
import WebKit

@testable import ArdiaRuntime
@testable import ArdiaWeb

@Observable
private final class FakeCodes: AuthenticatorCodes {
  static let account = AuthenticatorAccount(id: "1", title: "GitHub", issuer: "GitHub", name: "sam")

  var state = AuthenticatorState(phase: .open, device: AuthenticatorDevice(biometry: .faceID, state: .on), accounts: [account])
  var remaining = 20
  var copied: [String] = []
  var remembered: [String] = []
  var asked = 0
  var beforeCode: () -> Void = {}

  func offer(origin: String) -> ArdiaShell.AuthenticatorOffer {
    guard origin == CodeFillPageTests.site else { return .nothing }
    return state.phase == .open ? .accounts([ArdiaShell.AuthenticatorMatch(account: Self.account, sure: !remembered.isEmpty)]) : .locked
  }

  func code(_ id: String, at date: Date) -> AuthenticatorCodeShown? {
    guard state.phase == .open else { return nil }
    asked += 1
    beforeCode()
    defer { remaining = 30 }
    return AuthenticatorCodeShown(text: remaining > 2 ? "123456" : "999999", remaining: remaining, period: 30)
  }

  func unlockWithDevice() async throws(ArdiaShell.AuthenticatorProblem) { state.phase = .open }
  func rememberSite(_ id: String, origin: String) async throws(ArdiaShell.AuthenticatorProblem) { remembered.append(origin) }
  func copy(_ code: String) { copied.append(code) }
  func touch() {}
}

@Suite("Codes on a real page", .timeLimit(.minutes(1)))
struct CodeFillPageTests {
  nonisolated static let site = "https://github.com"
  nonisolated static let one = "<form><label for=c>Authentication code</label><input id=c autocomplete='one-time-code'></form>"
  nonisolated static let six = "<form aria-label='Verification code'>" + (1...6).map { "<input class=b maxlength=1 inputmode=numeric aria-label='Digit \($0)' style='width:30px;height:30px'>" }.joined() + "</form>"

  private static func onPage(
    _ html: String, at address: String = site + "/login", codes: FakeCodes = FakeCodes(), isPrivate: Bool = false,
    _ steps: (WebTab, WKWebView, FakeCodes) async throws -> Void
  ) async throws {
    try await PageTitleCommitTests.browse(title: "", isPrivate: isPrivate) { _, tab, view, _ in
      tab.session?.offerCodes(from: codes, script: authenticatorFieldScript())
      try PageTitleCommitTests.show(address, "<title>Page</title>" + html, in: view)
      try await waitForPage("the page") { tab.pageURL?.absoluteString == address && !view.isLoading }
      try await steps(tab, view, codes)
    }
  }

  private static func offered(_ tab: WebTab) async throws -> ArdiaShell.AuthenticatorMatch {
    var found: ArdiaShell.AuthenticatorMatch?
    try await waitForPage("the suggestion") {
      if case .accounts(let matches) = tab.codeOffer { found = matches.first }
      return found != nil
    }
    return try #require(found)
  }

  private static func typed(_ view: WKWebView) async throws -> String {
    try #require(try await view.evaluateJavaScript("[...document.querySelectorAll('input')].map((i) => i.value).join('')") as? String)
  }

  @Test("One tap fills a single box and six boxes, then the suggestion goes and the site is remembered", arguments: [one, six])
  func fills(html: String) async throws {
    try await Self.onPage(html) { tab, view, codes in
      let match = try await Self.offered(tab)
      #expect(!match.sure)
      #expect(try await Self.typed(view) == "")
      tab.fillCode(match)
      try await waitForPage("the code") { (try? await Self.typed(view)) == "123456" }
      try await waitForPage("the suggestion to go") { tab.codeOffer == .nothing && tab.codeFill == nil }
      #expect(codes.remembered == [Self.site])
      #expect(codes.copied.isEmpty)
    }
  }

  @Test("A private tab fills the code without remembering the site")
  func privateTabs() async throws {
    try await Self.onPage(Self.one, isPrivate: true) { tab, view, codes in
      tab.fillCode(try await Self.offered(tab))
      try await waitForPage("the code") { (try? await Self.typed(view)) == "123456" }
      try await waitForPage("the fill to end") { tab.codeFill == nil }
      #expect(codes.remembered.isEmpty)
    }
  }

  @Test("A locked authenticator offers to unlock, and shows no account")
  func locked() async throws {
    let codes = FakeCodes()
    codes.state.phase = .locked
    try await Self.onPage(Self.one, codes: codes) { tab, _, codes in
      try await waitForPage("the offer to unlock") { tab.codeOffer == .locked }
      #expect(codes.asked == 0)
      tab.unlockCodes()
      _ = try await Self.offered(tab)
    }
  }

  @Test("A filled box takes the suggestion away, and an emptied one brings it back")
  func typedByHand() async throws {
    try await Self.onPage(Self.one) { tab, view, _ in
      _ = try await Self.offered(tab)
      for (typed, shows) in [("1", false), ("", true), ("12", false), ("", true)] {
        _ = try await view.evaluateJavaScript("(() => { const box = document.querySelector('input'); box.value = '\(typed)'; box.dispatchEvent(new Event('input', { bubbles: true })); return 1 })()")
        try await waitForPage("the suggestion after typing \(typed)") { (tab.codeOffer != .nothing) == shows }
      }
    }
  }

  @Test("A box that appears late is noticed, and one that goes takes the suggestion with it")
  func lateBox() async throws {
    try await Self.onPage("<p>Wait") { tab, view, _ in
      _ = try await view.evaluateJavaScript("document.body.insertAdjacentHTML('beforeend', `\(Self.one)`); 1")
      _ = try await Self.offered(tab)
      _ = try await view.evaluateJavaScript("document.querySelector('form').remove(); 1")
      try await waitForPage("the suggestion to go") { tab.codeOffer == .nothing }
    }
  }

  @Test("A lookalike site and a plain http page get nothing", arguments: ["https://github.com.evil.example/login", "http://github.com/login"])
  func otherSites(address: String) async throws {
    try await Self.onPage(Self.one, at: address) { tab, _, codes in
      #expect(tab.codeWatch == nil)
      #expect(tab.codeOffer == .nothing)
      #expect(codes.asked == 0)
    }
  }

  @Test("A page that changes between the tap and the fill gets no code")
  func pageChanges() async throws {
    try await Self.onPage(Self.one) { tab, view, codes in
      let match = try await Self.offered(tab)
      codes.remaining = 1
      codes.beforeCode = { [weak codes] in
        codes?.beforeCode = {}
        try? PageTitleCommitTests.show("https://other.example/", "<title>Other</title>" + Self.one, in: view)
      }
      tab.fillCode(match)
      try await waitForPage("the other page") { tab.pageURL?.host() == "other.example" && !view.isLoading }
      try await waitForPage("the fill to end") { tab.codeFill == nil }
      #expect(try await Self.typed(view) == "")
      #expect(codes.copied.isEmpty && codes.remembered.isEmpty)
    }
  }

  @Test("A code about to run out waits for the next one")
  func freshCode() async throws {
    try await Self.onPage(Self.one) { tab, view, codes in
      let match = try await Self.offered(tab)
      codes.remaining = 1
      tab.fillCode(match)
      try await waitForPage("the next code") { (try? await Self.typed(view)) == "123456" }
    }
  }

  @Test("Putting the suggestion aside keeps it away until the page changes")
  func aside() async throws {
    try await Self.onPage(Self.one) { tab, view, _ in
      _ = try await Self.offered(tab)
      tab.dismissCodeOffer()
      _ = try await view.evaluateJavaScript("document.querySelector('form').style.paddingTop = '40px'; 1")
      try await Task.sleep(for: .milliseconds(400))
      #expect(tab.codeOffer == .nothing)
      try PageTitleCommitTests.show(Self.site + "/again", "<title>Again</title>" + Self.one, in: view)
      _ = try await Self.offered(tab)
    }
  }
}
