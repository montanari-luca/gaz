import Foundation

public nonisolated struct SystemTaker: Codable, Hashable, Identifiable, Sendable {
  public var id: String
  public var name: String
  public var isPhone: Bool

  public init(id: String, name: String, isPhone: Bool = false) {
    self.id = id
    self.name = name
    self.isPhone = isPhone
  }

  public var symbol: String {
    isPhone ? "iphone" : SystemMac(id: id, name: name).symbol
  }

  func sanitized() -> SystemTaker? {
    guard let id = SystemText.identifier(id) else { return nil }
    let name = LinkRules.label(name, limit: SystemMac.nameLimit)
    return SystemTaker(id: id, name: name.isEmpty ? String(localized: "Device") : name, isPhone: isPhone)
  }
}

public nonisolated struct SystemTakers: Codable, Hashable, Sendable {
  public static let limit = 16

  public var devices: [SystemTaker]
  public var takesFiles: Bool

  public init(devices: [SystemTaker] = [], takesFiles: Bool = false) {
    self.devices = devices
    self.takesFiles = takesFiles
  }

  func sanitized() -> SystemTakers {
    var seen = Set<String>()
    let devices = devices.compactMap { $0.sanitized() }.filter { seen.insert($0.id).inserted }
    return SystemTakers(devices: Array(devices.prefix(Self.limit)), takesFiles: takesFiles)
  }
}
