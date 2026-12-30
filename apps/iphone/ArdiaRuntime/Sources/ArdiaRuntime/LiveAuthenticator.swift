import ArdiaCoreKit
import ArdiaDesign
import ArdiaShell
import Foundation
import LocalAuthentication
import Observation
import UIKit
import UniformTypeIdentifiers

@Observable
public final class LiveAuthenticator: AuthenticatorSource {
  static let copiedFor: TimeInterval = 30

  public private(set) var state = AuthenticatorState()

  @ObservationIgnored public var edited: () -> Void = {}
  @ObservationIgnored private let runtime: CoreRuntime
  @ObservationIgnored private let device: (any AuthenticatorDeviceLock)?
  @ObservationIgnored private let siteKeys: any AuthenticatorSiteKeys
  @ObservationIgnored private let biometry: () -> AuthenticatorBiometry?
  @ObservationIgnored private var codes: ArdiaCoreKit.Authenticator?
  @ObservationIgnored private var opening: Task<Void, Never>?
  @ObservationIgnored private var watch: Task<Void, Never>?
  @ObservationIgnored private var idle: Task<Void, Never>?

  public convenience init(runtime: CoreRuntime) {
    self.init(
      runtime: runtime, device: FaceLock(reason: String(localized: "Unlock your two-factor codes")), siteKeys: SiteKeys(),
      biometry: { CodesMapping.biometry(FaceLock.biometry()) })
  }

  init(
    runtime: CoreRuntime, device: (any AuthenticatorDeviceLock)?, siteKeys: any AuthenticatorSiteKeys, biometry: @escaping () -> AuthenticatorBiometry?
  ) {
    self.runtime = runtime
    self.device = device
    self.siteKeys = siteKeys
    self.biometry = biometry
  }

  public func start() {
    guard opening == nil else { return }
    let events = runtime.mobileEvents()
    opening = Task { [weak self, runtime, device, siteKeys] in
      guard let client = await runtime.openedClient(), let codes = try? await client.core.openAuthenticator(device: device, siteKeys: siteKeys) else { return }
      self?.codes = codes
      self?.refresh()
    }
    watch = Task { [weak self] in
      for await event in events {
        switch event {
        case .authenticatorChanged, .settingsChanged, .resync: self?.refresh()
        case .authenticatorEdited: self?.edited()
        default: break
        }
      }
    }
  }

  private func refresh() {
    guard let codes else { return }
    let syncs = runtime.client.map { client in
      if case .bool(let on) = client.settings.get(key: .authenticatorSync) { on } else { true }
    }
    let next = CodesMapping.state(codes.view(), biometry: biometry(), syncs: syncs)
    if state != next { state = next }
    lockWhenIdle()
  }

  private func lockWhenIdle() {
    guard state.phase == .open else {
      idle?.cancel()
      idle = nil
      return
    }
    guard idle == nil else { return }
    idle = Task { [weak self] in
      while !Task.isCancelled {
        guard let left = self?.codes?.locksInMs() else { break }
        try? await Task.sleep(for: .milliseconds(max(left, 250)))
        guard !Task.isCancelled else { return }
        if self?.codes?.lockIfIdle() == true { break }
      }
      self?.idle = nil
      self?.refresh()
    }
  }

  private func run<T>(_ work: (ArdiaCoreKit.Authenticator) async throws -> T) async throws(ArdiaShell.AuthenticatorProblem) -> T {
    await opening?.value
    guard let codes else { throw .stopped }
    defer { refresh() }
    do {
      return try await work(codes)
    } catch let problem as ArdiaCoreKit.AuthenticatorProblem {
      throw CodesMapping.problem(problem)
    } catch {
      throw .stopped
    }
  }

  public func offer(origin: String) -> ArdiaShell.AuthenticatorOffer {
    guard state.phase == .open || state.phase == .locked, let codes else { return .nothing }
    return CodesMapping.offer(codes.offer(origin: origin))
  }

  public func code(_ id: String, at date: Date) -> AuthenticatorCodeShown? {
    guard state.phase == .open, let codes, date.timeIntervalSince1970 >= 0 else { return nil }
    return codes.code(id: id, unixSeconds: UInt64(date.timeIntervalSince1970)).map {
      AuthenticatorCodeShown(text: $0.text, remaining: Int($0.remaining), period: Int($0.period))
    }
  }

  public func copy(_ code: String) {
    UIPasteboard.general.setItems(
      [[UTType.utf8PlainText.identifier: code]], options: [.localOnly: true, .expirationDate: Date.now.addingTimeInterval(Self.copiedFor)])
  }

  public func touch() { codes?.touch() }

  public func lock() {
    codes?.lock()
    refresh()
  }

  public func recheck() async { try? await run { try await $0.checkDevice() } }

  public func unlockWithDevice() async throws(ArdiaShell.AuthenticatorProblem) { try await run { try await $0.unlockWithDevice() } }

  public func rememberSite(_ id: String, origin: String) async throws(ArdiaShell.AuthenticatorProblem) {
    try await run { try await $0.rememberSite(id: id, origin: origin) }
  }

