import ArdiaCoreKit
import ArdiaShell
import ArdiaSystem
import Foundation
import Synchronization
import Testing
@testable import ArdiaRuntime

@Suite("Texts and files between devices", .timeLimit(.minutes(3)))
struct ParcelsTests {
  final class Phone {
    let scratch: Scratch
    let items: SyncSecretsTests.Items
    let runtime: CoreRuntime
    let coordinator: SyncCoordinator
    var notices: [ParcelNotice] = []

    init(in scratch: Scratch, items: SyncSecretsTests.Items, name: String) async {
      self.scratch = scratch
      self.items = items
      (runtime, _) = await scratch.openRuntime()
      let secrets = SyncSecrets(items: items, keys: SyncSecretsTests.Keys(), materialOf: { try syncMaterialOf(entropy: $0) })
      coordinator = SyncCoordinator(runtime: runtime, paths: scratch.paths, deviceName: name, secrets: secrets)
      coordinator.onParcels = { [weak self] in self?.notices += $0 }
    }

    static func connected(_ name: String, to relay: LoopbackRelay) async throws -> Phone {
      let phone = await Phone(in: try Scratch(), items: SyncSecretsTests.Items(), name: name)
      try #require(phone.coordinator.usePhrase(try syncPhraseOf(entropy: try ScheduledPagesTests.fixture().entropy)))
      try #require(await phone.coordinator.useRelay(relay.address))
      return phone
    }

    var id: String { coordinator.pairing?.deviceId ?? "" }
    var downloads: URL { scratch.paths.downloads ?? scratch.root }
    var received: [String] {
      ((try? FileManager.default.contentsOfDirectory(atPath: downloads.path(percentEncoded: false))) ?? []).filter { !$0.hasPrefix(".") }.sorted()
    }

    func settle() async {
      while let carrying = coordinator.carrying { _ = await carrying.value }
      await coordinator.cycleNow()
      while let carrying = coordinator.carrying { _ = await carrying.value }
    }

    func again(_ name: String) async -> Phone {
      await die()
      let next = await Phone(in: scratch, items: items, name: name)
      await next.coordinator.start()
      return next
    }

    func die() async {
      coordinator.cancelCycle()
      try? await coordinator.session?.retire()
      await runtime.close()
    }

    func close() async {
      await die()
      scratch.remove()
    }
  }

  static func pair(_ relay: LoopbackRelay) async throws -> (Phone, Phone) {
    try relay.fill(from: try ScheduledPagesTests.fixture().chain)
    let (one, two) = (try await Phone.connected("One", to: relay), try await Phone.connected("Two", to: relay))
    for phone in [one, two, one] { await phone.settle() }
    return (one, two)
  }

  static func place(_ phone: Phone, in offer: SendOffer?) throws -> OpenPlace {
    let offer = try #require(offer)
    return try #require(offer.places.first { $0.to == [phone.id] })
  }

  static func file(_ bytes: Int, in scratch: Scratch, name: String = "report.bin") throws -> (URL, Data) {
    let data = Data((0..<bytes).map { UInt8(truncatingIfNeeded: $0 &* 31 &+ $0 / 251) })
    let file = scratch.root.appending(path: name)
    try data.write(to: file)
    return (file, data)
  }

