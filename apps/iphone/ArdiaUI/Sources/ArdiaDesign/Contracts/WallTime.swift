import Foundation

nonisolated public struct WallTime: Hashable, Comparable, Sendable, CustomStringConvertible {
  public let description: String

  private static let utc = TimeZone(secondsFromGMT: 0) ?? .gmt

  static func calendar(_ timeZone: TimeZone) -> Calendar {
    var calendar = Calendar(identifier: .gregorian)
    calendar.timeZone = timeZone
    return calendar
  }

  public init?(_ text: String) {
    guard text.utf8.count == 16 else { return nil }
    let parts = text.split(whereSeparator: { "-T:".contains($0) }).compactMap { Int($0) }
    guard parts.count == 5 else { return nil }
    let components = DateComponents(year: parts[0], month: parts[1], day: parts[2], hour: parts[3], minute: parts[4])
    guard let date = Self.calendar(Self.utc).date(from: components) else { return nil }
    self.init(date, in: Self.utc)
    guard description == text else { return nil }
  }

  public init(_ date: Date, in timeZone: TimeZone = .current) {
    let at = Self.calendar(timeZone).dateComponents([.year, .month, .day, .hour, .minute], from: date)
    let digits = { (value: Int?, width: Int) in
      let text = String(value ?? 0)
      return String(repeating: "0", count: max(0, width - text.count)) + text
    }
    description = "\(digits(at.year, 4))-\(digits(at.month, 2))-\(digits(at.day, 2))T\(digits(at.hour, 2)):\(digits(at.minute, 2))"
  }

  public var components: DateComponents {
    let parts = description.split(whereSeparator: { "-T:".contains($0) }).compactMap { Int($0) }
    var components = DateComponents(year: parts[0], month: parts[1], day: parts[2], hour: parts[3], minute: parts[4])
    components.calendar = Calendar(identifier: .gregorian)
    return components
  }

  public func date(in timeZone: TimeZone = .current) -> Date {
    var components = components
    components.calendar = nil
    return Self.calendar(timeZone).date(from: components) ?? .distantFuture
  }

  public static func < (left: WallTime, right: WallTime) -> Bool { left.description < right.description }
}
