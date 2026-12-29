#if os(iOS)
import ArdiaShell
import Foundation
import Synchronization
import WebKit

private final class FirstAnswer: Sendable {
  private let waiting: Mutex<CheckedContinuation<Bool, Never>?>

  init(_ continuation: CheckedContinuation<Bool, Never>) { waiting = Mutex(continuation) }

  nonisolated func give(_ answer: Bool) { waiting.withLock { $0.take() }?.resume(returning: answer) }
}

extension WebTab {
  static let unsavedDeadline = Duration.milliseconds(1500)

  func mayLoseWork(_ script: String) async -> Bool {
    guard let webView else { return false }
    return await withCheckedContinuation { continuation in
      let first = FirstAnswer(continuation)
      webView.callAsyncJavaScript(script, arguments: [:], in: nil, in: .defaultClient) { result in
        first.give((try? result.get()) as? Bool ?? true)
      }
      Task {
        try? await Task.sleep(for: Self.unsavedDeadline)
        first.give(true)
      }
    }
  }
}

extension WebSession {
  public func reasonToKeep(tab id: String, unsavedWork script: String) async -> TabStay? {
    guard let tab = existingTab(id), let webView = tab.webView else { return nil }
    if tab.isCapturing { return .call }
    if downloads.isDownloading(from: webView) { return .download }
    return await tab.mayLoseWork(script) ? .unsaved : nil
  }
}
#endif
