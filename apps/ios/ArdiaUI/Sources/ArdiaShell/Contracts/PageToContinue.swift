import Foundation
import Observation
import SwiftUI

nonisolated public struct PageToContinue: Hashable, Sendable {
  public var device: String
  public var isPhone: Bool
  public var url: String
  public var title: String
  public var tabID: String?

  public init(device: String, isPhone: Bool, url: String, title: String, tabID: String? = nil) {
    self.device = device
    self.isPhone = isPhone
    self.url = url
    self.title = title
    self.tabID = tabID
  }

  public var heading: String { String(localized: "Continue from \(device)") }
  public var symbol: String { isPhone ? "iphone" : "laptopcomputer" }

  public static func isOffered(here: Bool?, computers: Bool?) -> Bool { here ?? computers ?? true }
}

public protocol ContinueDesk: AnyObject, Observable {
  func pageToContinue(at now: Date) -> PageToContinue?
}

nonisolated extension EnvironmentValues {
  @Entry public var continueDesk: (any ContinueDesk)?
}

extension AppModel {
  public func carryOn(with page: PageToContinue) {
    if let id = page.tabID, tabs.tabs.contains(where: { $0.id == id }) {
      selectTab(id: id)
      return
    }
    guard let validated = try? core.validateExternalUrl(page.url, source: .sync), validated.kind == .web else { return }
    openPage(validated)
  }
}
