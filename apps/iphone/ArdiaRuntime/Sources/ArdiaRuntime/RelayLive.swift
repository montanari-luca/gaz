import ArdiaCoreKit
import Foundation

nonisolated struct RelayPause: Sendable {
  static let first = Duration.seconds(1)
  static let longest = Duration.seconds(300)

  private var next = first

  mutating func take(jitter: Double) -> Duration {
    defer { next = min(next * 2, Self.longest) }
    return next + .milliseconds(Int(min(max(jitter, 0), 1) * 1_000))
  }

  mutating func reset() {
    next = Self.first
  }
}

nonisolated enum RelayNews: Hashable, Sendable {
  case changed(UInt64)
  case mail
  case pong

  static let longest = 4096

  private struct Note: Decodable {
    let seq: UInt64
    let mail: String?
  }

  static func read(_ message: URLSessionWebSocketTask.Message) -> RelayNews? {
    let data: Data
    switch message {
    case .string(let text):
      if text == "pong" { return .pong }
      data = Data(text.utf8)
    case .data(let bytes): data = bytes
    @unknown default: return nil
    }
    guard data.count <= longest, let note = try? JSONDecoder().decode(Note.self, from: data) else { return nil }
    return note.mail == nil ? .changed(note.seq) : .mail
  }
}

final class RelayLive {
  static let quiet = Duration.seconds(50)
  static let pongWait = Duration.seconds(10)

  private var listening: Task<Void, Never>?

  isolated deinit {
    listening?.cancel()
  }

  func follow(_ request: RelayRequest?, over connection: RelayConnection, heard: @escaping @MainActor (UInt64) -> Void) {
    listening?.cancel()
    guard let asked = request.flatMap(Self.opening) else {
      listening = nil
      return
    }
    listening = Task {
      var pause = RelayPause()
      while !Task.isCancelled {
        if await Self.listen(asked, session: connection.session, heard: heard) { pause.reset() }
        try? await Task.sleep(for: pause.take(jitter: .random(in: 0...1)))
      }
    }
  }

  static func opening(_ request: RelayRequest) -> URLRequest? {
    guard var asked = RelayConnection.urlRequest(request), let url = asked.url,
      var parts = URLComponents(url: url, resolvingAgainstBaseURL: false)
    else { return nil }
    parts.scheme = url.scheme == "https" ? "wss" : "ws"
    asked.url = parts.url
    asked.timeoutInterval = (quiet + pongWait) * 2 / .seconds(1)
    return asked
  }

  func stop() {
    listening?.cancel()
    listening = nil
  }

  private static func listen(_ asked: URLRequest, session: URLSession, heard: (UInt64) -> Void) async -> Bool {
    let socket = session.webSocketTask(with: asked)
    socket.maximumMessageSize = RelayNews.longest
    socket.delegate = RelaySocketGuard()
    socket.resume()
    let clock = ContinuousClock()
    var lastHeard = clock.now
    let watch = Task {
      while !Task.isCancelled {
        try await clock.sleep(until: lastHeard + quiet)
        guard clock.now >= lastHeard + quiet else { continue }
        let asked = clock.now
        try? await socket.send(.string("ping"))
        try await clock.sleep(for: pongWait)
        guard lastHeard >= asked else { return socket.cancel(with: .goingAway, reason: nil) }
      }
    }
    defer {
      watch.cancel()
      socket.cancel(with: .goingAway, reason: nil)
    }
    var hasHeard = false
    return await withTaskCancellationHandler {
      while !Task.isCancelled, let message = try? await socket.receive(), let news = RelayNews.read(message) {
        hasHeard = true
        lastHeard = clock.now
        if case .changed(let seq) = news { heard(seq) }
      }
      return hasHeard
    } onCancel: {
      socket.cancel(with: .goingAway, reason: nil)
    }
  }
}

nonisolated private final class RelaySocketGuard: NSObject, URLSessionTaskDelegate {
  func urlSession(
    _ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse, newRequest request: URLRequest,
    completionHandler: @escaping (URLRequest?) -> Void
  ) {
    completionHandler(nil)
  }
}
