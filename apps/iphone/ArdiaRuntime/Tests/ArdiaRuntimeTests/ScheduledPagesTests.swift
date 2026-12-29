import ArdiaCoreKit
import ArdiaDesign
import ArdiaShell
import ArdiaSystem
import Foundation
import Testing
@testable import ArdiaRuntime

@Suite("Scheduled pages on this iPhone", .timeLimit(.minutes(3)))
struct ScheduledPagesTests {
  nonisolated struct Manifest: Decodable {
    let entropy: String
    let chainTag: String
  }

  static let profile = "profileoneaaaaaaaaaaaaaaaa"
  static let day: TimeInterval = 24 * 60 * 60

  static func fixture() throws -> (chain: URL, entropy: Data) {
    let vectors = try #require(Bundle.module.url(forResource: "ts-folder", withExtension: nil)).resolvingSymlinksInPath()
    let manifest = try JSONDecoder().decode(Manifest.self, from: Data(contentsOf: vectors.appending(path: "manifest.json")))
    let digits = Array(manifest.entropy)
    let entropy = Data(stride(from: 0, to: digits.count, by: 2).compactMap { UInt8(String(digits[$0...$0 + 1]), radix: 16) })
    return (vectors.appending(path: manifest.chainTag), entropy)
  }

  final class Phone {
    let scratch: Scratch
    let items: SyncSecretsTests.Items
    let runtime: CoreRuntime
    let coordinator: SyncCoordinator
    var now = Date.now
    var plans: [ScheduledNotices] = []
    var toasts: [[String]] = []

    init(in scratch: Scratch, items: SyncSecretsTests.Items) async {
      self.scratch = scratch
      self.items = items
      (runtime, _) = await scratch.openRuntime()
      let secrets = SyncSecrets(items: items, keys: SyncSecretsTests.Keys(), materialOf: { try syncMaterialOf(entropy: $0) })
      coordinator = SyncCoordinator(runtime: runtime, paths: scratch.paths, deviceName: "iPhone", secrets: secrets)
      coordinator.clock = { [weak self] in self?.now ?? .now }
      coordinator.onScheduled = { [weak self] in self?.plans.append($0) }
      coordinator.onOpenedScheduled = { [weak self] in self?.toasts.append($0) }
    }

    static func connected() async throws -> Phone {
      let fixture = try ScheduledPagesTests.fixture()
      let phone = await Phone(in: try Scratch(), items: SyncSecretsTests.Items())
      let folder = phone.scratch.root.appending(path: "Gaz Sync", directoryHint: .isDirectory)
      try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
      try FileManager.default.copyItem(at: fixture.chain, to: folder.appending(path: fixture.chain.lastPathComponent))
      try #require(phone.coordinator.usePhrase(try syncPhraseOf(entropy: fixture.entropy)))
      try #require(await phone.coordinator.useFolder(folder))
      return phone
    }

    func again() async -> Phone {
      await die()
      let next = await Phone(in: scratch, items: items)
      next.now = now
      await next.coordinator.start()
      return next
    }

    func die() async {
      coordinator.cancelCycle()
      coordinator.sceneEnteredBackground()
      try? await coordinator.session?.retire()
      await runtime.close()
    }

    func close() async {
      await die()
      scratch.remove()
    }

