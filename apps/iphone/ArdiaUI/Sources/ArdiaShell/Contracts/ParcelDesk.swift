import Foundation
import Observation
import SwiftUI

nonisolated public struct SendOffer: Hashable, Sendable {
  public var places: [OpenPlace]
  public var leftOut: String?
  public var takesFiles: Bool

  public init(places: [OpenPlace], leftOut: String? = nil, takesFiles: Bool = true) {
    self.places = places
    self.leftOut = leftOut
    self.takesFiles = takesFiles
  }

  public init?(devices: [OpenPlace], leftOut: [String], takesFiles: Bool) {
    guard !devices.isEmpty else { return nil }
    places = devices.count == 1 && leftOut.isEmpty ? devices : [.everywhere] + devices
    self.leftOut = leftOut.isEmpty ? nil : leftOut.formatted(.list(type: .and))
    self.takesFiles = takesFiles
  }
}

nonisolated public enum ParcelToShare: Hashable, Sendable {
  case text(String)
  case file(URL, name: String)
}

nonisolated public struct ParcelItem: Hashable, Sendable, Identifiable {
  public enum Stage: Hashable, Sendable {
    case moving(Double?)
    case here
    case failed
  }

  public var id: String
  public var profile: String
  public var title: String
  public var detail: String
  public var text: String?
  public var stage: Stage

  public init(id: String, profile: String = "", title: String, detail: String, text: String? = nil, stage: Stage) {
    self.id = id
    self.profile = profile
    self.title = title
    self.detail = detail
    self.text = text
    self.stage = stage
  }
}

nonisolated public enum ParcelCopy {
  public static let nothing = String(localized: "Write something or choose a file first.")
  public static let nothingWritten = String(localized: "Write something first.")
  public static let needsRelay = String(localized: "Files need a relay of your own. Set one up in Settings › Sync.")
  public static let oneLineLimit = 120

  public static func note(_ offer: SendOffer, place: OpenPlace) -> String? {
    if !offer.takesFiles { return needsRelay }
    guard place.to == nil, let names = offer.leftOut else { return nil }
    return String(localized: "Not available yet on \(names).")
  }

  public static func oneLine(_ text: String) -> String {
    let words = text.prefix(oneLineLimit * 4).split(whereSeparator: \.isWhitespace).joined(separator: " ")
    return words.count > oneLineLimit ? String(words.prefix(oneLineLimit)) + "…" : words
  }
}

public protocol ParcelDesk: AnyObject, Observable {
  var sendOffer: SendOffer? { get }
  var parcelItems: [ParcelItem] { get }
  func share(_ parcel: ParcelToShare, to place: OpenPlace) async -> String?
  func forget(_ item: ParcelItem)
  func forgetReceived()
}

nonisolated extension EnvironmentValues {
  @Entry public var parcelDesk: (any ParcelDesk)?
}
