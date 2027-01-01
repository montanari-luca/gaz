import ArdiaCoreKit
import Foundation

nonisolated enum SyncPlace: Sendable {
  case folder(URL, bookmark: Data, subfolder: String? = nil)
  case relay(String)

  static let relayPrefix = "ardia-relay:"

  var identity: String {
    switch self {
    case .folder(let url, _, let subfolder): SyncPairing.identity(of: url, subfolder: subfolder)
    case .relay(let host): Self.relayPrefix + host
    }
  }

  var isRelay: Bool {
    if case .relay = self { true } else { false }
  }

  func open(secret: Data, client: CoreClient?) -> OpenSyncPlace? {
    switch self {
    case .folder(let url, _, let subfolder): return .folder(CoordinatedSyncFolder(root: url, subfolder: subfolder))
    case .relay(let host):
      let connection = RelayConnection()
      guard let relay = try? client?.relay(at: host, secret: secret, over: connection) else { return nil }
      return .relay(relay, connection)
    }
  }
}

nonisolated enum SyncPlaceCheck: Hashable, Sendable {
  case matches
  case noSyncData
  case mismatch
  case unavailable(RelayProblem?)

  init(_ folder: FolderCheck) {
    self =
      switch folder {
      case .matches: .matches
      case .noSyncData: .noSyncData
      case .mismatch: .mismatch
      case .unavailable: .unavailable(nil)
      }
  }
}

nonisolated enum OpenSyncPlace: Sendable {
  case folder(CoordinatedSyncFolder)
  case relay(SyncRelay, RelayConnection)

  var folder: CoordinatedSyncFolder? {
    if case .folder(let folder) = self { folder } else { nil }
  }

  var relay: SyncRelay? {
    if case .relay(let relay, _) = self { relay } else { nil }
  }

  func start(_ start: SyncStart, client: CoreClient, store: ProtectedLocalStore) async throws(CoreError) -> StartedSync {
    switch self {
    case .folder(let folder): try await client.startSync(start, folder: folder, store: store)
    case .relay(let relay, _): try await client.startSync(start, relay: relay, store: store)
    }
  }

  func take(over session: SyncClient, identity: String) async throws {
    switch self {
    case .folder(let folder): try await session.session.changeFolder(folder: folder, folderIdentity: identity)
    case .relay(let relay, _): try await session.changeToRelay(relay, identity: identity)
    }
  }

  func check(secret: Data) async -> SyncPlaceCheck {
    switch self {
    case .folder(let folder): return SyncPlaceCheck(await SyncCoordinator.check(secret: secret, folder: folder))
    case .relay(let relay, _):
      switch try? await relay.check() {
      case .holds: return .matches
      case .empty: return .noSyncData
      case .refused(.denied): return .mismatch
      case .refused(let problem): return .unavailable(problem)
      case nil: return .unavailable(.unreachable)
      }
    }
  }

  func stopSending() {
    if case .relay(_, let connection) = self { connection.stop() }
  }
}

nonisolated enum RelayCopy {
  static func text(for problem: RelayProblem) -> String {
    switch problem {
    case .unreachable: String(localized: "Gaz can’t reach your relay. Check your internet connection.")
    case .denied: String(localized: "This relay belongs to a different recovery phrase.")
    case .gone: String(localized: "There’s no relay at this address anymore. Connect again with the code from your computer.")
    case .dayLimit: String(localized: "Your relay reached Cloudflare’s free daily limit. Sync goes on after midnight UTC.")
    case .busy: String(localized: "Your relay is busy. Sync goes on in a moment.")
    case .full: String(localized: "Your relay is full.")
    case .unreadable: String(localized: "Your relay sent an answer Gaz can’t read.")
    case .tooLarge: String(localized: "This sync file is too large for your relay.")
    case .taken: String(localized: "This relay already holds another sync.")
    case .deleted: String(localized: "This sync was deleted. Connect again with the code from your computer.")
    case .missing: String(localized: "This relay doesn’t have your computer’s sync data.")
    }
  }

  static func text(for problem: RelayJoinProblem) -> String {
    switch problem {
    case .noCode: String(localized: "Gaz couldn’t start connecting. Try again.")
    case .notARelay: String(localized: "Gaz can’t find a relay with this name. Check the name and your internet connection.")
    case .crowded: String(localized: "Too many devices are asking right now. Try again in a few minutes.")
    case .tooLate: String(localized: "This iPhone wasn’t approved in time. Try again.")
    case .notSafe: String(localized: "The answer didn’t come from your computer, so nothing was shared. Try again.")
    case .used: String(localized: "This code was already used or ran out. Show a new one on your computer, then scan it.")
    case .relay(.unreachable): String(localized: "Gaz can’t reach your relay. Check your internet connection, then scan the code again.")
    case .relay(let problem): text(for: problem)
    }
  }

  static func text(for check: SyncPlaceCheck) -> String {
    switch check {
    case .matches: ""
    case .noSyncData: text(for: RelayProblem.missing)
    case .mismatch: text(for: RelayProblem.denied)
    case .unavailable(.gone?): String(localized: "Gaz can’t find a relay with this name. Check the name and your internet connection.")
    case .unavailable(let problem): text(for: problem ?? .unreachable)
    }
  }
}
