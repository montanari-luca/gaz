import ArdiaCoreKit
import ArdiaSettings
import Foundation
import Synchronization
import Testing
@testable import ArdiaRuntime

@Suite("Syncing through a relay", .timeLimit(.minutes(3)))
struct RelaySyncTests {
  nonisolated final class Items: SecretItems, Sendable {
    let inner: SyncSecretsTests.Items
    private let onChange: @Sendable () -> Void

    init(_ inner: SyncSecretsTests.Items, onChange: @escaping @Sendable () -> Void) {
      self.inner = inner
      self.onChange = onChange
    }

    func read(_ item: KeychainItem) throws(KeychainProblem) -> Data { try inner.read(item) }
    func write(_ data: Data, to item: KeychainItem) throws(KeychainProblem) {
      onChange()
      try inner.write(data, to: item)
      onChange()
    }
    func delete(_ item: KeychainItem) {
      onChange()
      inner.delete(item)
      onChange()
    }
    func accounts(in service: String) throws(KeychainProblem) -> [String] { try inner.accounts(in: service) }
  }

  nonisolated struct Moment: Sendable {
    var folder: URL
    var items: [KeychainItem: Data]
  }

  final class Phone {
    let scratch: Scratch
    let items: SyncSecretsTests.Items
    let runtime: CoreRuntime
    let coordinator: SyncCoordinator
    let moments = Mutex<[Moment]>([])

    init(_ moment: Moment? = nil) async throws {
      scratch = try Scratch()
      items = SyncSecretsTests.Items()
      if let moment {
        items.state.withLock { $0.items = moment.items }
        try FileManager.default.createDirectory(at: scratch.paths.sync.deletingLastPathComponent(), withIntermediateDirectories: true)
        if FileManager.default.fileExists(atPath: moment.folder.path(percentEncoded: false)) {
          try FileManager.default.copyItem(at: moment.folder, to: scratch.paths.sync)
        }
      }
      (runtime, _) = await scratch.openRuntime()
      let watched = Watched()
      let secrets = SyncSecrets(
        items: Items(items) { watched.changed() }, keys: SyncSecretsTests.Keys(), materialOf: { try syncMaterialOf(entropy: $0) })
      coordinator = SyncCoordinator(runtime: runtime, paths: scratch.paths, deviceName: "iPhone", secrets: secrets)
      self.watched = watched
    }

    private let watched: Watched

    func remember(over relay: LoopbackRelay) {
      let (sync, items, root) = (scratch.paths.sync, items, scratch.root)
      let remember: @Sendable () -> Void = { [watched] in watched.remember(sync: sync, items: items, in: root) }
      watched.start(remember)
      relay.onAsked { _ in remember() }
    }

    func forget(over relay: LoopbackRelay) -> [Moment] {
      relay.onAsked(nil)
      return watched.finish()
    }

    func die() async {
      try? await coordinator.session?.retire()
      await runtime.close()
    }

    func close() async {
      await die()
      scratch.remove()
    }
  }

  nonisolated final class Watched: Sendable {
    private struct State {
      var action: (@Sendable () -> Void)?
      var moments: [Moment] = []
    }
    private let state = Mutex(State())

    func start(_ action: @escaping @Sendable () -> Void) { state.withLock { $0.action = action } }
    func changed() { state.withLock { $0.action }?() }

    func remember(sync: URL, items: SyncSecretsTests.Items, in root: URL) {
      let folder = root.appending(path: "moment-\(UUID().uuidString)", directoryHint: .isDirectory)
      for _ in 0..<5 {
        try? FileManager.default.removeItem(at: folder)
        guard FileManager.default.fileExists(atPath: sync.path(percentEncoded: false)) else { break }
        if (try? FileManager.default.copyItem(at: sync, to: folder)) != nil { break }
      }
      let stored = items.state.withLock { $0.items }
      state.withLock { $0.moments.append(Moment(folder: folder, items: stored)) }
    }

    func finish() -> [Moment] {
      state.withLock { state in
        state.action = nil
        return state.moments
      }
    }
  }

  static func phrase() throws -> String { try syncPhraseOf(entropy: Data((0..<32).map { UInt8($0) })) }