  @Test("A text and a file reach the other iPhone whole and once, and the relay keeps no part of the file")
  func arrives() async throws {
    let relay = try await LoopbackRelay()
    defer { relay.stop() }
    let (one, two) = try await Self.pair(relay)
    let offer = one.coordinator.sendOffer
    #expect(offer?.takesFiles == true)
    let place = try Self.place(two, in: offer)
    #expect(await one.coordinator.share(.text("two\nlines é"), to: place) == nil)
    let (file, data) = try Self.file(2_500_000, in: one.scratch)
    #expect(await one.coordinator.share(.file(file, name: "report.bin"), to: place) == nil)
    await one.settle()
    #expect(relay.heldParts.values.map(\.count) == [2])
    #expect(!relay.heldParts.values.flatMap(\.values).contains { $0.range(of: data.prefix(64)) != nil }, "the relay sees only sealed parts")
    for _ in 0..<2 { await two.settle() }
    #expect(two.received == ["report.bin"])
    #expect(try Data(contentsOf: two.downloads.appending(path: "report.bin")) == data)
    let texts = two.notices.compactMap { notice -> String? in if case .text(_, let from, let text) = notice { "\(from ?? ""): \(text)" } else { nil } }
    #expect(texts == ["One: two\nlines é"])
    #expect(two.notices.filter { $0 == .file(from: "One", name: "report.bin") }.count == 1)
    #expect(one.notices == [.sent(name: "report.bin", to: ["Two"])])
    #expect(relay.heldParts.isEmpty)
    #expect(two.coordinator.parcelItems.map(\.stage) == [.here, .here])
    #expect(two.coordinator.parcelItems.compactMap(\.text) == ["two\nlines é"])

    let later = await two.again("Two")
    for _ in 0..<2 { await later.settle() }
    #expect(later.notices.isEmpty && later.received == ["report.bin"])
    let key = try #require(later.coordinator.parcelItems.first { $0.text != nil }?.id)
    #expect(await later.coordinator.receivedText(key)?.text == "two\nlines é")
    later.coordinator.forgetReceived()
    while !later.coordinator.parcelItems.isEmpty { await Task.yield() }
    #expect(later.received == ["report.bin"], "forgetting the list leaves the file")
    await one.close()
    await later.close()
  }

  @Test("What the share extension leaves is sent once, the next time the app runs")
  func handsOver() async throws {
    let relay = try await LoopbackRelay()
    defer { relay.stop() }
    let (one, two) = try await Self.pair(relay)
    let handover = ParcelHandover(directory: one.scratch.paths.appGroupSystem)
    let (file, data) = try Self.file(300_000, in: one.scratch, name: "IMG_1.heic")
    try handover.leave(file: file, name: "IMG_1.heic", for: [two.id])
    try handover.leave(text: "from another app", for: nil)
    one.coordinator.carryParcels()
    await one.settle()
    await one.settle()
    let left = one.scratch.paths.appGroupSystem?.appending(path: "Parcels").path(percentEncoded: false) ?? ""
    #expect(try FileManager.default.contentsOfDirectory(atPath: left).isEmpty)
    for _ in 0..<2 { await two.settle() }
    #expect(two.received == ["IMG_1.heic"])
    #expect(try Data(contentsOf: two.downloads.appending(path: "IMG_1.heic")) == data)
    #expect(two.notices.count == 2 && two.notices.contains(.file(from: "One", name: "IMG_1.heic")))
    await one.close()
    await two.close()
  }

  @Test("A queued text that was lost and a damaged share are each told to the person who sent them")
  func tellsWhatIsNotSent() async throws {
    let relay = try await LoopbackRelay()
    defer { relay.stop() }
    let (one, two) = try await Self.pair(relay)
    let profile = try #require(one.coordinator.view?.profiles.first).syncId
    let parcel = ParcelToSend(profileSyncId: profile, to: [two.id], what: .text(text: "Bring milk"), handedOver: nil)
    #expect(try await one.coordinator.session?.send(parcel) == nil)
    let texts = one.scratch.paths.sync.appending(path: "Drops/Texts")
    for text in try FileManager.default.contentsOfDirectory(at: texts, includingPropertiesForKeys: nil) {
      try FileManager.default.removeItem(at: text)
    }
    let parcels = try #require(one.scratch.paths.appGroupSystem).appending(path: "Parcels")
    try ParcelHandover(directory: one.scratch.paths.appGroupSystem).leave(text: "Bring bread", for: nil)
    for parcel in try FileManager.default.contentsOfDirectory(at: parcels, includingPropertiesForKeys: nil) {
      try FileManager.default.removeItem(at: parcel.appending(path: "content"))
    }
    let next = await one.again("One")
    for _ in 0..<2 { await next.settle() }
    let lost = ParcelNotice.notSent(name: nil, why: DropCopy.text(.textLost))
    let damaged = ParcelNotice.notSent(name: "", why: DropCopy.text(.unreadable))
    #expect(next.notices.count == 2 && Set(next.notices) == [lost, damaged])
    for _ in 0..<2 { await two.settle() }
    #expect(two.notices.isEmpty)
    await next.close()
    await two.close()
  }

