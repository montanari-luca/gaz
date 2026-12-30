import ArdiaCoreKit
import Foundation
import Synchronization

nonisolated public final class RelayConnection: RelayWire {
  static let grace: TimeInterval = 3

  let session: URLSession
  private let carriers = Mutex<[ObjectIdentifier: RelayCarrier]>([:])

  public init() {
    let configuration = URLSessionConfiguration.ephemeral
    configuration.httpCookieStorage = nil
    configuration.httpShouldSetCookies = false
    configuration.urlCredentialStorage = nil
    configuration.urlCache = nil
    configuration.requestCachePolicy = .reloadIgnoringLocalCacheData
    configuration.waitsForConnectivity = false
    session = URLSession(configuration: configuration)
  }

  deinit {
    session.invalidateAndCancel()
  }

  static func isAllowed(_ url: URL) -> Bool {
    if url.scheme == "https" { return url.host()?.isEmpty == false && url.user() == nil }
    #if targetEnvironment(simulator)
      return url.scheme == "http" && url.host() == "127.0.0.1"
    #else
      return false
    #endif
  }

  static func urlRequest(_ request: RelayRequest) -> URLRequest? {
    guard let url = URL(string: request.url), isAllowed(url) else { return nil }
    var asked = URLRequest(url: url, timeoutInterval: TimeInterval(request.waitMs) / 1000)
    asked.httpMethod =
      switch request.method {
      case .get: "GET"
      case .put: "PUT"
      case .post: "POST"
      case .delete: "DELETE"
      }
    if let token = request.token { asked.setValue("Bearer \(token)", forHTTPHeaderField: "authorization") }
    if let device = request.device { asked.setValue(device, forHTTPHeaderField: "x-gaz-device") }
    asked.httpBody = request.body
    return asked
  }

  public func send(request: RelayRequest) throws -> RelayReply {
    guard let asked = Self.urlRequest(request) else { throw RelayWireError.Unreachable }
    let task = session.dataTask(with: asked)
    let carrier = RelayCarrier(task: task, mostBytes: Int(clamping: request.mostBytes))
    task.delegate = carrier
    carriers.withLock { $0[ObjectIdentifier(carrier)] = carrier }
    defer { _ = carriers.withLock { $0.removeValue(forKey: ObjectIdentifier(carrier)) } }
    task.resume()
    return try carrier.wait(asked.timeoutInterval + Self.grace)
  }

  public func stop() {
    for carrier in carriers.withLock({ Array($0.values) }) { carrier.end(.failure(.Stopped)) }
  }
}

nonisolated final class RelayCarrier: NSObject, URLSessionDataDelegate, Sendable {
  private struct State {
    var status: UInt16 = 0
    var body = Data()
    var end: Result<RelayReply, RelayWireError>?
  }

  private let task: URLSessionDataTask
  private let mostBytes: Int
  private let done = DispatchSemaphore(value: 0)
  private let state = Mutex(State())

  init(task: URLSessionDataTask, mostBytes: Int) {
    self.task = task
    self.mostBytes = mostBytes
  }

  func end(_ result: Result<RelayReply, RelayWireError>) {
    let isFirst = state.withLock { state in
      guard state.end == nil else { return false }
      state.end = result
      state.body = Data()
      return true
    }
    guard isFirst else { return }
    if case .failure = result { task.cancel() }
    done.signal()
  }

  func wait(_ seconds: TimeInterval) throws -> RelayReply {
    if done.wait(timeout: .now() + seconds) == .timedOut { end(.failure(.Unreachable)) }
    return try (state.withLock { $0.end } ?? .failure(.Unreachable)).get()
  }

  func urlSession(
    _ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse, newRequest request: URLRequest,
    completionHandler: @escaping (URLRequest?) -> Void
  ) {
    completionHandler(nil)
  }

  func urlSession(
    _ session: URLSession, dataTask: URLSessionDataTask, didReceive response: URLResponse,
    completionHandler: @escaping (URLSession.ResponseDisposition) -> Void
  ) {
    guard let response = response as? HTTPURLResponse else {
      end(.failure(.Unreachable))
      return completionHandler(.cancel)
    }
    guard response.expectedContentLength <= Int64(mostBytes) else {
      end(.failure(.TooLong))
      return completionHandler(.cancel)
    }
    state.withLock { $0.status = UInt16(clamping: response.statusCode) }
    completionHandler(.allow)
  }

  func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) {
    let isTooLong = state.withLock { state in
      guard state.end == nil else { return false }
      state.body.append(data)
      return state.body.count > mostBytes
    }
    if isTooLong { end(.failure(.TooLong)) }
  }

  func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: (any Error)?) {
    guard error == nil else { return end(.failure(.Unreachable)) }
    let reply = state.withLock { RelayReply(status: $0.status, body: $0.body) }
    end(.success(reply))
  }
}
