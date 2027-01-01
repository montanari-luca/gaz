import ArdiaShell
import Foundation
import Testing

@testable import ArdiaWeb

struct CodeFieldTests {
  static let origin = "https://github.com"

  static func field(filled: Any, origin: String = origin) -> [String: Any] {
    ["field": ["x": 1, "y": 2, "w": 3, "h": 4, "boxes": 6, "filled": filled, "origin": origin] as [String: Any]]
  }

  @Test func `only an empty box on the watched site brings the suggestion`() {
    #expect(CodeFieldReport.parse(Self.field(filled: false), origin: Self.origin) == .empty)
    #expect(CodeFieldReport.parse(Self.field(filled: true), origin: Self.origin) == .filled)
    #expect(CodeFieldReport.parse(["field": NSNull()], origin: Self.origin) == .gone)
    #expect(CodeFieldReport.parse(["idle": true], origin: Self.origin) == .idle)
    #expect(CodeFieldReport.parse(["replaced": true], origin: Self.origin) == .idle)
  }

  @Test func `an answer from another site or in another shape is thrown away`() {
    #expect(CodeFieldReport.parse(Self.field(filled: false, origin: "https://github.com.evil.example"), origin: Self.origin) == nil)
    #expect(CodeFieldReport.parse(Self.field(filled: "no"), origin: Self.origin) == nil)
    let broken: [Any?] = [nil, "field", 3, [String: Any](), ["field": 1], ["field": [String: Any]()]]
    for answer in broken { #expect(CodeFieldReport.parse(answer, origin: Self.origin) == nil) }
  }

  @Test(arguments: [
    ("filled", false, CodeFillAnswer.filled), ("filled", true, .filled), (nil, true, .filled), (nil, false, .refused),
    ("moved", false, .pageChanged), ("moved", true, .pageChanged), ("gone", false, .refused), ("gone", true, .pageChanged),
    ("length", false, .refused), ("refused", false, .refused), ("refused", true, .pageChanged),
  ] as [(String?, Bool, CodeFillAnswer)])
  func `a fill is reported for what it was`(answer: String?, pageChanged: Bool, expected: CodeFillAnswer) {
    #expect(CodeFillAnswer.read(answer, pageChanged: pageChanged) == expected)
  }

  @Test func `the first use on a guessed site names the site`() {
    let account = AuthenticatorAccount(id: "1", title: "GitHub", issuer: "GitHub", name: "sam@example.com")
    #expect(CodeOfferCopy.fill(AuthenticatorMatch(account: account, sure: true), on: "github.com") == "Fill GitHub Code")
    #expect(CodeOfferCopy.fill(AuthenticatorMatch(account: account, sure: false), on: "github.com") == "Use GitHub Code on github.com")
    #expect(CodeOfferCopy.row(AuthenticatorMatch(account: account, sure: true)) == "GitHub · sam@example.com")
  }

  @Test func `cancelling is quiet and the code never reaches a message`() {
    #expect(CodeOfferCopy.toast(.cancelled) == nil)
    #expect([.pageChanged, .couldNotFill, .locked].allSatisfy { CodeOfferCopy.toast($0)?.isEmpty == false })
  }

  @Test func `the script forgets the last page only once`() {
    #expect(CodeFieldScripts.wait("x()", first: true) == "x();\n__ardiaCodes.forget();\nreturn await __ardiaCodes.wait();")
    #expect(!CodeFieldScripts.wait("x()", first: false).contains("forget"))
  }
}
