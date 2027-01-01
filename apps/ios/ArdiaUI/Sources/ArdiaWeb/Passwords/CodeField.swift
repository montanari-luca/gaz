import ArdiaShell
import Foundation

nonisolated public struct CodeField: Hashable, Sendable {
  public let origin: String
  public let remembersSites: Bool

  public init(origin: String, remembersSites: Bool) {
    self.origin = origin
    self.remembersSites = remembersSites
  }
}

nonisolated enum CodeFieldReport: Hashable, Sendable {
  case idle
  case gone
  case filled
  case empty

  static func parse(_ answer: Any?, origin: String) -> CodeFieldReport? {
    guard let answer = answer as? [String: Any] else { return nil }
    if answer["idle"] != nil || answer["replaced"] != nil { return .idle }
    guard let field = answer["field"] else { return nil }
    if field is NSNull { return .gone }
    guard let field = field as? [String: Any], field["origin"] as? String == origin, let filled = field["filled"] as? Bool else { return nil }
    return filled ? .filled : .empty
  }
}

nonisolated enum CodeFillAnswer: Hashable, Sendable {
  case filled
  case pageChanged
  case refused

  static func read(_ answer: String?, pageChanged: Bool) -> CodeFillAnswer {
    switch answer {
    case "filled": .filled
    case nil where pageChanged: .filled
    case "moved": .pageChanged
    default: pageChanged ? .pageChanged : .refused
    }
  }
}

nonisolated enum CodeFieldScripts {
  static let tries = 3
  static let tryAgain = Duration.seconds(2)
  static let freshEnough = 2

  static func wait(_ detector: String, first: Bool) -> String {
    detector + ";\n" + (first ? "__ardiaCodes.forget();\n" : "") + "return await __ardiaCodes.wait();"
  }

  static let fill = "return globalThis.__ardiaCodes ? await __ardiaCodes.fill(code, origin) : \"gone\";"
}

nonisolated enum CodeOfferCopy {
  static func fill(_ match: AuthenticatorMatch, on site: String) -> String {
    match.sure ? String(localized: "Fill \(match.account.title) Code") : String(localized: "Use \(match.account.title) Code on \(site)")
  }

  static func row(_ match: AuthenticatorMatch) -> String {
    [match.account.title, match.account.detail].compactMap(\.self).joined(separator: " · ")
  }

  static func toast(_ problem: AuthenticatorProblem) -> String? {
    switch problem {
    case .cancelled: nil
    case .pageChanged: String(localized: "The page changed before Gaz could fill the code.")
    case .couldNotFill: String(localized: "Gaz couldn’t fill the code, so it copied it. Paste it instead.")
    default: String(localized: "Open the authenticator to use this code.")
    }
  }
}