  @Test("A file stopped halfway goes on from there, and one the relay lost says so")
  func goesOn() async throws {
    let relay = try await LoopbackRelay()
    defer { relay.stop() }
    let (one, two) = try await Self.pair(relay)
    let place = try Self.place(two, in: one.coordinator.sendOffer)
    let (file, data) = try Self.file(2_500_000, in: one.scratch)
    relay.answer { asked in asked.method == "PUT" && asked.target.hasSuffix("/1") && asked.target.contains("/drop/") ? .refusal(503, "busy") : nil }
    #expect(await one.coordinator.share(.file(file, name: "report.bin"), to: place) == nil)
    await one.settle()
    #expect(one.coordinator.parcelItems.map(\.stage) == [.moving(0.5)])
    try FileManager.default.removeItem(at: file)
    let next = await one.again("One")
    let uploads = { relay.asked.filter { $0.method == "PUT" && $0.target.contains("/drop/") && $0.target.hasSuffix("/0") }.count }
    let before = uploads()
    relay.answer(instead: nil)
    await next.settle()
    await next.settle()
    #expect(uploads() == before, "the first part isn't sent again")
    for _ in 0..<2 { await two.settle() }
    #expect(try Data(contentsOf: two.downloads.appending(path: "report.bin")) == data)

    let (other, _) = try Self.file(1_000, in: next.scratch, name: "lost.bin")
    #expect(await next.coordinator.share(.file(other, name: "lost.bin"), to: place) == nil)
    await next.settle()
    relay.answer { asked in asked.method == "GET" && asked.target.contains("/drop/") ? .refusal(404, "none") : nil }
    await two.settle()
    #expect(two.received == ["report.bin"])
    #expect(two.notices.last == .notReceived(from: "One", name: "lost.bin", why: DropCopy.text(.lost)))
    await next.close()
    await two.close()
  }

  final class Network: NetworkWatching {
    var isBack: () -> Void = {}
    func watch(_ isBack: @escaping () -> Void) { self.isBack = isBack }
  }

  nonisolated final class Gate: Sendable {
    private let state = Mutex(false)
    private let semaphore = DispatchSemaphore(value: 0)
    var isOpen: Bool { state.withLock { $0 } }
    func open() {
      state.withLock { $0 = true }
      semaphore.signal()
    }
    func pass() {
      guard !isOpen else { return }
      semaphore.wait()
      semaphore.signal()
    }
  }

  @Test("A file that failed waits its turn, and goes at once when the person asks or the network is back")
  func pauses() async throws {
    let relay = try await LoopbackRelay()
    defer { relay.stop() }
    let (one, two) = try await Self.pair(relay)
    let network = Network()
    one.coordinator.network = network
    one.coordinator.sceneBecameActive()
    await one.settle()
    let uploads = { relay.asked.filter { $0.method == "PUT" && $0.target.contains("/drop/") }.count }
    relay.answer { $0.method == "PUT" && $0.target.contains("/drop/") ? .refusal(503, "busy") : nil }
    let (file, _) = try Self.file(1_000, in: one.scratch)
    #expect(await one.coordinator.share(.file(file, name: "report.bin"), to: try Self.place(two, in: one.coordinator.sendOffer)) == nil)
    await one.settle()
    let once = uploads()
    try #require(once > 0)
    for _ in 0..<3 { await one.settle() }
    #expect(uploads() == once, "a sync alone doesn't start the upload again")
    network.isBack()
    await one.settle()
    #expect(uploads() == 2 * once)
    await one.coordinator.syncAsAsked()
    await one.settle()
    #expect(uploads() == 3 * once)
    relay.answer(instead: nil)
    await one.settle()
    #expect(uploads() == 3 * once && one.coordinator.parcelItems.map(\.stage) == [.moving(0)])
    await one.coordinator.syncAsAsked()
    await one.settle()
    #expect(one.notices == [.sent(name: "report.bin", to: ["Two"])])
    await one.close()
    await two.close()
  }

