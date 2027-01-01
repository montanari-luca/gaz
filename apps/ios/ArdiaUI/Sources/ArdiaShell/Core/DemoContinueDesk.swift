import Foundation
import Observation

@Observable
public final class DemoContinueDesk: ContinueDesk {
  public static let shared = DemoContinueDesk()

  public init() {}

  public func pageToContinue(at now: Date) -> PageToContinue? {
    PageToContinue(device: "MacBook Pro", isPhone: false, url: "https://sintra.example/guide", title: "Two Days in Sintra")
  }
}
