import Foundation
import Observation

@Observable
public final class CodeFillModel {
  public enum Step: Hashable, Sendable {
    case opening
    case missing
    case unreadable
    case locked
    case choosing
  }

  static let tooShort = 2

  public private(set) var step = Step.opening
  public private(set) var problem: CodeFillProblem?
  public private(set) var isBusy = false
  public private(set) var unsure: CodeFillAccount?
  public var query = ""

  @ObservationIgnored private let source: any CodeFillSource
  @ObservationIgnored private let request: CodeFillRequest
  @ObservationIgnored private let now: () -> Date
  @ObservationIgnored private let wait: (Duration) async throws -> Void
  @ObservationIgnored private let finish: (CodeFillOutcome) -> Void
  @ObservationIgnored private var isFinished = false
  private var matches: [CodeFillMatch] = []
  private var accounts: [CodeFillAccount] = []

  public init(
    source: any CodeFillSource, request: CodeFillRequest, now: @escaping () -> Date = { .now },
    wait: @escaping (Duration) async throws -> Void = { try await Task.sleep(for: $0) }, finish: @escaping (CodeFillOutcome) -> Void
  ) {
    self.source = source
    self.request = request
    self.now = now
    self.wait = wait
    self.finish = finish
  }

  public var biometry: CodeFillBiometry? { source.biometry }

  public var site: String? {
    guard case .choose(let origins) = request else { return nil }
    return origins.last.map(CodeFillRequest.name(of:))
  }

  public var here: [CodeFillAccount] {
    guard query.isEmpty else { return [] }
    return matches.compactMap { match in accounts.first { $0.id == match.id } }
  }

  public var others: [CodeFillAccount] {
    let shown = Set(here.map(\.id))
    return accounts.filter { !shown.contains($0.id) && $0.matches(query) }
  }

  public var isEmpty: Bool { accounts.isEmpty }

  public func code(_ id: String, at date: Date) -> CodeFillCode? { source.code(id, at: date) }

  public func start() async {
    guard step == .opening else { return }
    guard await source.open() else {
      step = .unreadable
      return
    }
    await follow()
    if step == .locked, source.biometry != nil { await unlockWithDevice() }
  }

  public func unlockWithDevice() async {
    await run { () async throws(CodeFillProblem) in try await self.source.unlockWithDevice() }
  }

  public func unlock(password: String) async {
    await run { () async throws(CodeFillProblem) in try await self.source.unlock(password: password) }
  }

  public func choose(_ account: CodeFillAccount) async {
    if site != nil, matches.first(where: { $0.id == account.id })?.sure != true {
      unsure = account
      return
    }
    await give(account.id)
  }

  public func answer(_ account: CodeFillAccount, fills: Bool) async {
    unsure = nil
    if fills { await give(account.id) }
  }

  public func cancel() { end(.cancelled) }

  public func leave() {
    source.lock()
    accounts = []
    matches = []
  }

  private func run(_ unlock: () async throws(CodeFillProblem) -> Void) async {
    guard !isBusy else { return }
    isBusy = true
    problem = nil
    do {
      try await unlock()
    } catch {
      problem = error
    }
    isBusy = false
    await follow()
  }

  private func follow() async {
    switch source.phase {
    case .missing: step = .missing
    case .unreadable: step = .unreadable
    case .locked: step = .locked
    case .open:
      accounts = source.accounts
      switch request {
      case .choose(let origins):
        matches = source.matches(origins)
        step = .choosing
      case .account(let id): await give(id)
      }
    }
  }

  private func give(_ id: String) async {
    guard !isBusy, !isFinished else { return }
    isBusy = true
    defer { isBusy = false }
    guard var code = source.code(id, at: now()) else { return end(.notFound) }
    if code.remaining <= Self.tooShort {
      try? await wait(.seconds(code.remaining))
      guard !Task.isCancelled, let next = source.code(id, at: now()) else { return end(.cancelled) }
      code = next
    }
    end(.code(code.text))
  }

  private func end(_ outcome: CodeFillOutcome) {
    guard !isFinished else { return }
    isFinished = true
    finish(outcome)
    leave()
  }
}
