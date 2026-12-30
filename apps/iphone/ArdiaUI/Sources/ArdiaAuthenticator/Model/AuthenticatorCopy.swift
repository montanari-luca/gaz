import ArdiaShell
import Foundation

nonisolated enum AuthenticatorCopy {
  static let shortestPassword = 8

  static let title = String(localized: "Authenticator")
  static let makePassword = String(localized: "Choose a password for your two-factor codes. Gaz encrypts them with it, and nobody else can open them, not even Gaz.")
  static let ownPassword = String(localized: "Only for your codes. It isn’t your iPhone’s passcode.")
  static let recoveryKey = String(localized: "If you forget your password, this key is the only way back to your codes. Gaz can’t show it again.")
  static let noWayBack = String(localized: "Without the password or the recovery key, nobody can open your codes. You can delete them from this iPhone and set up a new authenticator. Codes stop syncing here, and your other devices keep theirs.")
  static let eraseDetail = String(localized: "This deletes every code, the password and the recovery key from this iPhone and stops syncing codes here. Your other devices keep theirs. It can’t be undone.")
  static let removeDetail = String(localized: "Turn off two-factor sign-in on the site first, or you could be locked out of that account. This can’t be undone.")
  static let readableExport = String(localized: "Anyone who opens this file can make your codes.")
  static let keepBackupPassword = String(localized: "Keep its password somewhere safe. Without it, the backup can’t be opened.")
  static let trashFailed = String(localized: "Gaz couldn’t delete the file. Delete it yourself, because anyone who opens it can make your codes.")
  static let onlyCodes = String(localized: "Gaz takes only two-factor codes. Passwords and passkeys stay in the other app.")
  static let withoutExports = String(localized: "Authy and Microsoft Authenticator can’t export codes. Set those accounts up again on each site.")

  static func text(_ problem: AuthenticatorProblem, biometry: AuthenticatorBiometry? = nil) -> String {
    let name = biometry?.name ?? AuthenticatorBiometry.faceID.name
    return switch problem {
    case .cancelled: ""
    case .wrongPassword: String(localized: "That password isn’t right.")
    case .wrongRecoveryKey: String(localized: "That recovery key isn’t right.")
    case .tooManyTries(let seconds): String(localized: "Too many tries. Try again in \(seconds) seconds.")
    case .weakPassword: String(localized: "Use at least \(shortestPassword) characters.")
    case .passwordsDiffer: String(localized: "The two passwords don’t match.")
    case .locked: String(localized: "The authenticator locked. Unlock it and try again.")
    case .deviceRefused: String(localized: "\(name) didn’t unlock it. Use your password.")
    case .deviceNotNow: String(localized: "\(name) isn’t available right now. Use your password.")
    case .deviceChanged: String(localized: "\(name) changed on this iPhone. Type your password to turn it back on.")
    case .couldNotSave: String(localized: "Gaz couldn’t save that. Nothing changed.")
    case .couldNotRead: String(localized: "Gaz couldn’t read that file.")
    case .nothingFound: String(localized: "There are no codes in it.")
    case .pageChanged: String(localized: "The page changed before Gaz could fill the code.")
    case .couldNotFill: String(localized: "Gaz couldn’t fill the code, so it copied it. Paste it instead.")
    case .encrypted: String(localized: "That file is encrypted. Export it again without a password, then import that file.")
    case .badKey: String(localized: "That isn’t a valid setup key.")
    case .badSite: String(localized: "That isn’t a website address.")
    case .nothingToExport: String(localized: "There are no codes to export yet.")
    case .unsupported(let reason): reason
    case .tooMany: String(localized: "That’s more than Gaz can hold.")
    case .stopped: String(localized: "Gaz couldn’t finish that. Try again.")
    }
  }

  static func importTitle(_ count: Int) -> String {
    count == 1 ? String(localized: "Import 1 Code") : String(localized: "Import \(count) Codes")
  }

  static func skippedTitle(_ count: Int) -> String {
    count == 1 ? String(localized: "Gaz can’t import 1 entry") : String(localized: "Gaz can’t import \(count) entries")
  }

  static func partsMissing(_ count: Int) -> String {
    count == 1 ? String(localized: "This export has 1 more QR code.") : String(localized: "This export has \(count) more QR codes.")
  }

  static func added(_ added: AuthenticatorAdded) -> String {
    let count = added.ids.count
    return count == 1 ? String(localized: "Added 1 code.") : String(localized: "Added \(count) codes.")
  }

  static func unreadable(_ count: Int) -> String {
    String(localized: "Gaz can’t read \(count) more. They stay saved in case a newer version can.")
  }

  static func other(_ other: AuthenticatorOther) -> String {
    other.accounts == 1
      ? String(localized: "It has 1 code under its own password. Combine them to use one password everywhere.")
      : String(localized: "It has \(other.accounts) codes under its own password. Combine them to use one password everywhere.")
  }

  static func afterCombining(_ other: AuthenticatorOther) -> String {
    other.itsPasswordStays
      ? String(localized: "Afterward, that password and its recovery key open the codes on all your devices. The ones you use here stop working.")
      : String(localized: "Afterward, the password and recovery key you use here open the codes on all your devices.")
  }
}

extension AuthenticatorExport {
  nonisolated var title: String {
    switch self {
    case .backup: String(localized: "Gaz Backup")
    case .applePasswords: String(localized: "Apple Passwords")
    case .setupLinks: String(localized: "Setup Links")
    }
  }

  nonisolated var detail: String {
    switch self {
    case .backup: String(localized: "An encrypted file, best for keeping a copy")
    case .applePasswords: String(localized: "A readable file for the Passwords app")
    case .setupLinks: String(localized: "A readable file with one setup link per account")
    }
  }

  nonisolated var systemImage: String {
    switch self {
    case .backup: "lock.doc.fill"
    case .applePasswords: "key.fill"
    case .setupLinks: "link"
    }
  }

  nonisolated var isReadable: Bool { self != .backup }
}

nonisolated enum ImportSource: String, CaseIterable, Hashable, Identifiable {
  case google
  case apple
  case others
  case backup

  var id: String { rawValue }

  var title: String {
    switch self {
    case .google: String(localized: "Google Authenticator")
    case .apple: String(localized: "Apple Passwords")
    case .others: String(localized: "Aegis, 2FAS, Bitwarden or Ente")
    case .backup: String(localized: "Gaz Backup")
    }
  }

  var detail: String {
    switch self {
    case .google: String(localized: "Choose Transfer accounts, then Export accounts. Scan each QR code from another phone, or take screenshots and choose them here.")
    case .apple: String(localized: "On a Mac, choose File › Export All Passwords to File, then open that file here. Gaz reads only the codes and ignores your passwords.")
    case .others: String(localized: "Export without a password, then choose the file.")
    case .backup: String(localized: "Choose the file and type its backup password.")
    }
  }

  var systemImage: String {
    switch self {
    case .google: "qrcode"
    case .apple: "key.fill"
    case .others: "doc.fill"
    case .backup: "lock.doc.fill"
    }
  }
}
