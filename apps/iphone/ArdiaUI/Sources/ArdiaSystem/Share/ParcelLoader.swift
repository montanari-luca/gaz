import Foundation
import UniformTypeIdentifiers

public nonisolated enum ParcelLoader {
  static func fileType(of provider: NSItemProvider) -> UTType? {
    let types = provider.registeredTypeIdentifiers.compactMap { UTType($0) }
    guard !types.contains(where: { $0.conforms(to: .propertyList) }) else { return nil }
    let isOnDisk = types.contains { $0.conforms(to: .fileURL) }
    if !isOnDisk, types.contains(where: { $0.conforms(to: .url) || $0.conforms(to: .plainText) }) { return nil }
    let content = types.first { !$0.conforms(to: .url) && ($0.conforms(to: .data) || $0.conforms(to: .content)) }
    return content ?? (isOnDisk ? .fileURL : nil)
  }

  static func fileName(of provider: NSItemProvider) -> String? {
    guard let type = fileType(of: provider) else { return nil }
    let name = LinkRules.label(provider.suggestedName ?? "", limit: 200)
    guard !name.isEmpty else {
      return type.conforms(to: .image) ? String(localized: "Photo") : type.conforms(to: .movie) ? String(localized: "Video") : String(localized: "File")
    }
    return name
  }

  public static func leave(
    _ parcels: [SharedParcel], from request: ShareInputLoader.Request, for devices: [String]?, at handover: ParcelHandover
  ) async throws(ParcelFailure) {
    var made: [ParcelHandover.Made] = []
    do throws(ParcelFailure) {
      for parcel in parcels { made.append(try await make(parcel, from: request, for: devices, at: handover)) }
    } catch {
      handover.discard(made)
      throw error
    }
    try handover.show(made)
  }

  private static func make(
    _ parcel: SharedParcel, from request: ShareInputLoader.Request, for devices: [String]?, at handover: ParcelHandover
  ) async throws(ParcelFailure) -> ParcelHandover.Made {
    switch parcel {
    case .text(let text): return try handover.make(text: text, for: devices)
    case .file(_, let index):
      guard request.providers.indices.contains(index) else { throw .unreadable }
      return try await make(request.providers[index], for: devices, at: handover)
    }
  }

  private static func make(_ provider: NSItemProvider, for devices: [String]?, at handover: ParcelHandover) async throws(ParcelFailure) -> ParcelHandover.Made {
    guard let type = fileType(of: provider) else { throw .unreadable }
    let result: Result<ParcelHandover.Made, ParcelFailure> = await withCheckedContinuation { continuation in
      let take: @Sendable (URL?) -> Void = { file in
        guard let file else { return continuation.resume(returning: .failure(.unreadable)) }
        continuation.resume(returning: Result { () throws(ParcelFailure) in
          try handover.make(file: file, name: file.lastPathComponent, for: devices)
        })
      }
      if type == .fileURL {
        _ = provider.loadObject(ofClass: URL.self) { url, _ in
          let isScoped = url?.startAccessingSecurityScopedResource() == true
          take(url)
          if isScoped { url?.stopAccessingSecurityScopedResource() }
        }
      } else {
        provider.loadFileRepresentation(forTypeIdentifier: type.identifier) { url, _ in take(url) }
      }
    }
    return try result.get()
  }
}
