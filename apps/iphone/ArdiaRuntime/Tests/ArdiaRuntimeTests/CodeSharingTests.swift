import ArdiaCoreKit
import ArdiaShell
import AuthenticationServices
import Foundation
import Testing

@testable import ArdiaRuntime

final class FakeSuggestions: CodeSuggestionStore {
  var on = true
  var fails = false
  private(set) var writes: [[AuthenticatorSuggestion]] = []

  func isOn() async -> Bool { on }
  func replace(_ suggestions: [AuthenticatorSuggestion]) async -> Bool {
    guard !fails else { return false }
    writes.append(suggestions)
    return true
  }
  func turnOn() async { on = true }
  func chooseForSetup() async {}
}

final class FakeExchange: CodeExchange {
  var arriving: ASExportedCredentialData?
  var accepts = true
  private(set) var sent: [[AuthenticatorHanded]] = []

  func take(_ token: UUID) async throws -> ASExportedCredentialData {
    guard let arriving else { throw CocoaError(.fileReadUnknown) }
    return arriving
  }
  func send(_ handed: [AuthenticatorHanded]) async throws -> Bool {
    sent.append(handed)
    return accepts
  }
}

struct CodeSharingTests {
  static let secret = Data("12345678901234567890".utf8)

  static func code(issuer: String = "GitHub", name: String = "sam", period: UInt32 = 60, addresses: [String] = ["https://github.com/"]) -> AuthenticatorHanded {
    AuthenticatorHanded(
      title: "GitHub", issuer: issuer, name: name, secret: secret, hashing: .sha256, digits: 8, period: period, addresses: addresses)
  }

  static func exported(_ handed: [AuthenticatorHanded], named name: String = "Passwords") -> ASExportedCredentialData {
    CodeTransfer.exported(handed, version: .v1, from: "dev.example", named: name, at: Date(timeIntervalSince1970: 0))
  }

  @Test func `a code sent to another app reads back the same`() {
    let codes = [Self.code(), Self.code(issuer: "", name: "", addresses: [])]
    #expect(CodeTransfer.handed(Self.exported(codes)) == codes)
  }

  @Test func `a period the format can't hold is left out`() {
    #expect(CodeTransfer.handed(Self.exported([Self.code(period: 70_000), Self.code()])) == [Self.code()])
  }

  @Test func `passwords in a transfer are never read`() {
    let password = ASImportableCredential.basicAuthentication(.init(userName: nil, password: nil))
    let item = ASImportableItem(id: Data([1]), created: .now, lastModified: .now, title: "GitHub", credentials: [password])
    var data = Self.exported([])
    data.accounts[0].items = [item]
    #expect(CodeTransfer.handed(data).isEmpty)
  }

  @Test func `the other app's name is trimmed and an empty one is ignored`() {
    #expect(CodeTransfer.source(Self.exported([], named: "  Passwords\n")) == "Passwords")
    #expect(CodeTransfer.source(Self.exported([], named: " ")) == nil)
    #expect(CodeTransfer.source(Self.exported([], named: String(repeating: "a", count: 500)))?.count == CodeTransfer.longestName)
  }

  @Test func `suggestions are written once, again after a change, and never while Gaz is off`() async {
    let store = FakeSuggestions()
    let suggestions = CodeSuggestions(store: store)
    let github = AuthenticatorSuggestion(id: "1", label: "GitHub (sam)", sites: ["github.com"])
    store.on = false
    await suggestions.keep([github])
    #expect(store.writes.isEmpty && suggestions.isOn == false)
    store.on = true
    await suggestions.keep(nil)
    #expect(store.writes == [[github]] && suggestions.isOn == true)
    await suggestions.keep([github])
    #expect(store.writes.count == 1)
    store.fails = true
    await suggestions.keep([])
    store.fails = false
    await suggestions.keep(nil)
    #expect(store.writes == [[github], []])
  }

  @Test func `each site becomes one suggestion that names its account`() throws {
    let made = SystemCodeSuggestions.identities(AuthenticatorSuggestion(id: "1", label: "GitHub (sam)", sites: ["github.com", "github.dev"]))
    #expect(made.map(\.serviceIdentifier.identifier) == ["github.com", "github.dev"])
    #expect(made.allSatisfy { $0.recordIdentifier == "1" })
    #expect(try #require(made.first as? ASOneTimeCodeCredentialIdentity).label == "GitHub (sam)")
  }
}
