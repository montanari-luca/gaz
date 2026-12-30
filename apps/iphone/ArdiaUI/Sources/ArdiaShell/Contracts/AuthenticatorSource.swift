import Foundation
import Observation
import SwiftUI

nonisolated public enum AuthenticatorPhase: Hashable, Sendable {
  case loading
  case missing
  case damaged
  case tooNew
  case locked
  case open
}

nonisolated public enum AuthenticatorBiometry: Hashable, Sendable {
  case faceID
  case touchID
  case opticID

  public var name: String {
    switch self {
    case .faceID: "Face ID"
    case .touchID: "Touch ID"
    case .opticID: "Optic ID"
    }
  }

  public var systemImage: String {
    switch self {
    case .faceID: "faceid"
    case .touchID: "touchid"
    case .opticID: "opticid"
    }
  }
}

nonisolated public struct AuthenticatorDevice: Hashable, Sendable {
  public enum State: Hashable, Sendable {
    case off
    case on
    case notNow
    case changed
  }

  public var biometry: AuthenticatorBiometry
  public var state: State

  public init(biometry: AuthenticatorBiometry, state: State) {
    self.biometry = biometry
    self.state = state
  }
}

nonisolated public enum AuthenticatorLockDelay: String, Hashable, Sendable, CaseIterable {
  case oneMinute
  case fiveMinutes
  case fifteenMinutes
  case oneHour

  public var title: String {
    switch self {
    case .oneMinute: String(localized: "1 Minute")
    case .fiveMinutes: String(localized: "5 Minutes")
    case .fifteenMinutes: String(localized: "15 Minutes")
    case .oneHour: String(localized: "1 Hour")
    }
  }
}

nonisolated public struct AuthenticatorAccount: Hashable, Sendable, Identifiable {
  public var id: String
  public var title: String
  public var issuer: String
  public var name: String
  public var sites: [String]

  public init(id: String, title: String, issuer: String, name: String, sites: [String] = []) {
    self.id = id
    self.title = title
    self.issuer = issuer
    self.name = name
    self.sites = sites
  }

  public var detail: String? { name.isEmpty || name == title ? nil : name }

  public func matches(_ query: String) -> Bool {
    let words = query.split(whereSeparator: \.isWhitespace)
    return words.allSatisfy { word in
      ([title, issuer, name] + sites).contains { $0.localizedStandardContains(word) }
    }
  }
}

nonisolated public struct AuthenticatorOther: Hashable, Sendable {
  public var accounts: Int
  public var itsPasswordStays: Bool

  public init(accounts: Int, itsPasswordStays: Bool) {
    self.accounts = accounts
    self.itsPasswordStays = itsPasswordStays
  }
}

nonisolated public struct AuthenticatorState: Hashable, Sendable {
  public var phase: AuthenticatorPhase
  public var device: AuthenticatorDevice?
  public var accounts: [AuthenticatorAccount]
  public var unreadable: Int
  public var lockDelay: AuthenticatorLockDelay
  public var offers: Bool
  public var other: AuthenticatorOther?
  public var syncs: Bool?
  public var fillsOtherApps: Bool?

  public init(
    phase: AuthenticatorPhase = .loading, device: AuthenticatorDevice? = nil, accounts: [AuthenticatorAccount] = [], unreadable: Int = 0,
    lockDelay: AuthenticatorLockDelay = .fiveMinutes, offers: Bool = true, other: AuthenticatorOther? = nil, syncs: Bool? = nil,
    fillsOtherApps: Bool? = nil
  ) {
    self.phase = phase
    self.device = device
    self.accounts = accounts
    self.unreadable = unreadable
    self.lockDelay = lockDelay
    self.offers = offers
    self.other = other
    self.syncs = syncs
    self.fillsOtherApps = fillsOtherApps
  }

  public var opensWith: AuthenticatorBiometry? { device?.state == .on ? device?.biometry : nil }
}

