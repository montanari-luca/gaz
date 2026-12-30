import ArdiaDesign
import Foundation

nonisolated public struct OpenPlace: Hashable, Sendable, Identifiable {
  public var label: String
  public var to: [String]?

  public init(label: String, to: [String]?) {
    self.label = label
    self.to = to
  }

  public var id: String { to?.joined(separator: ",") ?? "*" }

  public static let everywhere = OpenPlace(label: String(localized: "All Devices"), to: nil)
  public static let hereLabel = String(localized: "This iPhone")
  public static let goneLabel = String(localized: "a removed device")
}

nonisolated public struct OpenLaterOffer: Hashable, Sendable {
  public var places: [OpenPlace]
  public var leftOut: String?

  public init(places: [OpenPlace] = [.everywhere], leftOut: String? = nil) {
    self.places = places
    self.leftOut = leftOut
  }

  public func offering(_ place: OpenPlace) -> OpenLaterOffer {
    guard !places.contains(where: { $0.to == place.to }) else { return self }
    return OpenLaterOffer(places: places + [place], leftOut: leftOut)
  }
}

nonisolated public struct PageToOpenLater: Hashable, Sendable, Identifiable {
  public var key: String?
  public var profile: String
  public var url: String
  public var title: String
  public var opens: WallTime
  public var place: OpenPlace

  public init(key: String? = nil, profile: String = "", url: String, title: String, opens: WallTime, place: OpenPlace = .everywhere) {
    self.key = key
    self.profile = profile
    self.url = url
    self.title = title
    self.opens = opens
    self.place = place
  }

  public var id: String { key ?? url }
}

nonisolated public enum OpenLater {
  public static let morning = 6
  public static let farthest: TimeInterval = 366 * 24 * 60 * 60
  public static let past = String(localized: "That time has passed. Choose a later one.")
  public static let clocks = String(
    localized: "Each device uses its own clock. If Gaz isn’t open on this iPhone then, a notification opens the page. A computer that’s asleep opens it when you’re back, up to 24 hours later.")

  public static func draft(url: String, title: String, now: Date = .now, timeZone: TimeZone = .current) -> PageToOpenLater {
    var calendar = Calendar(identifier: .gregorian)
    calendar.timeZone = timeZone
    let tomorrow = calendar.date(byAdding: .day, value: 1, to: now) ?? now
    let opens = calendar.date(bySettingHour: morning, minute: 0, second: 0, of: tomorrow) ?? tomorrow
    return PageToOpenLater(url: url, title: title, opens: WallTime(opens, in: timeZone))
  }

  public static func label(url: String, title: String) -> String {
    let title = title.trimmingCharacters(in: .whitespacesAndNewlines)
    guard title.isEmpty else { return title }
    let host = URL(string: url)?.host() ?? url
    return host.hasPrefix("www.") ? String(host.dropFirst(4)) : host
  }

  public static func when(_ opens: WallTime, locale: Locale = .current, timeZone: TimeZone = .current) -> String {
    let formatter = DateFormatter()
    formatter.locale = locale
    formatter.timeZone = timeZone
    formatter.dateStyle = .medium
    formatter.timeStyle = .short
    formatter.doesRelativeDateFormatting = true
    return formatter.string(from: opens.date(in: timeZone))
  }

  public static func note(_ offer: OpenLaterOffer, place: OpenPlace) -> String {
    guard place.to == nil, let names = offer.leftOut else { return clocks }
    return String(localized: "Each device uses its own clock. Not available yet on \(names).")
  }
}
