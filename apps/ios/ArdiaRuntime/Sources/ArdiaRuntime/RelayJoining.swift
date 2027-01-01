import ArdiaCoreKit
import Foundation

nonisolated public struct RelayJoining: Hashable, Sendable {
  public enum Phase: Hashable, Sendable {
    case idle
    case asking
    case comparing(String)
  }

  public internal(set) var phase = Phase.idle
  public internal(set) var problem: String?

  public init() {}

  static func failed(_ problem: String) -> RelayJoining {
    var joining = RelayJoining()
    joining.problem = problem
    return joining
  }
}

extension SyncCoordinator {
  static let askAgain = Duration.seconds(2)
  static let mostAsked = 200

  public var relayName: String? { pairing?.relayHost.map { syncRelayName(address: $0) } }
  public var pendingRelayName: String? { pendingRelay.map { syncRelayName(address: $0) } }

  var hasLostPlace: Bool {
    switch health {
    case .off, .needsReset, .chainMissing, .pairingLost, .folderProblem: true
    case .offline: relayProblem == .denied || relayProblem == .gone
    case .connecting, .ok: false
    }
  }

  @discardableResult
  public func useScanned(_ text: String) -> Bool {
    guard syncIsInvite(code: text) else { return usePhrase(text) }
    let connection = RelayConnection()
    guard !isConnecting, let join = runtime.client?.join(byInvite: text, over: connection) else { return false }
    stopJoining()
    folderProblem = nil
    asking = Task {
      _ = await connecting { await self.take(join) }
      connection.stop()
    }
    return true
  }

  @discardableResult
  public func useRelay(_ typed: String) async -> Bool {
    guard !isConnecting else { return false }
    stopJoining()
    guard let address = syncRelayAddress(typed: typed) else {
      joining = .failed(String(localized: "Enter the relay name shown on your computer."))
      return false
    }
    if let entropy = pendingEntropy {
      return await connecting { await self.connect(joined: entropy, at: address) }
    }
    if await isKnown(address) {
      return await connecting { await self.connectWithOwnPhrase(at: address) }
    }
    guard !Task.isCancelled, !isStopping else { return false }
    joining.phase = .asking
    asking = Task { await ask(at: address) }
    return false
  }

  @discardableResult
  public func retryRelay() async -> Bool {
    guard let pendingRelay else { return false }
    return await useRelay(pendingRelay)
  }

  public func stopJoining() {
    asking?.cancel()
    asking = nil
    joining = RelayJoining()
  }

  private func isKnown(_ address: String) async -> Bool {
    if pairing != nil, !hasLostPlace { return true }
    guard health != .needsReset, let pairing, let secret = try? secrets.startSecret(deviceId: pairing.deviceId) else { return false }
    return await find(.relay(address), secret: secret).check == .matches
  }

  private func take(_ join: RelayJoin) async -> Bool {
    let step = try? await join.advance()
    guard !Task.isCancelled else { return false }
    switch step {
    case .joined(let entropy): return await connect(joined: entropy, at: join.address())
    case .over(let reason): joining = .failed(RelayCopy.text(for: reason))
    case .waiting, .compare, nil: joining = .failed(RelayCopy.text(for: RelayJoinProblem.noCode))
    }
    return false
  }

  private func ask(at address: String) async {
    let connection = RelayConnection()
    let name = deviceName
    guard let client = await runtime.openedClient(),
      let join = try? client.askToJoin(at: address, deviceName: name, over: connection)
    else {
      if !Task.isCancelled { joining = .failed(RelayCopy.text(for: RelayJoinProblem.noCode)) }
      return
    }
    await withTaskCancellationHandler {
      for _ in 0..<Self.mostAsked {
        let step = try? await join.advance()
        guard !Task.isCancelled else { return }
        switch step {
        case .waiting: joining.phase = .asking
        case .compare(let code): joining.phase = .comparing(code)
        case .joined(let entropy):
          joining = RelayJoining()
          _ = await connecting { await self.connect(joined: entropy, at: address) }
          return
        case .over(let reason):
          joining = .failed(RelayCopy.text(for: reason))
          return
        case nil:
          joining = .failed(RelayCopy.text(for: RelayJoinProblem.noCode))
          return
        }
        try? await Task.sleep(for: Self.askAgain)
        guard !Task.isCancelled else { return }
      }
      joining = .failed(RelayCopy.text(for: RelayJoinProblem.tooLate))
    } onCancel: {
      connection.stop()
    }
  }

  private func connectWithOwnPhrase(at address: String) async -> Bool {
    let connected = await connect(to: .relay(address), startsOver: false)
    joining.problem = connected ? nil : folderProblem
    folderProblem = nil
    return connected
  }

  func connect(joined entropy: Data, at address: String) async -> Bool {
    let secret = pairing.flatMap { try? secrets.startSecret(deviceId: $0.deviceId) }
    let isSameSync = secret.map { $0 == entropy || $0 == (try? syncMaterialOf(entropy: entropy)) } ?? false
    if isSameSync, health != .needsReset {
      clearPendingEntropy()
      phraseAdded = false
      return await connectWithOwnPhrase(at: address)
    }
    guard pairing == nil || hasLostPlace else {
      joining = .failed(String(localized: "This iPhone already syncs with other devices. Stop syncing here first, then connect again."))
      return false
    }
    if pendingEntropy != entropy {
      clearPendingEntropy()
      pendingEntropy = entropy
    }
    pendingRelay = address
    phraseAdded = true
    return await connect(to: .relay(address), startsOver: true)
  }
}
