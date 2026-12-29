import ArdiaDesign
@testable import ArdiaSystem
import Foundation
import Testing
import UserNotifications

struct ScheduledNoticeTests {
  static func notice(_ minute: Int, url: String = "https://docs.example/a", title: String = "Docs") throws -> ScheduledNotice {
    let opens = try #require(WallTime("2030-01-02T0\(minute / 60):" + (minute % 60 < 10 ? "0" : "") + "\(minute % 60)"))
    return ScheduledNotice(opening: "sched:page\(minute)@\(opens)", url: url, title: title, opens: opens, spaceID: "work")
  }

  static func pending(_ draft: NotificationDraft) -> ScheduledNotices.Pending {
    ScheduledNotices.Pending(id: draft.id, body: draft.body, url: draft.info[SystemNotices.urlKey])
  }

  @Test func aNoticeFiresAtTheTimeOnThisIPhonesClock() throws {
    let notice = try Self.notice(65)
    let request = try #require(SystemNotices.scheduled(notice)).request()
    let trigger = try #require(request.trigger as? UNCalendarNotificationTrigger)
    #expect(!trigger.repeats)
    #expect(trigger.nextTriggerDate() == notice.opens.date())
    #expect(request.content.body == "Docs" && request.content.categoryIdentifier == NotificationDraft.Category.scheduled.rawValue)
    #expect(try #require(SystemNotices.scheduled(notice, isLate: true)).request().trigger == nil)
    let bare = try #require(SystemNotices.scheduled(try Self.notice(1, title: "")))
    #expect(bare.body == "docs.example")
    #expect(SystemNotices.scheduled(try Self.notice(1, url: "javascript:alert(1)")) == nil)
  }

  @Test func onlyTheNearestPagesWaitWithTheSystem() throws {
    let all = try (0..<120).reversed().map { try Self.notice($0) }
    let changes = ScheduledNotices(waiting: all).changes(pending: [], delivered: [], isOn: true)
    #expect(changes.add.count == ScheduledNotices.most && ScheduledNotices.most < 64)
    let nearest = try (0..<ScheduledNotices.most).map { SystemNotices.scheduledID(try Self.notice($0).opening) }
    #expect(changes.add.map(\.id) == nearest)
  }

  @Test func whatIsAlreadyThereStaysAndWhatIsGoneOrChangedGoes() throws {
    let kept = try Self.notice(1)
    let retitled = try Self.notice(2, title: "New Title")
    let canceled = try Self.notice(3)
    let pending = try [kept, try Self.notice(2), canceled].map { Self.pending(try #require(SystemNotices.scheduled($0))) }
    let changes = ScheduledNotices(waiting: [kept, retitled]).changes(pending: pending, delivered: [], isOn: true)
    #expect(changes.add.map(\.body) == ["New Title"])
    #expect(changes.removePending == [SystemNotices.scheduledID(canceled.opening)])
    #expect(changes.removeDelivered.isEmpty)
  }

  @Test func aShownNoticeStaysUntilItsPageIsAnswered() throws {
    let (due, done) = (try Self.notice(1), try Self.notice(2))
    let ids = [due, done].map { SystemNotices.scheduledID($0.opening) }
    let changes = ScheduledNotices(unanswered: [due.opening]).changes(pending: [], delivered: ids, isOn: true)
    #expect(changes.removeDelivered == [ids[1]] && changes.add.isEmpty)
    let late = ScheduledNotices(late: [due], unanswered: [due.opening]).changes(pending: [], delivered: [], isOn: true)
    #expect(late.add.map(\.id) == [ids[0]] && late.add.allSatisfy { $0.opens == nil })
  }

  @Test func turnedOffNothingWaitsOrShows() throws {
    let notice = try Self.notice(1)
    let pending = [Self.pending(try #require(SystemNotices.scheduled(notice)))]
    let changes = ScheduledNotices(waiting: [notice], late: [notice], unanswered: [notice.opening]).changes(pending: pending, delivered: [], isOn: false)
    #expect(changes.add.isEmpty && changes.removePending == pending.map(\.id))
  }

  @Test func everyMixOfStatesEndsWithWhatIsWanted() throws {
    let all = try (0..<4).map { try Self.notice($0) }
    let drafts = try all.map { try #require(SystemNotices.scheduled($0)) }
    for waitingBits in 0..<16 {
      for pendingBits in 0..<16 {
        for isOn in [true, false] {
          let waiting = all.indices.filter { waitingBits & (1 << $0) != 0 }
          let pending = all.indices.filter { pendingBits & (1 << $0) != 0 }
          let changes = ScheduledNotices(waiting: waiting.map { all[$0] })
            .changes(pending: pending.map { Self.pending(drafts[$0]) }, delivered: [], isOn: isOn)
          let end = Set(pending.map { drafts[$0].id }).subtracting(changes.removePending).union(changes.add.map(\.id))
          #expect(end == Set(isOn ? waiting.map { drafts[$0].id } : []))
          #expect(changes.add.allSatisfy { draft in !pending.contains { drafts[$0].id == draft.id } })
        }
      }
    }
  }

  @Test func aTapCarriesThePageAndRefusesAForgedOne() throws {
    let notice = try Self.notice(1)
    let content = try #require(SystemNotices.scheduled(notice)).content()
    let info = NotificationResponse.strings(content.userInfo)
    let category = NotificationDraft.Category.scheduled.rawValue
    let tap = NotificationResponse.openScheduled(ScheduledTap(opening: notice.opening, url: notice.url, spaceID: "work"))
    #expect(NotificationResponse.parse(action: NotificationResponse.defaultAction, category: category, info: info) == tap)
    #expect(NotificationResponse.parse(action: SystemNotices.openAction, category: category, info: info) == tap)
    #expect(NotificationResponse.parse(action: "delete", category: category, info: info) == nil)
    for (key, value) in [
      (SystemNotices.urlKey, "javascript:alert(1)"), (SystemNotices.urlKey, "file:///etc/passwd"), (SystemNotices.scheduledKey, "tab:1"),
      (SystemNotices.scheduledKey, "sched:a@tomorrow"), (SystemNotices.scheduledKey, "sched:" + String(repeating: "a", count: 300) + "@2030-01-02T00:01"),
    ] {
      var forged = info
      forged[key] = value
      #expect(NotificationResponse.parse(action: NotificationResponse.defaultAction, category: category, info: forged) == nil, "\(value)")
    }
  }
}
