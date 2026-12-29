import Foundation

nonisolated public enum NotificationAccess: Hashable, Sendable {
  case notAsked
  case allowed
  case denied
}

nonisolated public enum NotificationKind: String, CaseIterable, Hashable, Sendable, Identifiable {
  case downloads
  case macTabs
  case scheduled
  case received

  public var id: String { rawValue }

  public var title: String {
    switch self {
    case .downloads: String(localized: "Downloads")
    case .macTabs: String(localized: "Tabs From Your Mac")
    case .scheduled: String(localized: "Scheduled Pages")
    case .received: String(localized: "Texts and Files")
    }
  }
}

nonisolated public struct NotificationsState: Hashable, Sendable {
  public var access: NotificationAccess
  public var downloads: Bool
  public var macTabs: Bool
  public var scheduled: Bool
  public var received: Bool

  public init(access: NotificationAccess = .notAsked, downloads: Bool = true, macTabs: Bool = true, scheduled: Bool = true, received: Bool = true) {
    self.access = access
    self.downloads = downloads
    self.macTabs = macTabs
    self.scheduled = scheduled
    self.received = received
  }

  public func isOn(_ kind: NotificationKind) -> Bool {
    switch kind {
    case .downloads: downloads
    case .macTabs: macTabs
    case .scheduled: scheduled
    case .received: received
    }
  }

  public func kinds(_ offers: SettingsOffers) -> [NotificationKind] {
    NotificationKind.allCases.filter { $0 == .downloads || offers.sync }
  }
}
