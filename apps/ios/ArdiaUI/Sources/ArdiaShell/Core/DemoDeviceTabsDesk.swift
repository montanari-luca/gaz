import Foundation
import Observation

@Observable
public final class DemoDeviceTabsDesk: DeviceTabsDesk {
  public static let shared = DemoDeviceTabsDesk()

  public private(set) var deviceTabs = [
    DeviceTabs(
      id: "mac", name: "MacBook Pro", isPhone: false,
      pages: [
        DeviceTabs.Page(url: "https://garden.example/journal", title: "Garden Journal"),
        DeviceTabs.Page(url: "https://lisbon.example/guide", title: "Three Days in Lisbon"),
      ], takesRequests: true),
    DeviceTabs(
      id: "phone", name: "iPhone mini", isPhone: true,
      pages: [DeviceTabs.Page(url: "https://news.example/", title: "Morning News")], takesRequests: false),
  ]

  public private(set) var tabNotice: TabNotice?

  public init() {}

  public func bringTabs(from device: DeviceTabs) async { deviceTabs.removeAll { $0.id == device.id } }

  public func close(_ page: DeviceTabs.Page, on device: DeviceTabs) async {
    guard let index = deviceTabs.firstIndex(of: device) else { return }
    deviceTabs[index].pages.removeAll { $0 == page }
    tabNotice = .closed(device: device.name)
  }
}
