import Foundation
import Observation

@Observable
public final class DemoDeviceTabsDesk: DeviceTabsDesk {
  public static let shared = DemoDeviceTabsDesk()

  public private(set) var deviceTabs = [
    DeviceTabs(
      id: "mac", name: "MacBook Pro", isPhone: false,
      pages: [
        DeviceTabs.Page(url: "https://www.swift.org/blog/", title: "Blog | Swift.org"),
        DeviceTabs.Page(url: "https://en.wikipedia.org/wiki/Lisbon", title: "Lisbon - Wikipedia"),
      ], takesRequests: true),
    DeviceTabs(
      id: "phone", name: "iPhone mini", isPhone: true,
      pages: [DeviceTabs.Page(url: "https://news.ycombinator.com/", title: "Hacker News")], takesRequests: false),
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
