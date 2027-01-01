import ArdiaShell
import CoreGraphics
import Foundation
import ImageIO
import Testing
import UniformTypeIdentifiers

@testable import ArdiaAuthenticator

struct AuthenticatorModelTests {
  @Test func `a second password that differs is refused and never sent on`() throws {
    let fields: [SecretField] = [.current, .new, .newAgain]
    #expect(throws: AuthenticatorProblem.passwordsDiffer) { try SecretFields.check(fields, ["one", "two", "three"]) }
    #expect(try SecretFields.check(fields, ["one", "two", "two"]) == ["one", "two"])
    #expect(!SecretFields.isComplete(["one", ""]))
  }

  @Test func `a drawn code reads back as the same link`() async throws {
    let link = "otpauth-migration://offline?data=" + String(repeating: "Ab3%2B", count: 60)
    let image = try #require(PictureCodes.draw(link))
    let data = NSMutableData()
    let file = try #require(CGImageDestinationCreateWithData(data, UTType.png.identifier as CFString, 1, nil))
    CGImageDestinationAddImage(file, image, nil)
    #expect(CGImageDestinationFinalize(file))
    #expect(await PictureCodes.read(data as Data) == [link])
    #expect(await PictureCodes.read(Data("not a picture".utf8)) == nil)
  }

  @Test func `cancelling shows nothing and a second tap waits`() async {
    let work = AuthenticatorWork()
    #expect(await !work.run { () async throws(AuthenticatorProblem) in throw .cancelled })
    #expect(work.problem == nil)
    #expect(await !work.run { () async throws(AuthenticatorProblem) in throw .wrongPassword })
    #expect(work.problem == .wrongPassword)
    var ranTwice = false
    var second: Bool?
    let first = await work.run { () async throws(AuthenticatorProblem) in
      second = await work.run { () async throws(AuthenticatorProblem) in ranTwice = true }
    }
    #expect((first, second, ranTwice) == (true, false, false))
    #expect(!work.isBusy)
  }

  @Test func `every problem but a cancelled one says something`() {
    let all: [AuthenticatorProblem] = [
      .wrongPassword, .wrongRecoveryKey, .tooManyTries(seconds: 30), .weakPassword, .passwordsDiffer, .locked, .deviceRefused, .deviceNotNow, .deviceChanged,
      .couldNotSave, .couldNotRead, .nothingFound, .pageChanged, .couldNotFill, .encrypted, .badKey, .badSite, .nothingToExport, .unsupported("Why"), .tooMany, .stopped,
    ]
    #expect(all.allSatisfy { !AuthenticatorCopy.text($0, biometry: .touchID).isEmpty })
    #expect(AuthenticatorCopy.text(.deviceChanged, biometry: .touchID).hasPrefix("Touch ID"))
    #expect(AuthenticatorCopy.text(.cancelled).isEmpty)
  }

  @Test(arguments: [
    ("https://github.com/login?next=%2F", "https://github.com"), ("https://GitHub.com:443/", "https://github.com"),
    ("https://example.com:8443/a", "https://example.com:8443"), ("http://github.com", nil), ("about:blank", nil), ("", nil),
  ])
  func `only secure pages have an address to match`(address: String, origin: String?) {
    #expect(AuthenticatorSite.origin(of: address) == origin)
  }

  @Test func `codes are split for reading and spelled out for VoiceOver`() {
    let six = AuthenticatorCodeShown(text: "123456", remaining: 9, period: 30)
    #expect((six.grouped, six.spoken) == ("123 456", "1 2 3 4 5 6"))
    #expect(AuthenticatorCodeShown(text: "12345678", remaining: 9, period: 30).grouped == "1234 5678")
  }

  @Test func `search looks at the name, the account and its sites`() {
    let account = AuthenticatorAccount(id: "1", title: "GitHub", issuer: "GitHub", name: "sam@example.com", sites: ["github.com"])
    #expect(["", "git", "SAM", "github sam", ".com"].allSatisfy(account.matches))
    #expect(!account.matches("vercel"))
  }

  @Test func `the demo locks, opens and forgets like the real one`() async throws {
    let demo = DemoAuthenticator()
    #expect(demo.offer(origin: "https://github.com") == .accounts([AuthenticatorMatch(account: DemoAuthenticator.accounts[0], sure: true)]))
    demo.lock()
    #expect(demo.offer(origin: "https://github.com") == .locked)
    #expect(demo.code("1", at: .now) == nil)
    await #expect(throws: AuthenticatorProblem.wrongPassword) { try await demo.unlock(password: "nope") }
    try await demo.unlock(password: "password")
    #expect(demo.code("1", at: .now)?.text.count == 6)
    try await demo.erase(password: "password")
    #expect(demo.state.phase == .missing)
  }
}
