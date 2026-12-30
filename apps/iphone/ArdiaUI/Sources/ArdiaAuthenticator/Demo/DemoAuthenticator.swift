import ArdiaShell
import Foundation
import Observation

@Observable public final class DemoAuthenticator: AuthenticatorSource {
  public private(set) var state: AuthenticatorState
  public private(set) var copied: [String] = []
  private var password = "password"

  public init(phase: AuthenticatorPhase = .open) {
    state = AuthenticatorState(
      phase: phase, device: AuthenticatorDevice(biometry: .faceID, state: phase == .locked ? .changed : .on),
      accounts: phase == .open ? Self.accounts : [], syncs: true, fillsOtherApps: false)
  }

  public static func forLaunch(arguments: [String]) -> DemoAuthenticator {
    let named = arguments.firstIndex(of: "-ArdiaAuthenticator").map { arguments.dropFirst($0 + 1).first }
    return switch named {
    case "missing": DemoAuthenticator(phase: .missing)
    case "locked": DemoAuthenticator(phase: .locked)
    default: DemoAuthenticator()
    }
  }

  static let accounts = [
    AuthenticatorAccount(id: "1", title: "GitHub", issuer: "GitHub", name: "sam@example.com", sites: ["github.com"]),
    AuthenticatorAccount(id: "2", title: "Hostinger", issuer: "Hostinger", name: "sam@example.com"),
    AuthenticatorAccount(id: "3", title: "Vercel", issuer: "Vercel", name: "sam"),
  ]

  private func check(_ typed: String) throws(AuthenticatorProblem) {
    guard typed == password else { throw .wrongPassword }
  }

  private func open() {
    state.phase = .open
    if state.accounts.isEmpty { state.accounts = Self.accounts }
  }

  public func offer(origin: String) -> AuthenticatorOffer {
    let site = AuthenticatorSite.name(of: origin)
    guard Self.accounts.contains(where: { $0.sites.contains(site) }) else { return .nothing }
    guard state.phase == .open else { return .locked }
    return .accounts(state.accounts.filter { $0.sites.contains(site) }.map { AuthenticatorMatch(account: $0, sure: true) })
  }

  public func code(_ id: String, at date: Date) -> AuthenticatorCodeShown? {
    guard state.phase == .open, let number = Int(id) else { return nil }
    let seconds = Int(date.timeIntervalSince1970)
    let text = String(format: "%06d", (seconds / 30 * 7919 + number * 104_729) % 1_000_000)
    return AuthenticatorCodeShown(text: text, remaining: 30 - seconds % 30, period: 30)
  }

  public func unlockWithDevice() async throws(AuthenticatorProblem) { open() }
  public func rememberSite(_ id: String, origin: String) async throws(AuthenticatorProblem) {}
  public func copy(_ code: String) { copied.append(code) }
  public func touch() {}
  public func recheck() async {}

  public func lock() {
    guard state.phase == .open else { return }
    state.phase = .locked
    state.accounts = []
  }

  public func create(password: String) async throws(AuthenticatorProblem) -> String {
    guard password.count >= AuthenticatorCopy.shortestPassword else { throw .weakPassword }
    self.password = password
    open()
    return "ABCD-EFGH-JKLM-NPQR-STUV-WXYZ"
  }

  public func unlock(password: String) async throws(AuthenticatorProblem) {
    try check(password)
    open()
  }

  public func recover(key: String, password: String) async throws(AuthenticatorProblem) {
    self.password = password
    open()
  }

  public func useDevice(_ on: Bool) async throws(AuthenticatorProblem) { state.device?.state = on ? .on : .off }
  public func setLockDelay(_ delay: AuthenticatorLockDelay) async throws(AuthenticatorProblem) { state.lockDelay = delay }
  public func setOffers(_ on: Bool) async throws(AuthenticatorProblem) { state.offers = on }
  public func setSyncs(_ on: Bool) { state.syncs = on }

  public func add(_ draft: AuthenticatorDraft) async throws(AuthenticatorProblem) -> AuthenticatorAdded {
    guard !draft.key.isEmpty else { throw .badKey }
    let id = String(state.accounts.count + 1)
    state.accounts.append(AuthenticatorAccount(id: id, title: draft.issuer.isEmpty ? draft.name : draft.issuer, issuer: draft.issuer, name: draft.name))
    return AuthenticatorAdded(ids: [id], already: 0)
  }

  public func rename(_ account: AuthenticatorAccount) async throws(AuthenticatorProblem) {
    guard let at = state.accounts.firstIndex(where: { $0.id == account.id }) else { return }
    state.accounts[at] = account
  }

  public func remove(_ id: String) async throws(AuthenticatorProblem) { state.accounts.removeAll { $0.id == id } }

  private static let preview = AuthenticatorPreview(
    source: "Google Authenticator", found: [AuthenticatorFind(title: "Figma", name: "sam@example.com", already: false), AuthenticatorFind(title: "GitHub", name: "sam", already: true)])

  public func read(text: String) async throws(AuthenticatorProblem) -> AuthenticatorRead { .preview(Self.preview) }
  public func read(file: AuthenticatorFile) async throws(AuthenticatorProblem) -> AuthenticatorRead { .preview(Self.preview) }
  public func read(transfer token: UUID) async throws(AuthenticatorProblem) -> AuthenticatorRead { .preview(Self.preview) }
  public func read(pictureLinks: [String], name: String?) async throws(AuthenticatorProblem) -> AuthenticatorRead { .preview(Self.preview) }
  public func openBackup(password: String) async throws(AuthenticatorProblem) -> AuthenticatorPreview { Self.preview }

  public func importAccounts(_ chosen: Set<Int>) async throws(AuthenticatorProblem) -> AuthenticatorAdded {
    try await add(AuthenticatorDraft(issuer: "Figma", name: "sam@example.com", key: "demo"))
  }

  public func export(_ kind: AuthenticatorExport, password: String, backupPassword: String) async throws(AuthenticatorProblem) -> AuthenticatorFile {
    try check(password)
    return AuthenticatorFile(name: "Demo.txt", data: Data("demo".utf8))
  }

  public func fillOtherApps() async { state.fillsOtherApps = true }
  public func chooseForSetup() async {}

  public func sendToAnotherApp(password: String) async throws(AuthenticatorProblem) -> Bool {
    try check(password)
    return true
  }

  public func googleLinks(password: String) async throws(AuthenticatorProblem) -> AuthenticatorLinks {
    try check(password)
    return AuthenticatorLinks(links: ["otpauth-migration://offline?data=demo"])
  }

  public func changePassword(from current: String, to password: String) async throws(AuthenticatorProblem) {
    try check(current)
    self.password = password
  }

  public func newRecoveryKey(password: String) async throws(AuthenticatorProblem) -> String {
    try check(password)
    return "BCDE-FGHJ-KLMN-PQRS-TUVW-XYZA"
  }

  public func combine(password: String) async throws(AuthenticatorProblem) -> AuthenticatorAdded { AuthenticatorAdded(ids: [], already: 0) }
  public func leaveOtherOut() async throws(AuthenticatorProblem) { state.other = nil }

  public func erase(password: String) async throws(AuthenticatorProblem) {
    try check(password)
    try await startOver()
  }

  public func startOver() async throws(AuthenticatorProblem) {
    state = AuthenticatorState(phase: .missing, device: state.device, syncs: false)
  }
}
