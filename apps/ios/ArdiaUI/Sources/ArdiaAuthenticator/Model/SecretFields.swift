import ArdiaShell
import Foundation

nonisolated struct SecretField: Hashable, Sendable {
  enum Kind: Hashable, Sendable {
    case password
    case again
    case recoveryKey
  }

  let title: String
  var kind = Kind.password

  static let own = SecretField(title: String(localized: "Authenticator password"))
  static let current = SecretField(title: String(localized: "Current password"))
  static let password = SecretField(title: String(localized: "Password"))
  static let passwordAgain = SecretField(title: String(localized: "Password again"), kind: .again)
  static let new = SecretField(title: String(localized: "New password"))
  static let newAgain = SecretField(title: String(localized: "New password again"), kind: .again)
  static let backup = SecretField(title: String(localized: "Backup password"))
  static let backupAgain = SecretField(title: String(localized: "Backup password again"), kind: .again)
  static let recovery = SecretField(title: String(localized: "Recovery key"), kind: .recoveryKey)
  static let otherDevice = SecretField(title: String(localized: "Your other device’s authenticator password"))
}

nonisolated enum SecretFields {
  static func isComplete(_ texts: [String]) -> Bool { texts.allSatisfy { !$0.isEmpty } }

  static func check(_ fields: [SecretField], _ texts: [String]) throws(AuthenticatorProblem) -> [String] {
    for (at, field) in fields.enumerated() where field.kind == .again {
      guard texts[at] == texts[at - 1] else { throw .passwordsDiffer }
    }
    return zip(fields, texts).filter { $0.0.kind != .again }.map(\.1)
  }
}
