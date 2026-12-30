#if os(iOS)
import Foundation
import WebKit

public nonisolated struct PageWorkScripts: Sendable {
  let handler: String
  let watch: String
  let ask: String

  public init(handler: String, watch: String, ask: String) {
    self.handler = handler
    self.watch = watch
    self.ask = ask
  }
}

final class PageWork {
  static let deadline = Duration.milliseconds(1500)
  private static let world = WKContentWorld.world(name: PageScripts.mediaWorldName)

  private let proxy = ScriptMessageProxy()
  private var scripts: PageWorkScripts?
  private var frames: [String: WKFrameInfo] = [:]

  init() {
    proxy.receive = { [weak self] message in self?.received(message) }
  }

  func watch(_ controller: WKUserContentController, with scripts: PageWorkScripts?) {
    self.scripts = scripts
    frames = [:]
    guard let scripts else { return }
    controller.addUserScript(WKUserScript(source: scripts.watch, injectionTime: .atDocumentStart, forMainFrameOnly: false, in: Self.world))
    controller.add(proxy, contentWorld: Self.world, name: scripts.handler)
  }

  func stop(_ controller: WKUserContentController) {
    frames = [:]
    guard let scripts else { return }
    controller.removeScriptMessageHandler(forName: scripts.handler, contentWorld: Self.world)
  }

  private func received(_ message: WKScriptMessage) {
    guard let body = message.body as? [String: String] else { return }
    if let gone = body["gone"] { frames[gone] = nil }
    guard let here = body["here"] else { return }
    if message.frameInfo.isMainFrame { frames = [:] } else { frames[here] = message.frameInfo }
  }

  func mayBeLost(in view: WKWebView) async -> Bool {
    guard let scripts else { return true }
    return await withCheckedContinuation { continuation in
      let answers = Answers(waiting: frames.count + 1) { continuation.resume(returning: $0) }
      let all: [(id: String?, frame: WKFrameInfo?)] = [(nil, nil)] + frames.map { ($0.key, $0.value) }
      for (id, frame) in all {
        view.callAsyncJavaScript(scripts.ask, arguments: [:], in: frame, in: Self.world) { [weak self] result in
          if let id, case .failure(let error) = result, (error as? WKError)?.code == .javaScriptInvalidFrameTarget {
            self?.frames[id] = nil
            answers.add(mayBeLost: false)
          } else {
            answers.add(mayBeLost: (try? result.get()) as? Bool ?? true)
          }
        }
      }
      Task {
        try? await Task.sleep(for: Self.deadline)
        answers.finish(mayBeLost: true)
      }
    }
  }

  final class Answers {
    private var waiting: Int
    private var end: ((Bool) -> Void)?

    init(waiting: Int, end: @escaping (Bool) -> Void) {
      self.waiting = waiting
      self.end = end
    }

    func add(mayBeLost: Bool) {
      waiting -= 1
      if mayBeLost || waiting == 0 { finish(mayBeLost: mayBeLost) }
    }

    func finish(mayBeLost: Bool) {
      end?(mayBeLost)
      end = nil
    }
  }
}
#endif