  static func isSynced(_ coordinator: SyncCoordinator) -> Bool {
    if case .ok(let at) = coordinator.health { at != nil } else { false }
  }

  @Test("The phrase and the relay's name connect, and the next launch goes on through the relay")
  func connects() async throws {
    let relay = try await LoopbackRelay()
    defer { relay.stop() }
    let phone = try await Phone()
    let coordinator = phone.coordinator
    #expect(coordinator.usePhrase(try Self.phrase()))
    #expect(await coordinator.useRelay(relay.address))
    #expect(Self.isSynced(coordinator) && !coordinator.phraseAdded && coordinator.pendingEntropy == nil)
    let pairing = try #require(coordinator.pairing)
    #expect(pairing.relayHost == relay.address && pairing.folderBookmark.isEmpty)
    #expect(pairing.folderIdentity == "ardia-relay:\(relay.address)" && coordinator.relayName == relay.address)
    #expect(relay.stored > 0)
    #expect(relay.asked.allSatisfy { $0.headers["authorization"]?.hasPrefix("Bearer ") == true })

    let pairs = SyncPairingStore(directory: phone.scratch.paths.sync)
    #expect(try pairs.load() == pairing.with(chainSeen: true))
    #expect(await coordinator.stop())
    #expect(try pairs.load() == nil)
    await phone.close()
  }

  @Test("A relay that isn't there, holds another sync or none says so, and the phrase stays for another try")
  func saysWhatIsWrong() async throws {
    let relay = try await LoopbackRelay()
    defer { relay.stop() }
    let phone = try await Phone()
    let coordinator = phone.coordinator
    #expect(coordinator.usePhrase(try Self.phrase()))
    #expect(await !coordinator.useRelay("not a name"))
    #expect(coordinator.joining.problem == "Enter the relay name shown on your computer.")
    let refusals: [(Int, String, String)] = [
      (401, "denied", "This relay belongs to a different recovery phrase."),
      (404, "chain-missing", "This relay doesn’t have your computer’s sync data."),
      (429, "day-limit", "Your relay reached Cloudflare’s free daily limit. Sync goes on after midnight UTC."),
    ]
    for (status, code, text) in refusals {
      relay.answer { _ in .refusal(status, code) }
      #expect(await !coordinator.useRelay(relay.address))
      #expect(coordinator.folderProblem == text)
      #expect(coordinator.pairing == nil && coordinator.phraseAdded && coordinator.pendingRelayName == relay.address)
    }
    relay.answer(instead: nil)
    #expect(await coordinator.retryRelay())
    #expect(Self.isSynced(coordinator) && coordinator.folderProblem == nil)
    await phone.close()
  }

  @Test("Losing the relay keeps the pairing, and sync goes on when it's back")
  func comesBack() async throws {
    let relay = try await LoopbackRelay()
    defer { relay.stop() }
    let phone = try await Phone()
    let coordinator = phone.coordinator
    #expect(coordinator.usePhrase(try Self.phrase()))
    #expect(await coordinator.useRelay(relay.address))
    relay.answer { _ in LoopbackRelay.Answer(status: 502, body: Data("<html>".utf8)) }
    try await Task.sleep(for: .milliseconds(2_100))
    #expect(await !coordinator.cycleNow())
    #expect(coordinator.health == .offline && coordinator.relayProblem != nil && coordinator.pairing != nil)
    #expect(LiveSettings.attention(coordinator.health, onRelay: true, relay: coordinator.relayProblem) == .stalled)
    relay.answer(instead: nil)
    try await Task.sleep(for: .milliseconds(2_100))
    #expect(await coordinator.cycleNow())
    #expect(coordinator.relayProblem == nil)
    await phone.close()
  }

  @Test("A code that was used says so, a code that isn't one is refused, and neither changes anything")
  func refusesCodes() async throws {
    let relay = try await LoopbackRelay()
    defer { relay.stop() }
    let phone = try await Phone()
    let coordinator = phone.coordinator
    #expect(!coordinator.useScanned("gaz-pair:1:short:\(relay.address)"))
    #expect(!coordinator.useScanned("https://example.com/"))
    let secret = String(repeating: "A", count: 43)
    #expect(coordinator.useScanned("gaz-pair:1:\(secret):\(relay.address)"))
    await coordinator.asking?.value
    #expect(coordinator.joining.problem == "This code was already used or ran out. Show a new one on your computer, then scan it.")
    #expect(coordinator.pairing == nil && !coordinator.phraseAdded)
    #expect(relay.asked.allSatisfy { $0.headers["authorization"] == nil })
    await phone.close()
  }

