import ArdiaDesign
import Foundation

public nonisolated struct ScheduledTap: Hashable, Sendable {
  public var opening: String
  public var url: String
  public var spaceID: String?

  public init(opening: String, url: String, spaceID: String?) {
    self.opening = opening
    self.url = url
    self.spaceID = spaceID
  }
}

public nonisolated struct ScheduledNotice: Hashable, Sendable {
  public var opening: String
  public var url: String
  public var title: String
  public var opens: WallTime
  public var spaceID: String?

  public init(opening: String, url: String, title: String, opens: WallTime, spaceID: String?) {
    self.opening = opening
    self.url = url
    self.title = title
    self.opens = opens
    self.spaceID = spaceID
  }

  static func isOpening(_ id: String) -> Bool {
    guard id.utf8.count <= 200, id.hasPrefix("sched:"), let at = id.lastIndex(of: "@") else { return false }
    return WallTime(String(id[id.index(after: at)...])) != nil
  }
}

public nonisolated struct ScheduledNotices: Hashable, Sendable {
  public static let most = 40

  public var waiting: [ScheduledNotice]
  public var late: [ScheduledNotice]
  public var unanswered: Set<String>

  public init(waiting: [ScheduledNotice] = [], late: [ScheduledNotice] = [], unanswered: Set<String> = []) {
    self.waiting = waiting
    self.late = late
    self.unanswered = unanswered
  }

  public static func nearest(_ waiting: [ScheduledNotice]) -> [ScheduledNotice] {
    Array(waiting.sorted { ($0.opens, $0.opening) < ($1.opens, $1.opening) }.prefix(most))
  }

  public struct Pending: Hashable, Sendable {
    public var id: String
    public var body: String
    public var url: String?

    public init(id: String, body: String, url: String?) {
      self.id = id
      self.body = body
      self.url = url
    }
  }

  public struct Changes: Hashable, Sendable {
    public var add: [NotificationDraft] = []
    public var removePending: [String] = []
    public var removeDelivered: [String] = []
  }

  public func changes(pending: [Pending], delivered: [String], isOn: Bool) -> Changes {
    let wanted = isOn ? Self.nearest(waiting).compactMap { SystemNotices.scheduled($0) } : []
    let known = Dictionary(pending.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
    let ids = Set(wanted.map(\.id))
    let kept = Set(unanswered.map(SystemNotices.scheduledID))
    var changes = Changes()
    changes.add = wanted.filter { draft in
      known[draft.id].map { $0.body != draft.body || $0.url != draft.info[SystemNotices.urlKey] } ?? true
    }
    changes.removePending = pending.map(\.id).filter { !ids.contains($0) && !(isOn && kept.contains($0)) }
    changes.removeDelivered = delivered.filter { !kept.contains($0) }
    if isOn { changes.add += late.compactMap { SystemNotices.scheduled($0, isLate: true) } }
    return changes
  }
}

nonisolated extension SystemNotices {
  public static func scheduledID(_ opening: String) -> String { "scheduled." + opening }

  public static func scheduled(_ notice: ScheduledNotice, isLate: Bool = false) -> NotificationDraft? {
    guard ScheduledNotice.isOpening(notice.opening), notice.url.utf8.count <= LinkRules.longestLink, let url = WebLink.clean(notice.url)
    else { return nil }
    let page = LinkRules.title(notice.title)
    var info = [urlKey: url, scheduledKey: notice.opening]
    info[spaceKey] = notice.spaceID.flatMap(cleanSpace)
    return NotificationDraft(
      id: scheduledID(notice.opening),
      title: String(localized: "Scheduled Page"),
      body: page.isEmpty ? (WebLink.host(of: url) ?? url) : page,
      category: .scheduled,
      thread: scheduledThread,
      isPassive: false,
      filterCriteria: nil,
      info: info,
      opens: isLate ? nil : notice.opens
    )
  }
}
