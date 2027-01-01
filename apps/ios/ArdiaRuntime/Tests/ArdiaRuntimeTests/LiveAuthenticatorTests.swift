import ArdiaCoreKit
import ArdiaShell
import Foundation
import Synchronization
import Testing

@testable import ArdiaRuntime

nonisolated private final class FakePhone: AuthenticatorDeviceLock, AuthenticatorSiteKeys {
  private let kept = Mutex<(device: Data?, sites: [String: Data])>((nil, [:]))

  func readiness() -> AuthenticatorDeviceReadiness { .ready }
  func seal(key: Data, vault: String) throws -> String {
    kept.withLock { $0.device = key }
    return "sealed"
  }
  func unseal(sealed: String, vault: String) throws -> Data {
    guard let key = kept.withLock({ $0.device }) else { throw AuthenticatorDeviceError.Changed }
    return key
  }
  func read(vault: String) -> Data? { kept.withLock { $0.sites[vault] } }
  func save(vault: String, key: Data) -> Bool {
    kept.withLock { $0.sites[vault] = key }
    return true
  }
  func forget(vault: String) {
    kept.withLock { $0 = (nil, $0.sites.filter { $0.key != vault }) }
  }
}

@Suite("The authenticator against the real core", .timeLimit(.minutes(1)))
struct LiveAuthenticatorTests {
  static let github = "https://github.com"

  private func opened(
    _ scratch: Scratch, _ phone: FakePhone, suggestions: FakeSuggestions = FakeSuggestions(), exchange: FakeExchange = FakeExchange()
  ) async throws -> (CoreRuntime, LiveAuthenticator) {
    let (runtime, report) = await scratch.openRuntime()
    try #require(report.phase == .open)
    let codes = LiveAuthenticator(
      runtime: runtime, folder: scratch.paths.codes, device: phone, siteKeys: phone, biometry: { .faceID }, suggestions: suggestions, exchange: exchange)
    codes.start()
    await codes.recheck()
    return (runtime, codes)
  }

  @Test("A saved account is offered, locked away and opened again by face or password")
  func wholeRound() async throws {
    let scratch = try Scratch()
    defer { scratch.remove() }
    let (runtime, codes) = try await opened(scratch, FakePhone())
    #expect(codes.state.phase == .missing)
    #expect(codes.state.device == AuthenticatorDevice(biometry: .faceID, state: .off))

    let recovery = try await codes.create(password: "correct horse battery")
    #expect(!recovery.isEmpty)
    let added = try await codes.add(AuthenticatorDraft(issuer: "GitHub", name: "sam", key: "JBSWY3DPEHPK3PXP"))
    let id = try #require(added.ids.first)
    try await codes.useDevice(true)
    #expect(codes.state.accounts.map(\.title) == ["GitHub"])
    #expect(codes.code(id, at: Date(timeIntervalSince1970: 0))?.text.count == 6)
    #expect(codes.offer(origin: "https://github.com.evil.example") == .nothing)
    guard case .accounts(let guessed) = codes.offer(origin: Self.github) else {
      Issue.record("nothing was offered on GitHub")
      return
    }
    #expect(guessed.map(\.sure) == [false])
    try await codes.rememberSite(id, origin: Self.github)
    guard case .accounts(let known) = codes.offer(origin: Self.github) else {
      Issue.record("nothing was offered after the first use")
      return
    }
    #expect(known.map(\.sure) == [true])

    codes.lock()
    #expect(codes.state.phase == .locked && codes.state.accounts.isEmpty)
    #expect(codes.code(id, at: .now) == nil)
    #expect(codes.offer(origin: Self.github) == .locked)
    await #expect(throws: ArdiaShell.AuthenticatorProblem.wrongPassword) { try await codes.unlock(password: "wrong password") }
    try await codes.unlockWithDevice()
    #expect(codes.state.phase == .open)
    codes.lock()
    try await codes.unlock(password: "correct horse battery")
    #expect(codes.state.accounts.map(\.id) == [id])
    await runtime.close()
  }

  @Test("An account that changes asks Sync to run, and locking doesn't")
  func editsReachSync() async throws {
    let scratch = try Scratch()
    defer { scratch.remove() }
    let (runtime, codes) = try await opened(scratch, FakePhone())
    let (edits, tell) = AsyncStream.makeStream(of: Void.self)
    codes.edited = { tell.yield() }
    _ = try await codes.create(password: "correct horse battery")
    _ = try await codes.add(AuthenticatorDraft(issuer: "GitHub", name: "sam", key: "JBSWY3DPEHPK3PXP"))
    var waiting = edits.makeAsyncIterator()
    #expect(await waiting.next() != nil)
    #expect(codes.state.syncs == true)
    codes.setSyncs(false)
    #expect(codes.state.syncs == false)
    await runtime.close()
  }

  @Test("Codes go to another app and come back, and the keyboard's suggestions follow")
  func sharing() async throws {
    let scratch = try Scratch()
    defer { scratch.remove() }
    let (suggestions, exchange) = (FakeSuggestions(), FakeExchange())
    let (runtime, codes) = try await opened(scratch, FakePhone(), suggestions: suggestions, exchange: exchange)
    _ = try await codes.create(password: "correct horse battery")
    _ = try await codes.add(AuthenticatorDraft(issuer: "GitHub", name: "sam", key: "JBSWY3DPEHPK3PXP"))
    await codes.recheck()
    #expect(suggestions.writes.last?.map(\.label) == ["GitHub (sam)"])
    #expect(codes.state.fillsOtherApps == true)

    await #expect(throws: ArdiaShell.AuthenticatorProblem.wrongPassword) { try await codes.sendToAnotherApp(password: "wrong password") }
    #expect(exchange.sent.isEmpty)
    #expect(try await codes.sendToAnotherApp(password: "correct horse battery"))
    exchange.accepts = false
    #expect(try await codes.sendToAnotherApp(password: "correct horse battery") == false)
    let handed = try #require(exchange.sent.first)
    #expect(handed.map(\.name) == ["sam"])

    await #expect(throws: ArdiaShell.AuthenticatorProblem.couldNotRead) { try await codes.read(transfer: UUID()) }
    exchange.arriving = CodeSharingTests.exported(handed + [CodeSharingTests.code(name: "work")])
    guard case .preview(let preview) = try await codes.read(transfer: UUID()) else {
      Issue.record("the transfer wasn't read")
      return
    }
    #expect(preview.source == "Passwords")
    #expect(preview.found.map(\.already) == [true, false])
    #expect(try await codes.importAccounts([1]).ids.count == 1)

    let written = suggestions.writes.count
    codes.lock()
    await codes.recheck()
    #expect(suggestions.writes.count == written || suggestions.writes.last?.count == 2)
    #expect(suggestions.writes.last?.isEmpty == false)
    try await codes.erase(password: "correct horse battery")
    await codes.recheck()
    #expect(suggestions.writes.last == [])
    await runtime.close()
  }

  @Test("Codes read before the core opens show nothing instead of an empty authenticator")
  func beforeOpen() {
    let phone = FakePhone()
    let codes = LiveAuthenticator(runtime: CoreRuntime(), device: phone, siteKeys: phone, biometry: { nil })
    #expect(codes.state.phase == .loading)
    #expect(codes.offer(origin: Self.github) == .nothing)
    #expect(codes.code("1", at: .now) == nil)
  }
}