    func schedule(_ url: String = "https://docs.example/a", in wait: TimeInterval, on place: OpenPlace? = nil, key: String? = nil) async throws -> PageToOpenLater {
      let here = OpenPlace(label: OpenPlace.hereLabel, to: [try #require(coordinator.pairing).deviceId])
      let page = PageToOpenLater(
        key: key, profile: ScheduledPagesTests.profile, url: url, title: "Docs", opens: WallTime(now.addingTimeInterval(wait)), place: place ?? here)
      try #require(await coordinator.schedule(page))
      return try #require(coordinator.pagesToOpenLater.first { $0.url == url })
    }

    func inFront() async {
      coordinator.sceneBecameActive()
      await coordinator.keepSchedule()
    }

    var scheduledTabs: [Tab] {
      runtime.client?.tabs.snapshot().open.filter { $0.receivedKey?.hasPrefix("sched:") == true } ?? []
    }
  }

  @Test("A page waits, opens once in front when it's time, and never again after a restart")
  func opensOnce() async throws {
    var phone = try await Phone.connected()
    _ = try await phone.schedule(in: Self.day)
    #expect(phone.plans.last?.waiting.map(\.url) == ["https://docs.example/a"])
    await phone.inFront()
    #expect(phone.scheduledTabs.isEmpty && phone.toasts.isEmpty)

    phone.now += Self.day + 60
    await phone.coordinator.keepSchedule()
    let tab = try #require(phone.scheduledTabs.first)
    #expect(phone.scheduledTabs.count == 1 && phone.runtime.client?.tabs.snapshot().selectedId != tab.id)
    #expect(phone.toasts == [[try #require(tab.receivedKey)]])
    #expect(phone.plans.last == ScheduledNotices())
    #expect(phone.coordinator.pagesToOpenLater.isEmpty)

    try phone.runtime.applyMobile(.close(id: tab.id))
    await phone.coordinator.keepSchedule()
    phone = await phone.again()
    await phone.inFront()
    #expect(phone.scheduledTabs.isEmpty && phone.toasts.isEmpty)
    await phone.close()
  }

  @Test("A page for another device waits in the list and never opens or notifies here")
  func leavesOthersAlone() async throws {
    let phone = try await Phone.connected()
    let mac = try #require(phone.coordinator.view?.devices.first { !$0.isCurrent })
    let page = try await phone.schedule(in: Self.day, on: OpenPlace(label: mac.name, to: [mac.id]))
    #expect(page.place == OpenPlace(label: mac.name, to: [mac.id]))
    #expect(phone.plans.last == ScheduledNotices())
    phone.now += Self.day + 60
    await phone.inFront()
    #expect(phone.scheduledTabs.isEmpty)
    await phone.close()
  }

  @Test("In the background a page only notifies, once, and a page learned late does too")
  func notifiesInBackground() async throws {
    let phone = try await Phone.connected()
    _ = try await phone.schedule(in: Self.day)
    phone.now += Self.day + 60
    await phone.coordinator.keepSchedule()
    #expect(phone.scheduledTabs.isEmpty)
    let told = try #require(phone.plans.last)
    #expect(told.waiting.isEmpty && told.late.isEmpty && told.unanswered.count == 1)

    var ledger = try InboxLedger.load(phone.scratch.paths.inboxLedger)
    #expect(told.unanswered.allSatisfy { ledger.contains(InboxLedger.notice($0)) })
    ledger = InboxLedger()
    #expect(ledger.save(to: phone.scratch.paths.inboxLedger))
    await phone.coordinator.keepSchedule()
    #expect(phone.plans.last?.late.map(\.url) == ["https://docs.example/a"])
    await phone.coordinator.keepSchedule()
    #expect(phone.plans.last?.late == [] && phone.plans.last?.unanswered == told.unanswered)

    await phone.inFront()
    #expect(phone.scheduledTabs.count == 1)
    await phone.close()
  }

  @Test("In front a page's notification shows unless the page opens by itself")
  func showsWhatDoesNotOpen() async throws {
    let phone = try await Phone.connected()
    _ = try await phone.schedule(in: Self.day)
    let notice = try #require(phone.plans.last?.waiting.first)
    let draft = try #require(SystemNotices.scheduled(notice))
    let isShown = { (coordinator: SyncCoordinator) in
      await LiveNotifications.isShown(category: draft.category.rawValue, info: draft.info) { await coordinator.opensByItself($0) }
    }
    await phone.inFront()
    #expect(await isShown(phone.coordinator), "nothing has opened yet")
    phone.now += Self.day + 60
    #expect(await !isShown(phone.coordinator))
    #expect(phone.scheduledTabs.count == 1)
    #expect(await !isShown(phone.coordinator) && phone.scheduledTabs.count == 1)
    await phone.die()

    let locked = await Phone(in: phone.scratch, items: SyncSecretsTests.Items())
    locked.now = phone.now
    await locked.coordinator.start()
    await locked.inFront()
    #expect(locked.coordinator.session == nil)
    #expect(await isShown(locked.coordinator), "without a session no page opens")
    for category in NotificationDraft.Category.allCases where category != .scheduled {
      #expect(await LiveNotifications.isShown(category: category.rawValue, info: draft.info) { _ in true })
    }
    await locked.close()
  }

  @Test("A tap opens the page in front, and coming back to the front opens nothing more")
  func opensFromTap() async throws {
    let phone = try await Phone.connected()
    _ = try await phone.schedule(in: Self.day)
    let notice = try #require(phone.plans.last?.waiting.first)
    phone.now += Self.day + 60
    let tap = ScheduledTap(opening: notice.opening, url: notice.url, spaceID: notice.spaceID)
    let opened = try #require(await phone.coordinator.openScheduled(tap))
    #expect(phone.runtime.client?.tabs.snapshot().selectedId == opened)
    #expect(await phone.coordinator.openScheduled(tap) == opened)
    await phone.inFront()
    #expect(phone.scheduledTabs.map(\.id) == [opened] && phone.toasts.isEmpty)
    #expect(phone.plans.last?.unanswered == [])
    try phone.runtime.applyMobile(.close(id: opened))
    #expect(await phone.coordinator.openScheduled(tap) != nil)
    #expect(await phone.coordinator.openScheduled(ScheduledTap(opening: notice.opening + "x", url: "javascript:alert(1)", spaceID: nil)) == nil)
    await phone.close()
  }

  @Test("An edit moves the notification and opens again, and a cancel takes it away")
  func editsAndCancels() async throws {
    let phone = try await Phone.connected()
    let page = try await phone.schedule(in: Self.day)
    let first = try #require(phone.plans.last?.waiting.first)
    await phone.inFront()
    phone.now += Self.day + 60
    await phone.coordinator.keepSchedule()
    #expect(phone.scheduledTabs.count == 1)

    let kept = try await phone.schedule(in: Self.day)
    let moved = try await phone.schedule(in: 2 * Self.day, key: kept.key)
    #expect(moved.key == kept.key && moved.key != page.key)
    let second = try #require(phone.plans.last?.waiting.first)
    #expect(phone.plans.last?.waiting.count == 1 && second.opening != first.opening && second.opens == moved.opens)
    #expect(await phone.coordinator.cancelScheduled(moved))
    #expect(phone.plans.last == ScheduledNotices() && phone.coordinator.pagesToOpenLater.isEmpty)
    phone.now += 3 * Self.day
    await phone.coordinator.keepSchedule()
    #expect(phone.scheduledTabs.count == 1)
    var past = moved
    past.opens = WallTime(phone.now.addingTimeInterval(-60))
    #expect(await !phone.coordinator.schedule(past))
    await phone.close()
  }

  @Test("A page a day late is let go")
  func letsLatePagesGo() async throws {
    let phone = try await Phone.connected()
    _ = try await phone.schedule(in: Self.day)
    phone.now += 2 * Self.day + 120
    await phone.inFront()
    #expect(phone.scheduledTabs.isEmpty && phone.toasts.isEmpty && phone.coordinator.pagesToOpenLater.isEmpty)
    await phone.close()
  }

  @Test("An app that dies before the page is saved, before it's remembered or before it's answered opens it once", arguments: 0..<3)
  func survivesDying(step: Int) async throws {
    var phone = try await Phone.connected()
    _ = try await phone.schedule(in: Self.day)
    let paths = phone.scratch.paths
    let root = phone.scratch.root
    let files = FileManager.default
    let copy = { (from: URL, to: URL) in
      if files.fileExists(atPath: to.path(percentEncoded: false)) { try files.removeItem(at: to) }
      try files.copyItem(at: from, to: to)
    }
    await phone.die()
    try copy(paths.data, root.appending(path: "data-before"))
    try copy(paths.sync, root.appending(path: "sync-before"))
    let now = phone.now + Self.day + 60
    let open = { () async -> Phone in
      let next = await Phone(in: phone.scratch, items: phone.items)
      next.now = now
      await next.coordinator.start()
      await next.inFront()
      return next
    }
    phone = await open()
    let tab = try #require(phone.scheduledTabs.first)
    if step == 2 { try phone.runtime.applyMobile(.close(id: tab.id)) }
    try await phone.runtime.checkpoint()
    await phone.die()

    try copy(paths.inboxLedger, root.appending(path: "ledger-after"))
    try copy(root.appending(path: "sync-before"), paths.sync)
    if step == 0 { try copy(root.appending(path: "data-before"), paths.data) }
    if step == 2 { try copy(root.appending(path: "ledger-after"), paths.inboxLedger) }

    phone = await open()
    await phone.coordinator.keepSchedule()
    #expect(phone.scheduledTabs.count == (step == 2 ? 0 : 1))
    #expect(phone.toasts.count == (step == 0 ? 1 : 0))
    #expect(phone.plans.last?.unanswered == [])
    await phone.close()
  }

  @Test("Stopping sync takes every notification away")
  func stops() async throws {
    let phone = try await Phone.connected()
    _ = try await phone.schedule(in: Self.day)
    #expect(phone.plans.last?.waiting.count == 1)
    #expect(await phone.coordinator.stop())
    #expect(phone.plans.last == ScheduledNotices() && phone.coordinator.openLater == nil)
    await phone.close()
  }
}
