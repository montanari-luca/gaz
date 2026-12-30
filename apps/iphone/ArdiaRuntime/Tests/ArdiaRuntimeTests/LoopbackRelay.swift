import Foundation
import Network
import Synchronization

nonisolated final class LoopbackRelay: Sendable {
  struct Answer: Sendable {
    var status: Int
    var body: Data
    var headers: [String: String] = [:]

    static func json(_ value: Any, status: Int = 200) -> Answer {
      Answer(status: status, body: (try? JSONSerialization.data(withJSONObject: value)) ?? Data())
    }

    static func refusal(_ status: Int, _ code: String) -> Answer { json(["error": code], status: status) }
  }

  struct Asked: Sendable {
    var method: String
    var target: String
    var headers: [String: String]
    var body: Data
  }

  private struct File {
    var scope: String
    var id: String
    var bytes: Data?
  }

  private struct State {
    var files: [File] = []
    var parts: [String: [Int: Data]] = [:]
    var asked: [Asked] = []
    var connections: [NWConnection] = []
    var instead: (@Sendable (Asked) -> Answer?)?
    var onAsked: (@Sendable (Asked) -> Void)?
  }

  private let listener: NWListener
  private let queue = DispatchQueue(label: "loopback-relay")
  private let state = Mutex(State())

  init() async throws {
    let parameters = NWParameters.tcp
    parameters.requiredLocalEndpoint = .hostPort(host: "127.0.0.1", port: .any)
    listener = try NWListener(using: parameters)
    listener.newConnectionHandler = { [weak self] in self?.accept($0) }
    let states = AsyncStream<NWListener.State> { continuation in
      listener.stateUpdateHandler = { continuation.yield($0) }
    }
    listener.start(queue: queue)
    for await state in states {
      if case .ready = state { return }
      if case .failed(let error) = state { throw error }
    }
  }

  var address: String { "127.0.0.1:\(listener.port?.rawValue ?? 0)" }
  var asked: [Asked] { state.withLock { $0.asked } }
  var stored: Int { state.withLock { $0.files.count { $0.bytes != nil } } }

  var heldParts: [String: [Int: Data]] { state.withLock { $0.parts } }

  func fill(from chain: URL) throws {
    for scope in try FileManager.default.contentsOfDirectory(at: chain, includingPropertiesForKeys: nil) {
      for file in (try? FileManager.default.contentsOfDirectory(at: scope, includingPropertiesForKeys: nil)) ?? [] where file.pathExtension == "nns" {
        let (scope, id, bytes) = (scope.lastPathComponent, file.deletingPathExtension().lastPathComponent, try Data(contentsOf: file))
        state.withLock { $0.files.append(File(scope: scope, id: id, bytes: bytes)) }
      }
    }
  }

  func answer(instead: (@Sendable (Asked) -> Answer?)?) { state.withLock { $0.instead = instead } }
  func onAsked(_ action: (@Sendable (Asked) -> Void)?) { state.withLock { $0.onAsked = action } }

  func stop() {
    listener.cancel()
    for connection in state.withLock({ $0.connections }) { connection.cancel() }
  }

  private func accept(_ connection: NWConnection) {
    state.withLock { $0.connections.append(connection) }
    connection.start(queue: queue)
    read(connection, after: Data())
  }

  private func read(_ connection: NWConnection, after earlier: Data) {
    connection.receive(minimumIncompleteLength: 1, maximumLength: 1 << 20) { [weak self] data, _, isComplete, error in
      let received = earlier + (data ?? Data())
      guard let self else { return }
      guard let asked = Self.parse(received) else {
        if !isComplete, error == nil { self.read(connection, after: received) }
        return
      }
      let (instead, onAsked) = self.state.withLock { state in
        state.asked.append(asked)
        return (state.instead, state.onAsked)
      }
      onAsked?(asked)
      let answer = instead?(asked) ?? self.answer(asked)
      var head = "HTTP/1.1 \(answer.status) X\r\ncontent-length: \(answer.body.count)\r\nconnection: close\r\n"
      for (name, value) in answer.headers { head += "\(name): \(value)\r\n" }
      connection.send(content: Data((head + "\r\n").utf8) + answer.body, completion: .contentProcessed { _ in connection.cancel() })
    }
  }

  private static func parse(_ data: Data) -> Asked? {
    guard let end = data.range(of: Data("\r\n\r\n".utf8)) else { return nil }
    let lines = String(decoding: data[..<end.lowerBound], as: UTF8.self).components(separatedBy: "\r\n")
    let first = lines[0].split(separator: " ").map(String.init)
    guard first.count == 3 else { return nil }
    var headers: [String: String] = [:]
    for line in lines.dropFirst() {
      let parts = line.split(separator: ":", maxSplits: 1).map { $0.trimmingCharacters(in: .whitespaces) }
      if parts.count == 2 { headers[parts[0].lowercased()] = parts[1] }
    }
    let body = Data(data[end.upperBound...])
    guard body.count >= Int(headers["content-length"] ?? "0") ?? 0 else { return nil }
    return Asked(method: first[0], target: first[1], headers: headers, body: body)
  }

  private func answer(_ asked: Asked) -> Answer {
    let url = URLComponents(string: "http://relay\(asked.target)")
    let parts = (url?.path ?? "").split(separator: "/").map(String.init)
    guard parts.count >= 3, parts[0] == "v1" else { return .refusal(404, "none") }
    let asks = (try? JSONSerialization.jsonObject(with: asked.body)) as? [String: Any]
    let ids = asks?["ids"] as? [String] ?? []
    return state.withLock { state in
      switch (asked.method, parts[1]) {
      case ("GET", "changes"):
        let after = url?.queryItems?.first { $0.name == "after" }?.value.flatMap(Int.init) ?? 0
        let files = state.files.dropFirst(after).map { file -> [Any] in
          guard let bytes = file.bytes else { return [file.scope, file.id] }
          return [file.scope, file.id, bytes.count, 0]
        }
        return .json(["seq": state.files.count, "epoch": "one", "floor": 0, "more": false, "reset": false, "files": files])
      case ("PUT", "file"):
        guard parts.count == 5 else { return .refusal(400, "bad-request") }
        if let known = state.files.first(where: { $0.scope == parts[3] && $0.id == parts[4] }) {
          return known.bytes == asked.body ? .json(["ok": true]) : .refusal(409, "exists")
        }
        state.files.append(File(scope: parts[3], id: parts[4], bytes: asked.body))
        return .json(["ok": true])
      case ("POST", "read"):
        var body = Data()
        for id in ids {
          guard let bytes = state.files.first(where: { $0.id == id })?.bytes else { continue }
          body += Data(id.utf8)
          withUnsafeBytes(of: UInt32(bytes.count).bigEndian) { body += Data($0) }
          body += bytes
        }
        return Answer(status: 200, body: body)
      case ("POST", "remove"):
        for index in state.files.indices where ids.contains(state.files[index].id) { state.files[index].bytes = nil }
        return .json(["ok": true])
      case ("PUT", "drop"):
        guard parts.count == 4, let part = Int(parts[3]) else { return .refusal(400, "bad-request") }
        state.parts[parts[2], default: [:]][part] = asked.body
        return .json(["ok": true])
      case ("GET", "drop"):
        guard parts.count == 4, let part = Int(parts[3]), let bytes = state.parts[parts[2]]?[part] else { return .refusal(404, "none") }
        return Answer(status: 200, body: bytes)
      case ("DELETE", "drop"):
        guard parts.count == 3 else { return .refusal(400, "bad-request") }
        state.parts[parts[2]] = nil
        return .json(["ok": true])
      case ("PUT", "chain"): return .json(["ok": true])
      default: return .refusal(404, "none")
      }
    }
  }
}
