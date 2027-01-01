#if os(iOS)
import ArdiaShell
import WebKit

extension WebSession {
  public func reasonToKeep(tab id: String) async -> TabStay? {
    guard let tab = existingTab(id), let webView = tab.webView else { return nil }
    if tab.isCapturing { return .call }
    if downloads.isDownloading(from: webView) { return .download }
    return await tab.work.mayBeLost(in: webView) ? .unsaved : nil
  }
}
#endif
