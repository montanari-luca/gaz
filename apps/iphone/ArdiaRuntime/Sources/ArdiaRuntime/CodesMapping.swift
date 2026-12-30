import ArdiaCoreKit
import ArdiaShell
import Foundation
import LocalAuthentication

nonisolated enum CodesMapping {
  static func biometry(_ type: LABiometryType) -> AuthenticatorBiometry? {
    switch type {
    case .faceID: .faceID
    case .touchID: .touchID
    case .opticID: .opticID
    default: nil
    }
  }

  static func state(_ view: AuthenticatorView, biometry: AuthenticatorBiometry?, syncs: Bool?, fillsOtherApps: Bool? = nil) -> AuthenticatorState {
    AuthenticatorState(
      phase: phase(view.phase),
      device: view.device.flatMap { unlock in biometry.map { AuthenticatorDevice(biometry: $0, state: device(unlock)) } },
      accounts: view.entries.map(account),
      unreadable: Int(view.unreadable),
      lockDelay: delay(view.lockAfter),
      offers: view.offers,
      other: view.other.map { ArdiaShell.AuthenticatorOther(accounts: Int($0.accounts), itsPasswordStays: $0.itsPasswordStays) },
      syncs: syncs,
      fillsOtherApps: fillsOtherApps)
  }

  static func phase(_ phase: ArdiaCoreKit.AuthenticatorPhase) -> ArdiaShell.AuthenticatorPhase {
    switch phase {
    case .loading: .loading
    case .missing: .missing
    case .damaged: .damaged
    case .tooNew: .tooNew
    case .locked: .locked
    case .open: .open
    }
  }

  static func device(_ state: AuthenticatorDeviceUnlock) -> AuthenticatorDevice.State {
    switch state {
    case .off: .off
    case .on: .on
    case .notNow: .notNow
    case .changed: .changed
    }
  }

  static func account(_ entry: AuthenticatorEntry) -> AuthenticatorAccount {
    AuthenticatorAccount(id: entry.id, title: entry.title, issuer: entry.issuer, name: entry.name, sites: entry.sites)
  }

  static func delay(_ after: AuthenticatorLockAfter) -> AuthenticatorLockDelay {
    switch after {
    case .oneMinute: .oneMinute
    case .fiveMinutes: .fiveMinutes
    case .fifteenMinutes: .fifteenMinutes
    case .oneHour: .oneHour
    }
  }

  static func delay(_ delay: AuthenticatorLockDelay) -> AuthenticatorLockAfter {
    switch delay {
    case .oneMinute: .oneMinute
    case .fiveMinutes: .fiveMinutes
    case .fifteenMinutes: .fifteenMinutes
    case .oneHour: .oneHour
    }
  }

  static func offer(_ offer: ArdiaCoreKit.AuthenticatorOffer) -> ArdiaShell.AuthenticatorOffer {
    switch offer {
    case .nothing: .nothing
    case .locked: .locked
    case .accounts(let matches): .accounts(matches.map { ArdiaShell.AuthenticatorMatch(account: account($0.entry), sure: $0.sure) })
    }
  }

  static func added(_ added: ArdiaCoreKit.AuthenticatorAdded) -> ArdiaShell.AuthenticatorAdded {
    ArdiaShell.AuthenticatorAdded(ids: added.ids, already: Int(added.already))
  }

  static func skip(_ skipped: AuthenticatorSkipped) -> AuthenticatorSkip { AuthenticatorSkip(title: skipped.title, why: skipped.why) }

  static func preview(_ preview: ArdiaCoreKit.AuthenticatorPreview) -> ArdiaShell.AuthenticatorPreview {
    ArdiaShell.AuthenticatorPreview(
      source: preview.source, found: preview.found.map { AuthenticatorFind(title: $0.title, name: $0.name, already: $0.already) },
      skipped: preview.skipped.map(skip), partsMissing: Int(preview.partsMissing), readableFile: preview.readableFile)
  }

  static func read(_ read: ArdiaCoreKit.AuthenticatorRead) -> ArdiaShell.AuthenticatorRead {
    switch read {
    case .preview(let preview): .preview(self.preview(preview))
    case .backupLocked: .backupLocked
    }
  }

  static func export(_ kind: ArdiaShell.AuthenticatorExport) -> ArdiaCoreKit.AuthenticatorExport {
    switch kind {
    case .backup: .backup
    case .applePasswords: .applePasswords
    case .setupLinks: .setupLinks
    }
  }

  static func problem(_ problem: ArdiaCoreKit.AuthenticatorProblem) -> ArdiaShell.AuthenticatorProblem {
    switch problem {
    case .Cancelled: .cancelled
    case .WrongPassword: .wrongPassword
    case .WrongRecoveryKey: .wrongRecoveryKey
    case .TooManyTries(let seconds): .tooManyTries(seconds: Int(clamping: seconds))
    case .WeakPassword: .weakPassword
    case .Locked: .locked
    case .DeviceRefused: .deviceRefused
    case .DeviceNotNow: .deviceNotNow
    case .DeviceChanged: .deviceChanged
    case .CouldNotSave: .couldNotSave
    case .CouldNotRead: .couldNotRead
    case .NothingFound, .NoCodeOnPage: .nothingFound
    case .PageChanged: .pageChanged
    case .CouldNotFill: .couldNotFill
    case .Encrypted: .encrypted
    case .BadKey: .badKey
    case .BadSite: .badSite
    case .NothingToExport: .nothingToExport
    case .Unsupported(let why): .unsupported(why)
    case .TooMany: .tooMany
    case .Stopped: .stopped
    }
  }
}
