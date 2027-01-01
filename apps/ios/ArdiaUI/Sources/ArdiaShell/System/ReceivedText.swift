import Foundation
#if canImport(UIKit)
  import UIKit
#endif

public enum ReceivedText {
  nonisolated public static func link(in text: String) -> URL? {
    let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
    guard trimmed.utf8.count <= 32 * 1024, !trimmed.contains(where: \.isWhitespace), let url = URL(string: trimmed),
      let scheme = url.scheme?.lowercased(), scheme == "https" || scheme == "http", url.host()?.isEmpty == false
    else { return nil }
    return url
  }

  #if canImport(UIKit)
    public static func copy(_ text: String, core: (any CoreServices)?) {
      if let link = link(in: text), let core { return LinkPasteboard.copy(core.cleanLink(link), isPrivate: false) }
      UIPasteboard.general.string = text
    }
  #endif
}