  @Test("An app that dies at any moment of connecting is either not connected and can connect, or syncs", .timeLimit(.minutes(5)))
  func survivesDyingWhileConnecting() async throws {
    let relay = try await LoopbackRelay()
    defer { relay.stop() }
    let phone = try await Phone()
    phone.remember(over: relay)
    #expect(phone.coordinator.usePhrase(try Self.phrase()))
    #expect(await phone.coordinator.useRelay(relay.address))
    let moments = phone.forget(over: relay)
    await phone.die()
    #expect(moments.count > 6)
    var (unpaired, paired) = (0, 0)
    for moment in moments {
      let next = try await Phone(moment)
      await next.coordinator.start()
      if next.coordinator.pairing == nil {
        unpaired += 1
        #expect(next.coordinator.health == .off)
        #expect(next.coordinator.usePhrase(try Self.phrase()))
        #expect(await next.coordinator.useRelay(relay.address))
      } else {
        paired += 1
      }
      #expect(Self.isSynced(next.coordinator), "\(next.coordinator.health) \(String(describing: next.coordinator.relayProblem)) \(relay.asked.suffix(3).map(\.target))")
      #expect(next.coordinator.pairing?.relayHost == relay.address)
      await next.close()
    }
    #expect(unpaired > 0 && paired > 0)
    phone.scratch.remove()
  }

  @Test("An app that dies at any moment of a change from a folder to a relay syncs in one of the two", .timeLimit(.minutes(5)))
  func survivesDyingWhileMoving() async throws {
    let relay = try await LoopbackRelay()
    defer { relay.stop() }
    let phone = try await Phone()
    let folder = phone.scratch.root.appending(path: "Gaz Sync", directoryHint: .isDirectory)
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    let phrase = try Self.phrase()
    #expect(phone.coordinator.usePhrase(phrase))
    #expect(await phone.coordinator.useFolder(folder))
    let before = try #require(phone.coordinator.pairing)
    #expect(before.relayHost == nil)

    phone.remember(over: relay)
    #expect(await phone.coordinator.useRelay(relay.address))
    #expect(phone.coordinator.pairing?.deviceId == before.deviceId && Self.isSynced(phone.coordinator))
    let moments = phone.forget(over: relay)
    await phone.die()
    #expect(moments.count > 2)
    var places = Set<String?>()
    for moment in moments {
      let next = try await Phone(moment)
      await next.coordinator.start()
      let pairing = try #require(next.coordinator.pairing)
      #expect(pairing.deviceId == before.deviceId)
      places.insert(pairing.relayHost)
      if pairing.relayHost == nil { #expect(await next.coordinator.useRelay(relay.address)) }
      #expect(Self.isSynced(next.coordinator), "\(next.coordinator.health) \(String(describing: next.coordinator.relayProblem)) \(relay.asked.suffix(3).map(\.target))")
      await next.close()
    }
    #expect(places == [nil, relay.address])
    phone.scratch.remove()
  }

  @Test("A pairing saved before relays loads unchanged")
  func oldPairingsLoad() throws {
    let old = #"{"version":1,"deviceId":"phone","deviceName":"iPhone","folderBookmark":"AAEC","folderName":"Gaz Sync","folderIdentity":"abc","chainSeen":true,"ghosts":[]}"#
    let pairing = try JSONDecoder().decode(SyncPairing.self, from: Data(old.utf8))
    #expect(pairing.relayHost == nil && pairing.folderName == "Gaz Sync" && pairing.chainSeen)
    let again = try JSONSerialization.jsonObject(with: JSONEncoder().encode(pairing)) as? [String: Any]
    #expect(again?.keys.contains("relayHost") == false)
  }
}

extension SyncPairing {
  fileprivate func with(chainSeen: Bool) -> SyncPairing {
    var changed = self
    changed.chainSeen = chainSeen
    return changed
  }
}
