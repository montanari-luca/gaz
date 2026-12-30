import ArdiaCoreKit
import ArdiaEnclave
import ArdiaSystem
import Foundation
import LocalAuthentication

final class CoreCodeFill: CodeFillSource {
  private var codes: AutofillCodes?
  private var view: AuthenticatorView?

  func open() async -> Bool {
    guard let folder = AppGroup.codesDirectory else { return false }
    let device = FaceLock(reason: String(localized: "Fill a two-factor code"), comparesFaces: false)
    codes = try? await openAutofillCodes(folder: folder.path(percentEncoded: false), device: device)
    view = codes?.view()
    return codes != nil
  }

  var phase: CodeFillPhase {
    switch view?.phase {
    case .missing: .missing
    case .locked: .locked
    case .open: .open
    case .loading, .damaged, .tooNew, nil: .unreadable
    }
  }

  var biometry: CodeFillBiometry? {
    guard view?.device == .on else { return nil }
    return FaceLock.biometry() == .touchID ? .touchID : .faceID
  }

  var accounts: [CodeFillAccount] { view?.entries.map { CodeFillAccount(id: $0.id, title: $0.title, name: $0.name) } ?? [] }

  func matches(_ origins: [String]) -> [CodeFillMatch] {
    codes?.matches(origins: origins).map { CodeFillMatch(id: $0.entry.id, sure: $0.sure) } ?? []
  }

  func code(_ id: String, at date: Date) -> CodeFillCode? {
    guard date.timeIntervalSince1970 >= 0 else { return nil }
    return codes?.code(id: id, unixSeconds: UInt64(date.timeIntervalSince1970)).map { CodeFillCode(text: $0.text, remaining: Int($0.remaining)) }
  }

  func unlockWithDevice() async throws(CodeFillProblem) {
    try await run { try await $0.unlockWithDevice() }
  }

  func unlock(password: String) async throws(CodeFillProblem) {
    try await run { try await $0.unlock(password: password) }
  }

  func lock() {
    codes?.lock()
    view = codes?.view()
  }

  private func run(_ work: (AutofillCodes) async throws -> Void) async throws(CodeFillProblem) {
    guard let codes else { throw .stopped }
    defer { view = codes.view() }
    do {
      try await work(codes)
    } catch let problem as AuthenticatorProblem {
      throw Self.problem(problem)
    } catch {
      throw .stopped
    }
  }

  static func problem(_ problem: AuthenticatorProblem) -> CodeFillProblem {
    switch problem {
    case .Cancelled: .cancelled
    case .WrongPassword: .wrongPassword
    case .TooManyTries(let seconds): .tooManyTries(seconds: Int(seconds))
    case .DeviceRefused, .DeviceNotNow, .DeviceChanged: .useThePassword
    default: .stopped
    }
  }
}
