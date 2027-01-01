import Foundation

public nonisolated enum ParcelNotice: Hashable, Sendable {
  case text(key: String, from: String?, text: String)
  case file(from: String?, name: String)
  case notReceived(from: String?, name: String, why: String)
  case sent(name: String, to: [String])
  case notSent(name: String?, why: String)

  static func isKey(_ key: String) -> Bool {
    key.hasPrefix("drop:") && LinkRules.isCleanID(String(key.dropFirst(5)))
  }

  static func sender(_ from: String?) -> String {
    let name = LinkRules.label(from ?? "", limit: 60)
    return name.isEmpty ? String(localized: "another device") : name
  }

  public var title: String {
    switch self {
    case .text(_, let from, _): String(localized: "Text from \(Self.sender(from))")
    case .file(let from, _): String(localized: "File from \(Self.sender(from))")
    case .notReceived(let from, let name, _): String(localized: "Didn’t Get “\(name)” from \(Self.sender(from))")
    case .sent(let name, _): String(localized: "Sent “\(name)”")
    case .notSent(nil, _): String(localized: "Didn’t Send Your Text")
    case .notSent("", _): String(localized: "Didn’t Send What You Shared")
    case .notSent(let name?, _): String(localized: "Didn’t Send “\(name)”")
    }
  }

  public var detail: String {
    switch self {
    case .text(_, _, let text): LinkRules.label(text.prefix(800).split(whereSeparator: \.isWhitespace).joined(separator: " "), limit: 200)
    case .file(_, let name): LinkRules.label(name, limit: SystemNotices.longestName)
    case .notReceived(_, _, let why), .notSent(_, let why): why
    case .sent(_, let to): String(localized: "To \(to.formatted(.list(type: .and)))")
    }
  }

  public var isProblem: Bool {
    switch self {
    case .notReceived, .notSent: true
    case .text, .file, .sent: false
    }
  }

  public var isReceived: Bool {
    switch self {
    case .text, .file: true
    case .notReceived, .sent, .notSent: false
    }
  }

  public var draft: NotificationDraft? {
    let info: [String: String]
    let id: String
    switch self {
    case .text(let key, _, _):
      guard Self.isKey(key) else { return nil }
      info = [SystemNotices.parcelKey: key]
      id = key
    case .file: (info, id) = ([:], UUID().uuidString.lowercased())
    case .notReceived, .notSent: (info, id) = ([SystemNotices.problemKey: "1"], UUID().uuidString.lowercased())
    case .sent: return nil
    }
    let category: NotificationDraft.Category =
      switch self {
      case .text: .text
      default: .parcel
      }
    return NotificationDraft(
      id: "parcel." + id, title: title, body: detail, category: category, thread: SystemNotices.parcelsThread, isPassive: false, info: info)
  }
}
