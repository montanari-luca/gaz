import Foundation
import Observation
import SwiftUI

nonisolated public struct DeviceTabs: Hashable, Sendable, Identifiable {
  public struct Page: Hashable, Sendable {
    public var url: String
    public var title: String
    public var isClosing: Bool

    public init(url: String, title: String, isClosing: Bool = false) {
      self.url = url
      self.title = title
      self.isClosing = isClosing
    }
  }

  public var id: String
  public var name: String
  public var isPhone: Bool
  public var pages: [Page]
  public var takesRequests: Bool

  public init(id: String, name: String, isPhone: Bool, pages: [Page], takesRequests: Bool) {
    self.id = id
    self.name = name
    self.isPhone = isPhone
    self.pages = pages
    self.takesRequests = takesRequests
  }

  public static let title = String(localized: "Your Devices")
  public static let bring = String(localized: "Bring These Tabs Here")
  public static let closeThere = String(localized: "Close Tab There")
  public static let closing = String(localized: "Closing…")

  public func canClose(_ page: Page) -> Bool { takesRequests && !page.isClosing }

  public var note: String? {
    takesRequests ? nil : String(localized: "\(name) can’t close tabs for you yet, so tabs you bring here stay open there too.")
  }
}

public protocol DeviceTabsDesk: AnyObject, Observable {
  var deviceTabs: [DeviceTabs] { get }
  var tabNotice: TabNotice? { get }
  func bringTabs(from device: DeviceTabs) async
  func close(_ page: DeviceTabs.Page, on device: DeviceTabs) async
}

nonisolated extension EnvironmentValues {
  @Entry public var deviceTabsDesk: (any DeviceTabsDesk)?
}

nonisolated public enum TabStay: Int, Hashable, Sendable, CaseIterable, Comparable {
  case gone
  case pinned
  case unsaved
  case call
  case download
  case program
  case shared

  public static func < (one: TabStay, other: TabStay) -> Bool { one.rawValue < other.rawValue }

  public var text: String {
    switch self {
    case .gone: String(localized: "Already closed, or showing another page")
    case .pinned: String(localized: "Pinned there")
    case .unsaved: String(localized: "May have unsaved changes")
    case .call: String(localized: "Using the camera, microphone or screen")
    case .download: String(localized: "Downloading a file")
    case .program: String(localized: "Controlled by a program")
    case .shared: String(localized: "All open tabs are synced there")
    }
  }
}

nonisolated public enum TabNotice: Hashable, Sendable {
  case closing(device: String, host: String)
  case brought(Int, device: String, closesThere: Bool)
  case silent(device: String, wasBringing: Bool)
  case closed(device: String)
  case kept([TabStay], device: String)
  case closedHere(Int, device: String)
  case failed

  public static let anotherDevice = String(localized: "Another Device")

  public static func answer(_ stays: [TabStay], device: String, wasBringing: Bool) -> TabNotice? {
    let kept = stays.filter { $0 != .gone }
    if !kept.isEmpty { return .kept(kept, device: device) }
    if wasBringing { return nil }
    return stays.isEmpty ? .closed(device: device) : .kept(stays, device: device)
  }

  public var title: String {
    switch self {
    case .closing(let device, _): String(localized: "Closing a Tab on \(device)")
    case .brought(1, let device, _): String(localized: "Brought a Tab from \(device)")
    case .brought(let count, let device, _): String(localized: "Brought \(count) Tabs from \(device)")
    case .silent(let device, _): String(localized: "\(device) Didn’t Answer")
    case .closed(let device): String(localized: "Closed a Tab on \(device)")
    case .kept(let why, let device) where why.allSatisfy { $0 == .gone }: String(localized: "Nothing to Close on \(device)")
    case .kept(let why, let device) where why.count == 1: String(localized: "\(device) Kept a Tab Open")
    case .kept(let why, let device): String(localized: "\(device) Kept \(why.count) Tabs Open")
    case .closedHere(1, let device): String(localized: "\(device) Closed a Tab Here")
    case .closedHere(let count, let device): String(localized: "\(device) Closed \(count) Tabs Here")
    case .failed: String(localized: "That Didn’t Work")
    }
  }

  public var detail: String {
    switch self {
    case .closing(_, let host): host
    case .brought(_, _, true): String(localized: "They close there once they’re safe here")
    case .brought(_, _, false): String(localized: "They stay open there too")
    case .silent(_, true): String(localized: "Its tabs may still be open there too")
    case .silent(_, false): String(localized: "The tab may still be open there")
    case .closed: String(localized: "It’s in Recently Closed there")
    case .kept(let why, _): Set(why).sorted().map(\.text).joined(separator: " · ")
    case .closedHere: String(localized: "Find them in Recently Closed")
    case .failed: String(localized: "Nothing was closed. Sync, then try again.")
    }
  }

  public var isProblem: Bool {
    switch self {
    case .silent, .kept, .failed: true
    case .closing, .brought, .closed, .closedHere: false
    }
  }
}

extension Toast {
  public static func tabs(_ notice: TabNotice) -> Toast {
    Toast(
      key: "device-tabs", title: notice.title, detail: notice.detail, systemImage: "macbook.and.iphone",
      tone: notice.isProblem ? .warning : .neutral, length: .long)
  }
}
