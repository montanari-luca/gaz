import Foundation

public nonisolated enum NotificationResponse: Hashable, Sendable {
  case openDownload(UUID)
  case showDownloadInFiles(UUID)
  case showDownloads
  case openTab(url: String)
  case showTabs
  case openScheduled(ScheduledTap)
  case showText(String)
  case copyText(String)

  public static let defaultAction = "com.apple.UNNotificationDefaultActionIdentifier"

  public static func parse(action: String, category: String, info: [String: String]) -> NotificationResponse? {
    switch NotificationDraft.Category(rawValue: category) {
    case .download:
      guard let id = info[SystemNotices.downloadKey].flatMap(IntentInput.downloadID) else {
        return action == defaultAction ? .showDownloads : nil
      }
      switch action {
      case defaultAction, SystemNotices.openAction: return .openDownload(id)
      case SystemNotices.filesAction: return .showDownloadInFiles(id)
      default: return nil
      }
    case .macTabs:
      guard action == defaultAction || action == SystemNotices.openAction else { return nil }
      guard let raw = info[SystemNotices.urlKey] else { return .showTabs }
      guard raw.utf8.count <= LinkRules.longestLink, let url = WebLink.clean(raw) else { return nil }
      return .openTab(url: url)
    case .scheduled:
      guard action == defaultAction || action == SystemNotices.openAction else { return nil }
      guard let id = info[SystemNotices.scheduledKey], ScheduledNotice.isOpening(id),
        let raw = info[SystemNotices.urlKey], raw.utf8.count <= LinkRules.longestLink, let url = WebLink.clean(raw)
      else { return nil }
      return .openScheduled(ScheduledTap(opening: id, url: url, spaceID: info[SystemNotices.spaceKey].flatMap(SystemNotices.cleanSpace)))
    case .text:
      guard let key = info[SystemNotices.parcelKey], ParcelNotice.isKey(key) else { return nil }
      switch action {
      case defaultAction: return .showText(key)
      case SystemNotices.copyAction: return .copyText(key)
      default: return nil
      }
    case .parcel:
      return action == defaultAction && info[SystemNotices.problemKey] == nil ? .showDownloads : nil
    case nil:
      return nil
    }
  }

  public static func strings(_ info: [AnyHashable: Any]) -> [String: String] {
    var strings: [String: String] = [:]
    for key in [SystemNotices.downloadKey, SystemNotices.urlKey, SystemNotices.scheduledKey, SystemNotices.spaceKey, SystemNotices.parcelKey, SystemNotices.problemKey] {
      if let value = info[key] as? String { strings[key] = value }
    }
    return strings
  }
}
