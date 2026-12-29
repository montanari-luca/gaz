import ArdiaDesign
import Foundation

public nonisolated struct NotificationDraft: Hashable, Sendable {
  public enum Category: String, CaseIterable, Sendable {
    case download = "ardia.download"
    case macTabs = "ardia.mac-tabs"
    case scheduled = "ardia.scheduled"
    case text = "ardia.text"
    case parcel = "ardia.parcel"
  }

  public var id: String
  public var title: String
  public var body: String
  public var category: Category
  public var thread: String
  public var isPassive: Bool
  public var filterCriteria: String?
  public var info: [String: String]
  public var opens: WallTime?
}
