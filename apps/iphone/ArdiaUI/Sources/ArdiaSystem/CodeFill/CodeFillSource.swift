import Foundation

nonisolated public struct CodeFillAccount: Hashable, Sendable, Identifiable {
  public var id: String
  public var title: String
  public var name: String

  public init(id: String, title: String, name: String) {
    self.id = id
    self.title = title
    self.name = name
  }

  public var detail: String? { name.isEmpty || name == title ? nil : name }

  func matches(_ query: String) -> Bool {
    query.split(whereSeparator: \.isWhitespace).allSatisfy { title.localizedStandardContains($0) || name.localizedStandardContains($0) }
  }
}

nonisolated public struct CodeFillMatch: Hashable, Sendable {
  public var id: String
  public var sure: Bool

  public init(id: String, sure: Bool) {
    self.id = id
    self.sure = sure
  }
}

nonisolated public struct CodeFillCode: Hashable, Sendable {
  public var text: String
  public var remaining: Int

  public init(text: String, remaining: Int) {
    self.text = text
    self.remaining = remaining
  }

  var grouped: String {
    let middle = text.index(text.startIndex, offsetBy: text.count / 2)
    return middle > text.startIndex ? text[..<middle] + " " + text[middle...] : text
  }
}

nonisolated public enum CodeFillPhase: Hashable, Sendable {
  case missing
  case unreadable
  case locked
  case open
}

nonisolated public enum CodeFillBiometry: Hashable, Sendable {
  case faceID
  case touchID

  var name: String { self == .faceID ? "Face ID" : "Touch ID" }
  var systemImage: String { self == .faceID ? "faceid" : "touchid" }
}

nonisolated public enum CodeFillProblem: Error, Hashable, Sendable {
  case cancelled
  case wrongPassword
  case tooManyTries(seconds: Int)
  case useThePassword
  case stopped

  var text: String? {
    switch self {
    case .cancelled: nil
    case .wrongPassword: String(localized: "That password isn’t right.")
    case .tooManyTries(let seconds): String(localized: "Too many tries. Try again in \(seconds) seconds.")
    case .useThePassword: String(localized: "Use your authenticator password this time.")
    case .stopped: String(localized: "Gaz couldn’t finish that. Try again.")
    }
  }
}

nonisolated public enum CodeFillRequest: Hashable, Sendable {
  case choose(origins: [String])
  case account(String)

  public static func origin(domain: String) -> String { "https://" + domain.lowercased() }

  public static func origin(address: String) -> String? {
    guard let url = URL(string: address), let scheme = url.scheme?.lowercased(), let host = url.host(percentEncoded: false)?.lowercased(), !host.isEmpty else {
      return nil
    }
    return "\(scheme)://\(host)"
  }

  static func name(of origin: String) -> String {
    let host = URL(string: origin)?.host(percentEncoded: false) ?? origin
    return host.hasPrefix("www.") ? String(host.dropFirst(4)) : host
  }
}

nonisolated public enum CodeFillOutcome: Hashable, Sendable {
  case code(String)
  case cancelled
  case notFound
}

@MainActor public protocol CodeFillSource: AnyObject {
  var phase: CodeFillPhase { get }
  var biometry: CodeFillBiometry? { get }
  var accounts: [CodeFillAccount] { get }
  func open() async -> Bool
  func matches(_ origins: [String]) -> [CodeFillMatch]
  func code(_ id: String, at date: Date) -> CodeFillCode?
  func unlockWithDevice() async throws(CodeFillProblem)
  func unlock(password: String) async throws(CodeFillProblem)
  func lock()
}
