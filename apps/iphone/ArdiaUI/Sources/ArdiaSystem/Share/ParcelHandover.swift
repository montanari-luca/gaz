import Foundation

public nonisolated struct ParcelHandover: Sendable {
  public static let folder = "Parcels"
  public static let letter = "parcel.json"
  public static let content = "content"

  struct Made: Sendable {
    let hidden: URL
    let shown: URL
  }

  private let directory: URL?
  private let nowMs: @Sendable () -> Int64

  public init(
    directory: URL? = AppGroup.systemDirectory, nowMs: @escaping @Sendable () -> Int64 = { Int64(Date().timeIntervalSince1970 * 1000) }
  ) {
    self.directory = directory?.appending(path: Self.folder, directoryHint: .isDirectory)
    self.nowMs = nowMs
  }

  public func leave(text: String, for devices: [String]?) throws(ParcelFailure) {
    try show([try make(text: text, for: devices)])
  }

  public func leave(file: URL, name: String, for devices: [String]?) throws(ParcelFailure) {
    try show([try make(file: file, name: name, for: devices)])
  }

  func make(text: String, for devices: [String]?) throws(ParcelFailure) -> Made {
    try make(isText: true, name: "", for: devices) { place throws(ParcelFailure) in
      do { try Data(text.utf8).write(to: place) } catch { throw .couldNotSave }
    }
  }

  func make(file: URL, name: String, for devices: [String]?) throws(ParcelFailure) -> Made {
    try make(isText: false, name: name, for: devices) { place throws(ParcelFailure) in
      try Self.check(file)
      do { try FileManager.default.copyItem(at: file, to: place) } catch { throw .couldNotSave }
      try Self.check(place)
    }
  }

  static func check(_ file: URL) throws(ParcelFailure) {
    guard let values = try? URL(filePath: file.path(percentEncoded: false)).resourceValues(forKeys: [.isRegularFileKey, .fileSizeKey]) else {
      throw .unreadable
    }
    guard values.isRegularFile == true else { throw .notAFile }
    guard Int64(values.fileSize ?? 0) <= SharedParcel.mostBytes else { throw .tooLarge }
  }

  func show(_ parcels: [Made]) throws(ParcelFailure) {
    for parcel in parcels {
      do { try FileManager.default.moveItem(at: parcel.hidden, to: parcel.shown) } catch {
        discard(parcels)
        throw .couldNotSave
      }
    }
  }

  func discard(_ parcels: [Made]) {
    for place in parcels.flatMap({ [$0.shown, $0.hidden] }) { try? FileManager.default.removeItem(at: place) }
  }

  private func make(isText: Bool, name: String, for devices: [String]?, fill: (URL) throws(ParcelFailure) -> Void) throws(ParcelFailure) -> Made {
    guard let directory else { throw .couldNotSave }
    let now = nowMs()
    let id = String(format: "%013lld-", now) + UUID().uuidString.lowercased()
    let making = directory.appending(path: "." + id, directoryHint: .isDirectory)
    let files = FileManager.default
    do {
      let attributes: [FileAttributeKey: Any] = [.protectionKey: FileProtectionType.completeUntilFirstUserAuthentication]
      try files.createDirectory(at: making, withIntermediateDirectories: true, attributes: attributes)
    } catch {
      throw .couldNotSave
    }
    var isWhole = false
    defer { if !isWhole { try? files.removeItem(at: making) } }
    try fill(making.appending(path: Self.content))
    do {
      let letter = ParcelLetter(isText: isText, name: name, to: devices, createdMs: now)
      try JSONEncoder().encode(letter).write(to: making.appending(path: Self.letter))
    } catch {
      throw .couldNotSave
    }
    isWhole = true
    return Made(hidden: making, shown: directory.appending(path: id, directoryHint: .isDirectory))
  }
}