  @Test("Only a network that comes back or changes is news")
  func networkIsBack() {
    var change = NetworkChange()
    let states = [(true, "en0"), (true, "en0"), (false, nil), (false, "en0"), (true, "en0"), (true, "pdp_ip0")]
    let news = states.map { change.isBack(NetworkState(isReachable: $0.0, interface: $0.1)) }
    #expect(news == [false, false, false, false, true, true])
  }

  @Test("A tapped text shows while the first sync after a launch still runs")
  func showsBeforeTheSync() async throws {
    let relay = try await LoopbackRelay()
    defer { relay.stop() }
    let (one, two) = try await Self.pair(relay)
    #expect(await one.coordinator.share(.text("Bring milk"), to: try Self.place(two, in: one.coordinator.sendOffer)) == nil)
    await one.settle()
    for _ in 0..<2 { await two.settle() }
    let key = try #require(two.coordinator.parcelItems.first?.id)
    await two.die()
    let gate = Gate()
    relay.answer { _ in
      gate.pass()
      return nil
    }
    let opened = Task {
      try? await Task.sleep(for: .seconds(8))
      gate.open()
    }
    let next = await Phone(in: two.scratch, items: two.items, name: "Two")
    let text = await next.coordinator.receivedText(key)
    #expect(text?.text == "Bring milk" && text?.from == "One")
    #expect(!gate.isOpen, "the text doesn't wait for the relay")
    opened.cancel()
    gate.open()
    #expect(await next.coordinator.receivedText("drop:unknown") == nil)
    await next.coordinator.start()
    await one.close()
    await next.close()
  }

  @Test("Showing a tapped text closes what was open, never what is opened while it is looked up")
  func dismissesOnlyWhatWasOpen() async {
    let model = AppModel(core: PreviewCoreServices())
    model.send(.present(.library(.downloads)))
    let notice = await LiveNotifications.open(text: "drop:a", in: model) {
      #expect(!model.shell.isPresenting)
      model.send(.present(.settings(page: "sync")))
      return (from: "Mac", text: "Bring milk")
    }
    #expect(notice == .text(key: "drop:a", from: "Mac", text: "Bring milk"))
    #expect(model.shell.sheet == .settings(page: "sync"))
    #expect(await LiveNotifications.open(text: "drop:a", in: model) { nil } == nil)
  }

  @Test("A text queued before the first sync ends goes out after the app is left")
  func sendsAfterLeaving() async throws {
    let relay = try await LoopbackRelay()
    defer { relay.stop() }
    let (one, two) = try await Self.pair(relay)
    let handover = ParcelHandover(directory: one.scratch.paths.appGroupSystem)
    await one.die()
    try handover.leave(text: "Bring milk", for: [two.id])
    let gate = Gate()
    relay.answer { _ in
      gate.pass()
      return nil
    }
    let next = await Phone(in: one.scratch, items: one.items, name: "One")
    let work = ClearOnLeavingTests.HeldWork()
    next.coordinator.background = work
    next.coordinator.sceneBecameActive()
    let starting = Task { await next.coordinator.start() }
    while !next.coordinator.isStarting { await Task.yield() }
    next.coordinator.sceneEnteredBackground()
    #expect(work.work.count == 1)
    gate.open()
    await work.finish()
    await starting.value
    #expect(try await next.coordinator.session?.hasParcelsToSend() == false)
    for _ in 0..<2 { await two.settle() }
    #expect(two.notices == [.text(key: two.coordinator.parcelItems.first?.id ?? "", from: "One", text: "Bring milk")])
    await next.close()
    await two.close()
  }