  public func create(password: String) async throws(ArdiaShell.AuthenticatorProblem) -> String {
    try await run { try await $0.create(password: password) }
  }

  public func unlock(password: String) async throws(ArdiaShell.AuthenticatorProblem) { try await run { try await $0.unlock(password: password) } }

  public func recover(key: String, password: String) async throws(ArdiaShell.AuthenticatorProblem) {
    try await run { try await $0.recover(recovery: key, password: password) }
  }

  public func useDevice(_ on: Bool) async throws(ArdiaShell.AuthenticatorProblem) { try await run { try await $0.useDevice(on: on) } }

  public func setLockDelay(_ delay: AuthenticatorLockDelay) async throws(ArdiaShell.AuthenticatorProblem) {
    try await run { try await $0.setLockAfter(after: CodesMapping.delay(delay)) }
  }

  public func setOffers(_ on: Bool) async throws(ArdiaShell.AuthenticatorProblem) { try await run { try await $0.setOffers(on: on) } }

  public func setSyncs(_ on: Bool) {
    guard let client = runtime.client, (try? client.settings.set(key: .authenticatorSync, value: .bool(on))) != nil else { return }
    refresh()
    if on { edited() }
  }

  public func add(_ draft: AuthenticatorDraft) async throws(ArdiaShell.AuthenticatorProblem) -> ArdiaShell.AuthenticatorAdded {
    let account = AuthenticatorNewAccount(issuer: draft.issuer, name: draft.name, key: draft.key, site: draft.site)
    return CodesMapping.added(try await run { try await $0.add(account: account) })
  }

  public func rename(_ account: AuthenticatorAccount) async throws(ArdiaShell.AuthenticatorProblem) {
    try await run { try await $0.rename(id: account.id, issuer: account.issuer, name: account.name, sites: account.sites) }
  }

  public func remove(_ id: String) async throws(ArdiaShell.AuthenticatorProblem) { try await run { try await $0.remove(id: id) } }

  public func read(text: String) async throws(ArdiaShell.AuthenticatorProblem) -> ArdiaShell.AuthenticatorRead {
    CodesMapping.read(try await run { try await $0.readText(text: text) })
  }

  public func read(file: ArdiaShell.AuthenticatorFile) async throws(ArdiaShell.AuthenticatorProblem) -> ArdiaShell.AuthenticatorRead {
    CodesMapping.read(try await run { try await $0.readFile(bytes: file.data, name: file.name) })
  }

  public func read(pictureLinks: [String], name: String?) async throws(ArdiaShell.AuthenticatorProblem) -> ArdiaShell.AuthenticatorRead {
    CodesMapping.read(try await run { try await $0.readPicture(links: pictureLinks, name: name) })
  }

  public func openBackup(password: String) async throws(ArdiaShell.AuthenticatorProblem) -> ArdiaShell.AuthenticatorPreview {
    CodesMapping.preview(try await run { try await $0.openBackup(password: password) })
  }

  public func importAccounts(_ chosen: Set<Int>) async throws(ArdiaShell.AuthenticatorProblem) -> ArdiaShell.AuthenticatorAdded {
    CodesMapping.added(try await run { try await $0.import(chosen: chosen.sorted().map(UInt32.init)) })
  }

  public func export(
    _ kind: ArdiaShell.AuthenticatorExport, password: String, backupPassword: String
  ) async throws(ArdiaShell.AuthenticatorProblem) -> ArdiaShell.AuthenticatorFile {
    let file = try await run { try await $0.export(kind: CodesMapping.export(kind), password: password, backupPassword: backupPassword) }
    return ArdiaShell.AuthenticatorFile(name: file.name, data: file.bytes)
  }

  public func googleLinks(password: String) async throws(ArdiaShell.AuthenticatorProblem) -> ArdiaShell.AuthenticatorLinks {
    let links = try await run { try await $0.googleLinks(password: password) }
    return ArdiaShell.AuthenticatorLinks(links: links.links, skipped: links.skipped.map(CodesMapping.skip))
  }

  public func changePassword(from current: String, to password: String) async throws(ArdiaShell.AuthenticatorProblem) {
    try await run { try await $0.changePassword(current: current, password: password) }
  }

  public func newRecoveryKey(password: String) async throws(ArdiaShell.AuthenticatorProblem) -> String {
    try await run { try await $0.newRecoveryKey(password: password) }
  }

  public func combine(password: String) async throws(ArdiaShell.AuthenticatorProblem) -> ArdiaShell.AuthenticatorAdded {
    CodesMapping.added(try await run { try await $0.combine(password: password) })
  }

  public func leaveOtherOut() async throws(ArdiaShell.AuthenticatorProblem) { try await run { try await $0.leaveOtherOut() } }
  public func erase(password: String) async throws(ArdiaShell.AuthenticatorProblem) { try await run { try await $0.erase(password: password) } }
  public func startOver() async throws(ArdiaShell.AuthenticatorProblem) { try await run { try await $0.startOver() } }
}
