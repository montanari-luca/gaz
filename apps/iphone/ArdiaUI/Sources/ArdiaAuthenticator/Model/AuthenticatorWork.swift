import ArdiaShell
import Observation

@Observable final class AuthenticatorWork {
  private(set) var isBusy = false
  var problem: AuthenticatorProblem?

  @discardableResult
  func run(_ work: () async throws(AuthenticatorProblem) -> Void) async -> Bool {
    guard !isBusy else { return false }
    isBusy = true
    problem = nil
    defer { isBusy = false }
    do {
      try await work()
      return true
    } catch {
      problem = error == .cancelled ? nil : error
      return false
    }
  }
}
