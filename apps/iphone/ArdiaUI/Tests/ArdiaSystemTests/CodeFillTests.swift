import Foundation
import Testing
@testable import ArdiaSystem

private final class FakeCodes: CodeFillSource {
  var phase = CodeFillPhase.locked
  var biometry: CodeFillBiometry?
  var opens = true
  var refusal: CodeFillProblem?
  var remaining = 20
  var found: [CodeFillMatch] = []
  private(set) var deviceAsked = 0
  private(set) var locks = 0
  private let saved = [
    CodeFillAccount(id: "1", title: "GitHub", name: "sam"), CodeFillAccount(id: "2", title: "Vercel", name: "sam@example.com"),
    CodeFillAccount(id: "3", title: "Hostinger", name: ""),
  ]

  init(_ phase: CodeFillPhase = .locked, biometry: CodeFillBiometry? = nil, found: [CodeFillMatch] = []) {
    self.phase = phase
    self.biometry = biometry
    self.found = found
  }

  var accounts: [CodeFillAccount] { phase == .open ? saved : [] }
  func open() async -> Bool { opens }
  func matches(_ origins: [String]) -> [CodeFillMatch] { origins.isEmpty ? [] : found }

  func code(_ id: String, at date: Date) -> CodeFillCode? {
    guard phase == .open, saved.contains(where: { $0.id == id }) else { return nil }
    let isNext = date.timeIntervalSince1970 >= TimeInterval(remaining)
    return CodeFillCode(text: (isNext ? "22222" : "11111") + id, remaining: isNext ? 30 : remaining)
  }

  func unlockWithDevice() async throws(CodeFillProblem) {
    deviceAsked += 1
    try unlock()
  }

  func unlock(password: String) async throws(CodeFillProblem) {
    guard password == "right" else { throw .wrongPassword }
    try unlock()
  }

  func lock() {
    locks += 1
    if phase == .open { phase = .locked }
  }

  private func unlock() throws(CodeFillProblem) {
    if let refusal { throw refusal }
    phase = .open
  }
}

@MainActor struct CodeFillTests {
  private final class Clock {
    var now = Date(timeIntervalSince1970: 0)
    var outcomes: [CodeFillOutcome] = []
  }

  private let clock = Clock()
  private static let github = CodeFillRequest.choose(origins: ["https://github.com"])

  private func model(_ source: FakeCodes, _ request: CodeFillRequest = github) -> CodeFillModel {
    CodeFillModel(
      source: source, request: request, now: { [clock] in clock.now },
      wait: { [clock] in clock.now += TimeInterval($0.components.seconds) }, finish: { [clock] in clock.outcomes.append($0) })
  }

  @Test func `biometrics are asked at once and the site's own code comes first`() async {
    let source = FakeCodes(biometry: .faceID, found: [CodeFillMatch(id: "2", sure: true)])
    let model = model(source)
    await model.start()
    #expect(source.deviceAsked == 1)
    #expect(model.step == .choosing)
    #expect(model.site == "github.com")
    #expect(model.here.map(\.id) == ["2"])
    #expect(model.others.map(\.id) == ["1", "3"])
    await model.choose(model.here[0])
    #expect(clock.outcomes == [.code("111112")])
    #expect(source.phase == .locked && model.others.isEmpty)
  }

  @Test func `without biometrics it waits for the password and says why one failed`() async {
    let source = FakeCodes()
    let model = model(source)
    await model.start()
    #expect(model.step == .locked && source.deviceAsked == 0)
    await model.unlock(password: "wrong")
    #expect(model.step == .locked && model.problem == .wrongPassword)
    await model.unlock(password: "right")
    #expect(model.step == .choosing && model.problem == nil)
    #expect(clock.outcomes.isEmpty)
  }

  @Test func `a refused face leaves the password`() async {
    let source = FakeCodes(biometry: .faceID)
    source.refusal = .cancelled
    let model = model(source)
    await model.start()
    #expect(model.step == .locked && model.problem?.text == nil)
    source.refusal = nil
    await model.unlock(password: "right")
    #expect(model.step == .choosing)
  }

  @Test func `a code that isn't saved for the site asks first`() async {
    let source = FakeCodes(.open, found: [CodeFillMatch(id: "1", sure: false)])
    let model = model(source)
    await model.start()
    for account in model.here + model.others {
      await model.choose(account)
      #expect(model.unsure == account && clock.outcomes.isEmpty)
      await model.answer(account, fills: false)
      #expect(model.unsure == nil && clock.outcomes.isEmpty)
    }
    let account = model.here[0]
    await model.choose(account)
    await model.answer(account, fills: true)
    #expect(clock.outcomes == [.code("111111")])
  }

  @Test func `choosing text for any box needs no site and no question`() async {
    let model = model(FakeCodes(.open), .choose(origins: []))
    await model.start()
    #expect(model.site == nil && model.here.isEmpty && model.others.count == 3)
    model.query = "example ver"
    #expect(model.others.map(\.id) == ["2"])
    await model.choose(model.others[0])
    #expect(clock.outcomes == [.code("111112")])
  }

  @Test(arguments: [(3, "111111"), (2, "222221"), (1, "222221")])
  func `a code about to run out waits for the next one`(remaining: Int, expected: String) async {
    let source = FakeCodes(.open)
    source.remaining = remaining
    let model = model(source, .account("1"))
    await model.start()
    #expect(clock.outcomes == [.code(expected)])
  }

  @Test func `a suggestion fills after unlocking and a deleted one says so`() async {
    let first = model(FakeCodes(biometry: .touchID), .account("3"))
    await first.start()
    #expect(clock.outcomes == [.code("111113")])
    let gone = model(FakeCodes(.open), .account("9"))
    await gone.start()
    #expect(clock.outcomes.last == .notFound)
  }

  @Test func `it answers once, whatever comes after`() async {
    let source = FakeCodes(.open)
    let model = model(source)
    await model.start()
    model.cancel()
    model.cancel()
    await model.answer(CodeFillAccount(id: "1", title: "GitHub", name: ""), fills: true)
    #expect(clock.outcomes == [.cancelled])
    #expect(source.locks == 1)
  }

  @Test func `a missing or unreadable vault explains itself`() async {
    for (phase, step) in [(CodeFillPhase.missing, CodeFillModel.Step.missing), (.unreadable, .unreadable)] {
      let model = model(FakeCodes(phase))
      await model.start()
      #expect(model.step == step)
    }
    let shut = FakeCodes()
    shut.opens = false
    let model = model(shut)
    await model.start()
    #expect(model.step == .unreadable)
  }

  @Test func `addresses become origins without their paths`() {
    #expect(CodeFillRequest.origin(domain: "GitHub.com") == "https://github.com")
    #expect(CodeFillRequest.origin(address: "https://GitHub.com/login?next=1") == "https://github.com")
    #expect(CodeFillRequest.origin(address: "http://github.com/login") == "http://github.com")
    #expect(CodeFillRequest.origin(address: "github") == nil)
    #expect(CodeFillRequest.origin(address: "file:///etc/hosts") == nil)
  }
}
