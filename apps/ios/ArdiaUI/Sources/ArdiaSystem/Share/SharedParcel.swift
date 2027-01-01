import Foundation

public nonisolated enum SharedParcel: Hashable, Sendable {
  case text(String)
  case file(name: String, provider: Int)

  public static let longestInlineText = 64 * 1024
  public static let mostBytes: Int64 = 100_000_000

  public var needsRelay: Bool {
    switch self {
    case .text(let text): text.utf8.count > Self.longestInlineText
    case .file: true
    }
  }

  public var label: String {
    switch self {
    case .text(let text): LinkRules.label(text.prefix(400).split(whereSeparator: \.isWhitespace).joined(separator: " "), limit: 120)
    case .file(let name, _): LinkRules.label(name, limit: 120)
    }
  }
}

public nonisolated enum ParcelFailure: Error, Hashable, Sendable {
  case tooLarge
  case notAFile
  case unreadable
  case couldNotSave
}

public nonisolated struct ParcelLetter: Codable, Hashable, Sendable {
  public var v = 1
  public var isText: Bool
  public var name: String
  public var to: [String]?
  public var createdMs: Int64

  public init(isText: Bool, name: String, to: [String]?, createdMs: Int64) {
    self.isText = isText
    self.name = name
    self.to = to
    self.createdMs = createdMs
  }
}
