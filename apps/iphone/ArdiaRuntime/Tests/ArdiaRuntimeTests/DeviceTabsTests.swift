import ArdiaCoreKit
import ArdiaShell
import Foundation
import Testing
@testable import ArdiaRuntime

@Suite("Tabs open on another device", .timeLimit(.minutes(3)))
struct DeviceTabsTests {
  final class Heard {
    var notices: [TabNotice] = []
    var stays: [String: TabStay] = [:]
    var looked: [String] = []
  }

  typealias Phone = ParcelsTests.Phone

  static func listen(to phone: Phone) -> Heard {
    let heard = Heard()
    phone.coordinator.onTabNotice = { heard.notices.append($0) }
    phone.coordinator.reasonToKeep = { id in
      heard.looked.append(id)
      return heard.stays[id]
    }
    return heard
  }

  static func open(_ path: String, on phone: Phone, isPrivate: Bool = false) throws -> String {
    let request = OpenRequest(
      url: "https://example.test/\(path)", title: path, origin: .typed, isPrivate: isPrivate, after: nil, selecting: true, spaceId: nil,
      received: nil, pinnedKey: nil)
    let change = try phone.runtime.applyMobile(.open(request: request))
    return try #require(change.opened).id
  }

  static func urls(_ phone: Phone) -> [String] {
    phone.runtime.tabsSnapshot().tabs.map(\.url).filter { $0.hasPrefix("https://example.test/") }.map { String($0.dropFirst(21)) }.sorted()
  }

  static func settle(_ phones: [Phone], rounds: Int = 2) async {
    for _ in 0..<rounds { for phone in phones { await phone.settle() } }
  }

  static func listed(_ phone: Phone, from other: Phone) throws -> DeviceTabs {
    try #require(phone.coordinator.deviceTabs.first { $0.id == other.id })
  }

  static func page(_ path: String, in device: DeviceTabs) throws -> DeviceTabs.Page {
    try #require(device.pages.first { $0.url.hasSuffix("/" + path) })
  }

  @Test("A tab is closed on the other iPhone, which says so and answers once")
  func closesThere() async throws {
    let relay = try await LoopbackRelay()
    defer { relay.stop() }
    let (one, two) = try await ParcelsTests.pair(relay)
    let (asker, asked) = (Self.listen(to: one), Self.listen(to: two))
    two.coordinator.sceneBecameActive()
    let shut = try Self.open("shut", on: two)
    _ = try Self.open("stays", on: two)
    await Self.settle([two, one])

    let device = try Self.listed(one, from: two)
    #expect(device.name == "Two" && device.isPhone && device.takesRequests && device.note == nil)
    let page = try Self.page("shut", in: device)
    #expect(device.canClose(page))
    await one.coordinator.close(page, on: device)
    #expect(try Self.page("shut", in: Self.listed(one, from: two)).isClosing)
    #expect(Self.urls(two) == ["shut", "stays"], "nothing closes before the other iPhone hears of it")
    await Self.settle([one, two, one])

    #expect(Self.urls(two) == ["stays"])
    #expect(asked.looked == [shut])
    #expect(asked.notices == [.closedHere(1, device: "One")])
    #expect(asker.notices == [.closing(device: "Two", host: "example.test"), .closed(device: "Two")])
    #expect(try Self.listed(one, from: two).pages.map(\.isClosing) == [false])

    _ = try Self.open("shut", on: two)
    await Self.settle([two, one])
    #expect(Self.urls(two) == ["shut", "stays"], "what was asked is done once, even when the page is opened again")
    await one.close()
    await two.close()
  }

  @Test("Tabs that may lose work, are in a call or are private stay open, and the asker hears why")
  func keeps() async throws {
    let relay = try await LoopbackRelay()
    defer { relay.stop() }
    let (one, two) = try await ParcelsTests.pair(relay)
    let (asker, asked) = (Self.listen(to: one), Self.listen(to: two))
    two.coordinator.sceneBecameActive()
    asked.stays = [try Self.open("draft", on: two): .unsaved, try Self.open("call", on: two): .call]
    _ = try Self.open("plain", on: two)
    _ = try Self.open("secret", on: two, isPrivate: true)
    await Self.settle([two, one])
    let device = try Self.listed(one, from: two)
    #expect(device.pages.map(\.title).sorted() == ["call", "draft", "plain"])
    await one.coordinator.bringTabs(from: device)
    await Self.settle([one, two, one])
    #expect(Self.urls(two) == ["call", "draft", "secret"])
    #expect(Self.urls(one) == ["call", "draft", "plain"])
    #expect(asker.notices.first == .brought(3, device: "Two", closesThere: true))
    let last = try #require(asker.notices.last)
    #expect(last.title == "Two Kept 2 Tabs Open")
    #expect(last.detail == "May have unsaved changes · Using the camera, microphone or screen")
    await one.close()
    await two.close()
  }

  @Test("Tabs brought here are on disk before the other iPhone is asked to close them", arguments: [false, true])
  func bringsSafely(dies: Bool) async throws {
    let relay = try await LoopbackRelay()
    defer { relay.stop() }
    let (one, two) = try await ParcelsTests.pair(relay)
    _ = Self.listen(to: one)
    _ = Self.listen(to: two)
    two.coordinator.sceneBecameActive()
    _ = try Self.open("a", on: two)
    _ = try Self.open("b", on: two)
    await Self.settle([two, one])
    await one.coordinator.bringTabs(from: try Self.listed(one, from: two))
    let here = dies ? await one.again("One") : one
    #expect(Self.urls(here) == ["a", "b"])
    await Self.settle([here, two, here])
    #expect(Self.urls(two).isEmpty)
    #expect(Self.urls(here) == ["a", "b"], "each tab comes once")
    await here.close()
    await two.close()
  }

  @Test("An iPhone in the background closes nothing, and does it once it is open again")
  func waitsForTheApp() async throws {
    let relay = try await LoopbackRelay()
    defer { relay.stop() }
    let (one, two) = try await ParcelsTests.pair(relay)
    _ = Self.listen(to: one)
    let asked = Self.listen(to: two)
    _ = try Self.open("a", on: two)
    await Self.settle([two, one])
    let device = try Self.listed(one, from: two)
    await one.coordinator.close(try Self.page("a", in: device), on: device)
    await Self.settle([one, two])
    #expect(Self.urls(two) == ["a"] && asked.looked.isEmpty && asked.notices.isEmpty)
    two.coordinator.sceneBecameActive()
    await Self.settle([two, one])
    #expect(Self.urls(two).isEmpty)
    await one.close()
    await two.close()
  }
}