nonisolated public struct AuthenticatorCodeShown: Hashable, Sendable {
  public var text: String
  public var remaining: Int
  public var period: Int

  public init(text: String, remaining: Int, period: Int) {
    self.text = text
    self.remaining = remaining
    self.period = period
  }

  public var grouped: String {
    let middle = text.index(text.startIndex, offsetBy: text.count / 2)
    guard middle > text.startIndex else { return text }
    return text[..<middle] + " " + text[middle...]
  }

  public var spoken: String { text.map(String.init).joined(separator: " ") }
}

nonisolated public enum AuthenticatorProblem: Error, Hashable, Sendable {
  case cancelled
  case wrongPassword
  case wrongRecoveryKey
  case tooManyTries(seconds: Int)
  case weakPassword
  case passwordsDiffer
  case locked
  case deviceRefused
  case deviceNotNow
  case deviceChanged
  case couldNotSave
  case couldNotRead
  case nothingFound
  case pageChanged
  case couldNotFill
  case encrypted
  case badKey
  case badSite
  case nothingToExport
  case unsupported(String)
  case tooMany
  case stopped
}

nonisolated public struct AuthenticatorDraft: Hashable, Sendable {
  public var issuer = ""
  public var name = ""
  public var key = ""
  public var site = ""

  public init(issuer: String = "", name: String = "", key: String = "", site: String = "") {
    self.issuer = issuer
    self.name = name
    self.key = key
    self.site = site
  }
}

nonisolated public struct AuthenticatorFind: Hashable, Sendable {
  public var title: String
  public var name: String
  public var already: Bool

  public init(title: String, name: String, already: Bool) {
    self.title = title
    self.name = name
    self.already = already
  }
}

nonisolated public struct AuthenticatorSkip: Hashable, Sendable {
  public var title: String
  public var why: String

  public init(title: String, why: String) {
    self.title = title
    self.why = why
  }
}

nonisolated public enum AuthenticatorArrival: Hashable, Sendable {
  case links(String)
  case transfer(UUID)

  func joined(by next: AuthenticatorArrival) -> AuthenticatorArrival {
    guard case .links(let first) = self, case .links(let second) = next else { return next }
    return .links(first + "\n" + second)
  }
}

nonisolated public struct AuthenticatorPreview: Hashable, Sendable {
  public var source: String
  public var found: [AuthenticatorFind]
  public var skipped: [AuthenticatorSkip]
  public var partsMissing: Int
  public var readableFile: String?

  public init(source: String, found: [AuthenticatorFind], skipped: [AuthenticatorSkip] = [], partsMissing: Int = 0, readableFile: String? = nil) {
    self.source = source
    self.found = found
    self.skipped = skipped
    self.partsMissing = partsMissing
    self.readableFile = readableFile
  }

  public var fresh: Set<Int> { Set(found.indices.filter { !found[$0].already }) }
}

nonisolated public enum AuthenticatorRead: Hashable, Sendable {
  case preview(AuthenticatorPreview)
  case backupLocked
}

nonisolated public struct AuthenticatorAdded: Hashable, Sendable {
  public var ids: [String]
  public var already: Int

  public init(ids: [String], already: Int) {
    self.ids = ids
    self.already = already
  }
}

nonisolated public enum AuthenticatorExport: String, Hashable, Sendable, CaseIterable, Identifiable {
  case backup
  case applePasswords
  case setupLinks

  public var id: String { rawValue }
}

nonisolated public struct AuthenticatorFile: Hashable, Sendable {
  public var name: String
  public var data: Data

  public init(name: String, data: Data) {
    self.name = name
    self.data = data
  }
}

nonisolated public struct AuthenticatorLinks: Hashable, Sendable {
  public var links: [String]
  public var skipped: [AuthenticatorSkip]

  public init(links: [String], skipped: [AuthenticatorSkip] = []) {
    self.links = links
    self.skipped = skipped
  }
}

nonisolated public struct AuthenticatorMatch: Hashable, Sendable, Identifiable {
  public var account: AuthenticatorAccount
  public var sure: Bool
  public var id: String { account.id }

  public init(account: AuthenticatorAccount, sure: Bool) {
    self.account = account
    self.sure = sure
  }
}

