import Foundation
import Observation

@Observable
public final class DemoParcelDesk: ParcelDesk {
  public static let shared = DemoParcelDesk()

  public let sendOffer = SendOffer(
    devices: [OpenPlace(label: "MacBook Pro", to: ["mac"]), OpenPlace(label: "iPad", to: ["ipad"])], leftOut: ["Pixel"], takesFiles: true)
  public private(set) var parcelItems = [
    ParcelItem(id: "sending", title: "Trip to Lisbon.mov", detail: "Sending to MacBook Pro", stage: .moving(0.4)),
    ParcelItem(id: "text", title: "Meet at the north door at 6", detail: "From MacBook Pro", text: "Meet at the north door at 6", stage: .here),
    ParcelItem(id: "file", title: "Report.pdf", detail: "From iPad", stage: .here),
    ParcelItem(id: "failed", title: "Backup.zip", detail: "This file arrived damaged. Send it again.", stage: .failed),
  ]

  public init() {}

  public func share(_ parcel: ParcelToShare, to place: OpenPlace) async -> String? {
    let title =
      switch parcel {
      case .text(let text): ParcelCopy.oneLine(text)
      case .file(_, let name): name
      }
    parcelItems.insert(ParcelItem(id: UUID().uuidString, title: title, detail: "Sending to \(place.label)", stage: .moving(nil)), at: 0)
    return nil
  }

  public func forget(_ item: ParcelItem) { parcelItems.removeAll { $0.id == item.id } }
  public func forgetReceived() { parcelItems.removeAll { if case .moving = $0.stage { false } else { true } } }
}
