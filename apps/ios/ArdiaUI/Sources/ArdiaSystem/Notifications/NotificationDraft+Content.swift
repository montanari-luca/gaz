import ArdiaDesign
import Foundation
import UserNotifications

extension NotificationDraft {
  public func content() -> UNMutableNotificationContent {
    let content = UNMutableNotificationContent()
    content.title = title
    content.body = body
    content.categoryIdentifier = category.rawValue
    content.threadIdentifier = thread
    content.userInfo = info
    content.interruptionLevel = isPassive ? .passive : .active
    if let filterCriteria { content.filterCriteria = filterCriteria }
    return content
  }

  public func request() -> UNNotificationRequest {
    let trigger = opens.map { UNCalendarNotificationTrigger(dateMatching: $0.components, repeats: false) }
    return UNNotificationRequest(identifier: id, content: content(), trigger: trigger)
  }
}

extension SystemNotices {
  public static func categories() -> Set<UNNotificationCategory> {
    let open = UNNotificationAction(
      identifier: openAction, title: String(localized: "Open"), options: [.foreground], icon: UNNotificationActionIcon(systemImageName: "arrow.up.forward.app"))
    let files = UNNotificationAction(
      identifier: filesAction, title: String(localized: "Show in Files"), options: [.foreground], icon: UNNotificationActionIcon(systemImageName: "folder"))
    let copy = UNNotificationAction(
      identifier: copyAction, title: String(localized: "Copy"), options: [.foreground], icon: UNNotificationActionIcon(systemImageName: "doc.on.doc"))
    return [
      UNNotificationCategory(identifier: NotificationDraft.Category.download.rawValue, actions: [open, files], intentIdentifiers: [], options: []),
      UNNotificationCategory(identifier: NotificationDraft.Category.macTabs.rawValue, actions: [open], intentIdentifiers: [], options: []),
      UNNotificationCategory(identifier: NotificationDraft.Category.scheduled.rawValue, actions: [open], intentIdentifiers: [], options: []),
      UNNotificationCategory(identifier: NotificationDraft.Category.text.rawValue, actions: [copy], intentIdentifiers: [], options: []),
    ]
  }
}
