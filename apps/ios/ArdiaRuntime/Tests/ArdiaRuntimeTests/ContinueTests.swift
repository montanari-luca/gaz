import ArdiaCoreKit
import ArdiaShell
import Foundation
import Testing
@testable import ArdiaRuntime

@Suite("Continue the page used last on another device", .timeLimit(.minutes(3)))
struct ContinueTests {
  typealias Phone = ParcelsTests.Phone

  static func offer(_ phone: Phone, after minutes: Double = 0) -> [String]? {
    phone.coordinator.pageToContinue(at: .now.addingTimeInterval(minutes * 60)).map { [$0.device, String($0.url.dropFirst(21)), $0.tabID ?? ""] }
  }

  static func behind(_ path: String, on phone: Phone) throws {
    let request = OpenRequest(
      url: "https://example.test/\(path)", title: path, origin: .sent, isPrivate: false, after: nil, selecting: false, spaceId: nil,
      received: nil, pinnedKey: nil)
    try phone.runtime.applyMobile(.open(request: request), nowMs: Date().unixMilliseconds + 5000)
  }

  static func turn(_ isOn: Bool, on phone: Phone) throws {
    try #require(phone.runtime.client).settings.set(key: .continueFromDevices, value: .bool(isOn))
  }

  @Test("The page in front is offered on the other iPhone for 15 minutes, never one opened behind it")
  func offersThePageInFront() async throws {
    let relay = try await LoopbackRelay()
    defer { relay.stop() }
    let (one, two) = try await ParcelsTests.pair(relay)
    _ = try DeviceTabsTests.open("shown", on: two)
    try Self.behind("behind", on: two)
    await DeviceTabsTests.settle([two, one])
    #expect(Self.offer(one) == nil, "an iPhone that was never in front wasn't used")
    two.coordinator.sceneBecameActive()
    await DeviceTabsTests.settle([two, one])
    #expect(Self.offer(one) == ["Two", "shown", ""])
    #expect(one.coordinator.pageToContinue(at: .now)?.isPhone == true)
    #expect(Self.offer(one, after: 14) == ["Two", "shown", ""])
    #expect(Self.offer(one, after: 16) == nil)
    #expect(await LiveOmnibox(runtime: one.runtime).idle(limit: 5).continued?.url == "https://example.test/shown")
    #expect(Self.offer(two) == nil, "an iPhone isn't offered its own page")

    let here = try DeviceTabsTests.open("shown", on: one)
    #expect(Self.offer(one) == nil, "the page was used here since")
    try one.runtime.applyMobile(.close(id: here))
    #expect(Self.offer(one) == ["Two", "shown", ""])
    await one.close()
    await two.close()
  }

  @Test("A private page is never told, and the page used before it isn't told as used again")
  func keepsPrivatePagesPrivate() async throws {
    let relay = try await LoopbackRelay()
    defer { relay.stop() }
    let (one, two) = try await ParcelsTests.pair(relay)
    _ = try DeviceTabsTests.open("secret", on: two, isPrivate: true)
    try Self.behind("plain", on: two)
    two.coordinator.sceneBecameActive()
    await DeviceTabsTests.settle([two, one])
    #expect(two.coordinator.usedAt.isEmpty)
    #expect(Self.offer(one) == nil)
    #expect(one.coordinator.view?.profiles.flatMap(\.deviceTabs).flatMap(\.tabs).contains { $0.url.hasSuffix("/secret") } == false)
    await one.close()
    await two.close()
  }

  @Test("The switch stops telling and offering, follows the computers until it is changed here, and a restart keeps the offer")
  func hasASwitch() async throws {
    let relay = try await LoopbackRelay()
    defer { relay.stop() }
    let (one, first) = try await ParcelsTests.pair(relay)
    _ = try DeviceTabsTests.open("shown", on: first)
    first.coordinator.sceneBecameActive()
    await DeviceTabsTests.settle([first, one])
    #expect(Self.offer(one) != nil)
    try Self.turn(false, on: one)
    #expect(Self.offer(one) == nil)
    try Self.turn(true, on: one)

    let two = await first.again("Two")
    await DeviceTabsTests.settle([two, one])
    #expect(Self.offer(one) == ["Two", "shown", ""], "a launch in the background takes nothing back")
    try Self.turn(false, on: two)
    await DeviceTabsTests.settle([two, one])
    #expect(Self.offer(one) == nil)
    #expect(one.coordinator.view?.profiles.flatMap(\.deviceTabs).contains { $0.usedAt != nil } == false)

    for (here, computers, expected) in [(nil, nil, true), (nil, false, false), (true, false, true), (false, true, false)] as [(Bool?, Bool?, Bool)] {
      #expect(ArdiaShell.PageToContinue.isOffered(here: here, computers: computers) == expected)
    }
    await one.close()
    await two.close()
  }
}
