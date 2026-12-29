import ArdiaCoreKit
import ArdiaShell
import ArdiaSystem
import Foundation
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