nonisolated public enum AuthenticatorSite {
  public static let longest = 300

  public static func origin(of address: String?) -> String? {
    guard let url = address.flatMap(URL.init(string:)), url.scheme?.lowercased() == "https",
      let host = url.host(percentEncoded: false)?.lowercased(), !host.isEmpty
    else { return nil }
    let port = url.port.flatMap { $0 == 443 ? nil : ":\($0)" } ?? ""
    let origin = "https://" + host + port
    return origin.utf8.count <= longest ? origin : nil
  }

  public static func name(of origin: String) -> String {
    let host = URL(string: origin)?.host(percentEncoded: false) ?? origin
    return host.hasPrefix("www.") ? String(host.dropFirst(4)) : host
  }
}

nonisolated public enum AuthenticatorOffer: Hashable, Sendable {
  case nothing
  case locked
  case accounts([AuthenticatorMatch])
}

@MainActor public protocol AuthenticatorCodes: AnyObject, Observable {
  var state: AuthenticatorState { get }
  func offer(origin: String) -> AuthenticatorOffer
  func code(_ id: String, at date: Date) -> AuthenticatorCodeShown?
  func unlockWithDevice() async throws(AuthenticatorProblem)
  func rememberSite(_ id: String, origin: String) async throws(AuthenticatorProblem)
  func copy(_ code: String)
  func touch()
}

@MainActor public protocol AuthenticatorSource: AuthenticatorCodes {
  func lock()
  func recheck() async
  func create(password: String) async throws(AuthenticatorProblem) -> String
  func unlock(password: String) async throws(AuthenticatorProblem)
  func recover(key: String, password: String) async throws(AuthenticatorProblem)
  func useDevice(_ on: Bool) async throws(AuthenticatorProblem)
  func setLockDelay(_ delay: AuthenticatorLockDelay) async throws(AuthenticatorProblem)
  func setOffers(_ on: Bool) async throws(AuthenticatorProblem)
  func setSyncs(_ on: Bool)
  func fillOtherApps() async
  func chooseForSetup() async
  func add(_ draft: AuthenticatorDraft) async throws(AuthenticatorProblem) -> AuthenticatorAdded
  func rename(_ account: AuthenticatorAccount) async throws(AuthenticatorProblem)
  func remove(_ id: String) async throws(AuthenticatorProblem)
  func read(text: String) async throws(AuthenticatorProblem) -> AuthenticatorRead
  func read(file: AuthenticatorFile) async throws(AuthenticatorProblem) -> AuthenticatorRead
  func read(transfer token: UUID) async throws(AuthenticatorProblem) -> AuthenticatorRead
  func read(pictureLinks: [String], name: String?) async throws(AuthenticatorProblem) -> AuthenticatorRead
  func openBackup(password: String) async throws(AuthenticatorProblem) -> AuthenticatorPreview
  func importAccounts(_ chosen: Set<Int>) async throws(AuthenticatorProblem) -> AuthenticatorAdded
  func export(_ kind: AuthenticatorExport, password: String, backupPassword: String) async throws(AuthenticatorProblem) -> AuthenticatorFile
  func sendToAnotherApp(password: String) async throws(AuthenticatorProblem) -> Bool
  func googleLinks(password: String) async throws(AuthenticatorProblem) -> AuthenticatorLinks
  func changePassword(from current: String, to password: String) async throws(AuthenticatorProblem)
  func newRecoveryKey(password: String) async throws(AuthenticatorProblem) -> String
  func combine(password: String) async throws(AuthenticatorProblem) -> AuthenticatorAdded
  func leaveOtherOut() async throws(AuthenticatorProblem)
  func erase(password: String) async throws(AuthenticatorProblem)
  func startOver() async throws(AuthenticatorProblem)
}

public struct AuthenticatorSettingsLink {
  public let view: () -> AnyView

  public init(_ view: @escaping () -> AnyView) {
    self.view = view
  }
}

nonisolated extension EnvironmentValues {
  @Entry public var authenticator: (any AuthenticatorSource)?
  @Entry public var authenticatorSettings: AuthenticatorSettingsLink?
}