  @Test("Turning sync off without a connection deletes what waits, and nothing else ever does")
  func turnsOffOffline() async throws {
    let relay = try await LoopbackRelay()
    defer { relay.stop() }
    let (one, two) = try await Self.pair(relay)
    let group = try #require(one.scratch.paths.appGroupSystem)
    let kept = {
      [one.scratch.paths.sync.appending(path: "Drops"), group.appending(path: "Parcels")].map { FileManager.default.fileExists(atPath: $0.path(percentEncoded: false)) }
    }
    let leave = { try ParcelHandover(directory: group).leave(text: "Bring bread", for: [two.id]) }
    relay.answer { _ in .refusal(503, "busy") }
    let (file, _) = try Self.file(1_000, in: one.scratch)
    #expect(await one.coordinator.share(.file(file, name: "report.bin"), to: try Self.place(two, in: one.coordinator.sendOffer)) == nil)
    await one.settle()
    try leave()
    #expect(kept() == [true, true])

    await one.die()
    let unpaired = await Phone(in: one.scratch, items: SyncSecretsTests.Items(), name: "One")
    await unpaired.coordinator.start()
    #expect(unpaired.coordinator.session == nil && kept() == [true, true], "a lost key deletes nothing")
    await unpaired.die()

    let pairing = one.scratch.paths.sync.appending(path: "pairing.json")
    let aside = pairing.appendingPathExtension("aside")
    try FileManager.default.moveItem(at: pairing, to: aside)
    let forgetful = await Phone(in: one.scratch, items: one.items, name: "One")
    await forgetful.coordinator.start()
    #expect(forgetful.coordinator.session == nil && kept() == [true, true], "a missing file isn’t the person turning sync off")
    await forgetful.die()
    try FileManager.default.moveItem(at: aside, to: pairing)

    let next = await Phone(in: one.scratch, items: one.items, name: "One")
    await next.coordinator.start()
    #expect(kept() == [true, true])
    #expect(await next.coordinator.stop())
    #expect(kept() == [false, false] && next.coordinator.parcelItems.isEmpty)
    #expect(SyncStopping.load(directory: one.scratch.paths.sync)?.pending != nil, "the relay hears about it later")

    try leave()
    let later = await next.again("One")
    #expect(kept() == [false, false], "what was left while sync was being turned off goes too")
    await later.close()
    await two.close()
  }

  @Test("A notice is posted when the app is away or covered, and shown on the page otherwise")
  func splitsNotices() {
    let notices: [ParcelNotice] = [.text(key: "drop:a", from: "Mac", text: "Bring milk"), .sent(name: "a.pdf", to: ["Mac"])]
    let split = { (isActive: Bool, isCovered: Bool, canPost: Bool) in
      let split = LiveNotifications.split(notices, isActive: isActive, isCovered: isCovered, canPost: canPost)
      return [split.posted.map(\.title), split.shown.map(\.title)]
    }
    let (text, sent) = (notices[0].title, notices[1].title)
    #expect(split(false, false, true) == [[text], []])
    #expect(split(true, false, true) == [[], [text, sent]])
    #expect(split(true, true, true) == [[text], [sent]])
    #expect(split(true, true, false) == [[], [text, sent]], "without permission the page is the only place")
  }

  @Test("Without a relay a file is refused in words and nothing is kept")
  func needsRelay() async throws {
    let phone = try await ScheduledPagesTests.Phone.connected()
    let (file, _) = try Self.file(100, in: phone.scratch)
    let place = OpenPlace(label: OpenPlace.everywhere.label, to: nil)
    let problem = await phone.coordinator.share(.file(file, name: "a.bin"), to: place)
    #expect(problem == DropCopy.text(.needsRelay) || problem == DropCopy.text(.noDevice))
    #expect(phone.coordinator.parcelItems.isEmpty)
    await phone.close()
  }

  @Test("The relay is asked to delete with the right method")
  func asksToDelete() {
    let request = RelayRequest(method: .delete, url: "http://127.0.0.1:1/v1/drop/a", token: "t", device: nil, body: nil, mostBytes: 10, waitMs: 1_000)
    #expect(RelayConnection.urlRequest(request)?.httpMethod == "DELETE")
  }
}
