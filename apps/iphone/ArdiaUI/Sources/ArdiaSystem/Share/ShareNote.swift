import Foundation

public nonisolated enum ShareNote: Hashable, Sendable {
  case notPaired
  case macOffline
  case noNetwork
  case refused
  case unsupported
  case couldNotSave
  case tooManyWaiting
  case noTaker
  case needsRelay
  case tooLarge
  case notAFile
  case unreadable

  public init(_ status: ShareSheetModel.Status) {
    switch status {
    case .notPaired: self = .notPaired
    case .macOffline: self = .macOffline
    case .noNetwork: self = .noNetwork
    case .noTaker: self = .noTaker
    case .needsRelay: self = .needsRelay
    }
  }

  public init(_ failure: ParcelFailure) {
    switch failure {
    case .tooLarge: self = .tooLarge
    case .notAFile: self = .notAFile
    case .unreadable: self = .unreadable
    case .couldNotSave: self = .couldNotSave
    }
  }

  public init(failure: OutboxFailure?) {
    self = failure == .full ? .tooManyWaiting : .couldNotSave
  }

  public var title: LocalizedStringResource {
    switch self {
    case .notPaired: "No Mac Paired"
    case .macOffline: "Mac Offline"
    case .noNetwork: "No Network"
    case .refused: "Can’t Share This Link"
    case .unsupported: "Nothing to Share"
    case .couldNotSave: "Couldn’t Save"
    case .tooManyWaiting: "Too Many Waiting"
    case .noTaker: "No Other Device Yet"
    case .needsRelay: "Files Need a Relay"
    case .tooLarge: "File Too Large"
    case .notAFile: "Can’t Send a Folder"
    case .unreadable: "Couldn’t Read the File"
    }
  }

  public var detail: LocalizedStringResource {
    switch self {
    case .notPaired: "Turn on Sync in Gaz to send pages to your Mac."
    case .macOffline: "It sends when your Mac is back."
    case .noNetwork: "It sends when you’re online."
    case .refused: "Gaz only shares web pages."
    case .unsupported: "Share a page, text, a photo or a file."
    case .couldNotSave: "Open Gaz, then try again."
    case .tooManyWaiting: "Open Gaz to send them, then try again."
    case .noTaker: "Turn on Sync in Gaz here and on your other devices, and keep Gaz up to date there."
    case .needsRelay: "Set one up in Gaz, in Settings › Sync."
    case .tooLarge: "Files can be up to 100 MB."
    case .notAFile: "Compress it first."
    case .unreadable: "Try again."
    }
  }

  public var symbol: String {
    switch self {
    case .notPaired: "laptopcomputer.slash"
    case .macOffline: "moon.zzz"
    case .noNetwork: "wifi.slash"
    case .refused: "hand.raised"
    case .unsupported: "questionmark.circle"
    case .couldNotSave: "exclamationmark.triangle"
    case .tooManyWaiting: "tray.full"
    case .noTaker: "macbook.and.iphone"
    case .needsRelay: "externaldrive.badge.wifi"
    case .tooLarge, .notAFile, .unreadable: "exclamationmark.triangle"
    }
  }
}
